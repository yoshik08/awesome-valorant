//! Stretch and Boost: the only part of the app that can change Windows itself. `sv-shared` decides what to do, this
//! does it, one thing after the other on one thread.
//!
//! Valorant's process is never opened: whether it runs is read from Windows' list of programs, by name.

mod admin;
mod boost;
mod pretend;
pub(crate) mod programs;
pub mod startup;
mod stretch;
mod windows;

pub use admin::helper;
pub use boost::{BoostStatus, TweakStatus};
pub use pretend::Pretend;
pub use programs::{foreground, is_running, name_of};
pub use stretch::StretchStatus;
pub use windows::ThisPc;
pub(crate) use windows::{exec, system_file};

use boost::Boost;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use stretch::Stretch;
use sv_shared::boost::{Answer, Cmd, Id};
use sv_shared::stretch::{Mode, Res};

/// Whether this run may really change Windows. Off until `allow` is called, and only the app itself does that, on this
/// PC's own data (the owner's yes, 2026-12-30). Tests, mock runs and runs on other data never do: there the display is
/// only read, and Boost's commands go to a pretend Windows.
static REAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn allow() {
    REAL.store(true, std::sync::atomic::Ordering::SeqCst);
}
pub fn is_real() -> bool {
    REAL.load(std::sync::atomic::Ordering::SeqCst)
}

pub const GAME: &str = "VALORANT-Win64-Shipping.exe";

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// `\\.\DISPLAY1`
    pub device: String,
    pub name: String,
    pub primary: bool,
    pub current: Mode,
    pub modes: Vec<Mode>,
}

/// The PC as this module sees it: the real one, or a pretend one.
pub trait Windows: Send {
    fn monitors(&self) -> Vec<Monitor>;
    /// Changes the display until the next restart of Windows. Says whether the driver fills the screen, as far as it
    /// tells.
    fn show(&self, device: &str, mode: Mode) -> Result<Option<bool>, String>;
    /// A second copy of this app that puts the display back when this one dies.
    fn guard(&self, state: &Path);
    /// The program in front.
    fn front(&self) -> Option<String>;
    fn is_game_running(&self) -> bool;
    fn run(&self, cmds: &[Cmd]) -> Vec<Answer>;
    /// Where Valorant is installed.
    fn game_file(&self) -> String;
}

/// What Settings ask for.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub stretch: bool,
    pub res: Res,
    /// None: the main display.
    pub device: Option<String>,
    pub native_on_alt_tab: bool,
    pub boost: bool,
    /// Switches the user touched; the others are as they come.
    pub tweaks: BTreeMap<Id, bool>,
}

impl Default for Wanted {
    fn default() -> Self {
        Self { stretch: false, res: sv_shared::stretch::PRESETS[0], device: None, native_on_alt_tab: false, boost: false, tweaks: BTreeMap::new() }
    }
}

pub struct Options {
    /// Ours: what was changed is written down here before it is changed.
    pub data: PathBuf,
    /// Valorant's settings folder; none where its files may not be written.
    pub valorant: Option<PathBuf>,
    pub windows: Box<dyn Windows>,
    pub wanted: Box<dyn Fn() -> Wanted + Send>,
    /// Boost's own part: this app gets out of the way.
    pub quiet: Box<dyn Fn(bool) + Send>,
    pub changed: Box<dyn Fn() + Send>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub stretch: StretchStatus,
    pub boost: BoostStatus,
    pub game: bool,
}

enum Ask {
    Settings,
    Look,
    Preset(bool, Box<dyn FnOnce(Result<(), String>) + Send>),
    Stop(Sender<()>),
}

pub struct Pc {
    asks: Sender<Ask>,
    status: Arc<Mutex<Status>>,
}

impl Pc {
    pub fn start(o: Options) -> Self {
        let (asks, inbox) = channel();
        let status: Arc<Mutex<Status>> = Arc::default();
        let shared = status.clone();
        let run = move || Work::new(o, shared).run(&inbox);
        if let Err(e) = std::thread::Builder::new().name("windows".into()).stack_size(512 * 1024).spawn(run) {
            log::error!("Stretch and Boost don’t work: {e}");
        }
        Self { asks, status }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn settings_changed(&self) {
        _ = self.asks.send(Ask::Settings);
    }

    /// Reads the displays, the game and Windows' settings again: someone is looking.
    pub fn look(&self) {
        _ = self.asks.send(Ask::Look);
    }

    /// Valorant's own graphics settings: the competitive preset, or back to what they were.
    pub fn preset(&self, on: bool, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        _ = self.asks.send(Ask::Preset(on, Box::new(done)));
    }

    /// Quitting: the native display and everything that is only for the game go back first. At most eight seconds.
    pub fn stop(&self) {
        let (done, finished) = channel();
        if self.asks.send(Ask::Stop(done)).is_ok() && finished.recv_timeout(Duration::from_secs(8)) == Err(RecvTimeoutError::Timeout) {
            log::warn!("Stretch and Boost took too long to undo");
        }
    }
}

/// The app is being uninstalled: the native display, Valorant's own files and every Boost switch come back, and Windows
/// no longer starts it. Blocking.
pub fn undo_everything(mut o: Options) {
    let off = Wanted { stretch: false, boost: false, ..(o.wanted)() };
    o.wanted = Box::new(move || off.clone());
    let mut w = Work::new(o, Arc::default());
    w.stretch.undo(&*w.windows);
    w.boost.preset(false, w.game).unwrap_or_else(|e| log::warn!("uninstall: {e}"));
    w.boost.revert_all(&*w.windows, false).iter().for_each(|e| log::warn!("uninstall: {e}"));
    startup::sync(false);
}

struct Work {
    windows: Box<dyn Windows>,
    wanted: Box<dyn Fn() -> Wanted + Send>,
    now: Wanted,
    game: bool,
    stretch: Stretch,
    boost: Boost,
    status: Arc<Mutex<Status>>,
    changed: Box<dyn Fn() + Send>,
}

impl Work {
    fn new(o: Options, status: Arc<Mutex<Status>>) -> Self {
        let now = (o.wanted)();
        let game = o.windows.is_game_running();
        let stretch = Stretch::new(o.data.join("stretch-state.txt"), o.valorant.clone());
        let boost = Boost::new(o.data.join("boost-journal.json"), o.windows.game_file(), o.valorant, o.quiet);
        let mut w = Self { windows: o.windows, wanted: o.wanted, now, game, stretch, boost, status, changed: o.changed };
        w.stretch.start(&*w.windows, &w.now, w.game);
        w.boost.start(&*w.windows, &w.now, w.game);
        w.say();
        w
    }

    fn run(mut self, inbox: &Receiver<Ask>) {
        loop {
            // Nothing switched on: nothing to watch, and this thread sleeps.
            let wait = if self.stretch.watches_front(&self.now) { Some(1) } else { (self.now.stretch || self.now.boost).then_some(2) };
            let ask = match wait {
                Some(s) => inbox.recv_timeout(Duration::from_secs(s)),
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match ask {
                Ok(Ask::Settings) => self.settings(),
                Ok(Ask::Look) => self.look(),
                Ok(Ask::Preset(on, done)) => {
                    self.watch();
                    let r = self.boost.preset(on, self.game);
                    self.say();
                    done(r);
                }
                Ok(Ask::Stop(done)) => {
                    self.stop();
                    _ = done.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => self.watch(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn settings(&mut self) {
        self.watch();
        let before = std::mem::replace(&mut self.now, (self.wanted)());
        self.stretch.settings(&*self.windows, &self.now, &before, self.game);
        if (self.now.boost, &self.now.tweaks) != (before.boost, &before.tweaks) {
            self.boost.sync(&*self.windows, &self.now, self.game);
        }
        self.say();
    }

    fn look(&mut self) {
        self.watch();
        self.stretch.read_monitors(&*self.windows);
        self.boost.read_hags(&*self.windows);
        self.say();
    }

    /// Did the game start or end, is it in front?
    fn watch(&mut self) {
        let game = self.windows.is_game_running();
        if game != self.game {
            self.game = game;
            log::info!("Valorant {}", if game { "started" } else { "ended" });
            self.stretch.game(&*self.windows, &self.now, game);
            self.boost.sync(&*self.windows, &self.now, game);
            self.say();
        }
        if self.stretch.watches_front(&self.now)
            && let Some(front) = self.windows.front()
            && self.stretch.front(&*self.windows, &self.now, front.to_lowercase().starts_with("valorant"))
        {
            self.say();
        }
    }

    fn stop(&mut self) {
        self.stretch.stop(&*self.windows);
        self.boost.stop(&*self.windows);
        self.say();
    }

    fn say(&self) {
        let new = Status { stretch: self.stretch.status(&self.now), boost: self.boost.status(&self.now, self.game), game: self.game };
        let mut old = self.status.lock().unwrap();
        if *old != new {
            *old = new;
            drop(old);
            (self.changed)();
        }
    }
}

/// Every `GameUserSettings.ini` Valorant keeps: one for the PC and one for each account, in `WindowsClient` or, in some
/// builds, `Windows`.
fn game_settings(folder: Option<&Path>) -> Vec<PathBuf> {
    let Some(folder) = folder else { return Vec::new() };
    let accounts = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_name().to_str().is_some_and(crate::display_mode::is_account)).map(|e| e.path());
    let mut all: Vec<PathBuf> =
        std::iter::once(folder.to_owned()).chain(accounts).flat_map(|d| ["WindowsClient", "Windows"].map(|s| d.join(s).join("GameUserSettings.ini"))).filter(|f| f.is_file()).collect();
    all.sort();
    all
}

fn is_read_only(file: &Path) -> bool {
    std::fs::metadata(file).is_ok_and(|m| m.permissions().readonly())
}

fn set_read_only(file: &Path, on: bool) -> std::io::Result<()> {
    let mut p = std::fs::metadata(file)?.permissions();
    p.set_readonly(on);
    std::fs::set_permissions(file, p)
}

/// Keeps the file as it is now under another name, once: a later change never replaces that first copy. Without a copy
/// the file may not be changed.
fn keep_original(file: &Path, name: &str) -> std::io::Result<()> {
    let copy = file.with_file_name(name);
    if copy.exists() {
        return Ok(());
    }
    crate::files::write_atomic(&copy, &std::fs::read(file)?)
}

fn write_game_settings(file: &Path, text: &str) -> std::io::Result<()> {
    set_read_only(file, false)?;
    crate::files::write_atomic(file, text.as_bytes())
}

#[cfg(test)]
mod tests;
