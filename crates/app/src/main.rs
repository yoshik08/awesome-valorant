//! Awesome Valorant: SexyVal for Windows as a native app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod backend;
mod career;
mod charts;
mod clips;
mod clips_settings;
mod collection;
mod date_field;
mod diagnostics;
mod general;
#[cfg(feature = "shots")]
mod heap;
mod hub;
mod lineups;
mod live;
mod load;
mod loadout;
mod mastery;
mod match_sheet;
mod met;
mod missions;
mod mmr;
mod mmrchip;
mod modal;
mod motion;
mod network;
mod news;
mod out;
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
mod price_source;
mod rail;
mod recovery;
mod replays;
mod riot_page;
#[cfg(feature = "shots")]
mod scan;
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
mod updates;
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
    /// Where it was when the window closed: a new one starts there.
    place: Option<shell::Place>,
    /// Since when another window is in front of it.
    left: Option<std::time::Instant>,
    /// Its size and position, saved a moment after the last move.
    bounds: Option<serde_json::Value>,
    saving: Option<Task<()>>,
    /// The version before an update: the next window says what is new.
    news: Option<String>,
    #[cfg(feature = "shots")]
    scripted: bool,
    /// Being opened, or getting ready for the tray. Dropping it stops that.
    job: Option<Task<()>>,
    headless: bool,
    /// When someone wanted to see the window, until it is there.
    asked: Option<std::time::Instant>,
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
    m.asked = Some(std::time::Instant::now());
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
    // The click itself takes the front away from the window, a moment before we hear of it.
    let main = cx.default_global::<Main>();
    let just_left = main.left.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(600));
    let front = main.window.filter(|w| just_left || cx.active_window().is_some_and(|a| a.window_id() == w.window_id()));
    match front {
        Some(w) if backend::AppModel::global(cx).0.read(cx).backend.settings.bool("closeToTray", true) => {
            remember_place(cx);
            _ = w.update(cx, |_, w, _| w.remove_window());
        }
        _ => show(cx),
    }
}

/// Another window came to the front. With Boost's quiet mode on, a minimized window goes to the tray: it costs nothing
/// there while the game runs.
fn minimized(window: &Window, cx: &mut App) {
    let b = backend::AppModel::global(cx).0.read(cx).backend.clone();
    if !b.is_boost_quiet() || !b.settings.bool("closeToTray", true) {
        return;
    }
    let Some(h) = native(window).map(|h| h.0 as isize) else { return };
    let this = Window::window_handle(window);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
        if unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(HWND(h as *mut _)) }.as_bool() {
            cx.update(|cx| {
                remember_place(cx);
                _ = this.update(cx, |_, w, _| w.remove_window());
            });
        }
    })
    .detach();
}

/// The chosen icon on the open window.
fn dress_window(cx: &mut App) {
    let look = general::look(backend::AppModel::global(cx).0.read(cx));
    if let Some(w) = cx.default_global::<Main>().window {
        _ = w.update(cx, |_, w, _| native(w).map(|h| tray::dress(h, &look)));
    }
}

/// Before the window goes: where you are.
fn remember_place(cx: &mut App) {
    let shell = cx.default_global::<Main>().shell.clone().and_then(|s| s.upgrade());
    let place = shell.map(|s| s.update(cx, |s, cx| s.place(cx)));
    if place.is_some() {
        cx.default_global::<Main>().place = place;
    }
    save_bounds(cx);
}

/// The window moved or changed its size.
fn moved(window: &Window, cx: &mut App) {
    if is_off_screen() {
        return;
    }
    let (b, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) => (b, true),
        WindowBounds::Fullscreen(_) => return,
    };
    let n = |p: Pixels| f32::from(p).round() as i64;
    let v = serde_json::json!({ "width": n(b.size.width), "height": n(b.size.height), "x": n(b.origin.x), "y": n(b.origin.y), "maximized": maximized });
    let saving = cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
        cx.update(save_bounds);
    });
    let m = cx.default_global::<Main>();
    (m.bounds, m.saving) = (Some(v), Some(saving));
}

fn save_bounds(cx: &mut App) {
    let settings = backend::AppModel::global(cx).0.read(cx).backend.settings.clone();
    if let Some(v) = cx.default_global::<Main>().bounds.take().filter(|v| settings.value("window").as_ref() != Some(v)) {
        settings.set("window", v);
    }
}

/// Enough of the title bar is on this screen to take hold of it: wide enough, and not above its top edge. (Bounds that
/// don't meet still have a width in common.)
fn can_be_held(window: Bounds<Pixels>, screen: Bounds<Pixels>) -> bool {
    let grip = Bounds { origin: window.origin + point(px(0.0), px(8.0)), size: gpui_kit::size(window.size.width, px(24.0)) };
    let common = screen.intersect(&grip).size;
    common.width > px(120.0) && common.height > px(16.0)
}

/// Where the window was, if that is still on a screen.
fn saved_bounds(cx: &App) -> WindowBounds {
    let v = backend::AppModel::global(cx).0.read(cx).backend.settings.value("window").unwrap_or_default();
    let n = |k: &str| v[k].as_f64().map(|n| n as f32);
    let size = size(px(n("width").unwrap_or(1280.0).max(1100.0)), px(n("height").unwrap_or(800.0).max(680.0)));
    let at = n("x").zip(n("y")).map(|(x, y)| Bounds { origin: point(px(x), px(y)), size });
    let seen = |b: &Bounds<Pixels>| cx.displays().iter().any(|d| can_be_held(*b, d.bounds()));
    let b = at.filter(seen).unwrap_or_else(|| Bounds::centered(None, size, cx));
    if v["maximized"] == true { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }
}

/// The window is gone. With "Close to tray" the app stays, without its pictures and graphics session.
fn closed(cx: &mut App) {
    let m = cx.default_global::<Main>();
    (m.window, m.shell, m.left) = (None, None, None);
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
        // Once the driver has let go too. Everything the screens held is free by then, but only inside this process.
        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
        cx.background_executor().spawn(async { pictures::give_back() }).await;
    });
    cx.default_global::<Main>().job = Some(job);
}

/// Hands memory back to Windows while nobody looks (`usage::Rest` says when).
fn keep_small(cx: &mut App) {
    const EVERY: std::time::Duration = std::time::Duration::from_secs(5);
    cx.spawn(async move |cx| {
        let (start, mut rest) = (std::time::Instant::now(), usage::Rest::default());
        loop {
            cx.background_executor().timer(EVERY).await;
            let doing = cx.update(|cx| usage::Doing {
                window: match cx.default_global::<Main>() {
                    Main { window: None, .. } => usage::Window::None,
                    Main { left: Some(_), .. } => usage::Window::Behind,
                    _ => usage::Window::Front,
                },
                touched: pictures::last_touch(cx),
                video: sv_media::live_players() > 0,
                recording: backend::AppModel::global(cx).0.read(cx).backend.highlights.status().is_some_and(|s| s.recording),
            });
            if rest.is_due(start.elapsed().as_secs(), doing) {
                let tidy = cx.background_executor().spawn(async move {
                    let before = usage::memory().1;
                    // Tidying up the heaps makes whoever needs them wait: not in the middle of a match.
                    if !doing.recording {
                        pictures::give_back();
                    }
                    usage::let_go(doing.window == usage::Window::Behind);
                    log::info!("a quiet moment: of {before:.0} MB in RAM, what isn’t needed went back to Windows");
                });
                tidy.await;
            }
        }
    })
    .detach();
}

/// Ends without saving anything and starts a new copy, which waits until this one is gone.
fn restart(cx: &mut App) {
    backend::AppModel::global(cx).0.read(cx).backend.clips.stop();
    tray::gone();
    start_again();
    std::process::exit(0);
}

/// Another copy, which waits until this one is gone.
fn start_again() {
    if is_off_screen() {
        log::info!("a check ends here instead of starting again");
    } else if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).env(AFTER, std::process::id().to_string()).spawn()) {
        log::error!("couldn’t start again: {e}");
    }
}

/// Said by the uninstaller before it removes the files (`installer/installer.nsi`).
const UNINSTALL: &str = "--av-uninstall";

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

#[cfg(feature = "shots")]
#[global_allocator]
static HEAP: heap::Watched = heap::Watched;

fn main() {
    #[cfg(feature = "shots")]
    heap::start();
    _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
    // A second copy with one small job for Stretch or Boost, not the app.
    if let Some(code) = sv_core::pc::helper(&std::env::args().skip(1).collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    wait_for_the_old_one();
    let config = backend::Config::from_env();
    if std::env::args().any(|a| a == UNINSTALL) {
        return backend::undo_everything(&config);
    }
    let Some((tray, mut asks)) = tray::start(&config.data, !is_off_screen() || std::env::var_os("AV_TRAY").is_some()) else { return };
    sign_in::sweep(&config.data, "sign-in-page-");
    sign_in::sweep(&config.data, "riot-page-");
    let moved = config.sexyval.as_ref().is_some_and(|from| sv_core::moving::bring_over(from, &config.data, &config.vault));
    let to = config.data.clone();
    std::thread::spawn(move || sv_core::moving::bring_matches(&to));
    let resumed = updates::resume(&config.data);
    let news = news::updated_from(&config.data);
    // Started by Windows, or by an update that found it in the tray: it stays there, and never touches the graphics card.
    let asked = std::env::args().any(|a| a == sv_core::pc::startup::HIDDEN) || resumed.as_ref().is_some_and(|r| r.hidden);
    let hidden = asked && backend::stays_in_tray(&config.data);
    let app = application().with_assets(assets::Assets);
    let app = if hidden { app.with_windowing(WindowingRequest::Headless) } else { app };
    app.run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        assets::load_fonts(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        let model = backend::init(config, cx);
        overlays::start(model.clone(), cx);
        updates::start(&model, cx);
        keep_small(cx);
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
                    tray::Ask::Stop(on) => overlays::the(cx).update(cx, |o, cx| if on { _ = o.stop(cx) } else { o.start_again(cx) }),
                    tray::Ask::Quit => cx.quit(),
                });
            }
        })
        .detach();
        if moved {
            let words = if sv_core::moving::REPLACES {
                "Everything from the old version came along. Saved Riot accounts sign in once more; Stretch and Boost are off until you switch them on."
            } else {
                "Your SexyVal data came along: settings, history, watchlist and spending. Saved Riot accounts sign in once more. Stretch, Boost, launch at startup and the web store are off until you switch them on."
            };
            model.update(cx, |m, cx| m.toast(backend::Level::Ok, words.into(), cx));
        }
        let main = cx.default_global::<Main>();
        main.news = news;
        main.headless = hidden;
        if let Some(r) = resumed {
            main.place = r.place;
            if r.version != news::VERSION {
                model.update(cx, |m, cx| m.toast(backend::Level::Info, format!("Updated to {}", news::VERSION).into(), cx));
            }
        }
        if hidden {
            log::info!("started in the tray");
        } else {
            open(cx);
        }
    });
}

fn open(cx: &mut App) {
    let model = backend::AppModel::global(cx).0.clone();
    let off = is_off_screen();
    let asked = std::env::var("AV_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some(size(px(w.parse().ok()?), px(h.parse().ok()?)))));
    let bounds = match asked {
        None if !off => saved_bounds(cx),
        size => WindowBounds::Windowed(Bounds::centered(None, size.unwrap_or(gpui_kit::size(px(1280.0), px(800.0))), cx)),
    };
    let size = bounds.get_bounds().size;
    let options = WindowOptions {
        window_bounds: Some(bounds),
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
        if let Some(p) = cx.default_global::<Main>().place.take() {
            shell.update(cx, |s, cx| s.put(p, cx));
        }
        window.on_window_should_close(cx, |_, cx| {
            remember_place(cx);
            true
        });
        let main = cx.default_global::<Main>();
        main.shell = Some(shell.downgrade());
        if let Some(asked) = main.asked.take() {
            window.on_next_frame(move |_, _| log::info!("the window came from the tray in {} ms", asked.elapsed().as_millis()));
        }
        if let Some(from) = main.news.take()
            && let Some(n) = news::News::new(from, shell.downgrade(), cx)
        {
            let focus = n.read(cx).focus.clone();
            shell.update(cx, |s, cx| s.open_over(n.into(), &focus, window, cx));
        }
        #[cfg(feature = "shots")]
        if !std::mem::replace(&mut cx.default_global::<Main>().scripted, true) {
            shots::run(shell.clone(), window, cx);
        }
        shell
    })
    .detach_and_log_err(cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_window_comes_back_where_its_title_bar_can_be_held() {
        let at = |x: f32, y: f32| Bounds { origin: point(px(x), px(y)), size: gpui_kit::size(px(1445.0), px(838.0)) };
        let screen = Bounds { origin: point(px(0.0), px(0.0)), size: gpui_kit::size(px(1920.0), px(1080.0)) };
        // 39 above the edge: what SexyVal had saved, and nothing to drag it by.
        assert_eq!([(95.0, -39.0), (95.0, -8.0), (95.0, 0.0), (-1400.0, 50.0), (1850.0, 50.0), (95.0, 1075.0)].map(|(x, y)| can_be_held(at(x, y), screen)), [false, true, true, false, false, false]);
    }
}
