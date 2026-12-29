//! The tray icon, and one running copy per data folder. A hidden window on a thread of its own owns both: a second copy
//! finds it by name, asks it to show the app, and leaves.

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_LARGE_ICON, NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("AwesomeValorantTray");
const ICON: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;
const REMOVE: u32 = WM_APP + 3;
const TELL: u32 = WM_APP + 4;
const LOOK: u32 = WM_APP + 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Show,
    /// A click on the icon: show the window, or put it away when it is in front.
    Click,
    /// The agent select overlay, on or off.
    Overlay(bool),
    Quit,
}

/// What the icon looks like and its menu says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    /// The square's colour and the mark's, as 0xRRGGBB.
    pub tile: u32,
    pub mark: u32,
    pub overlay: bool,
    pub tip: String,
}

impl Default for Look {
    fn default() -> Self {
        Self { tile: 0xf5f5f7, mark: 0, overlay: true, tip: "Awesome Valorant".into() }
    }
}

struct State {
    say: UnboundedSender<Ask>,
    look: Look,
    icon: Option<HICON>,
    /// Explorer says this when it starts again: every icon has to come back.
    explorer: u32,
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

#[derive(Clone, Copy)]
pub struct Tray(isize);

impl Tray {
    /// A Windows notification from the icon.
    pub fn tell(self, title: &str, text: &str) {
        let both = Box::new((title.to_owned(), text.to_owned()));
        // SAFETY: `on_message` takes the box back; a message that wasn't posted leaves it to us.
        unsafe {
            let raw = Box::into_raw(both);
            if PostMessageW(Some(HWND(self.0 as *mut _)), TELL, WPARAM(0), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        }
    }

    fn set(self, look: Look) {
        // SAFETY: as in `tell`.
        unsafe {
            let raw = Box::into_raw(Box::new(look));
            if PostMessageW(Some(HWND(self.0 as *mut _)), LOOK, WPARAM(0), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        }
    }

    /// Off the taskbar at once; Windows leaves a dead icon there otherwise.
    pub fn remove(&self) {
        unsafe { _ = SendMessageW(HWND(self.0 as *mut _), REMOVE, None, None) };
    }
}

fn name(data: &Path) -> HSTRING {
    let mut h = DefaultHasher::new();
    data.to_string_lossy().to_lowercase().hash(&mut h);
    format!("Local\\AwesomeValorant-{:016x}", h.finish()).into()
}

static TRAY: std::sync::OnceLock<Tray> = std::sync::OnceLock::new();

/// A Windows notification, from wherever.
pub fn tell(title: &str, text: &str) {
    if let Some(t) = TRAY.get() {
        t.tell(title, text);
    }
}

/// Takes the icon away, from wherever.
pub fn gone() {
    if let Some(t) = TRAY.get() {
        t.remove();
    }
}

/// `None`: another copy already runs on this data, and was asked to show itself. `icon`: checks run without one.
pub fn start(data: &Path, icon: bool) -> Option<(Tray, UnboundedReceiver<Ask>)> {
    let name = name(data);
    // Kept until the process ends.
    let lock = unsafe { CreateMutexW(None, false, &name) };
    if lock.is_ok() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // It may still be starting.
        for _ in 0..30 {
            if let Ok(h) = unsafe { FindWindowW(CLASS, &name) } {
                let mut pid = 0;
                unsafe {
                    GetWindowThreadProcessId(h, Some(&mut pid));
                    _ = AllowSetForegroundWindow(pid);
                    _ = PostMessageW(Some(h), SHOW, WPARAM(0), LPARAM(0));
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        return None;
    }
    let (say, asks) = unbounded();
    let (tx, made) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("tray".into()).stack_size(256 * 1024).spawn(move || run(&name, icon, say, &tx)).ok()?;
    let tray = Tray(made.recv().unwrap_or(0));
    _ = TRAY.set(tray);
    Some((tray, asks))
}

fn run(name: &HSTRING, icon: bool, say: UnboundedSender<Ask>, made: &std::sync::mpsc::Sender<isize>) {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        let look = Look::default();
        let state = State { say, icon: icon.then(|| draw_icon(&look, SM_CXSMICON)).flatten(), look, explorer: RegisterWindowMessageW(w!("TaskbarCreated")) };
        STATE.set(Some(state));
        // An ordinary window that is never shown: message-only ones don't hear from Explorer.
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, name, WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None) else { return };
        put(h);
        _ = made.send(h.0 as isize);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Cut to what fits, with the closing zero.
fn fill(to: &mut [u16], text: &str) {
    let room = to.len() - 1;
    to.iter_mut().zip(text.encode_utf16().take(room).chain([0])).for_each(|(t, c)| *t = c);
}

fn data(h: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: ICON, hIcon: icon, ..Default::default() };
    STATE.with_borrow(|s| fill(&mut d.szTip, s.as_ref().map_or("Awesome Valorant", |s| &s.look.tip)));
    d
}

fn put(h: HWND) {
    if let Some(icon) = STATE.with_borrow(|s| s.as_ref()?.icon)
        && !unsafe { Shell_NotifyIconW(NIM_ADD, &data(h, icon)) }.as_bool()
    {
        log::warn!("no tray icon for now");
    }
}

fn say(a: Ask) {
    STATE.with_borrow(|s| s.as_ref().map(|s| s.say.unbounded_send(a)));
}

extern "system" fn on_message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        SHOW => say(Ask::Show),
        REMOVE => {
            if let Some(i) = STATE.with_borrow_mut(|s| s.as_mut()?.icon.take()) {
                _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(h, i)) };
            }
        }
        TELL => {
            let (title, text) = *unsafe { Box::from_raw(lp.0 as *mut (String, String)) };
            if let Some(i) = STATE.with_borrow(|s| s.as_ref()?.icon) {
                let mut d = data(h, i);
                d.uFlags = NIF_INFO;
                d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME;
                fill(&mut d.szInfoTitle, &title);
                fill(&mut d.szInfo, &text);
                _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
            }
        }
        ICON if lp.0 as u32 == NIN_BALLOONUSERCLICK => say(Ask::Show),
        ICON if lp.0 as u32 == WM_LBUTTONUP => say(Ask::Click),
        ICON if lp.0 as u32 == WM_RBUTTONUP => {
            if let Some(a) = ask(h) {
                say(a);
            }
        }
        LOOK => {
            let look = *unsafe { Box::from_raw(lp.0 as *mut Look) };
            // Without an icon (checks) only the look is remembered.
            let old = STATE.with_borrow_mut(|s| {
                let s = s.as_mut()?;
                let repaint = s.icon.is_some() && (s.look.tile, s.look.mark) != (look.tile, look.mark);
                s.look = look;
                let new = repaint.then(|| draw_icon(&s.look, SM_CXSMICON)).flatten()?;
                s.icon.replace(new)
            });
            if let Some(i) = STATE.with_borrow(|s| s.as_ref()?.icon) {
                _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data(h, i)) };
            }
            if let Some(i) = old {
                _ = unsafe { DestroyIcon(i) };
            }
        }
        _ if STATE.with_borrow(|s| s.as_ref().is_some_and(|s| m == s.explorer)) => put(h),
        _ => return unsafe { DefWindowProcW(h, m, wp, lp) },
    }
    LRESULT(0)
}

fn ask(h: HWND) -> Option<Ask> {
    let overlay = STATE.with_borrow(|s| s.as_ref().is_some_and(|s| s.look.overlay));
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        _ = AppendMenuW(menu, MF_STRING, 1, w!("Show Awesome Valorant"));
        _ = AppendMenuW(menu, MF_STRING | if overlay { MF_CHECKED } else { MF_UNCHECKED }, 3, w!("Agent select overlay"));
        _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        _ = AppendMenuW(menu, MF_STRING, 2, w!("Quit"));
        let mut at = POINT::default();
        _ = GetCursorPos(&mut at);
        // Without this the menu stays open when you click elsewhere.
        _ = SetForegroundWindow(h);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, at.x, at.y, None, h, None);
        _ = DestroyMenu(menu);
        match picked.0 {
            1 => Some(Ask::Show),
            2 => Some(Ask::Quit),
            3 => Some(Ask::Overlay(!overlay)),
            _ => None,
        }
    }
}

/// The mark from the title bar: a rounded square with the open "A".
fn pixels(size: usize, tile: u32, mark: u32) -> Vec<u8> {
    const LINES: [[f32; 4]; 3] = [[5.0, 18.0, 12.0, 6.0], [12.0, 6.0, 19.0, 18.0], [8.6, 14.0, 15.4, 14.0]];
    let scale = 32.0 / size as f32;
    let cover = |d: f32| (0.5 - d / scale).clamp(0.0, 1.0);
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = ((x as f32 + 0.5) * scale, (y as f32 + 0.5) * scale);
            let (qx, qy) = ((px - 16.0).abs() - 7.0, (py - 16.0).abs() - 7.0);
            let square = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 9.0;
            // The mark's 24 units, a little smaller than the square.
            let (gx, gy) = ((px - 16.0) / 0.95 + 12.0, (py - 16.0) / 0.95 + 12.0);
            let line = LINES.iter().map(|[ax, ay, bx, by]| {
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((gx - ax) * dx + (gy - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (gx - ax - t * dx).hypot(gy - ay - t * dy) - 1.6
            });
            let ink = 1.0 - cover(line.fold(f32::MAX, f32::min) * 0.95);
            // Blue first, as Windows wants it.
            let mix = |shift: u32| {
                let part = |c: u32| (c >> shift & 0xff) as f32;
                (part(mark) + (part(tile) - part(mark)) * ink).round() as u8
            };
            out.extend([mix(0), mix(8), mix(16), (cover(square) * 255.0) as u8]);
        }
    }
    out
}

/// The window's own icon, in the taskbar and Alt+Tab. Windows keeps the handle for as long as the window lives.
pub fn dress(h: HWND, look: &Look) {
    for (which, size) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        let Some(new) = draw_icon(look, size) else { continue };
        let old = unsafe { SendMessageW(h, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(new.0 as isize))) };
        if old.0 != 0 && old.0 != new.0 as isize {
            _ = unsafe { DestroyIcon(HICON(old.0 as *mut _)) };
        }
    }
}

/// Brings the icon, its menu and the window's icon up to date.
pub fn refresh(cx: &mut gpui_kit::App) {
    let Some(look) = cx.try_global::<crate::backend::AppModel>().map(|m| crate::general::look(m.0.read(cx))) else { return };
    let before = &mut cx.default_global::<Shown>().0;
    if before.as_ref() == Some(&look) {
        return;
    }
    let repaint = before.as_ref().is_none_or(|b| (b.tile, b.mark) != (look.tile, look.mark));
    *before = Some(look.clone());
    if let Some(t) = TRAY.get() {
        t.set(look);
    }
    if repaint {
        crate::dress_window(cx);
    }
}

#[derive(Default)]
struct Shown(Option<Look>);
impl gpui_kit::Global for Shown {}

fn draw_icon(look: &Look, size: SYSTEM_METRICS_INDEX) -> Option<HICON> {
    let n = unsafe { GetSystemMetrics(size) }.max(16);
    let color = pixels(n as usize, look.tile, look.mark);
    let mask = vec![0u8; ((n + 15) / 16 * 2 * n) as usize];
    unsafe { CreateIcon(None, n, n, 1, 32, mask.as_ptr(), color.as_ptr()) }.inspect_err(|e| log::warn!("tray icon: {e}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[test]
    fn a_second_copy_shows_the_first_and_leaves() {
        let here = std::env::temp_dir().join(format!("av-tray-{}", std::process::id()));
        let (_tray, mut asks) = start(&here, false).expect("the first copy runs");
        assert!(start(&here, false).is_none());
        assert_eq!(futures::executor::block_on(asks.next()), Some(Ask::Show));
        // Other data (a check beside the owner's app) is another app.
        assert!(start(&here.join("other"), false).is_some());
    }

    #[test]
    fn the_icon_is_a_white_square_with_a_dark_mark() {
        let p = pixels(32, 0xffffff, 0);
        let at = |x: usize, y: usize| (p[(y * 32 + x) * 4], p[(y * 32 + x) * 4 + 3]);
        assert_eq!((at(0, 0).1, at(16, 3), at(16, 11).0 < 60), (0, (255, 255), true));
        // Ember: red, and Windows wants blue first.
        assert_eq!(pixels(32, 0xff453a, 0xffffff)[(3 * 32 + 16) * 4..][..4], [0x3a, 0x45, 0xff, 255]);
    }
}
