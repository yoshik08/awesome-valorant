//! Riot's own sign-in page in a web view, the only place one is used. It opens when asked, keeps its data in a throwaway
//! folder, hands over the redirect and the sign-in cookies, and is destroyed.

use futures::channel::oneshot;
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::cell::RefCell;
use std::num::NonZeroIsize;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use sv_core::jar::RIOT_AUTH_HOST;
use sv_shared::connection::{AuthRedirect, parse_auth_redirect};
use sv_shared::val_web::{ValCookie, is_uploadable_cookie};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOWFRAME, HBRUSH};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

pub type SignedIn = (AuthRedirect, Vec<ValCookie>);

const DONE: u32 = WM_APP + 7;

struct Open {
    view: Option<WebView>,
    /// Dropped after the view: it owns the folder's lock.
    context: Option<WebContext>,
    url: String,
    redirect: Rc<RefCell<Option<AuthRedirect>>>,
    answer: Rc<RefCell<Option<SignedIn>>>,
}

struct Host(HWND);
impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = Win32WindowHandle::new(NonZeroIsize::new(self.0.0 as isize).ok_or(HandleError::Unavailable)?);
        // SAFETY: the window outlives the web view inside it (`window_proc` drops the view first).
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(raw)) })
    }
}

/// SAFETY: `GWLP_USERDATA` holds the `Box<RefCell<Open>>` set in `open` until `WM_NCDESTROY` takes it back; everything
/// runs on the window's own thread.
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Open>).as_ref() };
    match (msg, state) {
        (WM_SIZE, Some(s)) => {
            let mut r = RECT::default();
            _ = unsafe { GetClientRect(hwnd, &mut r) };
            if let Ok(s) = s.try_borrow()
                && let Some(v) = &s.view
            {
                _ = v.set_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(r.right, r.bottom).into() });
            }
        }
        // Posted from the navigation callback: cookies can't be read from inside it.
        (DONE, Some(s)) => {
            // The view is taken out first: reading cookies pumps messages, which may come back here.
            let (view, url, redirect) = {
                let mut s = s.borrow_mut();
                (s.view.take(), s.url.clone(), s.redirect.borrow_mut().take())
            };
            if let (Some(v), Some(r)) = (view, redirect) {
                let cookies = cookies(&v, &url);
                drop(v);
                *s.borrow().answer.borrow_mut() = Some((r, cookies));
                _ = unsafe { DestroyWindow(hwnd) };
            }
            return LRESULT(0);
        }
        (WM_CLOSE, Some(s)) => {
            drop(s.borrow_mut().view.take());
            _ = unsafe { DestroyWindow(hwnd) };
            return LRESULT(0);
        }
        (WM_NCDESTROY, Some(_)) => {
            let open = unsafe { Box::from_raw(SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut RefCell<Open>) };
            let mut open = open.into_inner();
            drop(open.view.take());
            drop(open.context.take());
            unsafe { PostQuitMessage(0) };
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Riot's sign-in cookies, as a browser would send them to `url`. The mock server plays Riot's sign-in host.
fn cookies(v: &WebView, url: &str) -> Vec<ValCookie> {
    let mock = url.starts_with("http://127.0.0.1");
    let one = |c: wry::cookie::Cookie<'static>| {
        let domain = if mock { RIOT_AUTH_HOST.to_owned() } else { c.domain().unwrap_or(RIOT_AUTH_HOST).to_owned() };
        is_uploadable_cookie(c.name(), &domain).then(|| ValCookie {
            name: c.name().into(),
            value: c.value().into(),
            domain,
            path: c.path().unwrap_or("/").into(),
            secure: c.secure().unwrap_or(true),
            http_only: c.http_only().unwrap_or(false),
            expiration_date: c.expires_datetime().map(|t| t.unix_timestamp() as f64),
        })
    };
    v.cookies_for_url(url).map(|l| l.into_iter().filter_map(one).collect()).unwrap_or_default()
}

const FOLDER: &str = "sign-in-page-";

/// Removes what a crash or a hard shutdown left behind.
pub fn sweep(data: &Path, folder: &str) {
    for e in std::fs::read_dir(data).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(folder) {
            _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Opens the page. Resolves with the sign-in, or with nothing when the window is closed.
///
/// On a thread of its own: starting a web view runs a message loop, which GPUI must not be inside of.
pub fn open(url: String, data: &Path, visible: bool) -> oneshot::Receiver<Result<Option<SignedIn>, String>> {
    let (answer, result) = oneshot::channel();
    let folder = data.join(format!("{FOLDER}{}", sv_core::time::random_hex(4)));
    std::thread::spawn(move || {
        _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        _ = answer.send(run(url, folder.clone(), visible));
        // WebView2's processes hold the folder for a moment after the view is gone.
        for _ in 0..40 {
            if std::fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        log::warn!("the sign-in page's temporary folder is still in use");
    });
    result
}

fn run(url: String, folder: PathBuf, visible: bool) -> Result<Option<SignedIn>, String> {
    let fail = |e: windows::core::Error| e.message();
    let answer: Rc<RefCell<Option<SignedIn>>> = Rc::default();
    let hwnd = unsafe {
        let instance = GetModuleHandleW(None).map_err(fail)?.into();
        let class = w!("AwesomeValorantSignIn");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class,
            hbrBackground: HBRUSH((COLOR_WINDOWFRAME.0 + 1) as usize as *mut _),
            hCursor: LoadCursorW(None, IDC_ARROW).map_err(fail)?,
            ..Default::default()
        });
        let scale = GetDpiForSystem() as i32;
        let (w, h) = (480 * scale / 96, 760 * scale / 96);
        // Checks run off-screen and never take focus.
        let (x, y) = if visible { ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2) } else { (-20_000, 0) };
        CreateWindowExW(
            if visible { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW },
            class,
            w!("Sign in with Riot · tick “Stay signed in”"),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(fail)?
    };
    let redirect: Rc<RefCell<Option<AuthRedirect>>> = Rc::default();
    let mut context = WebContext::new(Some(folder));
    let seen = redirect.clone();
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&url)
        .with_navigation_handler(move |to| {
            // The redirect itself is never loaded: its address is the answer.
            let Some(r) = parse_auth_redirect(&to) else { return to.starts_with("http://127.0.0.1:") || to.starts_with("https://") || to == "about:blank" };
            *seen.borrow_mut() = Some(r);
            _ = unsafe { PostMessageW(Some(hwnd), DONE, WPARAM(0), LPARAM(0)) };
            false
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .build(&Host(hwnd));
    let view = match view {
        Ok(v) => v,
        Err(e) => {
            _ = unsafe { DestroyWindow(hwnd) };
            return Err(format!("Windows’ web view couldn’t open ({e})"));
        }
    };
    let early = redirect.borrow().is_some();
    let state = Box::new(RefCell::new(Open { view: Some(view), context: Some(context), url, redirect, answer: answer.clone() }));
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_SHOWNOACTIVATE });
        // Already signed in before there was anywhere to put the answer.
        if early {
            _ = PostMessageW(Some(hwnd), DONE, WPARAM(0), LPARAM(0));
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(answer.take())
}
