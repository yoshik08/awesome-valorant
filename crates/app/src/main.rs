//! Awesome Valorant: SexyVal for Windows as a native app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod backend;
mod career;
mod charts;
mod collection;
mod diagnostics;
mod general;
mod hub;
mod lineups;
mod live;
mod load;
mod loadout;
mod mastery;
mod match_sheet;
mod missions;
mod mmr;
mod modal;
mod motion;
mod network;
mod overlays;
mod palette;
mod party;
mod past;
mod pc_settings;
mod performance;
mod pictures;
mod pill;
mod player;
mod preview;
mod recovery;
mod replays;
mod riot_page;
mod settings;
mod sheet;
mod shell;
#[cfg(feature = "shots")]
mod shots;
mod sign_in;
mod spend;
mod store;
mod theme;
mod thumb;
mod tile;
mod tray;
mod ui;
mod usage;
mod warp_row;
mod when;

use futures::StreamExt;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos};

const APP_ID: &str = "com.awesomevalorant.app";

struct Log;
impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.level() <= log::Level::Warn || m.target().starts_with("sv_") || m.target().starts_with("awesome")
    }
    /// To the console, and the last few hundred to Settings › Diagnostics; secrets are taken out first.
    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let when = format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000 % 24, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
            eprintln!("{}", sv_core::diary::line(&when, r.level().as_str(), &format!("{}: {}", r.target(), r.args())));
        }
    }
    fn flush(&self) {}
}

fn native(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Checks run far off-screen and never take focus: a test window must not cover the game or catch its keys.
fn is_off_screen() -> bool {
    std::env::var_os("AV_OFFSCREEN").is_some()
}

/// Moves a test window out of sight with exactly this much picture inside its invisible borders. From another thread:
/// GPUI can't take a resize while it is still building the window.
fn park(h: HWND, width: i32, height: i32) {
    let h = h.0 as isize;
    std::thread::spawn(move || {
        let h = HWND(h as *mut _);
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        unsafe {
            _ = SetWindowPos(h, None, -20_000, 0, width, height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            _ = GetWindowRect(h, &mut outer);
            _ = GetClientRect(h, &mut inner);
            let (w, t) = (outer.right - outer.left, outer.bottom - outer.top);
            _ = SetWindowPos(h, None, 0, 0, 2 * w - inner.right, 2 * t - inner.bottom, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    });
}

/// The open window, and where it was when it was last closed.
#[derive(Default)]
struct Main {
    window: Option<AnyWindowHandle>,
    shell: Option<WeakEntity<shell::Shell>>,
    view: Option<shell::View>,
    /// Being opened, or getting ready for the tray. Dropping it stops that.
    job: Option<Task<()>>,
    headless: bool,
}
impl Global for Main {}

/// Brings the window to the front, or makes a new one: in the tray there is none.
fn show(cx: &mut App) {
    let m = cx.default_global::<Main>();
    if let Some(w) = m.window {
        if !is_off_screen() {
            _ = w.update(cx, |_, w, _| w.activate_window());
        }
        return;
    }
    let headless = std::mem::take(&mut m.headless);
    let job = cx.spawn(async move |cx| {
        if headless && let Err(e) = cx.update(|cx| cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect()))).await {
            log::error!("graphics didn’t come back: {e}");
        }
        cx.update(open);
    });
    cx.default_global::<Main>().job = Some(job);
}

/// The icon was clicked: a window in front is put away, anything else comes up.
fn click(cx: &mut App) {
    let front = cx.default_global::<Main>().window.filter(|w| cx.active_window().is_some_and(|a| a.window_id() == w.window_id()));
    match front {
        Some(w) if backend::AppModel::global(cx).0.read(cx).backend.settings.bool("closeToTray", true) => _ = w.update(cx, |_, w, _| w.remove_window()),
        _ => show(cx),
    }
}

/// The chosen icon on the open window.
fn dress_window(cx: &mut App) {
    let look = general::look(backend::AppModel::global(cx).0.read(cx));
    if let Some(w) = cx.default_global::<Main>().window {
        _ = w.update(cx, |_, w, _| native(w).map(|h| tray::dress(h, &look)));
    }
}

/// The window is gone. With "Close to tray" the app stays, without its pictures and graphics session.
fn closed(cx: &mut App) {
    let m = cx.default_global::<Main>();
    m.window = None;
    m.shell = None;
    if !backend::AppModel::global(cx).0.read(cx).backend.settings.bool("closeToTray", true) {
        return cx.quit();
    }
    let job = cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
        let quiet = cx.update(|cx| {
            pictures::clear(cx);
            sv_media::release_device();
            cx.default_global::<Main>().headless = true;
            cx.request_windowing(WindowingRequest::Headless)
        });
        if let Err(e) = quiet.await {
            log::warn!("the graphics session stays: {e}");
        }
    });
    cx.default_global::<Main>().job = Some(job);
}

/// Ends without saving anything and starts a new copy, which waits until this one is gone.
fn restart(cx: &mut App) {
    backend::AppModel::global(cx).0.read(cx).backend.clips.stop();
    tray::gone();
    if is_off_screen() {
        log::info!("a check ends here instead of starting again");
    } else if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).env(AFTER, std::process::id().to_string()).spawn()) {
        log::error!("couldn’t start again: {e}");
    }
    std::process::exit(0);
}

/// Which copy this one follows.
const AFTER: &str = "AV_AFTER";

fn wait_for_the_old_one() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let Some(pid) = std::env::var(AFTER).ok().and_then(|p| p.parse().ok()) else { return };
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, 10_000);
            _ = CloseHandle(p);
        }
    }
}

fn main() {
    _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
    // A second copy with one small job for Stretch or Boost, not the app.
    if let Some(code) = sv_core::pc::helper(&std::env::args().skip(1).collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    wait_for_the_old_one();
    let config = backend::Config::from_env();
    let Some((tray, mut asks)) = tray::start(&config.data, !is_off_screen()) else { return };
    sign_in::sweep(&config.data, "sign-in-page-");
    sign_in::sweep(&config.data, "riot-page-");
    application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        assets::load_fonts(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        let model = backend::init(config, cx);
        overlays::start(model.clone(), cx);
        cx.observe(&model, |_, cx| tray::refresh(cx)).detach();
        cx.on_app_quit(move |_| {
            tray.remove();
            async {}
        })
        .detach();
        cx.on_window_closed(|cx, id| {
            if cx.default_global::<Main>().window.is_some_and(|w| w.window_id() == id) {
                closed(cx);
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Some(ask) = asks.next().await {
                cx.update(|cx| match ask {
                    tray::Ask::Show => show(cx),
                    tray::Ask::Click => click(cx),
                    tray::Ask::Overlay(on) => {
                        backend::AppModel::global(cx).0.read(cx).backend.settings.set("overlayEnabled", serde_json::json!(on));
                        overlays::refresh(cx);
                        tray::refresh(cx);
                    }
                    tray::Ask::Quit => cx.quit(),
                });
            }
        })
        .detach();
        open(cx);
    });
}

fn open(cx: &mut App) {
    let model = backend::AppModel::global(cx).0.clone();
    let off = is_off_screen();
    let size = std::env::var("AV_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some(size(px(w.parse().ok()?), px(h.parse().ok()?))))).unwrap_or(size(px(1280.0), px(800.0)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        window_min_size: Some(gpui_kit::size(px(1100.0), px(680.0))),
        titlebar: Some(TitlebarOptions { title: Some("Awesome Valorant".into()), appears_transparent: true, traffic_light_position: None }),
        app_id: Some(APP_ID.into()),
        focus: !off,
        show: !off,
        // GPUI draws a window that isn't active at 30 frames a second. Checks measure what an active one does.
        inactive_frame_interval: if off { None } else { WindowOptions::default().inactive_frame_interval },
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.default_global::<Main>().window = Some(Window::window_handle(window));
        if let Some(h) = native(window).filter(|_| off) {
            park(h, size.width.as_f32() as i32, size.height.as_f32() as i32);
        }
        if let Some(h) = native(window) {
            tray::dress(h, &general::look(model.read(cx)));
        }
        let shell = cx.new(|cx| shell::Shell::new(model, window, cx));
        let before = cx.default_global::<Main>().view;
        if let Some(v) = before {
            shell.update(cx, |s, cx| s.go(v, cx));
        }
        cx.default_global::<Main>().shell = Some(shell.downgrade());
        #[cfg(feature = "shots")]
        if before.is_none() {
            shots::run(shell.clone(), window, cx);
        }
        shell
    })
    .detach_and_log_err(cx);
}
