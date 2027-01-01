use crate::draw::{Artist, Drawn};
use crate::{Monitor, Panel, Place, Position, Ranks, Scene};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sv_media::Bitmap;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

const MARGIN: f32 = 16.0;
const FADE: Duration = Duration::from_millis(200);
/// How far the panel drops in, in DIPs.
const DROP: f32 = 4.0;
/// Windows' drawing library and its software renderer take some 20 MB. A while after the last drawing they go: the panels
/// change a few times in a match.
const REST: u32 = 3000;
/// Something is waiting in the channel.
const WAKE: u32 = WM_APP + 1;

enum Command {
    Show(Scene, Place),
    Hide,
    Quit,
    /// For checks: what is on screen.
    Picture(Sender<Option<Bitmap>>),
}

/// What the window looks like right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub visible: bool,
    /// The window handle, for checks.
    pub hwnd: isize,
    /// x, y, width, height in screen pixels.
    pub bounds: (i32, i32, i32, i32),
}

pub struct Overlay {
    commands: Sender<Command>,
    thread: u32,
    state: Arc<Mutex<State>>,
    done: Option<std::thread::JoinHandle<()>>,
}

impl Overlay {
    pub fn new() -> Result<Self> {
        let (commands, inbox) = channel();
        let (ready, started) = channel();
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        let done = std::thread::Builder::new()
            .name("overlay".into())
            .spawn(move || {
                let w = Window::create(shared);
                let id = unsafe { GetCurrentThreadId() };
                match w {
                    Ok(w) => {
                        _ = ready.send(Ok(id));
                        w.run(&inbox);
                    }
                    Err(e) => _ = ready.send(Err(e)),
                }
            })
            .map_err(windows::core::Error::from)?;
        let thread = started.recv().map_err(|_| windows::core::Error::from_thread())??;
        Ok(Self { commands, thread, state, done: Some(done) })
    }

    fn send(&self, c: Command) {
        if self.commands.send(c).is_ok() {
            _ = unsafe { PostThreadMessageW(self.thread, WAKE, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn show(&self, panel: Panel, place: Place) {
        self.send(Command::Show(Scene::Map(panel), place));
    }

    /// Goes where the canvas says on the chosen monitor; `At` moves the canvas itself (tests).
    pub fn show_ranks(&self, ranks: Ranks, place: Place) {
        self.send(Command::Show(Scene::Ranks(ranks), place));
    }

    pub fn hide(&self) {
        self.send(Command::Hide);
    }

    /// Off the screen at once, even if its own thread should hang; then the window's end. Waits for that, up to a second,
    /// and says whether it came.
    pub fn kill(mut self) -> bool {
        let hwnd = HWND(self.state().hwnd as *mut _);
        _ = unsafe { ShowWindowAsync(hwnd, SW_HIDE) };
        self.send(Command::Quit);
        let Some(done) = self.done.take() else { return true };
        let until = Instant::now() + Duration::from_secs(1);
        while !done.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        done.is_finished()
    }

    /// A copy of what is on screen, for checks.
    pub fn picture(&self) -> Option<Bitmap> {
        let (to, from) = channel();
        self.send(Command::Picture(to));
        from.recv_timeout(Duration::from_secs(5)).ok().flatten()
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.send(Command::Quit);
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> windows::core::BOOL {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `out` is the Vec below, alive for the whole enumeration; `info` is sized as the API asks.
        unsafe {
            if GetMonitorInfoW(m, (&raw mut info).cast()).as_bool() {
                let (mut x, mut y) = (96, 96);
                _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                let r = info.monitorInfo.rcMonitor;
                let end = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
                (*(out.0 as *mut Vec<Monitor>)).push(Monitor {
                    device: String::from_utf16_lossy(&info.szDevice[..end]),
                    primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                    bounds: (r.left, r.top, r.right, r.bottom),
                    scale: x as f32 / 96.0,
                });
            }
        }
        true.into()
    }
    let mut out: Vec<Monitor> = Vec::new();
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut out as isize));
        SetThreadDpiAwarenessContext(old);
    }
    out
}

/// `cubic-bezier(0.23, 1, 0.32, 1)`
fn ease_out(t: f32) -> f32 {
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        if at(0.23, 0.32, mid) < t { lo = mid } else { hi = mid }
    }
    at(1.0, 1.0, lo)
}

struct Window {
    hwnd: HWND,
    /// Only while something is being drawn, and a little longer.
    artist: Option<Artist>,
    /// The timer that ends that.
    rest: usize,
    state: Arc<Mutex<State>>,
}

struct Shown {
    scene: Scene,
    place: Place,
    drawn: Drawn,
    at: (i32, i32),
    scale: f32,
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // Even if a click ever reached it, it goes to what is underneath.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // Resolution, arrangement or scaling changed: place it again.
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WAKE, WPARAM(1), LPARAM(0)) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

impl Window {
    fn create(state: Arc<Mutex<State>>) -> Result<Self> {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None)?.into();
            let class = w!("AwesomeValorantOverlay");
            // A second overlay finds the class there already.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: class, ..Default::default() });
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            let hwnd = CreateWindowExW(ex, class, w!("Agent select"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)?;
            state.lock().unwrap().hwnd = hwnd.0 as isize;
            Ok(Self { hwnd, artist: None, rest: 0, state })
        }
    }

    fn run(mut self, inbox: &Receiver<Command>) {
        // What is on screen, or was last: the same panel comes up again without being drawn again.
        let (mut drawn, mut visible) = (None::<Shown>, false);
        let mut msg = MSG::default();
        // Blocks, using no CPU, until there is something to do.
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            if msg.hwnd.is_invalid() && msg.message == WAKE {
                let mut last = None;
                while let Ok(c) = inbox.try_recv() {
                    match c {
                        Command::Picture(to) => _ = to.send(drawn.as_ref().filter(|_| visible).map(|s| s.drawn.pixels())),
                        c => last = Some(c),
                    }
                }
                // The monitors changed: what was drawn may be for another size.
                let moved = msg.wParam.0 == 1;
                match last {
                    Some(Command::Picture(_)) => {}
                    Some(Command::Quit) => break,
                    Some(Command::Hide) => {
                        if let Some(s) = drawn.as_ref().filter(|_| std::mem::take(&mut visible)) {
                            self.hide(s);
                        }
                        if moved {
                            drawn = None;
                        }
                    }
                    Some(Command::Show(scene, place)) => {
                        let same = !moved && drawn.as_ref().is_some_and(|s| s.scene == scene && s.place == place);
                        let fits = same || {
                            let new = self.compose(scene, place).inspect_err(|e| log::warn!("overlay: {}", e.message())).ok();
                            new.map(|s| drawn = Some(s)).is_some()
                        };
                        if let Some(s) = drawn.as_ref().filter(|_| fits && !(same && visible)) {
                            self.show(s, !std::mem::replace(&mut visible, true));
                        }
                    }
                    None if moved => {
                        if let Some(s) = drawn.take().filter(|_| visible) {
                            drawn = self.compose(s.scene, s.place).inspect_err(|e| log::warn!("overlay: {}", e.message())).ok();
                            drawn.iter().for_each(|s| self.show(s, false));
                        }
                    }
                    None => {}
                }
                continue;
            }
            if msg.hwnd.is_invalid() && msg.message == WM_TIMER && msg.wParam.0 == self.rest {
                _ = unsafe { KillTimer(None, self.rest) };
                (self.rest, self.artist) = (0, None);
                continue;
            }
            unsafe { DispatchMessageW(&msg) };
        }
        drop(drawn);
        _ = unsafe { DestroyWindow(self.hwnd) };
    }

    fn artist(&mut self) -> Result<&Artist> {
        // The same timer, started anew.
        self.rest = unsafe { SetTimer(None, self.rest, REST, None) };
        if self.artist.is_none() {
            self.artist = Some(Artist::new()?);
        }
        Ok(self.artist.as_ref().unwrap())
    }

    fn compose(&mut self, scene: Scene, place: Place) -> Result<Shown> {
        let all = monitors();
        let m = all.iter().find(|m| Some(&m.device) == place.monitor.as_ref()).or_else(|| all.iter().find(|m| m.primary)).or(all.first());
        let (bounds, scale) = m.map_or(((0, 0, 1920, 1080), 1.0), |m| (m.bounds, m.scale));
        let (left, top, right, bottom) = bounds;
        let (drawn, at, scale) = match &scene {
            Scene::Map(panel) => {
                let drawn = self.artist()?.draw(panel, place.size, scale)?;
                let margin = (MARGIN * scale).round() as i32;
                let at = match place.position {
                    Position::TopCenter => (left + (right - left - drawn.width) / 2, top + margin),
                    Position::TopLeft => (left + margin, top + margin),
                    Position::TopRight => (right - margin - drawn.width, top + margin),
                    Position::At(x, y) => (x, y),
                };
                (drawn, at, scale)
            }
            // The canvas is measured in the monitor's own pixels: Valorant ignores Windows' scaling.
            Scene::Ranks(r) => {
                let (w, h) = ((right - left) as f32, (bottom - top) as f32);
                let fit = (w / 1920.0).min(h / 1080.0);
                let (x, y) = match place.position {
                    Position::At(x, y) => (x, y),
                    _ => (left + ((w - 1920.0 * fit) / 2.0).round() as i32, top + ((h - 1080.0 * fit) / 2.0).round() as i32),
                };
                let (drawn, from) = self.artist()?.draw_ranks(r, fit)?;
                (drawn, (x + (r.place.0 * fit).round() as i32, y + (from * fit).round() as i32), fit)
            }
        };
        Ok(Shown { scene, place, drawn, at, scale })
    }

    /// A panel that is already up changes in place, a first one fades and drops in.
    fn show(&self, s: &Shown, appearing: bool) {
        self.put(s, if appearing { 0.0 } else { 1.0 });
        // Topmost again on every show: a borderless game can take the top back after alt-tab.
        _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        *self.state.lock().unwrap() = State { visible: true, hwnd: self.hwnd.0 as isize, bounds: (s.at.0, s.at.1, s.drawn.width, s.drawn.height) };
        if appearing {
            self.fade(s, true);
        }
    }

    fn hide(&self, s: &Shown) {
        self.fade(s, false);
        _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.state.lock().unwrap().visible = false;
    }

    fn fade(&self, s: &Shown, showing: bool) {
        let start = Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
            let e = ease_out(t);
            self.put(s, if showing { e } else { 1.0 - e });
            if t >= 1.0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    /// `amount`: 0 is gone, 1 is in place.
    fn put(&self, s: &Shown, amount: f32) {
        let y = s.at.1 - (DROP * s.scale * (1.0 - amount)).round() as i32;
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: (amount * 255.0).round() as u8, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let (to, size, from) = (POINT { x: s.at.0, y }, SIZE { cx: s.drawn.width, cy: s.drawn.height }, POINT::default());
        if let Err(e) = unsafe { UpdateLayeredWindow(self.hwnd, None, Some(&to), Some(&size), Some(s.drawn.dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA) } {
            log::warn!("overlay: {}", e.message());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eases_like_the_original_curve() {
        assert!(ease_out(0.0) < 0.001 && ease_out(1.0) > 0.999);
        // Worked out by hand from the curve: x = 0.2 at s = 0.317.
        assert!((ease_out(0.2) - 0.686).abs() < 0.01, "{}", ease_out(0.2));
    }
}
