//! `main/update.ts` and `core/services/resume.ts`, the app's side: when to look, when to install, and coming back to the
//! same place afterwards.

use crate::backend::{AppModel, Backend, Model};
use crate::news::VERSION;
use crate::shell::Place;
use crate::{Main, tray};
use gpui_kit::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_core::update::State;
use sv_shared::update::{Moment, is_safe};

const FIRST_LOOK: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(4 * 3600);
const TICK: Duration = Duration::from_secs(20);
/// What electron-builder's installer understands: this is an update, no questions.
const QUIET: [&str; 2] = ["--updated", "/S"];
const RUN_AGAIN: &str = "--force-run";

/// Looks for updates now and then, and installs a downloaded one at a quiet moment.
pub fn start(model: &Entity<Model>, cx: &mut App) {
    let b = model.read(cx).backend.clone();
    if !b.updater.is_on() {
        return;
    }
    cx.spawn(async move |cx| {
        let mut looked = None::<Instant>;
        let mut wait = FIRST_LOOK;
        loop {
            cx.background_executor().timer(wait).await;
            wait = TICK;
            if !b.settings.bool("autoUpdate", true) {
                continue;
            }
            if looked.is_none_or(|t| t.elapsed() > EVERY) {
                looked = Some(Instant::now());
                check(&b);
            }
            if b.updater.status().state == State::Ready {
                cx.update(|cx| {
                    if is_safe(moment(cx)) {
                        log::info!("update: a quiet moment");
                        install(cx);
                    }
                });
            }
        }
    })
    .detach();
}

pub fn check(b: &Arc<Backend>) {
    let u = b.updater.clone();
    b.rt.spawn(async move { u.check().await });
}

/// Seconds since the mouse or a key was last used, in any program.
fn idle() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut l) }.as_bool() { u64::from(unsafe { GetTickCount() }.wrapping_sub(l.dwTime)) / 1000 } else { 0 }
}

fn moment(cx: &mut App) -> Moment {
    let phase = AppModel::global(cx).0.read(cx).live.phase();
    let main = cx.default_global::<Main>();
    let (hidden, left, shell) = (main.window.is_none(), main.left, main.shell.clone().and_then(|s| s.upgrade()));
    let unsaved = shell.is_some_and(|s| s.read(cx).loadout.read(cx).changes() > 0);
    Moment { phase, video: sv_media::live_players() > 0, unsaved, hidden, unfocused_ms: left.map_or(0, |t| t.elapsed().as_millis() as i64), idle_s: idle() }
}

/// Hands over to the installer. Everything is saved first, and the next start comes back to this place.
pub fn install(cx: &mut App) {
    let b = AppModel::global(cx).0.read(cx).backend.clone();
    let Some(file) = b.updater.installer() else { return };
    crate::remember_place(cx);
    let main = cx.default_global::<Main>();
    save(&b.config.data, main.window.is_none(), main.place.as_ref(), &b);
    b.close();
    tray::gone();
    if sv_core::pc::is_real() {
        if let Err(e) = std::process::Command::new(&file).args(QUIET).arg(RUN_AGAIN).spawn() {
            log::error!("the update didn’t start: {e}");
            crate::start_again();
        }
    } else {
        // Everything but the installer itself, until there is one to run.
        log::info!("trial run: {} is not started, only the app again", file.display());
        crate::start_again();
    }
    std::process::exit(0);
}

/// The app is ending anyway, and an update is ready: it goes in without starting the app again.
pub fn at_quit(b: &Backend) {
    if sv_core::pc::is_real()
        && b.settings.bool("autoUpdate", true)
        && let Some(file) = b.updater.installer()
        && let Err(e) = std::process::Command::new(file).args(QUIET).spawn()
    {
        log::error!("the update didn’t start: {e}");
    }
}

/// `resume.json`
fn save(data: &Path, hidden: bool, place: Option<&Place>, b: &Backend) {
    let v = json!({
        "version": VERSION,
        "window": b.settings.value("window").unwrap_or_else(|| json!({ "width": 1280, "height": 800 })),
        "hiddenInTray": hidden,
        "ui": place.map(Place::write),
        "savedAt": b.time.wall_ms(),
    });
    if let Err(e) = sv_core::files::write_json(&data.join("resume.json"), &v) {
        log::warn!("resume.json: {e}");
    }
}

/// Where the app was when an update closed it.
pub struct Resume {
    pub hidden: bool,
    pub place: Option<Place>,
    pub version: String,
}

/// Read once: an ordinary start later begins as always.
pub fn resume(data: &Path) -> Option<Resume> {
    let file = data.join("resume.json");
    let v: Value = sv_core::files::read_json(&file).ok()?;
    _ = std::fs::remove_file(&file);
    Some(Resume { hidden: v["hiddenInTray"] == true, place: Place::read(&v["ui"]), version: v["version"].as_str().unwrap_or_default().into() })
}

#[cfg(test)]
mod tests {
    use super::resume;
    use crate::shell::View;

    #[test]
    fn sexyvals_resume_file_is_read_once() {
        let d = std::env::temp_dir().join(format!("av-resume-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(resume(&d).is_none());
        let text = r#"{"version":"3.0.1","window":{"width":1280,"height":800},"hiddenInTray":true,"ui":{"view":"shop","sub":"bundles","scrollTop":420,"profileQuery":"me#NA1"},"savedAt":1}"#;
        std::fs::write(d.join("resume.json"), text).unwrap();
        let r = resume(&d).unwrap();
        let p = r.place.unwrap();
        assert_eq!((r.hidden, r.version.as_str(), p.view, p.tab, p.top, p.who.as_deref()), (true, "3.0.1", View::Store, 1, 420.0, Some("me#NA1")));
        assert!(resume(&d).is_none());
        std::fs::write(d.join("resume.json"), r#"{"ui":null}"#).unwrap();
        assert!(resume(&d).unwrap().place.is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}
