//! Clips: recording while you are in a match, and the folder they lie in. What is recorded and how is `sv-recorder`'s job,
//! what is worth keeping `sv_shared::highlights`'. Here both meet the match you play and Riot's details of it.
//!
//! A clip that is worth showing goes straight into your folder. One that only Riot's details can tell about (a clutch, a
//! first blood) waits in a folder of the app's own, and either joins the others after the match or is deleted.

use crate::hotkey::{HotKey, play_chirp};
use crate::players::priority;
use crate::riot::Session;
use crate::time::{Time, random_hex};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
pub use sv_recorder::{Done, Keeper, Options, Quality, Sound, Status, bitrate, microphones};
use sv_recorder::{Recorder, mp4};
use sv_shared::highlights::{Event, Info, State, has_rounds, live_events, over_limit, settle, verdict};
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
    fn round(&self, played: i64);
    fn save(&self);
    fn status(&self) -> Status;
}

impl Running for Recorder {
    fn round(&self, played: i64) {
        Self::round(self, played);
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
    fn round(&self, _: i64) {}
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
    /// The wishes it was started with.
    with: Option<Wishes>,
    played: i64,
    /// Takes that were decided on and aren't in their place yet.
    decided: HashMap<u64, Info>,
    told: BTreeSet<String>,
}

pub struct Highlights {
    me: Weak<Self>,
    session: Arc<Session>,
    time: Arc<dyn Time>,
    camera: Box<dyn Camera>,
    /// The app's own folder for what waits.
    waiting: PathBuf,
    wishes: Box<dyn Fn() -> Wishes + Send + Sync>,
    say: Say,
    now: Mutex<Now>,
    /// One at a time moves and changes files.
    shelf: Mutex<()>,
    /// Looks at the game come one after the other, also when one waits for files.
    turn: Mutex<()>,
}

impl Highlights {
    pub fn new(session: Arc<Session>, time: Arc<dyn Time>, camera: Box<dyn Camera>, waiting: PathBuf, wishes: Box<dyn Fn() -> Wishes + Send + Sync>, say: Say) -> Arc<Self> {
        Arc::new_cyclic(|me| Self { me: me.clone(), session, time, camera, waiting, wishes, say, now: Mutex::default(), shelf: Mutex::default(), turn: Mutex::default() })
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
            let goes_on = game.is_some_and(|g| g.id == n.scene.match_id) && n.with.as_ref() == Some(&w);
            if goes_on { None } else { Some((n.key.take(), n.running.take())).filter(|o| o.1.is_some()) }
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
            };
            n.running.is_none()
        };
        if starts {
            self.begin(w);
        }
        let mut n = self.now();
        if n.played != g.rounds
            && let Some(r) = &n.running
        {
            r.round(g.rounds);
            n.played = g.rounds;
        }
    }

    fn begin(&self, w: Wishes) {
        // The window comes a little after the match; it is looked for again at the next look.
        let Some(t) = self.camera.game() else { return };
        let rounds = self.now().scene.rounds;
        if room(&self.waiting).is_some_and(|r| r < ROOM) || room(&w.folder).is_some_and(|r| r < ROOM) {
            return self.trouble("No clips: the disk is almost full.");
        }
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
            // Where nobody waits for the next round, ten seconds make a fight.
            quiet: if rounds { 110 } else { 10 },
            allow_processor: false,
            through_windows: false,
        };
        let Some(me) = self.me.upgrade() else { return };
        match self.camera.start(o, Arc::new(Shelf { id: random_hex(4), all: Arc::downgrade(&me) })) {
            Ok(r) => {
                let key = w.key.filter(|_| self.camera.has_keys());
                (self.now().running, self.now().with) = (Some(r), Some(w));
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
            n.with = None;
            (n.key.take(), n.running.take())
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
        self.clone().blocking(move |s| s.apply(&mine, &raw, &me)).await;
        (self.say)(News::Changed);
    }

    async fn blocking<T: Send + 'static>(self: Arc<Self>, f: impl FnOnce(&Self) -> T + Send + 'static) -> T {
        tokio::task::spawn_blocking(move || f(&self)).await.expect("a job with files")
    }

    fn apply(&self, clips: &[Clip], raw: &Value, me: &str) {
        let _one = self.shelf();
        let infos: Vec<Info> = clips.iter().map(|c| c.info.clone()).collect();
        let done = settle(&infos, raw, me, &(self.wishes)().events);
        if done.is_none() {
            log::warn!("clips: Riot’s details don’t line up with {} clips", clips.len());
        }
        let (mut kept, mut gone) = (0, 0);
        for (i, c) in clips.iter().enumerate() {
            let waits = c.info.state == State::Waiting;
            let info = match &done {
                Some(d) => d[i].clone(),
                // Nothing will ever say more about them.
                None => (!waits).then(|| Info { checked: true, ..c.info.clone() }),
            };
            // What you have seen in your folder isn't taken away again, whatever Riot says: it only gets its right name.
            let info = info.or_else(|| (!waits).then(|| Info { checked: true, kills: Vec::new(), events: Vec::new(), ..c.info.clone() }));
            let Some(info) = info else {
                gone += 1;
                _ = std::fs::remove_file(&c.file);
                continue;
            };
            kept += 1;
            if let Err(e) = self.write(&c.file, &info).and_then(|()| self.put_away(&c.file, &info)) {
                log::warn!("clips: one keeps its old name ({e})");
            }
        }
        log::info!("clips: checked against Riot’s details: {kept} kept, {gone} deleted");
        self.keep_to_limit();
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
                let (old, new): (Vec<Clip>, Vec<Clip>) = read_folder(&s.waiting).into_iter().partition(|c| now - c.info.at > WAITS);
                old.iter().for_each(|c| _ = std::fs::remove_file(&c.file));
                new.into_iter().filter_map(|c| c.info.match_id).collect::<BTreeSet<String>>()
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
                all.trouble("A clip couldn’t be put into your clips folder. Check the folder in Settings › Clips.");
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
