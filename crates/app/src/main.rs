//! Awesome Valorant: SexyVal for Windows as a native app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod backend;
mod collection;
mod motion;
mod pictures;
mod player;
mod preview;
mod settings;
mod sheet;
mod shell;
#[cfg(feature = "shots")]
mod shots;
mod sign_in;
mod store;
mod theme;
mod tile;
mod ui;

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
    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            eprintln!("{} {}: {}", r.level(), r.target(), r.args());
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

fn main() {
    _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
    let config = backend::Config::from_env();
    sign_in::sweep(&config.data);
    application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        assets::load_fonts(cx);
        cx.set_quit_mode(QuitMode::LastWindowClosed);
        let model = backend::init(config, cx);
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
            if let Some(h) = native(window).filter(|_| off) {
                park(h, size.width.as_f32() as i32, size.height.as_f32() as i32);
            }
            let shell = cx.new(|cx| shell::Shell::new(model, window, cx));
            #[cfg(feature = "shots")]
            shots::run(shell.clone(), window, cx);
            shell
        })
        .detach_and_log_err(cx);
    });
}
