//! The real window, off-screen: it takes no focus, lets clicks through, and is where and how big it should be.

use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_media::Bitmap;
use sv_overlay::{Group, Line, Overlay, Panel, Place, Position, Rank, Ranks, Side, Size, State, monitors};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

const AT: (i32, i32) = (-20_000, -20_000);

fn wait(o: &Overlay, ok: impl Fn(&State) -> bool) -> State {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        let s = o.state();
        if ok(&s) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never happened: {:?}", o.state());
}

fn split(side: Option<Side>, found: bool) -> Panel {
    Panel { map: Some("Split".into()), icon: Some(Arc::new(Bitmap { width: 92, height: 46, bgra: [90, 120, 60, 255].repeat(92 * 46) })), side, found }
}

fn place(size: Size) -> Place {
    Place { size, position: Position::At(AT.0, AT.1), monitor: None }
}

fn save(o: &Overlay, name: &str) -> Bitmap {
    let b = o.picture().unwrap();
    let rgba = b.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch/shots");
    std::fs::create_dir_all(&dir).unwrap();
    image::RgbaImage::from_raw(b.width, b.height, rgba).unwrap().save(dir.join(name)).unwrap();
    b
}

#[test]
fn never_takes_focus_and_lets_every_click_through() {
    let before = unsafe { GetForegroundWindow() };
    let o = Overlay::new().unwrap();
    o.show(split(Some(Side::Attack), false), place(Size::Medium));
    let s = wait(&o, |s| s.visible);
    std::thread::sleep(Duration::from_millis(250));
    let hwnd = HWND(s.hwnd as *mut _);
    let ex = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32);
    for (style, name) in [(WS_EX_LAYERED, "layered"), (WS_EX_TRANSPARENT, "click-through"), (WS_EX_NOACTIVATE, "no focus"), (WS_EX_TOPMOST, "on top"), (WS_EX_TOOLWINDOW, "no taskbar entry")] {
        assert!(ex.contains(style), "{name}");
    }
    unsafe {
        assert!(IsWindowVisible(hwnd).as_bool());
        assert_ne!(GetForegroundWindow(), hwnd);
        assert_eq!(GetForegroundWindow(), before);
        // Windows asks the panel whose click this is, and it says "whoever is underneath". (`WindowFromPoint` can't be
        // used here: it answers nothing for a point on no monitor.)
        assert_eq!(SendMessageW(hwnd, WM_NCHITTEST, None, None).0, HTTRANSPARENT as isize);
        assert_eq!(SendMessageW(hwnd, WM_MOUSEACTIVATE, None, None).0, MA_NOACTIVATE as isize);
    }
    o.hide();
    wait(&o, |s| !s.visible);
    assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
    drop(o);
    let t = Instant::now();
    while unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        assert!(t.elapsed() < Duration::from_secs(2), "the window outlived its owner");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn sizes_to_its_content_and_updates_in_place() {
    let scale = monitors().iter().find(|m| m.primary).map_or(1.0, |m| m.scale);
    let o = Overlay::new().unwrap();
    o.show(Panel { found: true, ..Default::default() }, place(Size::Medium));
    let found = wait(&o, |s| s.visible);
    save(&o, "overlay-found.png");
    o.show(split(Some(Side::Attack), false), place(Size::Medium));
    let medium = wait(&o, |s| s.bounds.2 != found.bounds.2);
    save(&o, "overlay-attack.png");
    o.show(split(Some(Side::Defense), true), place(Size::Small));
    let small = wait(&o, |s| s.bounds.3 != medium.bounds.3);
    save(&o, "overlay-small.png");
    assert_eq!((medium.bounds.3, small.bounds.3), ((62.0 * scale).ceil() as i32, (50.0 * scale).ceil() as i32));
    // SexyVal's own panels: 288 px (Split, Attack first, medium) and 237 px (small, Attack first), give or take rounding.
    let dip = medium.bounds.2 as f32 / scale;
    assert!((280.0..296.0).contains(&dip), "{dip}");
}

#[test]
fn ranks_go_beside_valorants_own_rows() {
    let b = monitors().iter().find(|m| m.primary).map_or((0, 0, 1920, 1080), |m| m.bounds);
    let fit = ((b.2 - b.0) as f32 / 1920.0).min((b.3 - b.1) as f32 / 1080.0);
    let icon = Arc::new(Bitmap { width: 24, height: 24, bgra: [200, 80, 200, 255].repeat(24 * 24) });
    let is = |n: &str| Rank::Is(n.into(), Some(icon.clone()));
    let line = |name: &str, party, rank, rr: Option<&str>, peak| Line {
        name: name.into(),
        me: name == "Mint",
        party,
        agent: Some(icon.clone()),
        tier: if let Rank::Is(n, _) = &rank { if n.starts_with("Asc") { 21 } else { 18 } } else { 0 },
        rank,
        rr: rr.map(Into::into),
        peak,
        facts: if party.is_some() { "Lv 132 · 1.24 K/D · Met 2×".into() } else { String::new() },
        form: vec![Some(true), Some(false), None, Some(true)],
    };
    let lines = vec![
        line("Mint", Some('A'), is("Ascendant 1"), Some("40 RR"), is("Imm 1")),
        line("A very long name that never fits", Some('A'), is("Diamond 3"), Some("99 RR"), Rank::Words("None".into())),
        line("Third", None, Rank::Words("Unrated".into()), None, is("Plat 2")),
        line("Fourth", Some('B'), Rank::Words("Loading".into()), None, Rank::Blank),
        line("Fifth", Some('B'), is("Gold 1"), None, is("Gold 3")),
    ];
    let group = |title: &str, top| Group { title: title.into(), top, lines: lines.clone(), note: "Average Diamond 2".into(), enemy: title.starts_with("Enemy") };
    let o = Overlay::new().unwrap();
    o.show_ranks(Ranks { place: (150.0, 310.0, 410.0), row_height: 34.0, groups: vec![group("Your team", Some(340.0)), group("Enemy team", Some(570.0))] }, place(Size::Medium));
    let s = wait(&o, |s| s.visible);
    let p = save(&o, "overlay-ranks.png");
    let near = |a: i32, b: f32| (a as f32 - b).abs() <= 1.5;
    assert!(near(s.bounds.0 - AT.0, 150.0 * fit) && near(s.bounds.1 - AT.1, 314.0 * fit), "{:?}", s.bounds);
    assert!(near(s.bounds.2, 410.0 * fit) && near(s.bounds.3, (743.0 - 314.0) * fit), "{:?}", s.bounds);
    // Between the two teams there is nothing: the strip with the round's sides stays readable.
    let alpha = |y: f32| p.bgra[((((y - 314.0) * fit) as u32 * p.width + p.width / 2) * 4 + 3) as usize];
    assert!(alpha(400.0) > 200 && alpha(530.0) == 0 && alpha(600.0) > 200);
}

#[test]
fn a_forced_end_leaves_no_window_behind() {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    let o = Overlay::new().unwrap();
    o.show(split(Some(Side::Attack), false), place(Size::Medium));
    let hwnd = HWND(wait(&o, |s| s.visible).hwnd as *mut _);
    assert!(unsafe { IsWindow(Some(hwnd)) }.as_bool());
    assert!(o.kill());
    assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
}

/// Tab held, let go and held again shows the same picture; and after the drawing library went, a new one is drawn.
#[test]
fn comes_up_again_as_it_was_and_still_draws_after_a_rest() {
    let o = Overlay::new().unwrap();
    o.show(split(Some(Side::Attack), false), place(Size::Medium));
    let first = (wait(&o, |s| s.visible).bounds, o.picture().unwrap());
    o.hide();
    wait(&o, |s| !s.visible);
    assert!(o.picture().is_none());
    o.show(split(Some(Side::Attack), false), place(Size::Medium));
    assert!((wait(&o, |s| s.visible).bounds, o.picture().unwrap()) == first);
    std::thread::sleep(Duration::from_millis(3500));
    o.show(split(Some(Side::Defense), false), place(Size::Medium));
    wait(&o, |s| s.bounds.2 != first.0.2);
    assert!(o.picture().unwrap() != first.1);
    o.hide();
    wait(&o, |s| !s.visible);
}
