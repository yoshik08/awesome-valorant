//! Three threads for a match: one asks for the picture sixty times a second and hands it to the encoder, one collects the
//! sound ten times a second, and one writes files. Between matches none of them exists.

use crate::encoder::{Encoder, Settings};
use crate::gpu::{self, Converter, Gpu, Next, Photo, Small, Source};
use crate::mp4::{Part, SECOND, SoundFormat, VideoFormat, Writer, header_of};
use crate::plan::{Closed, Job, Packet, Plan, Ring, Rules};
use crate::{Error, Quality, Result, bitrate, now, sound, step, video_size};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use sv_shared::highlights::{Moment, Tracker};
use sv_shared::killfeed::{Corner, corner};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow};
use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFShutdown, MFStartup};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible};
use windows::core::{BOOL, PCWSTR};

pub use crate::sound::Options as Sound;

/// The little picture on a card, and how many bytes it may take in the file.
const PHOTO: (u32, u32) = (480, 270);
const PHOTO_BYTES: usize = 56 * 1024;
/// Longer than this no clip gets, in seconds. The key may save more: its length decides then.
const LONGEST: i64 = 180;
/// The disk is this far behind: it will not catch up.
const TOO_SLOW: usize = 256 << 20;

#[derive(Clone, Debug)]
pub struct Options {
    /// The game's window.
    pub window: isize,
    /// The monitor's own size, when it is known.
    pub panel: Option<(u32, u32)>,
    /// At most this many lines; 0 for as many as the game draws.
    pub lines: u32,
    pub fps: u32,
    pub quality: Quality,
    pub sound: Option<Sound>,
    /// Seconds: what the key saves, and what a clip keeps before the first kill and after the last.
    pub key: u32,
    pub before: u32,
    pub after: u32,
    /// Look for kills.
    pub watch: bool,
    /// You come back after dying, as in Deathmatch: nobody else's kills are ever on your screen.
    pub comes_back: bool,
    /// Without a kill for this many seconds a fight is over, when nobody says that a round ended.
    pub quiet: u32,
    /// For checks: without a graphics card, and as if it weren't NVIDIA's.
    pub allow_processor: bool,
    pub through_windows: bool,
}

/// A finished take, in milliseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub id: u64,
    pub manual: bool,
    /// Rounds played when it began.
    pub round: Option<i64>,
    /// Where each part starts in the clip, and when it was recorded by this PC's clock (Unix time).
    pub parts: Vec<(i64, i64)>,
    pub length: i64,
    /// When the kills are in the clip, and whether you were alive for sure. While you watch a teammate, their kills look
    /// like yours.
    pub kills: Vec<(i64, bool)>,
}

/// What the app does with takes. Called from the thread that writes files.
pub trait Keeper: Send + Sync + 'static {
    /// Where this take is written to.
    fn file(&self, id: u64) -> PathBuf;
    /// What the clip knows about itself, or nothing to throw it away.
    fn keep(&self, done: &Done) -> Option<Vec<u8>>;
    /// It is whole and lies in its file.
    fn saved(&self, file: PathBuf, done: &Done);
    /// Something the user should know.
    fn trouble(&self, text: &str);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub recording: bool,
    pub encoder: String,
    pub source: &'static str,
    pub size: (u32, u32),
    pub fps: u32,
    /// Bytes of picture and sound held in memory.
    pub memory: usize,
    /// Pictures in the video, and those left out because the card or this thread was too busy.
    pub pictures: u64,
    pub dropped: u64,
    pub kills: u32,
    /// How often the kill list was looked at, and how often something yellow covered it.
    pub looks: (u64, u64),
    pub trouble: Option<String>,
}

enum Command {
    Save,
    /// Rounds played, and since when.
    Round(i64, i64),
    Begins(i64),
    Stop,
}

pub struct Recorder {
    commands: Sender<Command>,
    status: Arc<Mutex<Status>>,
    thread: Option<JoinHandle<()>>,
}

impl Recorder {
    pub fn start(o: Options, keeper: Arc<dyn Keeper>) -> std::io::Result<Self> {
        let (commands, inbox) = channel();
        let status: Arc<Mutex<Status>> = Arc::default();
        let out = status.clone();
        let run = move || {
            with_windows(|| picture(&o, &inbox, &out, &keeper));
            out.lock().unwrap().recording = false;
        };
        let thread = std::thread::Builder::new().name("clips: picture".into()).stack_size(1 << 20).spawn(run)?;
        Ok(Self { commands, status, thread: Some(thread) })
    }

    /// The key was pressed.
    pub fn save(&self) {
        _ = self.commands.send(Command::Save);
    }

    /// This many rounds are over, the last one since `ago` milliseconds.
    pub fn round(&self, played: i64, ago: i64) {
        _ = self.commands.send(Command::Round(played, now() - ago * 10_000));
    }

    /// A round began `ago` milliseconds ago.
    pub fn begins(&self, ago: i64) {
        _ = self.commands.send(Command::Begins(now() - ago * 10_000));
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Finishes what is open. Waits for the files.
    pub fn stop(mut self) {
        self.end();
    }

    fn end(&mut self) {
        _ = self.commands.send(Command::Stop);
        if let Some(t) = self.thread.take() {
            _ = t.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.end();
    }
}

/// Windows' media parts, for as long as `f` runs.
fn with_windows(f: impl FnOnce()) {
    // SAFETY: this thread's own, left again after everything made in `f` is gone.
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED);
        if MFStartup(MF_VERSION, MFSTARTUP_FULL).is_ok() {
            f();
            _ = MFShutdown();
        } else {
            log::error!("clips: Windows’ media parts are missing");
        }
        if com.is_ok() {
            CoUninitialize();
        }
    }
}

/// Waits for a point in time without making the whole PC's timer run faster.
struct Timer(HANDLE);

impl Timer {
    fn new() -> Result<Self> {
        Ok(Self(unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)? }))
    }
    fn until(&self, time: i64) -> Result<()> {
        let left = time - now();
        if left > 0 {
            unsafe {
                SetWaitableTimer(self.0, &-left, 0, None, None, false)?;
                WaitForSingleObject(self.0, 1000);
            }
        }
        Ok(())
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        _ = unsafe { CloseHandle(self.0) };
    }
}

/// The largest window on screen that belongs to this program, and the largest size its monitor can show.
pub fn window_of(process: u32) -> Option<(isize, Option<(u32, u32)>)> {
    struct Found(u32, HWND, i64);
    unsafe extern "system" fn look(w: HWND, p: LPARAM) -> BOOL {
        // SAFETY: `p` is the structure below, which outlives the enumeration.
        unsafe {
            let (f, mut owner, mut r) = (&mut *(p.0 as *mut Found), 0, RECT::default());
            GetWindowThreadProcessId(w, Some(&mut owner));
            if owner == f.0 && IsWindowVisible(w).as_bool() && GetWindowRect(w, &mut r).is_ok() {
                let size = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
                if size > f.2 {
                    (f.1, f.2) = (w, size);
                }
            }
            true.into()
        }
    }
    let mut f = Found(process, HWND::default(), 64 * 64);
    unsafe { _ = EnumWindows(Some(look), LPARAM((&raw mut f) as isize)) };
    (!f.1.is_invalid()).then(|| (f.1.0 as isize, panel_of(f.1)))
}

fn panel_of(window: HWND) -> Option<(u32, u32)> {
    unsafe {
        let mut m = MONITORINFOEXW::default();
        m.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), (&raw mut m).cast()).ok().ok()?;
        let mode = |n| {
            let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            EnumDisplaySettingsW(PCWSTR(m.szDevice.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(n), &mut d).as_bool().then_some((d.dmPelsWidth, d.dmPelsHeight))
        };
        (0..).map_while(mode).max_by_key(|s| u64::from(s.0) * u64::from(s.1))
    }
}

// ---------- the picture ----------

enum End {
    Stop,
    /// The window changed its size, or the card was reset.
    Again,
}

/// What outlives a change of the picture's size.
#[derive(Default)]
struct Kept {
    takes: u64,
    round: Option<i64>,
}

fn picture(o: &Options, inbox: &Receiver<Command>, status: &Mutex<Status>, keeper: &Arc<dyn Keeper>) {
    let (work, todo) = channel();
    let files = Files { work, behind: Arc::default() };
    let (k, b, longest) = (keeper.clone(), files.behind.clone(), o.key.max(LONGEST as u32) + 10);
    let writer = std::thread::Builder::new().name("clips: files".into()).stack_size(1 << 20).spawn(move || write(&todo, &k, &b, longest));
    let mut kept = Kept::default();

    let (heard, sounds) = channel();
    let silent = Arc::new(AtomicBool::new(false));
    let listener = o.sound.clone().map(|s| {
        let (stop, k) = (silent.clone(), keeper.clone());
        std::thread::Builder::new().name("clips: sound".into()).stack_size(1 << 20).spawn(move || {
            with_windows(|| {
                let out = |n: usize, pts: i64, data: &[u8]| _ = heard.send(Packet { track: 1 + n, pts, key: true, data: data.into() });
                if let Err(e) = sound::run(&s, &stop, out, |t| k.trouble(t)) {
                    log::error!("clips: no sound ({e})");
                    k.trouble("Clips have no sound: Windows’ sound encoder can’t be used.");
                }
            });
        })
    });

    let mut told = String::new();
    let mut failed = 0;
    'all: loop {
        match session(o, inbox, status, &files, &sounds, &mut kept) {
            Ok(End::Stop) => break,
            Ok(End::Again) => failed = 0,
            Err(e) => {
                let text = e.to_string();
                failed += 1;
                if text != told {
                    log::error!("clips: {text}");
                    status.lock().unwrap().trouble = Some(text.clone());
                    told = text;
                }
                if failed == 5 {
                    keeper.trouble("Clips can’t be recorded on this PC right now. Settings › Clips says why.");
                }
            }
        }
        status.lock().unwrap().recording = false;
        // A while before the next try, but the end is heard at once.
        let wait = if failed > 0 { Duration::from_millis(1000 * failed.min(10)) } else { Duration::from_millis(200) };
        let until = Instant::now() + wait;
        loop {
            match inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Command::Round(n, _)) => kept.round = Some(n),
                // Nothing is being recorded that could be saved.
                Ok(Command::Save | Command::Begins(_)) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break 'all,
            }
        }
    }
    silent.store(true, Relaxed);
    if let Some(Ok(l)) = listener {
        _ = l.join();
    }
    drop(files);
    if let Ok(w) = writer {
        _ = w.join();
    }
}

/// What is known about being alive. While you watch a teammate, the list frames their rows as if they were yours.
#[derive(Default)]
struct Alive {
    died: Option<i64>,
    /// When a new round began.
    back: Option<i64>,
}

impl Alive {
    /// Whether a kill at `at` is yours for sure.
    fn sure(&self, at: i64) -> bool {
        // A kill in the same moment, or a while later, when the next round has long begun.
        self.died.is_none_or(|d| at < d + SECOND || at > d + 100 * SECOND || self.back.is_some_and(|b| b > d && at >= b))
    }
}

fn session(o: &Options, inbox: &Receiver<Command>, status: &Mutex<Status>, files: &Files, sounds: &Receiver<Packet>, kept: &mut Kept) -> Result<End> {
    let window = HWND(o.window as _);
    let fps = o.fps.clamp(15, 240);
    let gpu: Gpu = step("graphics card", gpu::device(window, o.allow_processor))?;
    let mut source = step("the game’s picture", Source::new(&gpu, window, fps))?;
    let (x, y, w, h) = source.inside;
    let size = video_size((w, h), o.panel, o.lines);
    let mut converter = match Converter::new(&gpu, &source, size, false) {
        Ok(c) => Some(c),
        Err(_) if o.allow_processor => None,
        e => step("scaling", e.map(Some))?,
    };
    let bits = bitrate(size, fps, o.quality);
    let effort = match o.quality {
        Quality::Light => 0,
        Quality::High => 1,
        Quality::Best => 3,
    };
    let mut encoder = step("video encoder", Encoder::new(&gpu, &source, Settings { size, fps, bitrate: bits, effort, allow_processor: o.allow_processor, through_windows: o.through_windows }))?;
    log::info!("clips: {}x{} at {fps} from the {}, {} Mbit/s with {}", size.0, size.1, source.name(), bits / 1_000_000, encoder.name());
    *status.lock().unwrap() = Status { recording: true, encoder: encoder.name(), source: source.name(), size, fps, ..Default::default() };

    let second = |s: u32| i64::from(s) * SECOND;
    let key = second(o.key.max(5));
    let rules = Rules { before: second(o.before), after: second(o.after), join: 3 * SECOND, quiet: second(o.quiet), longest: LONGEST * SECOND };
    let tracks = o.sound.as_ref().map_or(Vec::new(), |s| sound::formats(s.microphone.is_some()));
    let mut ring = Ring::new(rules.memory(key), tracks.len());
    let mut plan = Plan::new(rules, kept.takes);
    if let Some(n) = kept.round {
        plan.round(n, now());
    }
    // Sound from before this picture belongs to another one.
    while sounds.try_recv().is_ok() {}

    let (cx, cy, cw, ch) = corner(w, h);
    let mut list = if o.watch && cw > 0 && ch > 0 { Some(Small::new(&gpu, (cw, ch))?) } else { None };
    let (mut tracker, mut alive) = (Tracker::default(), Alive::default());
    // The take that wants a little picture, and the one whose picture is on its way.
    let (mut photo, mut wanted, mut coming): (Option<Photo>, Option<u64>, Option<u64>) = (None, None, None);

    let (timer, start) = (Timer::new()?, now());
    let (mut frame, mut looked_at, mut worked_at) = (0i64, 0i64, start);
    let mut newest = None;
    let (mut is_new, mut sent) = (false, 0i64);
    let (mut hurry, mut checked) = (false, (0u64, 0u64));
    let (mut have_header, mut pictures, mut dropped, mut kills, mut looks) = (false, 0u64, 0u64, 0u32, (0u64, 0u64));
    let mut encoded: Vec<(i64, bool, Arc<[u8]>)> = Vec::new();
    let mut keep = |encoded: &mut Vec<(i64, bool, Arc<[u8]>)>, ring: &mut Ring| {
        for (pts, key, data) in encoded.drain(..) {
            if !have_header {
                let header = header_of(&data);
                if !key || header.is_empty() {
                    continue;
                }
                files.send(Work::Format(VideoFormat { width: size.0, height: size.1, fps, header }, tracks.clone()));
                have_header = true;
            }
            ring.push(Packet { track: 0, pts, key, data });
        }
    };
    let end = loop {
        // Fallen behind: go on with the current one instead of rushing through old ones.
        let next = (frame + 1).max((now() - start) * i64::from(fps) / SECOND);
        dropped += if pictures > 0 { (next - frame - 1) as u64 } else { 0 };
        frame = next;
        let pts = start + frame * SECOND / i64::from(fps);
        timer.until(pts)?;

        match source.next()? {
            (Next::New, t) => (newest, is_new) = (t, true),
            (Next::Same, _) => {}
            (Next::Changed, _) => break End::Again,
        }
        let mut stop = false;
        while let Ok(c) = inbox.try_recv() {
            match c {
                Command::Save => wanted = Some(plan.save(now(), key)),
                Command::Begins(at) => {
                    alive.back = Some(at);
                    plan.begins(at);
                }
                Command::Round(n, at) => {
                    // Said again after a change of the picture's size: no new round.
                    if kept.round.replace(n) != Some(n) {
                        alive.back = Some(at);
                    }
                    plan.round(n, at);
                }
                Command::Stop => stop = true,
            }
        }
        if stop {
            break End::Stop;
        }

        encoder.poll(|pts, key, data| encoded.push((pts, key, data.into())))?;
        keep(&mut encoded, &mut ring);

        if let Some(t) = &newest {
            // A still picture isn't encoded again and again, only often enough for a clip to go on.
            if is_new || pts - sent >= SECOND / 2 {
                if encoder.encode(converter.as_mut(), is_new.then_some(t), pts - SECOND / i64::from(fps))? {
                    (is_new, sent, pictures) = (false, pts, pictures + 1);
                } else {
                    dropped += 1;
                }
            }
            // The corner is asked for at one picture and read at a later one.
            if let Some(l) = &mut list {
                if l.is_asked() {
                    let seen = l.read(&gpu, |bgra, pitch| Corner { bgra, pitch, width: cw as usize, lines: ch as usize, height: h }.look())?;
                    if let Some(s) = &seen {
                        looks = (looks.0 + 1, looks.1 + u64::from(s.is_none()));
                    }
                    for m in seen.map(|s| tracker.look(&s, looked_at / 10_000)).unwrap_or_default() {
                        match m {
                            Moment::Kill(at) => {
                                let sure = alive.sure(at * 10_000);
                                log::info!("clips: a kill{}", if sure { "" } else { ", maybe a teammate’s" });
                                wanted = Some(plan.kill(at * 10_000, sure));
                                kills += 1;
                            }
                            Moment::Death(at) => {
                                let at = at * 10_000;
                                // Your grenade may still get somebody.
                                plan.over(at + 3 * SECOND / 2);
                                alive.died = (!o.comes_back).then_some(at);
                            }
                        }
                    }
                } else if pts - looked_at >= SECOND / 4 {
                    l.ask(&gpu, t, (x + cx, y + cy));
                    looked_at = pts;
                }
            }
            if let (Some(p), Some(id)) = (&mut photo, coming) {
                if let Some(bgra) = p.read(&gpu)? {
                    files.send(Work::Photo(id, bgra));
                    coming = None;
                }
            } else if let Some(id) = wanted.take() {
                let p = match &mut photo {
                    Some(p) => p,
                    None => photo.insert(Photo::new(&gpu, &source, PHOTO, converter.is_none())?),
                };
                p.take(&gpu, t)?;
                coming = Some(id);
            }
        }

        if pts - worked_at >= SECOND / 4 {
            worked_at = pts;
            while let Ok(p) = sounds.try_recv() {
                ring.push(p);
            }
            files.jobs(plan.work(&ring, now()));
            // Before other programs only where it can't be helped: in Valorant that took Crust 3 % of the FPS, and 10 % of the
            // slowest ones.
            if pictures - checked.0 >= 5 * u64::from(fps) {
                let lost = dropped - checked.1;
                if !hurry && lost * 10 >= pictures - checked.0 {
                    log::info!("clips: {lost} pictures were left out in five seconds, so it goes before other programs now");
                    hurry = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) }.is_ok();
                }
                checked = (pictures, dropped);
            }
            let mut s = status.lock().unwrap();
            (s.memory, s.pictures, s.dropped, s.kills, s.looks) = (ring.bytes(), pictures, dropped, kills, looks);
        }
    };
    // What the encoder still holds belongs to the last half second, and so does the sound that is on its way.
    _ = encoder.finish(|pts, key, data| encoded.push((pts, key, data.into())));
    keep(&mut encoded, &mut ring);
    plan.stop(now());
    std::thread::sleep(Duration::from_millis(150));
    while let Ok(p) = sounds.try_recv() {
        ring.push(p);
    }
    files.jobs(plan.work(&ring, now() + SECOND));
    kept.takes = plan.last();
    Ok(end)
}

// ---------- the files ----------

enum Work {
    Format(VideoFormat, Vec<SoundFormat>),
    Job(Job),
    /// A take's little picture, BGRA. The last one counts.
    Photo(u64, Vec<u8>),
}

/// To the thread that writes, with a count of what it hasn't written yet.
struct Files {
    work: Sender<Work>,
    behind: Arc<AtomicUsize>,
}

impl Files {
    fn send(&self, w: Work) {
        _ = self.work.send(w);
    }
    fn jobs(&self, jobs: Vec<Job>) {
        for j in jobs {
            if let Job::Write(_, all) = &j {
                self.behind.fetch_add(all.iter().map(|p| p.data.len()).sum(), Relaxed);
            }
            self.send(Work::Job(j));
        }
    }
}

struct Open {
    path: PathBuf,
    writer: Writer<BufWriter<File>>,
    parts: Vec<Part>,
}

/// BGRA as a JPEG that fits.
fn jpeg(bgra: &[u8]) -> Vec<u8> {
    let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    for quality in [86, 75, 60, 40] {
        let mut out = Vec::new();
        let done = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(&rgb, PHOTO.0, PHOTO.1, image::ExtendedColorType::Rgb8);
        if done.is_ok() && out.len() <= PHOTO_BYTES {
            return out;
        }
    }
    Vec::new()
}

fn write(work: &Receiver<Work>, keeper: &Arc<dyn Keeper>, behind: &AtomicUsize, longest: u32) {
    let mut format: Option<(VideoFormat, Vec<SoundFormat>)> = None;
    // `None`: this one failed, and the rest of it is let go.
    let mut open: HashMap<u64, Option<Open>> = HashMap::new();
    let mut photos: HashMap<u64, Vec<u8>> = HashMap::new();
    while let Ok(w) = work.recv() {
        match w {
            Work::Format(v, s) => format = Some((v, s)),
            Work::Photo(id, bgra) => _ = photos.insert(id, bgra),
            Work::Job(Job::Cut(id)) => {
                let begin = || -> Result<Open> {
                    let (v, s) = format.as_ref().ok_or(Error::Other("no picture yet"))?;
                    let path = keeper.file(id);
                    if let Some(d) = path.parent() {
                        std::fs::create_dir_all(d)?;
                    }
                    let writer = Writer::new(BufWriter::with_capacity(1 << 20, File::create(&path)?), v, s, longest, PHOTO_BYTES)?;
                    Ok(Open { path, writer, parts: Vec::new() })
                };
                if let Some(o) = open.entry(id).or_insert_with(|| begin().inspect_err(|e| failed(keeper, e)).ok()) {
                    o.writer.cut();
                }
            }
            Work::Job(Job::Write(id, all)) => {
                let size: usize = all.iter().map(|p| p.data.len()).sum();
                let late = behind.fetch_sub(size, Relaxed) > TOO_SLOW;
                let Some(slot) = open.get_mut(&id) else { continue };
                let Some(o) = slot else { continue };
                let mut put = || -> Result<()> {
                    if late {
                        return Err(Error::Other("the disk is too slow"));
                    }
                    for p in &all {
                        if p.track == 0 {
                            o.parts.extend(o.writer.video(p.pts, p.key, &p.data)?);
                        } else {
                            o.writer.sound(p.track - 1, p.pts, &p.data)?;
                        }
                    }
                    Ok(())
                };
                if let Err(e) = put() {
                    failed(keeper, &e);
                    let path = o.path.clone();
                    *slot = None;
                    _ = std::fs::remove_file(path);
                }
            }
            Work::Job(Job::Close(c)) => {
                let photo = photos.remove(&c.id);
                let Some(Some(o)) = open.remove(&c.id) else { continue };
                let (path, done) = (o.path.clone(), done(&c, &o));
                let close = || -> Result<bool> {
                    let Some(note) = keeper.keep(&done) else { return Ok(false) };
                    o.writer.finish(None, &note, &photo.map(|p| jpeg(&p)).unwrap_or_default())?;
                    Ok(true)
                };
                match close() {
                    Ok(true) => keeper.saved(path, &done),
                    Ok(false) => _ = std::fs::remove_file(path),
                    Err(e) => {
                        failed(keeper, &e);
                        _ = std::fs::remove_file(path);
                    }
                }
            }
        }
    }
}

fn failed(keeper: &Arc<dyn Keeper>, e: &Error) {
    log::error!("clips: a clip was lost ({e})");
    // ERROR_DISK_FULL and ERROR_HANDLE_DISK_FULL
    let full = matches!(e, Error::File(f) if matches!(f.raw_os_error(), Some(112 | 39)));
    keeper.trouble(if full { "A clip couldn’t be saved: the disk is full." } else { "A clip couldn’t be saved. Settings › Diagnostics has the details." });
}

fn done(c: &Closed, o: &Open) -> Done {
    let (clock, here) = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64), now());
    let ms = |t: i64| t / 10_000;
    let length = o.writer.length();
    let ends = |i: usize| o.parts.get(i + 1).map_or(length, |n| n.0);
    let place = |at: i64| o.parts.iter().enumerate().find_map(|(i, p)| Some(at - p.1 + p.0).filter(|t| *t >= p.0 && *t < ends(i)));
    Done {
        id: c.id,
        manual: c.manual,
        round: c.round,
        parts: o.parts.iter().map(|p| (ms(p.0), clock - ms(here - p.1))).collect(),
        length: ms(length),
        kills: c.kills.iter().filter_map(|k| Some((ms(place(k.0)?), k.1))).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_dying_kills_are_a_teammates_until_the_next_round() {
        let s = |t: i64| t * SECOND;
        let mut a = Alive::default();
        assert!(a.sure(s(5)));
        a.died = Some(s(10));
        assert!(a.sure(s(10)) && !a.sure(s(20)) && a.sure(s(120)), "both at once, watching, and long after");
        a.back = Some(s(40));
        // The teammate's last kill is seen only after the round has ended.
        assert!(!a.sure(s(39)) && a.sure(s(41)));
        a.died = Some(s(50));
        assert!(!a.sure(s(60)), "dead again");
    }
}
