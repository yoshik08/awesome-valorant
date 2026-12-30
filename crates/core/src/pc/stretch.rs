//! `main/services/stretch.ts`: stretched resolution. Valorant's settings file is written only while the game is closed,
//! kept once and then read-only so the game can't undo it. The display changes while Valorant runs and goes back when it
//! ends, when this is switched off, and when this app dies.

use super::{Monitor, Wanted, Windows, game_settings, keep_original, set_read_only, write_game_settings};
use std::path::PathBuf;
use sv_shared::stretch::{self, Action, Event, Mode, Phase, State};

/// SexyVal's name for it: a copy it made is still the original here.
pub const BACKUP: &str = "GameUserSettings.sexyval-backup.ini";
/// `DMDFO_STRETCH`
const FILL: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StretchStatus {
    pub line: String,
    pub phase: Phase,
    pub error: Option<String>,
    pub monitors: Vec<Monitor>,
}

pub struct Stretch {
    state: State,
    /// Which display is stretched, and the mode it had before.
    native: Option<(String, Mode)>,
    monitors: Vec<Monitor>,
    /// The display really changed.
    shown: bool,
    guarded: bool,
    error: Option<String>,
    file: PathBuf,
    game_files: Option<PathBuf>,
}

impl Stretch {
    pub fn new(file: PathBuf, game_files: Option<PathBuf>) -> Self {
        Self { state: State::default(), native: None, monitors: Vec::new(), shown: false, guarded: false, error: None, file, game_files }
    }

    pub fn read_monitors(&mut self, w: &dyn Windows) {
        let l = w.monitors();
        // A display that is off for a moment isn't gone.
        if !l.is_empty() {
            self.monitors = l;
        }
    }

    fn monitor(&self, want: Option<&String>) -> Option<&Monitor> {
        let l = &self.monitors;
        want.and_then(|d| l.iter().find(|m| m.device == *d)).or_else(|| l.iter().find(|m| m.primary)).or(l.first())
    }

    fn target(&self, s: &Wanted) -> Option<Mode> {
        stretch::pick_mode(&self.monitor(s.device.as_ref())?.modes, s.res)
    }

    pub fn status(&self, s: &Wanted) -> StretchStatus {
        let line = match self.target(s) {
            Some(t) if self.shown => format!("Stretched to {} @ {} Hz", t.res, t.hz),
            _ => "Native".into(),
        };
        StretchStatus { line, phase: self.state.phase, error: self.error.clone(), monitors: self.monitors.clone() }
    }

    pub fn start(&mut self, w: &dyn Windows, s: &Wanted, game: bool) {
        // Still stretched on disk: this app died before it could put the display back.
        self.native = std::fs::read_to_string(&self.file).ok().and_then(|t| stretch::read_watchdog(&t));
        if s.stretch {
            self.state.phase = Phase::Idle;
        }
        if s.stretch || self.native.is_some() {
            self.read_monitors(w);
        }
        self.step(w, s, Event::Startup { stretched: self.native.is_some(), game });
        // Switched on during a match, and the app closed before the game did: the file is still waiting.
        if s.stretch && !game && self.is_file_missing(s) {
            self.step(w, s, Event::Changed { game });
        }
    }

    fn is_file_missing(&self, s: &Wanted) -> bool {
        game_settings(self.game_files.as_deref()).iter().any(|f| std::fs::read_to_string(f).is_ok_and(|t| stretch::stretch_ini(&t, s.res) != t))
    }

    pub fn settings(&mut self, w: &dyn Windows, s: &Wanted, before: &Wanted, game: bool) {
        if s.stretch != before.stretch {
            self.read_monitors(w);
            self.step(w, s, if s.stretch { Event::Enable { game } } else { Event::Disable });
        } else if s.stretch && (s.res != before.res || s.device != before.device) {
            if s.device != before.device && self.state.phase == Phase::Stretched {
                self.restore_native(w).unwrap_or_else(|e| log::warn!("stretch: {e}"));
                self.save_native(w, s);
            }
            self.step(w, s, Event::Changed { game });
        }
    }

    pub fn game(&mut self, w: &dyn Windows, s: &Wanted, runs: bool) {
        self.step(w, s, if runs { Event::GameStart } else { Event::GameExit });
    }

    /// Only "Native while alt-tabbed" needs to know what is in front, and only while a game is on.
    pub fn watches_front(&self, s: &Wanted) -> bool {
        s.native_on_alt_tab && matches!(self.state.phase, Phase::Stretched | Phase::AltTabbed)
    }

    /// Says whether something changed.
    pub fn front(&mut self, w: &dyn Windows, s: &Wanted, game_in_front: bool) -> bool {
        let e = match (game_in_front, self.state.phase) {
            (true, Phase::AltTabbed) => Event::FocusGained,
            (false, Phase::Stretched) => Event::FocusLost,
            _ => return false,
        };
        self.step(w, s, e);
        true
    }

    fn step(&mut self, w: &dyn Windows, s: &Wanted, e: Event) {
        let was = self.state.phase;
        let (state, actions) = stretch::step(self.state, e, s.native_on_alt_tab);
        self.state = state;
        if !actions.is_empty() {
            self.error = None;
        }
        for a in actions {
            let done = match a {
                Action::SaveNative => {
                    self.save_native(w, s);
                    Ok(())
                }
                Action::Apply => self.apply(w, s),
                Action::RestoreNative => self.restore_native(w),
                Action::WriteIni => self.write_files(s),
                Action::RestoreIni => self.restore_files(),
                Action::Watchdog => {
                    if !std::mem::replace(&mut self.guarded, true) {
                        w.guard(&self.file);
                    }
                    Ok(())
                }
            };
            if let Err(e) = done {
                log::warn!("stretch {a:?}: {e}");
                self.error = Some(e);
            }
        }
        if matches!(e, Event::GameExit | Event::Disable) && self.error.is_none() {
            // Left behind by a copy that died, with stretch switched off since.
            if was == Phase::Off {
                self.restore_native(w).unwrap_or_else(|e| self.error = Some(e));
            }
            self.native = self.native.take().filter(|_| self.error.is_some());
        }
    }

    fn save_native(&mut self, w: &dyn Windows, s: &Wanted) {
        self.read_monitors(w);
        let target = self.target(s);
        // Already in the stretched mode: what was saved before is the native one.
        if let Some(m) = self.monitor(s.device.as_ref()).filter(|m| target.is_none_or(|t| !stretch::is_same(m.current, t))) {
            self.native = Some((m.device.clone(), Mode { fixed: 0, ..m.current }));
        }
    }

    fn apply(&mut self, w: &dyn Windows, s: &Wanted) -> Result<(), String> {
        let (Some(t), Some(m)) = (self.target(s), self.monitor(s.device.as_ref())) else { return Err(format!("{} isn’t available on this monitor", s.res)) };
        let device = m.device.clone();
        // On disk first: from the next line on, a crash leaves a stretched desktop behind.
        let file = stretch::watchdog_state(&device, self.native.as_ref().map(|n| n.1));
        crate::files::write_atomic(&self.file, file.as_bytes()).map_err(|e| format!("Couldn’t note the native resolution: {e}"))?;
        self.shown = false;
        let filled = w.show(&device, Mode { fixed: FILL, ..t })?;
        self.shown = true;
        // The driver ignored the wish to fill the screen. Its own settings can still do it.
        if filled == Some(false) {
            return Err("The graphics driver kept black bars: set its scaling to Full-screen".into());
        }
        Ok(())
    }

    fn restore_native(&mut self, w: &dyn Windows) -> Result<(), String> {
        let Some((device, mode)) = &self.native else { return Ok(()) };
        w.show(device, *mode).map_err(|e| format!("Couldn’t restore the native resolution: {e}"))?;
        self.shown = false;
        crate::files::write_atomic(&self.file, stretch::watchdog_state("", None).as_bytes()).unwrap_or_else(|e| log::warn!("stretch: {e}"));
        // Alt-tabbed only: the game is still on, and what is native has to be known when it ends. (SexyVal forgets it
        // here, and then leaves the desktop stretched.)
        if self.state.phase != Phase::AltTabbed {
            self.native = None;
        }
        Ok(())
    }

    fn write_files(&mut self, s: &Wanted) -> Result<(), String> {
        for f in game_settings(self.game_files.as_deref()) {
            let one = || {
                keep_original(&f, BACKUP)?;
                let text = std::fs::read_to_string(&f)?;
                write_game_settings(&f, &stretch::stretch_ini(&text, s.res))?;
                set_read_only(&f, true)
            };
            one().map_err(|e| format!("Couldn’t write Valorant’s settings file: {e}"))?;
        }
        Ok(())
    }

    fn restore_files(&mut self) -> Result<(), String> {
        for f in game_settings(self.game_files.as_deref()) {
            let copy = f.with_file_name(BACKUP);
            let one = || {
                set_read_only(&f, false)?;
                // No copy: this file was never changed.
                if copy.exists() {
                    crate::files::write_atomic(&f, &std::fs::read(&copy)?)?;
                    std::fs::remove_file(&copy)?;
                }
                Ok::<_, std::io::Error>(())
            };
            one().map_err(|e| format!("Couldn’t put Valorant’s settings file back: {e}"))?;
        }
        Ok(())
    }

    /// Uninstalling: the display and Valorant's files go back, whether or not Stretch counts as switched on.
    pub fn undo(&mut self, w: &dyn Windows) {
        self.stop(w);
        // Only where this app left its copy: a file it never touched keeps everything, its read-only mark too.
        if game_settings(self.game_files.as_deref()).iter().any(|f| f.with_file_name(BACKUP).exists()) {
            self.restore_files().unwrap_or_else(|e| log::warn!("uninstall: {e}"));
        }
    }

    /// Quitting. Valorant's file stays as it is: stretch is still switched on.
    pub fn stop(&mut self, w: &dyn Windows) {
        self.state.phase = Phase::Idle;
        self.restore_native(w).unwrap_or_else(|e| log::warn!("stretch: {e}"));
    }
}
