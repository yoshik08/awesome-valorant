//! Clips: recording while you are in a match, and the folder they lie in. What is recorded and how is `sv-recorder`'s job,
//! what is worth keeping `sv_shared::highlights`'. Here both meet the match you play and Riot's details of it.
//!
//! A clip that is worth showing goes straight into your folder. One that only Riot's details can tell about (a clutch, a
//! first blood) waits in a folder of the app's own, and either joins the others after the match or is deleted.

use crate::game_log::{GameLog, Said};
use crate::hotkey::{HotKey, play_chirp};
use crate::players::priority;
use crate::riot::Session;
use crate::time::{Time, random_hex};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
pub use sv_recorder::{Done, Keeper, Options, Quality, Sound, Status, bitrate, microphones};
use sv_recorder::{Recorder, mp4};
use sv_shared::highlights::{Event, Info, State, has_rounds, is_quick, live_events, over_limit, settle, verdict};
use sv_shared::live::Live;

/// A clip whose match Riot says nothing about isn't worth its space for longer.
const WAITS: i64 = 3 * 86_400_000;
/// With less than this much room on the disk nothing is recorded: Windows itself needs some.
const ROOM: u64 = 3 << 30;

/// The settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Wishes {
    pub on: bool,
    pub events: BTreeSet<Event>,
    /// Windows' number of the key, and the seconds it saves. `None`: no key.
    pub key: Option<(u32, u32)>,
    /// Two quiet notes when the key was heard.
    pub chirp: bool,
    pub before: u32,
    pub after: u32,
    pub lines: u32,
    pub fps: u32,
    pub quality: Quality,
    pub sound: bool,
    pub microphone: Option<String>,
    pub voice: i32,
    /// Also in deathmatch and other modes without rounds.
    pub endless: bool,
    /// Your folder.
    pub folder: PathBuf,
    /// Bytes; 0 for no limit.
    pub limit: u64,
}

/// Starts a recording: the real thing, or a pretend one on the mock.
pub trait Camera: Send + Sync {
    /// The game's window and its program, when it is on screen.
    fn game(&self) -> Option<Target>;
    fn start(&self, o: Options, keeper: Arc<dyn Keeper>) -> Result<Box<dyn Running>, String>;
    /// Whether Windows may be asked for a key.
    fn has_keys(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub window: isize,
    pub process: u32,
    pub panel: Option<(u32, u32)>,
}

/// Dropping it finishes what is open and waits for the files.
pub trait Running: Send {
    /// This many rounds are over, the last one since `ago` milliseconds.
    fn round(&self, played: i64, ago: i64);
    /// A round began `ago` milliseconds ago.
    fn begins(&self, ago: i64);
    fn save(&self);
    fn status(&self) -> Status;
}

impl Running for Recorder {
    fn round(&self, played: i64, ago: i64) {
        Self::round(self, played, ago);
    }
    fn begins(&self, ago: i64) {
        Self::begins(self, ago);
    }
    fn save(&self) {
        Self::save(self);
    }
    fn status(&self) -> Status {
        Self::status(self)
    }
}

pub struct ThisPc;

impl Camera for ThisPc {
    fn game(&self) -> Option<Target> {
        let process = crate::pc::programs::id_of(crate::pc::GAME)?;
        sv_recorder::window_of(process).map(|(window, panel)| Target { window, process, panel })
    }
    fn start(&self, o: Options, keeper: Arc<dyn Keeper>) -> Result<Box<dyn Running>, String> {
        Recorder::start(o, keeper).map(|r| Box::new(r) as _).map_err(|e| e.to_string())
    }
}

/// On the mock: nothing is recorded, everything else is as it would be.
pub struct Pretend;

struct PretendRunning;

impl Camera for Pretend {
    fn game(&self) -> Option<Target> {
        Some(Target { window: 0, process: 0, panel: None })
    }
    fn start(&self, _: Options, _: Arc<dyn Keeper>) -> Result<Box<dyn Running>, String> {
        Ok(Box::new(PretendRunning))
    }
    fn has_keys(&self) -> bool {
        false
    }
}

impl Running for PretendRunning {
    fn round(&self, _: i64, _: i64) {}
    fn begins(&self, _: i64) {}
    fn save(&self) {}
    fn status(&self) -> Status {
        Status { recording: true, encoder: "Pretend encoder".into(), source: "window", size: (1920, 1080), fps: 60, memory: 74 << 20, pictures: 3600, ..Default::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub file: PathBuf,
    pub info: Info,
    pub bytes: u64,
}

impl Clip {
    /// "31 Dec 2026, 18:53", in this PC's time.
    pub fn when(&self) -> String {
        let t = jiff::Timestamp::from_millisecond(self.info.at).unwrap_or_default().to_zoned(jiff::tz::TimeZone::system());
        t.strftime("%-d %b %Y, %H:%M").to_string()
    }
}

/// Everything about the match that a clip should know.
#[derive(Clone, Debug, Default)]
struct Scene {
    match_id: String,
    map: Option<String>,
    agent: Option<String>,
    queue: String,
    who: Option<String>,
    rounds: bool,
    /// Rounds so short that the score comes too late to tell them apart.
    quick: bool,
}

type Say = Box<dyn Fn(News) + Send + Sync>;

pub enum News {
    /// The list or the recorder's state is another one.
    Changed,
    Saved(String),
    Trouble(String),
}

#[derive(Default)]
struct Now {
    scene: Scene,
    running: Option<Box<dyn Running>>,
    key: Option<HotKey>,
    /// Reads the game's log while it records.
    reader: Option<Reader>,
    /// The log says when rounds begin and end, so nobody has to go by the score.
    log_knows: bool,
    /// The wishes it was started with.
    with: Option<Wishes>,
    /// And the game's window.
    target: Option<Target>,
    played: i64,
    /// Takes that were decided on and aren't in their place yet.
    decided: HashMap<u64, Info>,
    told: BTreeSet<String>,
    /// The app is ending: nothing begins any more.
    over: bool,
}

/// Dropping it ends the thread.
struct Reader(Arc<AtomicBool>);

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

pub struct Highlights {
    me: Weak<Self>,
    session: Arc<Session>,
    time: Arc<dyn Time>,
    camera: Box<dyn Camera>,
    /// The app's own folder for what waits.
    waiting: PathBuf,
    /// Valorant's `ShooterGame.log`.
    log: PathBuf,
    wishes: Box<dyn Fn() -> Wishes + Send + Sync>,
    say: Say,
    now: Mutex<Now>,
    /// One at a time moves and changes files.
    shelf: Mutex<()>,
    /// Looks at the game come one after the other, also when one waits for files.
    turn: Mutex<()>,
}

impl Highlights {
    pub fn new(session: Arc<Session>, time: Arc<dyn Time>, camera: Box<dyn Camera>, (waiting, log): (PathBuf, PathBuf), wishes: Box<dyn Fn() -> Wishes + Send + Sync>, say: Say) -> Arc<Self> {
        Arc::new_cyclic(|me| Self { me: me.clone(), session, time, camera, waiting, log, wishes, say, now: Mutex::default(), shelf: Mutex::default(), turn: Mutex::default() })
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn trouble(&self, text: &str) {
        // Once per match is enough.
        if self.now().told.insert(text.into()) {
            (self.say)(News::Trouble(text.into()));
        }
    }

    /// Called at every look at the game: starts with a match, ends with it, and says which round it is. May wait for files,
    /// so never on a thread that draws.
    pub fn follow(&self, live: &Live, who: Option<&str>) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let w = (self.wishes)();
        let game = match live {
            Live::InGame(g) if w.on => Some(g),
            _ => None,
        };
        let stop = {
            let mut n = self.now();
            // The game may have crashed and come back in the middle of its match: then it has another window.
            let lost = n.running.as_ref().is_some_and(|r| !r.status().recording) && self.camera.game().is_some_and(|t| n.target.is_some_and(|old| (old.window, old.process) != (t.window, t.process)));
            let goes_on = game.is_some_and(|g| g.id == n.scene.match_id) && n.with.as_ref() == Some(&w) && !lost;
            if goes_on { None } else { Some((n.reader.take(), n.key.take(), n.running.take())).filter(|o| o.2.is_some()) }
        };
        if stop.is_some() {
            log::info!("clips: the recording ends");
            // Waits until the last files are written. The scene is still this match's.
            drop(stop);
            (self.say)(News::Changed);
        }
        let Some(g) = game else {
            self.now().with = None;
            return;
        };
        let me = g.mine.iter().chain(&g.theirs).find(|r| r.is_me);
        let starts = {
            let mut n = self.now();
            if n.over {
                return;
            }
            if n.scene.match_id != g.id {
                (n.played, n.told) = (-1, BTreeSet::new());
            }
            n.scene = Scene {
                match_id: g.id.clone(),
                map: g.map.as_ref().map(|m| m.name.clone()),
                agent: me.and_then(|m| m.agent.as_ref()).map(|a| a.0.clone()),
                queue: g.queue.clone(),
                who: who.map(str::to_owned),
                rounds: !g.ffa && has_rounds(&g.queue, &g.mode),
                quick: is_quick(&g.queue, &g.mode),
            };
            n.running.is_none()
        };
        if starts {
            self.begin(w);
        }
        let mut n = self.now();
        // In team deathmatch the score counts kills: that would end a clip in the middle of a fight.
        let played = if n.scene.rounds { g.rounds } else { 0 };
        // It comes late, so it only says where a recording begins when the game's log knows better.
        if n.played != played
            && (n.played < 0 || !n.log_knows)
            && let Some(r) = &n.running
        {
            r.round(played, 0);
            n.played = played;
        }
    }

    fn begin(&self, w: Wishes) {
        // The window comes a little after the match; it is looked for again at the next look.
        let Some(t) = self.camera.game() else { return };
        let (rounds, quick) = {
            let n = self.now();
            (n.scene.rounds, n.scene.quick)
        };
        if room(&self.waiting).is_some_and(|r| r < ROOM) || room(&w.folder).is_some_and(|r| r < ROOM) {
            return self.trouble("No clips: the disk is almost full.");
        }
        // A match that began long ago says nothing about what the game writes today.
        let (log, last) = GameLog::open(&self.log);
        let log_knows = last.is_some_and(|t| crate::time::age(self.time.wall_ms(), t) < 10 * 60_000);
        let o = Options {
            window: t.window,
            panel: t.panel,
            lines: w.lines,
            fps: w.fps,
            quality: w.quality,
            sound: w.sound.then(|| Sound { process: t.process, microphone: w.microphone.clone(), volume: w.voice }),
            key: w.key.map_or(0, |k| k.1),
            before: w.before,
            after: w.after,
            watch: !w.events.is_empty() && (rounds || w.endless),
            comes_back: !rounds,
            // Where there are no rounds, or nobody says when they end, ten seconds make a fight.
            quiet: if rounds && (!quick || log_knows) { 110 } else { 10 },
            allow_processor: false,
            through_windows: false,
        };
        let Some(me) = self.me.upgrade() else { return };
        match self.camera.start(o, Arc::new(Shelf { id: random_hex(4), all: Arc::downgrade(&me) })) {
            Ok(r) => {
                let key = w.key.filter(|_| self.camera.has_keys());
                {
                    let mut n = self.now();
                    (n.running, n.with, n.target) = (Some(r), Some(w), Some(t));
                    // It doesn't know the round yet.
                    n.played = -1;
                    n.log_knows = log_knows;
                    n.reader = rounds.then(|| self.read_log(log)).flatten();
                }
                if let Some((code, _)) = key {
                    let me = self.me.clone();
                    let pressed = move || {
                        if let Some(me) = me.upgrade() {
                            me.save();
                        }
                    };
                    let got = HotKey::new(code, Arc::new(pressed));
                    if got.is_none() {
                        self.trouble("Another program uses your clip key. Pick another one in Settings › Clips.");
                    }
                    self.now().key = got;
                }
                (self.say)(News::Changed);
            }
            Err(e) => {
                log::error!("clips: {e}");
                self.trouble("Clips can’t be recorded right now. Settings › Diagnostics has the details.");
            }
        }
    }

    /// Tells the recorder when rounds begin and end, from the game's own log.
    fn read_log(&self, mut log: GameLog) -> Option<Reader> {
        let (stop, me) = (Arc::new(AtomicBool::new(false)), self.me.clone());
        let over = stop.clone();
        let run = move || {
            while !over.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(400));
                let news = log.news();
                let Some(me) = me.upgrade().filter(|_| !news.is_empty()) else { continue };
                let wall = me.time.wall_ms();
                let mut n = me.now();
                if over.load(Relaxed) {
                    return;
                }
                n.log_knows = true;
                for (t, said) in news {
                    let ago = (wall - t).max(0);
                    match (&n.running, said) {
                        (Some(r), Said::Over(k)) => {
                            log::info!("clips: round {k} ended {ago} ms ago");
                            r.round(k + 1, ago);
                        }
                        (Some(r), Said::Begins) => r.begins(ago),
                        (None, _) => {}
                    }
                }
            }
        };
        std::thread::Builder::new().name("clips: rounds".into()).stack_size(256 * 1024).spawn(run).ok()?;
        Some(Reader(stop))
    }

    /// The key was pressed. Says whether anything is being recorded.
    pub fn save(&self) -> bool {
        let n = self.now();
        let heard = n.running.as_ref().inspect(|r| r.save()).is_some();
        if heard && n.with.as_ref().is_some_and(|w| w.chirp) && self.camera.has_keys() {
            play_chirp();
        }
        heard
    }

    /// The match played now or last.
    pub fn last_match(&self) -> Option<String> {
        Some(self.now().scene.match_id.clone()).filter(|m| !m.is_empty())
    }

    pub fn status(&self) -> Option<Status> {
        self.now().running.as_ref().map(|r| r.status())
    }

    /// The app ends.
    pub fn stop(&self) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let all = {
            let mut n = self.now();
            (n.with, n.over) = (None, true);
            (n.reader.take(), n.key.take(), n.running.take())
        };
        drop(all);
    }

    // ---------- the folder ----------

    fn shelf(&self) -> MutexGuard<'_, ()> {
        self.shelf.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Your clips, the newest first. Goes through the folder, so not on a thread that draws.
    pub fn list(&self) -> Vec<Clip> {
        let mut all = read_folder(&(self.wishes)().folder);
        all.sort_by_key(|c| std::cmp::Reverse(c.info.at));
        all
    }

    /// Puts a finished file into your folder, under the name it should have.
    fn put_away(&self, from: &Path, info: &Info) -> std::io::Result<PathBuf> {
        let folder = (self.wishes)().folder;
        std::fs::create_dir_all(&folder)?;
        let to = free_name(&folder, &info.file_name(&stamp(info.at)), Some(from));
        if to != from && std::fs::rename(from, &to).is_err() {
            // Another disk.
            std::fs::copy(from, &to).inspect_err(|_| _ = std::fs::remove_file(&to))?;
            std::fs::remove_file(from)?;
        }
        Ok(to)
    }

    fn write(&self, file: &Path, info: &Info) -> std::io::Result<()> {
        mp4::write_note(&mut OpenOptions::new().read(true).write(true).open(file)?, &serde_json::to_vec(info)?)
    }

    /// Changes what a clip knows, and its name if that says something else now. Gives where it lies.
    pub fn change(&self, c: &Clip, f: impl FnOnce(&mut Info)) -> std::io::Result<PathBuf> {
        let _one = self.shelf();
        let mut info = read_info(&c.file)?;
        f(&mut info);
        self.write(&c.file, &info)?;
        let to = self.put_away(&c.file, &info).unwrap_or_else(|e| {
            log::info!("clips: the file keeps its name ({e})");
            c.file.clone()
        });
        (self.say)(News::Changed);
        Ok(to)
    }

    /// A new clip from a part of one, in milliseconds. The old one stays.
    pub fn trim(&self, c: &Clip, from: i64, to: i64) -> Result<PathBuf, String> {
        let _one = self.shelf();
        let part = self.waiting.join(format!("{}.part", random_hex(6)));
        let run = || -> std::io::Result<PathBuf> {
            std::fs::create_dir_all(&self.waiting)?;
            let info = read_info(&c.file)?;
            let mut cut = Info::default();
            let note = |at: i64, length: i64| {
                cut = Info { favorite: false, manual: true, ..info.cut(at / 10_000, length / 10_000) };
                serde_json::to_vec(&cut).unwrap_or_default()
            };
            mp4::trim(&mut File::open(&c.file)?, File::create(&part)?, from * 10_000, to * 10_000, note)?;
            self.put_away(&part, &cut)
        };
        let done = run().map_err(|e| {
            log::error!("clips: not trimmed ({e})");
            _ = std::fs::remove_file(&part);
            "The clip couldn’t be trimmed.".to_owned()
        });
        (self.say)(News::Changed);
        done
    }

    /// Into Windows' recycle bin.
    pub fn delete(&self, files: &[PathBuf]) -> bool {
        let _one = self.shelf();
        let gone = recycle(files);
        (self.say)(News::Changed);
        gone
    }

    /// Several rounds or lives got into one clip: each becomes one of its own, without encoding anything again.
    fn take_apart(&self, c: &Clip, pieces: &[(Option<(i64, i64)>, Info)]) -> std::io::Result<()> {
        // Nobody may be watching it: it goes afterwards.
        drop(OpenOptions::new().read(true).write(true).open(&c.file)?);
        let mut made = Vec::new();
        let run = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.waiting)?;
            for (window, info) in pieces {
                let (from, to) = window.unwrap_or((0, info.length));
                let part = self.waiting.join(format!("{}.part", random_hex(6)));
                made.push(part.clone());
                let mut cut = Info::default();
                let note = |at: i64, length: i64| {
                    cut = info.cut(at / 10_000, length / 10_000);
                    serde_json::to_vec(&cut).unwrap_or_default()
                };
                mp4::trim(&mut File::open(&c.file)?, File::create(&part)?, from * 10_000, to * 10_000, note)?;
                made.push(self.put_away(&part, &cut)?);
            }
            Ok(())
        };
        let done = { run }();
        match &done {
            Ok(()) if c.info.state == State::Waiting => std::fs::remove_file(&c.file)?,
            // You have seen this one.
            Ok(()) => _ = recycle(std::slice::from_ref(&c.file)),
            Err(_) => made.iter().for_each(|f| _ = std::fs::remove_file(f)),
        }
        done
    }

    fn keep_to_limit(&self) {
        let w = (self.wishes)();
        if w.limit == 0 {
            return;
        }
        let all = read_folder(&w.folder);
        let sizes: Vec<(u64, i64, bool)> = all.iter().map(|c| (c.bytes, c.info.at, c.info.favorite)).collect();
        let old: Vec<PathBuf> = over_limit(&sizes, w.limit).into_iter().map(|i| all[i].file.clone()).collect();
        if !old.is_empty() {
            log::info!("clips: {} old ones go to keep to the limit", old.len());
            recycle(&old);
        }
    }

    // ---------- after the match ----------

    /// Riot's details of a match are there, or should be: every clip of it is checked against them.
    pub async fn check(self: &Arc<Self>, match_id: &str) {
        let Some(me) = self.session.snapshot().puuid else { return };
        let all = self.clone().blocking(|s| [read_folder(&s.waiting), read_folder(&(s.wishes)().folder)].concat()).await;
        let mine: Vec<Clip> = all.into_iter().filter(|c| c.info.match_id.as_deref() == Some(match_id) && !c.info.checked && c.info.who.as_deref() == Some(&me)).collect();
        if mine.is_empty() {
            return;
        }
        let mut raw = None;
        // They can take some minutes.
        for wait in [0, 60, 180, 600] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            match self.session.match_details(&me, match_id, priority::FIRST).await {
                Ok(Some(j)) => {
                    raw = Some(j);
                    break;
                }
                Ok(None) => {}
                Err(e) => log::info!("clips: no match details yet ({e})"),
            }
        }
        let Some(raw) = raw else { return };
        let raw = Arc::new(raw);
        let mut left = mine;
        for _ in 0..10 {
            let (raw, me) = (raw.clone(), me.clone());
            left = self.clone().blocking(move |s| s.apply(&left, &raw, &me)).await;
            (self.say)(News::Changed);
            if left.is_empty() {
                break;
            }
            // Somebody watches it right now, so it can't be changed.
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    }

    async fn blocking<T: Send + 'static>(self: Arc<Self>, f: impl FnOnce(&Self) -> T + Send + 'static) -> T {
        tokio::task::spawn_blocking(move || f(&self)).await.expect("a job with files")
    }

    /// Gives the clips that couldn't be changed now.
    fn apply(&self, clips: &[Clip], raw: &Value, me: &str) -> Vec<Clip> {
        let _one = self.shelf();
        let infos: Vec<Info> = clips.iter().map(|c| c.info.clone()).collect();
        let w = (self.wishes)();
        let done = settle(&infos, raw, me, &w.events, (i64::from(w.before) * 1000, i64::from(w.after) * 1000));
        if done.is_none() {
            log::warn!("clips: Riot’s details don’t line up with {} clips", clips.len());
        }
        let (mut kept, mut gone, mut left) = (0, 0, Vec::new());
        for (i, c) in clips.iter().enumerate() {
            let waits = c.info.state == State::Waiting;
            let pieces = match &done {
                // What you have seen in your folder isn't taken away again, whatever Riot says: it only gets its right name.
                Some(d) if d[i].pieces.is_empty() && !waits => vec![(None, d[i].whole.clone())],
                Some(d) => d[i].pieces.clone(),
                // Nothing will ever say more about them.
                None if waits => Vec::new(),
                None => vec![(None, Info { checked: true, ..c.info.clone() })],
            };
            if pieces.is_empty() {
                gone += 1;
                _ = std::fs::remove_file(&c.file);
                continue;
            }
            kept += pieces.len();
            let put = match &pieces[..] {
                [(None, info)] => self.write(&c.file, info).and_then(|()| self.put_away(&c.file, info)).map(|_| ()),
                _ => self.take_apart(c, &pieces),
            };
            if let Err(e) = put {
                log::warn!("clips: one can’t be changed now ({e})");
                left.push(c.clone());
            }
        }
        log::info!("clips: checked against Riot’s details: {kept} kept, {gone} deleted");
        self.keep_to_limit();
        left
    }

    /// At the start: what an earlier run left behind is checked now, and what is too old goes.
    pub async fn catch_up(self: &Arc<Self>) {
        let left = self
            .clone()
            .blocking(|s| {
                let now = s.time.wall_ms();
                for f in std::fs::read_dir(&s.waiting).into_iter().flatten().flatten() {
                    // Never finished: the app or the PC stopped in the middle.
                    if f.path().extension().is_some_and(|e| e == "part") {
                        _ = std::fs::remove_file(f.path());
                    }
                }
                // Your folder couldn't be reached when these were done.
                let (done, left): (Vec<Clip>, Vec<Clip>) = read_folder(&s.waiting).into_iter().partition(|c| c.info.state == State::Kept);
                for c in done {
                    let _one = s.shelf();
                    if let Err(e) = s.put_away(&c.file, &c.info) {
                        log::warn!("clips: one still can’t be put into your folder ({e})");
                    }
                }
                let (old, new): (Vec<Clip>, Vec<Clip>) = left.into_iter().partition(|c| now - c.info.at > WAITS);
                old.iter().for_each(|c| _ = std::fs::remove_file(&c.file));
                // And what was shown at once but never checked: the app ended before Riot's details were there.
                let shown = read_folder(&(s.wishes)().folder).into_iter().filter(|c| !c.info.checked && now - c.info.at < WAITS);
                new.into_iter().chain(shown).filter_map(|c| c.info.match_id).collect::<BTreeSet<String>>()
            })
            .await;
        let playing = self.now().scene.match_id.clone();
        for id in left.into_iter().filter(|id| *id != playing) {
            self.check(&id).await;
        }
    }
}

/// Takes of one recording.
struct Shelf {
    id: String,
    all: Weak<Highlights>,
}

impl Keeper for Shelf {
    fn file(&self, id: u64) -> PathBuf {
        let dir = self.all.upgrade().map_or_else(std::env::temp_dir, |a| a.waiting.clone());
        dir.join(format!("{}-{id}.part", self.id))
    }

    fn keep(&self, done: &Done) -> Option<Vec<u8>> {
        let all = self.all.upgrade()?;
        let w = (all.wishes)();
        let mut n = all.now();
        let (kills, sure) = (done.kills.len(), done.kills.iter().filter(|k| k.1).count());
        let state = if done.manual { Some(State::Kept) } else { verdict(kills, sure, &w.events) }?;
        // Without rounds Riot's details have nothing to add, and a clip would wait for nothing.
        if state == State::Waiting && !n.scene.rounds {
            return None;
        }
        let info = Info {
            manual: done.manual,
            state,
            at: done.parts.first()?.1,
            parts: done.parts.clone(),
            length: done.length,
            events: if done.manual { Vec::new() } else { live_events(if state == State::Kept { sure } else { kills }) },
            kills: done.kills.iter().map(|k| k.0).collect(),
            doubt: done.kills.iter().filter(|k| !k.1).map(|k| k.0).collect(),
            match_id: Some(n.scene.match_id.clone()),
            round: done.round,
            map: n.scene.map.clone(),
            agent: n.scene.agent.clone(),
            queue: Some(n.scene.queue.clone()),
            who: n.scene.who.clone(),
            ..Default::default()
        };
        let note = serde_json::to_vec(&info).ok()?;
        n.decided.insert(done.id, info);
        Some(note)
    }

    fn saved(&self, file: PathBuf, done: &Done) {
        let Some(all) = self.all.upgrade() else { return };
        let Some(info) = all.now().decided.remove(&done.id) else { return };
        let _one = all.shelf();
        let whole = file.with_extension("mp4");
        let put = if info.state == State::Waiting { std::fs::rename(&file, &whole).map(|()| whole) } else { all.put_away(&file, &info) };
        match put {
            Ok(_) if info.state == State::Kept => {
                log::info!("clips: {} saved, {} s", info.name(), info.length / 1000);
                all.keep_to_limit();
                (all.say)(News::Saved(info.name()));
                (all.say)(News::Changed);
            }
            Ok(_) => {}
            Err(e) => {
                log::error!("clips: a clip couldn’t be put into your folder ({e})");
                // It waits beside the others, and is put away at the next start.
                _ = std::fs::rename(&file, file.with_extension("mp4"));
                all.trouble("A clip couldn’t be put into your clips folder. Check the folder in Settings › Clips. The clip is safe and gets there at the next start.");
            }
        }
    }

    fn trouble(&self, text: &str) {
        if let Some(a) = self.all.upgrade() {
            a.trouble(text);
        }
    }
}

// ---------- files ----------

fn read_info(file: &Path) -> std::io::Result<Info> {
    Ok(serde_json::from_slice(&mp4::read_words(&mut File::open(file)?)?)?)
}

/// Our clips in a folder. Anything else in it isn't ours and isn't shown.
fn read_folder(folder: &Path) -> Vec<Clip> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    all.filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")))
        .filter_map(|file| {
            let info = read_info(&file).ok()?;
            let bytes = std::fs::metadata(&file).ok()?.len();
            Some(Clip { file, info, bytes })
        })
        .collect()
}

/// A clip's little picture, as a JPEG.
pub fn picture(file: &Path) -> Option<Vec<u8>> {
    mp4::read_note(&mut File::open(file).ok()?).ok().map(|n| n.1).filter(|p| !p.is_empty())
}

/// "2026-12-30 21.14": sorts by itself, and Windows allows no colon.
fn stamp(at: i64) -> String {
    jiff::Timestamp::from_millisecond(at).unwrap_or_default().to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H.%M").to_string()
}

/// A name that no other file has. `mine` may keep the one it has.
fn free_name(folder: &Path, name: &str, mine: Option<&Path>) -> PathBuf {
    (1..).map(|n| folder.join(if n == 1 { format!("{name}.mp4") } else { format!("{name} ({n}).mp4") })).find(|p| !p.exists() || Some(p.as_path()) == mine).expect("there are enough numbers")
}

/// Bytes left on the disk of a folder, which need not exist yet.
fn room(folder: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let there = folder.ancestors().find(|a| a.exists())?;
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&windows::core::HSTRING::from(there), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Into the recycle bin, without asking: the app has asked already.
fn recycle(files: &[PathBuf]) -> bool {
    use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    use windows::core::PCWSTR;
    if files.is_empty() {
        return true;
    }
    // Each name ends with a zero, and the list with one more.
    let names: Vec<u16> = files.iter().flat_map(|f| std::os::windows::ffi::OsStrExt::encode_wide(f.as_os_str()).chain([0])).chain([0]).collect();
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(names.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16, ..Default::default() };
    // SAFETY: the names live until the call is over.
    let done = unsafe { SHFileOperationW(&mut op) };
    done == 0 && !op.fAnyOperationsAborted.as_bool()
}

/// `Videos` of this Windows user.
pub fn videos() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: Windows allocates the text; it is copied and freed once.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Http, NoAnswer, Request, Response};
    use crate::testing::TempDir;
    use futures::future::BoxFuture;
    use serde_json::json;
    use sv_recorder::mp4::{SECOND, VideoFormat, Writer, header_of, units};
    use sv_shared::live::{Game, MapInfo, Row};

    const VIDEO: &[u8] = include_bytes!("../../recorder/tests/data/tiny.h264");

    /// Hands the test what the recorder would have been given.
    #[derive(Default)]
    struct Film {
        started: Mutex<Vec<(Options, Arc<dyn Keeper>)>>,
        rounds: Arc<Mutex<Vec<i64>>>,
        saves: Arc<Mutex<u32>>,
        running: Arc<Mutex<i32>>,
        /// The game's window; another one after it crashed.
        window: Arc<Mutex<isize>>,
    }
    /// The last two: the window that is there, and the one being recorded.
    struct Reel(Arc<Mutex<Vec<i64>>>, Arc<Mutex<u32>>, Arc<Mutex<i32>>, Arc<Mutex<isize>>, isize);

    impl Camera for Arc<Film> {
        fn game(&self) -> Option<Target> {
            Some(Target { window: 7 + *self.window.lock().unwrap(), process: 8, panel: None })
        }
        fn start(&self, o: Options, keeper: Arc<dyn Keeper>) -> Result<Box<dyn Running>, String> {
            let window = o.window;
            self.started.lock().unwrap().push((o, keeper));
            *self.running.lock().unwrap() += 1;
            Ok(Box::new(Reel(self.rounds.clone(), self.saves.clone(), self.running.clone(), self.window.clone(), window)))
        }
        fn has_keys(&self) -> bool {
            false
        }
    }
    impl Running for Reel {
        fn round(&self, n: i64, _: i64) {
            self.0.lock().unwrap().push(n);
        }
        fn begins(&self, _: i64) {
            self.0.lock().unwrap().push(-1);
        }
        fn save(&self) {
            *self.1.lock().unwrap() += 1;
        }
        fn status(&self) -> Status {
            Status { recording: 7 + *self.3.lock().unwrap() == self.4, ..Default::default() }
        }
    }
    impl Drop for Reel {
        fn drop(&mut self) {
            *self.2.lock().unwrap() -= 1;
        }
    }

    struct Offline;
    impl Http for Offline {
        fn send(&self, _: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            unreachable!("nothing here asks anyone")
        }
    }

    struct Set {
        all: Arc<Highlights>,
        film: Arc<Film>,
        wishes: Arc<Mutex<Wishes>>,
        news: Arc<Mutex<Vec<String>>>,
        dir: TempDir,
    }

    fn set(name: &str) -> Set {
        let dir = TempDir::new(name);
        let wishes = Arc::new(Mutex::new(Wishes {
            on: true,
            events: sv_shared::highlights::wanted(None),
            key: Some((0x77, 30)),
            chirp: false,
            before: 8,
            after: 4,
            lines: 1080,
            fps: 60,
            quality: Quality::High,
            sound: true,
            microphone: None,
            voice: 100,
            endless: false,
            folder: dir.path().join("Clips"),
            limit: 0,
        }));
        let (film, news) = (Arc::new(Film::default()), Arc::new(Mutex::new(Vec::new())));
        let (w, n) = (wishes.clone(), news.clone());
        let time: Arc<dyn Time> = crate::time::SystemTimes::new();
        let session = Arc::new(Session::new(crate::riot::SessionOptions {
            lockfile: dir.path().join("none"),
            shooter_log: dir.path().join("none"),
            cache: dir.path().join("cache.json"),
            override_pd: None,
            override_glz: None,
            http: Arc::new(Offline),
            store_http: Arc::new(Offline),
            time: time.clone(),
            accounts: None,
            mode: Box::new(|| crate::riot::AccountMode::Follow),
            platform: Box::new(|| "PC".into()),
        }));
        let say: Say = Box::new(move |x| {
            n.lock().unwrap().push(match x {
                News::Changed => return,
                News::Saved(s) | News::Trouble(s) => s,
            })
        });
        let all = Highlights::new(session, time, Box::new(film.clone()), (dir.path().join("waiting"), dir.path().join("game.log")), Box::new(move || w.lock().unwrap().clone()), say);
        Set { all, film, wishes, news, dir }
    }

    fn game(id: &str, queue: &str, rounds: i64) -> Live {
        let me = Row { puuid: "me".into(), is_me: true, agent: Some(("KAY/O".into(), None)), ..Default::default() };
        Live::InGame(Box::new(Game { id: id.into(), map: Some(MapInfo { name: "Ascent".into(), ..Default::default() }), queue: queue.into(), mine: vec![me], rounds, ..Default::default() }))
    }

    impl Set {
        /// What the recorder does with a finished take.
        fn take(&self, id: u64, at: i64, kills: &[(i64, bool)], manual: bool) -> bool {
            let keeper = self.film.started.lock().unwrap().last().unwrap().1.clone();
            let file = keeper.file(id);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let mut pictures: Vec<(bool, Vec<u8>)> = Vec::new();
            let mut now = Vec::new();
            for u in units(VIDEO) {
                now.extend([0, 0, 0, 1]);
                now.extend(u);
                if matches!(u[0] & 31, 1 | 5) {
                    pictures.push((u[0] & 31 == 5, std::mem::take(&mut now)));
                }
            }
            let format = VideoFormat { width: 192, height: 108, fps: 30, header: header_of(&pictures[0].1) };
            let mut w = Writer::new(File::create(&file).unwrap(), &format, &[], 30, 100).unwrap();
            for (i, (key, data)) in pictures.iter().enumerate() {
                w.video(i as i64 * SECOND / 30, *key, data).unwrap();
            }
            let done = Done { id, manual, round: Some(3), parts: vec![(0, at)], length: 4000, kills: kills.to_vec() };
            let Some(note) = keeper.keep(&done) else {
                drop(w);
                std::fs::remove_file(file).unwrap();
                return false;
            };
            w.finish(None, &note, b"photo").unwrap();
            keeper.saved(file, &done);
            true
        }
        fn names(&self, folder: &str) -> Vec<String> {
            let mut l: Vec<String> = std::fs::read_dir(self.dir.path().join(folder)).into_iter().flatten().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
            l.sort();
            l
        }
    }

    #[test]
    fn it_records_exactly_while_you_are_in_a_match() {
        let s = set("clips-follow");
        let running = || *s.film.running.lock().unwrap();
        s.all.follow(&Live::Menus, Some("me"));
        assert!(running() == 0 && !s.all.save());
        s.all.follow(&game("m1", "competitive", 0), Some("me"));
        s.all.follow(&game("m1", "competitive", 0), Some("me"));
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        assert_eq!((running(), s.film.started.lock().unwrap().len()), (1, 1));
        assert_eq!(*s.film.rounds.lock().unwrap(), [0, 1], "each round is said once");
        assert!(s.all.save() && *s.film.saves.lock().unwrap() == 1);
        let o = s.film.started.lock().unwrap()[0].0.clone();
        assert!(o.watch && o.window == 7 && o.key == 30 && o.quiet == 110 && o.sound.is_some_and(|x| x.process == 8));
        assert!(!o.comes_back);
        // The game crashed and is back in the same match, in another window.
        *s.film.window.lock().unwrap() = 1;
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        assert_eq!((running(), s.film.started.lock().unwrap().iter().map(|o| o.0.window).collect::<Vec<_>>()), (1, vec![7, 8]));
        assert_eq!(*s.film.rounds.lock().unwrap(), [0, 1, 1], "the new recording knows the round");
        // Another setting starts it anew; switched off, it ends in the middle of the match.
        s.wishes.lock().unwrap().fps = 120;
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        assert_eq!((running(), s.film.started.lock().unwrap().len()), (1, 3));
        s.wishes.lock().unwrap().on = false;
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        assert_eq!(running(), 0);
        s.wishes.lock().unwrap().on = true;
        s.all.follow(&game("m2", "deathmatch", 0), Some("me"));
        let o = s.film.started.lock().unwrap().last().unwrap().0.clone();
        assert!(!o.watch && o.comes_back, "no clips by themselves in deathmatch");
        let told = s.film.rounds.lock().unwrap().len();
        s.all.follow(&game("m2", "deathmatch", 7), Some("me"));
        assert_eq!(s.film.rounds.lock().unwrap().len(), told, "the score isn't a round there");
        s.all.follow(&Live::Menus, Some("me"));
        assert_eq!((running(), s.all.last_match().as_deref()), (0, Some("m2")));
        // The app ends in the middle of a match, and a last look at it comes in late.
        s.all.stop();
        s.all.follow(&game("m3", "competitive", 0), Some("me"));
        assert_eq!(running(), 0);
    }

    #[test]
    fn clips_wait_for_riot_or_go_straight_to_the_folder() {
        let s = set("clips-takes");
        s.all.follow(&game("m1", "competitive", 3), Some("me"));
        let at = 1_798_700_000_000;
        assert!(s.take(1, at, &[(1000, true), (2000, true), (3000, true)], false));
        // One kill: maybe a clutch. Three that may all be a teammate's: Riot decides.
        assert!(s.take(2, at + 100_000, &[(1000, true)], false));
        assert!(s.take(3, at + 200_000, &[(1000, false), (2000, false), (3000, false)], false));
        assert!(s.take(4, at + 300_000, &[], true));
        assert_eq!(s.names("waiting").len(), 2);
        let all = s.all.list();
        assert_eq!(all.iter().map(|c| c.info.name()).collect::<Vec<_>>(), ["Clip", "3K"], "the newest first");
        let c = &all[1].info;
        assert_eq!((c.agent.as_deref(), c.map.as_deref(), c.match_id.as_deref(), c.who.as_deref(), c.kills.len()), (Some("KAY/O"), Some("Ascent"), Some("m1"), Some("me"), 3));
        assert!(all[1].file.file_name().unwrap().to_string_lossy().starts_with("3K KAYO Ascent 20"));
        assert_eq!(*s.news.lock().unwrap(), ["3K", "Clip"]);
        assert_eq!(picture(&all[1].file).unwrap(), b"photo");
        // Nothing that Riot could add: no reason to wait.
        s.wishes.lock().unwrap().events = [Event::Ace].into();
        s.all.follow(&game("m1", "competitive", 3), Some("me"));
        assert!(!s.take(5, at, &[(1000, true)], false));
        // In deathmatch nobody decides later.
        s.wishes.lock().unwrap().events = sv_shared::highlights::wanted(None);
        s.all.follow(&game("m2", "deathmatch", 0), Some("me"));
        assert!(!s.take(6, at, &[(1000, true)], false));
        assert_eq!(s.names("waiting").len(), 2);
    }

    /// Riot's details: you killed twice in round 1 as the last of your team, and your teammate three times in round 2.
    fn details(at: i64) -> Value {
        let players = [["me", "Blue"], ["mate", "Blue"], ["e1", "Red"], ["e2", "Red"], ["e3", "Red"]].map(|p| json!({ "subject": p[0], "teamId": p[1] }));
        let kill = |round: i64, t: i64, killer: &str, victim: &str| json!({ "round": round, "roundTime": t, "gameTime": round * 100_000 + t, "killer": killer, "victim": victim, "finishingDamage": { "damageType": "Weapon" } });
        json!({
            "matchInfo": { "gameStartMillis": at - 100_000 },
            "players": players,
            "kills": [kill(1, 500, "e1", "mate"), kill(1, 1000, "me", "e1"), kill(1, 2000, "me", "e2"), kill(2, 1000, "mate", "e1"), kill(2, 2000, "mate", "e2"), kill(2, 3000, "mate", "e3")],
            "roundResults": [{ "roundNum": 1, "winningTeam": "Blue" }, { "roundNum": 2, "winningTeam": "Blue" }],
        })
    }

    #[test]
    fn riots_details_decide_what_waited() {
        let s = set("clips-settle");
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        let at = 1_798_700_000_000;
        assert!(s.take(1, at, &[(1000, true), (2000, true)], false));
        assert!(s.take(2, at + 100_000, &[(1000, false), (2000, false), (3000, false)], false));
        // Counted as yours although it wasn't: it was in your folder already, so it stays, under an honest name.
        assert!(s.take(3, at + 100_000, &[(1000, true), (2000, true), (3000, true)], false));
        assert_eq!((s.names("waiting").len(), s.names("Clips").len()), (2, 1));
        let all = [read_folder(&s.dir.path().join("waiting")), read_folder(&s.dir.path().join("Clips"))].concat();
        s.all.apply(&all, &details(at), "me");
        assert!(s.names("waiting").is_empty());
        let mut names: Vec<String> = s.all.list().iter().map(|c| c.info.name()).collect();
        names.sort();
        assert_eq!(names, ["2K Clutch", "Clip"], "a teammate's, so nothing of yours is in it");
        assert!(s.all.list().iter().all(|c| c.info.checked && c.info.state == State::Kept));
        assert!(s.names("Clips").iter().any(|n| n.starts_with("2K Clutch KAYO Ascent")), "{:?}", s.names("Clips"));
        // Details that say nothing about these clips: what waited has no reason to stay.
        assert!(s.take(4, at, &[(1000, true)], false));
        s.all.apply(&read_folder(&s.dir.path().join("waiting")), &json!({ "players": [] }), "me");
        assert!(s.names("waiting").is_empty() && s.names("Clips").len() == 2);
    }

    #[test]
    fn a_clip_can_be_named_trimmed_and_starred() {
        let s = set("clips-change");
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        let at = 1_798_700_000_000;
        for id in 1..=2 {
            assert!(s.take(id, at, &[(500, true), (2500, true), (3000, true)], false));
        }
        assert_eq!(s.names("Clips").len(), 2, "the same minute, two names");
        let c = s.all.list()[0].clone();
        let file = s.all.change(&c, |i| (i.title, i.favorite) = (Some("  my: best? ".into()), true)).unwrap();
        assert!(file.file_name().unwrap().to_string_lossy().starts_with("my best KAYO Ascent"), "{}", file.display());
        let c = s.all.list().into_iter().find(|c| c.info.favorite).unwrap();
        let cut = s.all.trim(&c, 2200, 3600).unwrap();
        let info = read_info(&cut).unwrap();
        // It starts with the whole picture at 2 s.
        assert!((info.length - 1600).abs() < 50 && info.kills == [500, 1000] && info.at == at + 2000 && info.manual && !info.favorite, "{info:?}");
        assert!(c.file.exists() && s.names("waiting").is_empty());
        assert_eq!(s.names("Clips").len(), 3);
        // Somebody else's video in the folder isn't a clip, and isn't touched.
        std::fs::write(s.dir.path().join("Clips").join("holiday.mp4"), b"not one of ours, and long enough to be read").unwrap();
        assert_eq!(s.all.list().len(), 3);
    }

    #[test]
    fn what_an_earlier_run_left_is_cleaned_up() {
        let s = set("clips-left");
        let waiting = s.dir.path().join("waiting");
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        // Recorded long ago, and nobody ever asked Riot.
        assert!(s.take(1, 1_700_000_000_000, &[(1000, true)], false));
        assert!(s.take(2, s.all.time.wall_ms() - 60_000, &[(1000, true)], false));
        std::fs::write(waiting.join("half.part"), "x").unwrap();
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(s.all.catch_up());
        assert_eq!(s.names("waiting").len(), 1, "{:?}", s.names("waiting"));
    }

    #[test]
    fn the_games_log_says_when_rounds_end() {
        let s = set("clips-log");
        let file = s.dir.path().join("game.log");
        let line = |ago: i64, what: &str| {
            let t = jiff::Timestamp::from_millisecond(s.all.time.wall_ms() - ago).unwrap().strftime("%Y.%m.%d-%H.%M.%S:%3f").to_string();
            format!("[{t}][  1]LogShooterGameState: Warning: {what}\r\n")
        };
        s.all.follow(&game("m1", "SKRM", 0), Some("me"));
        assert_eq!(s.film.started.lock().unwrap()[0].0.quiet, 10, "nobody says when its rounds end");
        s.all.follow(&Live::Menus, Some("me"));
        std::fs::write(&file, line(60_000, "AShooterGameState::OnRoundEnded for round '4'")).unwrap();
        s.film.rounds.lock().unwrap().clear();
        s.all.follow(&game("m2", "SKRM", 0), Some("me"));
        assert_eq!(s.film.started.lock().unwrap()[1].0.quiet, 110);
        let mut f = OpenOptions::new().append(true).open(&file).unwrap();
        std::io::Write::write_all(&mut f, (line(20, "AShooterGameState::OnRoundEnded for round '0'") + &line(10, "Gameplay started at local time 0.000000 (server time 9.1)")).as_bytes()).unwrap();
        for _ in 0..60 {
            if s.film.rounds.lock().unwrap().len() == 3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // The score follows seconds later and says nothing new.
        s.all.follow(&game("m2", "SKRM", 1), Some("me"));
        assert_eq!(*s.film.rounds.lock().unwrap(), [0, 1, -1]);
    }

    #[test]
    fn a_clip_of_two_rounds_becomes_two() {
        let s = set("clips-apart");
        s.wishes.lock().unwrap().events = [Event::K2, Event::K3].into();
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        let at = 1_798_700_000_000;
        assert!(s.take(1, at, &[(400, true), (900, true), (2500, true), (3000, true)], false) || s.take(2, at, &[(400, true), (900, true), (2500, true)], false));
        let kill = |round: i64, t: i64, victim: &str| json!({ "round": round, "roundTime": 1000, "gameTime": t, "killer": "me", "victim": victim, "finishingDamage": { "damageType": "Weapon" } });
        let mut raw = details(at);
        raw["kills"] = json!([kill(1, 100_400, "e1"), kill(1, 100_900, "e2"), kill(2, 102_500, "e1"), kill(2, 103_000, "e3")]);
        let all = s.all.list();
        assert_eq!(all.len(), 1);
        assert!(s.all.apply(&all, &raw, "me").is_empty());
        let mut done = s.all.list();
        done.reverse();
        assert_eq!(done.iter().map(|c| (c.info.name(), c.info.round, c.info.kills.len())).collect::<Vec<_>>(), [("2K".into(), Some(1), 2), ("2K".into(), Some(2), 2)]);
        assert!(done.iter().all(|c| c.info.checked && c.info.length < 3000) && s.names("waiting").is_empty(), "{done:?}");
    }

    #[test]
    fn a_clip_that_is_being_watched_is_left_for_later() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = set("clips-watched");
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        let at = 1_798_700_000_000;
        assert!(s.take(1, at, &[(1000, true), (2000, true), (3000, true)], false));
        let all = s.all.list();
        // As Windows' player opens it: others may only read.
        let open = OpenOptions::new().read(true).share_mode(1).open(&all[0].file).unwrap();
        let left = s.all.apply(&all, &details(at), "me");
        assert!(left.len() == 1 && !s.all.list()[0].info.checked);
        drop(open);
        assert!(s.all.apply(&left, &details(at), "me").is_empty() && s.all.list()[0].info.checked);
    }

    /// By hand: goes over the clips of an earlier version again. AV_RECUT: a folder with copies of them (they are changed) and
    /// a `<match id>.json` of Riot's details for each match. AV_RECUT_EVENTS: what is wanted, as in settings.json.
    #[test]
    fn cut_old_clips_again() {
        let Some(folder) = std::env::var_os("AV_RECUT").map(PathBuf::from) else { return };
        let s = set("clips-recut");
        let wanted: Value = serde_json::from_str(&std::env::var("AV_RECUT_EVENTS").unwrap()).unwrap();
        {
            let mut w = s.wishes.lock().unwrap();
            (w.folder, w.events) = (folder.clone(), sv_shared::highlights::wanted(Some(&wanted)));
        }
        let mut by_match: HashMap<String, Vec<Clip>> = HashMap::new();
        for mut c in read_folder(&folder) {
            // A copy: it goes for good when nothing in it is wanted.
            c.info.state = State::Waiting;
            by_match.entry(c.info.match_id.clone().unwrap()).or_default().push(c);
        }
        for (id, clips) in by_match {
            let raw: Value = serde_json::from_slice(&std::fs::read(folder.join(format!("{id}.json"))).unwrap()).unwrap();
            let me = clips[0].info.who.clone().unwrap();
            let left = s.all.apply(&clips, &raw, &me);
            assert!(left.is_empty(), "{left:?}");
        }
        for c in s.all.list() {
            eprintln!("{} {} ms, round {:?}, kills {:?}", c.file.file_name().unwrap().display(), c.info.length, c.info.round, c.info.kills);
        }
    }

    #[test]
    fn a_clip_survives_a_folder_that_cant_be_reached() {
        let s = set("clips-folder");
        let good = s.wishes.lock().unwrap().folder.clone();
        std::fs::write(s.dir.path().join("file"), "x").unwrap();
        s.wishes.lock().unwrap().folder = s.dir.path().join("file").join("Clips");
        s.all.follow(&game("m1", "competitive", 1), Some("me"));
        // Older than what waits for Riot may get: this one waits for your folder.
        assert!(s.take(1, 1_700_000_000_000, &[(500, true), (2500, true), (3000, true)], false));
        assert!(s.names("waiting").len() == 1 && s.news.lock().unwrap().iter().any(|n| n.contains("clips folder")));
        s.wishes.lock().unwrap().folder = good;
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(s.all.catch_up());
        assert!(s.names("waiting").is_empty() && s.names("Clips").len() == 1, "{:?}", s.names("Clips"));
    }

    #[test]
    fn there_is_room_and_a_videos_folder() {
        assert!(room(Path::new(r"C:\no\such\folder\yet")).is_some_and(|r| r > 0));
        assert!(videos().is_some());
        assert!(recycle(&[]));
    }
}
