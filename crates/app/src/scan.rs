//! A check that finds the controls of a screen by itself: the pointer goes over all of it, whatever lights up is pressed
//! once, and what that changed is written down. `scan <name> [pages]`, with a picture of every control beside the list.

use crate::backend::AppModel;
use crate::shell::Shell;
use gpui_kit::*;
use image::{RgbaImage, imageops};
use std::fmt::Write;
use std::time::Duration;

/// Nothing worth pressing is narrower or lower.
const STEP: (usize, usize) = (22, 14);
/// A scan stops here and says how many it left.
const LONGEST: Duration = Duration::from_secs(75);
/// Of controls with the same size (days of a month, rows of a list), this many are pressed.
const ALIKE: usize = 3;
/// What `out.rs` would have opened, and the like, since it was last read.
pub static OUT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

type Rect4 = (i32, i32, i32, i32);

fn at(p: (i32, i32)) -> Point<Pixels> {
    point(px(p.0 as f32), px(p.1 as f32))
}

fn shot(cx: &mut AsyncWindowContext) -> Option<RgbaImage> {
    cx.update(|w, _| w.render_to_image().ok()).ok().flatten()
}

/// The box around everything that differs, connected to `near`: other things on the screen may be moving.
fn lit(a: &RgbaImage, b: &RgbaImage, near: (i32, i32)) -> Option<Rect4> {
    let (w, h) = (a.width() as i32, a.height() as i32);
    if a.dimensions() != b.dimensions() {
        return None;
    }
    let differs = |x: i32, y: i32| (0..w).contains(&x) && (0..h).contains(&y) && a.get_pixel(x as u32, y as u32) != b.get_pixel(x as u32, y as u32);
    // The first change close to the pointer, then as far as it goes on.
    let seed = (0i32..=30).flat_map(|r| (-r..=r).flat_map(move |d| [(d, -r), (d, r), (-r, d), (r, d)])).map(|(dx, dy)| (near.0 + dx, near.1 + dy)).find(|p| differs(p.0, p.1))?;
    let mut r = (seed.0, seed.1, seed.0, seed.1);
    loop {
        let before = r;
        let (l, t, rr, bb) = (r.0 - 12, r.1 - 12, r.2 + 12, r.3 + 12);
        for x in l..=rr {
            for y in [t, t + 3, t + 6, t + 9, t + 11, bb - 11, bb - 9, bb - 6, bb - 3, bb] {
                if differs(x, y) {
                    r = (r.0.min(x), r.1.min(y), r.2.max(x), r.3.max(y));
                }
            }
        }
        for y in t..=bb {
            for x in [l, l + 3, l + 6, l + 9, l + 11, rr - 11, rr - 9, rr - 6, rr - 3, rr] {
                if differs(x, y) {
                    r = (r.0.min(x), r.1.min(y), r.2.max(x), r.3.max(y));
                }
            }
        }
        if r == before {
            return Some(r);
        }
    }
}

fn changed(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let n = a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count();
    n as f64 / (a.width() * a.height()).max(1) as f64 * 100.0
}

/// Everything about the app that a press could change, as text.
#[derive(Default, Clone, PartialEq)]
struct Now {
    place: String,
    over: String,
    settings: std::collections::BTreeMap<String, String>,
    toasts: Vec<String>,
}

fn now(shell: &Entity<Shell>, cx: &mut App) -> Now {
    let (place, over) = shell.update(cx, |s, cx| {
        let over = [("skin sheet", s.sheet.is_some()), ("match window", s.match_sheet.is_some()), ("window", s.over.is_some()), ("Ctrl+K", s.palette.is_some())];
        let mut p = s.place(cx);
        p.top = 0.0;
        (p.write().to_string(), over.iter().filter(|o| o.1).map(|o| o.0).collect::<Vec<_>>().join(" and "))
    });
    let m = AppModel::global(cx).0.read(cx);
    Now { place, over, settings: m.backend.settings.all().into_iter().map(|(k, v)| (k, v.to_string())).collect(), toasts: m.toasts.iter().map(|t| t.text.to_string()).collect() }
}

fn difference(a: &Now, b: &Now, picture: f64) -> String {
    let mut d = String::new();
    if a.place != b.place {
        _ = write!(d, "goes to {}; ", b.place);
    }
    if a.over != b.over {
        _ = write!(d, "{}; ", if b.over.is_empty() { format!("closes {}", a.over) } else { format!("opens {}", b.over) });
    }
    for (k, v) in &b.settings {
        if a.settings.get(k) != Some(v) && k != "henrikKey" {
            _ = write!(d, "{k} = {}; ", v.chars().take(60).collect::<String>());
        }
    }
    for t in b.toasts.iter().filter(|t| !a.toasts.contains(t)) {
        _ = write!(d, "says “{t}”; ");
    }
    for o in OUT.lock().unwrap().drain(..) {
        _ = write!(d, "{o}; ");
    }
    _ = write!(d, "{picture:.1}% of the picture");
    d
}

async fn wait(ms: u64, cx: &AsyncWindowContext) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

/// Back to where it began: nothing open, the same place, the pointer out of the way.
async fn back(shell: &Entity<Shell>, place: &crate::shell::Place, open: &[(String, String)], cx: &mut AsyncWindowContext) {
    for _ in 0..2 {
        _ = cx.update(|w, cx| {
            if let Ok(k) = Keystroke::parse_with_os("escape", OperatingSystem::Windows) {
                w.dispatch_keystroke(k, cx);
            }
        });
        wait(60, cx).await;
    }
    _ = cx.update(|w, cx| {
        shell.update(cx, |s, cx| {
            (s.sheet, s.match_sheet, s.over, s.palette) = (None, None, None, None);
            s.put(place.clone(), cx);
        });
        AppModel::global(cx).0.clone().update(cx, |m, _| m.toasts.clear());
        w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at((2, 60)), ..Default::default() }), cx);
    });
    wait(220, cx).await;
    for (verb, arg) in open {
        if verb == "wait" {
            wait(arg.parse().unwrap_or(300), cx).await;
        } else {
            _ = cx.update(|w, cx| crate::shots::step(shell, verb, arg, std::time::Instant::now(), w, cx));
        }
    }
    if !open.is_empty() {
        _ = cx.update(|w, cx| w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at((2, 60)), ..Default::default() }), cx));
        wait(400, cx).await;
    }
}

fn click(p: (i32, i32), w: &mut Window, cx: &mut App) {
    for e in [
        PlatformInput::MouseMove(MouseMoveEvent { position: at(p), ..Default::default() }),
        PlatformInput::MouseDown(MouseDownEvent { position: at(p), click_count: 1, ..Default::default() }),
        PlatformInput::MouseUp(MouseUpEvent { position: at(p), click_count: 1, ..Default::default() }),
    ] {
        w.dispatch_event(e, cx);
    }
}

/// One press at a known place, with the same report. Nothing is put back.
pub async fn press(shell: &Entity<Shell>, p: (i32, i32), cx: &mut AsyncWindowContext) {
    OUT.lock().unwrap().clear();
    let (before, still) = (cx.update(|_, cx| now(shell, cx)), shot(cx));
    _ = cx.update(|w, cx| click(p, w, cx));
    wait(600, cx).await;
    if let (Ok(a), Ok(b)) = (before, cx.update(|_, cx| now(shell, cx))) {
        let picture = still.zip(shot(cx)).map_or(0.0, |(a, b)| changed(&a, &b));
        eprintln!("[shots] press {},{}: {}", p.0, p.1, difference(&a, &b, picture));
    }
}

/// `open`: steps that bring back what is on top of the screen, a sheet or a menu, before every press. `first`: the page to begin with, each most of a window further down.
pub async fn run(shell: &Entity<Shell>, name: &str, first: u32, pages: u32, open: &[(String, String)], cx: &mut AsyncWindowContext) {
    let dir = std::path::PathBuf::from(std::env::var("AV_SHOTS").unwrap_or_default()).join(format!("scan-{name}"));
    _ = std::fs::create_dir_all(&dir);
    let mut list = String::new();
    let (mut n, mut left_over, began) = (0, 0, std::time::Instant::now());
    for page in first..first + pages {
        let Ok((place, more)) = cx.update(|_, cx| {
            shell.update(cx, |s, cx| {
                let mut p = s.place(cx);
                let (view, limit) = s.reach(cx);
                p.top = (view * 0.85 * page as f32).min(limit);
                (p.clone(), page == 0 || view * 0.85 * (page as f32 - 1.0) < limit)
            })
        }) else {
            return;
        };
        if !more {
            break;
        }
        back(shell, &place, open, cx).await;
        let Some(still) = shot(cx) else { return };
        let (w, h) = (still.width() as i32, still.height() as i32);
        // The sidebar is the same everywhere: only the first scan of a run, "sidebar", covers it.
        let left = if name == "sidebar" || !open.is_empty() { 4 } else { if w >= 1280 { 240 } else { 208 } };
        let right = if name == "sidebar" { 236 } else { w - 14 };
        let mut found: Vec<Rect4> = Vec::new();
        for y in (44..h - 4).step_by(STEP.1) {
            for x in (left..right).step_by(STEP.0) {
                if found.iter().any(|r| (r.0 - 2..=r.2 + 2).contains(&x) && (r.1 - 2..=r.3 + 2).contains(&y)) {
                    continue;
                }
                _ = cx.update(|w, cx| w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at((x, y)), ..Default::default() }), cx));
                wait(7, cx).await;
                if let Some(r) = shot(cx).and_then(|s| lit(&still, &s, (x, y))) {
                    // A whole card lights up around its own buttons: those are found inside it afterwards.
                    // A name only gets its line: the text above it belongs to it.
                    let r = if r.3 - r.1 < 8 { (r.0, r.1 - 16, r.2, r.3 + 3) } else { r };
                    if !found.contains(&r) {
                        found.push(r);
                    }
                }
            }
        }
        let mut alike = std::collections::HashMap::<(i32, i32), usize>::new();
        for r in found {
            let same = alike.entry(((r.2 - r.0) / 3, (r.3 - r.1) / 3)).or_default();
            *same += 1;
            if *same > ALIKE {
                continue;
            }
            if began.elapsed() > LONGEST {
                left_over += 1;
                continue;
            }
            n += 1;
            let mid = ((r.0 + r.2) / 2, (r.1 + r.3) / 2);
            let crop = imageops::crop_imm(&still, (r.0 - 6).max(0) as u32, (r.1 - 6).max(0) as u32, (r.2 - r.0 + 12).min(700) as u32, (r.3 - r.1 + 12).min(160) as u32).to_image();
            _ = crop.save(dir.join(format!("{n:03}.png")));
            OUT.lock().unwrap().clear();
            let Ok(before) = cx.update(|_, cx| now(shell, cx)) else { return };
            _ = cx.update(|w, cx| click(mid, w, cx));
            wait(450, cx).await;
            let Ok(after) = cx.update(|_, cx| now(shell, cx)) else {
                _ = writeln!(list, "{n:03}\tthe window closed");
                break;
            };
            let picture = shot(cx).map_or(0.0, |s| changed(&still, &s));
            _ = writeln!(list, "{n:03}\t{},{} {}x{}\t{}", mid.0, mid.1, r.2 - r.0, r.3 - r.1, difference(&before, &after, picture));
            back(shell, &place, open, cx).await;
        }
    }
    _ = std::fs::write(dir.join("list.txt"), &list);
    eprintln!("[shots] scan {name}: {n} controls pressed, {left_over} left, {} s", began.elapsed().as_secs());
}
