//! Riot's purchase-history page in a web view (`main/platform/riotPage.ts`): shown when you have to sign in on it,
//! otherwise never. A script runs in it and its answer comes back; nothing else is read.

use futures::channel::oneshot;
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::cell::RefCell;
use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::rc::Rc;
use sv_core::spending::{PageResult, page_result};
use sv_shared::val_web::ValCookie;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;
use wry::cookie::{Cookie, Expiration, time::OffsetDateTime};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

const RUN: u32 = WM_APP + 8;
const DONE: u32 = WM_APP + 9;
/// A page that says nothing for this long.
const PATIENCE_MS: u32 = 75_000;

pub struct Ask {
    pub url: String,
    pub script: String,
    /// Where the page keeps its data. `keep`: a sign-in on it is remembered.
    pub folder: PathBuf,
    pub keep: bool,
    pub cookies: Vec<ValCookie>,
    /// A person signs in here. A "sign in" answer leaves it open.
    pub visible: bool,
    /// Checks: also a visible one stays out of sight.
    pub off_screen: bool,
}

struct Open {
    view: Option<WebView>,
    context: Option<WebContext>,
    script: String,
    site: String,
    visible: bool,
    said: Rc<RefCell<Option<PageResult>>>,
    answer: Rc<RefCell<Option<PageResult>>>,
}

struct Host(HWND);
impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = Win32WindowHandle::new(NonZeroIsize::new(self.0.0 as isize).ok_or(HandleError::Unavailable)?);
        // SAFETY: the window outlives the web view inside it (`window_proc` drops the view first).
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(raw)) })
    }
}

/// SAFETY: `GWLP_USERDATA` holds the `Box<RefCell<Open>>` set in `run` until `WM_NCDESTROY` takes it back; everything
/// runs on the window's own thread.
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Open>).as_ref() };
    let finish = |s: &RefCell<Open>, r: PageResult| {
        let view = s.borrow_mut().view.take();
        drop(view);
        *s.borrow().answer.borrow_mut() = Some(r);
        _ = unsafe { DestroyWindow(hwnd) };
    };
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
        // A page finished loading. One that isn't Riot support yet is somebody signing in: left alone.
        (RUN, Some(s)) => {
            if let Ok(s) = s.try_borrow()
                && let Some(v) = &s.view
                && v.url().is_ok_and(|u| u.starts_with(&s.site))
            {
                _ = v.evaluate_script(&s.script);
            }
            return LRESULT(0);
        }
        (DONE, Some(s)) => {
            let said = s.borrow().said.borrow_mut().take();
            if let Some(r) = said {
                let stays = s.borrow().visible && !r.ok && r.code == "signin";
                if !stays {
                    finish(s, r);
                }
            }
            return LRESULT(0);
        }
        (WM_TIMER, Some(s)) => {
            finish(s, PageResult::failed("timeout"));
            return LRESULT(0);
        }
        (WM_CLOSE, Some(s)) => {
            finish(s, PageResult::failed("closed"));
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

/// On a thread of its own: a web view runs a message loop.
pub fn open(ask: Ask) -> oneshot::Receiver<PageResult> {
    let (answer, result) = oneshot::channel();
    std::thread::spawn(move || {
        _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let (folder, keep) = (ask.folder.clone(), ask.keep);
        let r = run(ask).unwrap_or_else(|e| {
            log::warn!("Riot's page didn't open: {e}");
            PageResult::failed("http")
        });
        _ = answer.send(r);
        // WebView2's processes hold the folder for a moment after the view is gone.
        for _ in 0..if keep { 0 } else { 40 } {
            if std::fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
    result
}

fn is_riot(url: &str) -> bool {
    url::Url::parse(url)
        .is_ok_and(|u| (u.scheme() == "https" && u.host_str().is_some_and(|h| h == "riotgames.com" || h.ends_with(".riotgames.com"))) || (u.scheme() == "http" && u.host_str() == Some("127.0.0.1")))
}

fn run(ask: Ask) -> Result<PageResult, String> {
    let fail = |e: windows::core::Error| e.message();
    let shown = ask.visible && !ask.off_screen;
    let answer: Rc<RefCell<Option<PageResult>>> = Rc::default();
    let hwnd = unsafe {
        let instance = GetModuleHandleW(None).map_err(fail)?.into();
        let class = w!("AwesomeValorantRiotPage");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).map_err(fail)?, ..Default::default() });
        let scale = GetDpiForSystem() as i32;
        let (w, h) = (1100 * scale / 96, 820 * scale / 96);
        let (x, y) = if shown { ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2) } else { (-20_000, 0) };
        CreateWindowExW(
            if shown { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW },
            class,
            w!("Riot purchase history"),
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
    let said: Rc<RefCell<Option<PageResult>>> = Rc::default();
    let mut context = WebContext::new(Some(ask.folder));
    let heard = said.clone();
    let post = move |m: u32| _ = unsafe { PostMessageW(Some(hwnd), m, WPARAM(0), LPARAM(0)) };
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_url("about:blank")
        .with_ipc_handler(move |m| {
            *heard.borrow_mut() = Some(page_result(m.body()));
            post(DONE);
        })
        .with_on_page_load_handler(move |e, _| {
            if matches!(e, PageLoadEvent::Finished) {
                post(RUN);
            }
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_navigation_handler({
            let visible = ask.visible;
            // Signing in may go through Google, Apple or Xbox; unseen it has no business elsewhere.
            move |to| to == "about:blank" || is_riot(&to) || (visible && to.starts_with("https://"))
        })
        .build(&Host(hwnd));
    let view = match view {
        Ok(v) => v,
        Err(e) => {
            _ = unsafe { DestroyWindow(hwnd) };
            return Err(e.to_string());
        }
    };
    let local = ask.url.starts_with("http://127.0.0.1");
    for c in ask.cookies {
        let domain = if local { "127.0.0.1".to_owned() } else { c.domain };
        let mut b = Cookie::build((c.name, c.value)).domain(domain).path(c.path).secure(c.secure && !local).http_only(c.http_only);
        if let Some(t) = c.expiration_date.and_then(|t| OffsetDateTime::from_unix_timestamp(t as i64).ok()) {
            b = b.expires(Expiration::DateTime(t));
        }
        _ = view.set_cookie(&b.build());
    }
    _ = view.load_url(&ask.url);
    let site = url::Url::parse(&ask.url).map(|u| u.origin().ascii_serialization()).unwrap_or_default();
    let state = Box::new(RefCell::new(Open { view: Some(view), context: Some(context), script: ask.script, site, visible: ask.visible, said, answer: answer.clone() }));
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        // Out of sight or not, a page that is never shown at all doesn't run its timers at full speed.
        _ = ShowWindow(hwnd, if shown { SW_SHOW } else { SW_SHOWNOACTIVATE });
        if !ask.visible {
            SetTimer(Some(hwnd), 1, PATIENCE_MS, None);
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(answer.take().unwrap_or_else(|| PageResult::failed("closed")))
}
