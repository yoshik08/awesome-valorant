//! Pictures on screen: loaded off the main thread, decoded at the size they are shown, and kept in a cache that is capped
//! in bytes. The least recently drawn go first, from the GPU's atlas too.

use futures::channel::oneshot;
use gpui_kit::{App, Bounds, Corners, Global, IntoElement, Pixels, RenderImage, Styled, Task, Window, canvas, point, px, size};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use sv_core::images::{ImageStore, NoPicture};
use sv_media::{Bitmap, Fit, Light, Placed, Shadow};
use tokio::sync::Semaphore;

/// Pixels kept for pictures, whether on screen or not; the graphics card holds as much again. A full Collection screen at
/// 1920x1080 needs about 8 MB. What was let go comes back from disk faster than a screen change can be seen.
const BUDGET: usize = 12 * 1024 * 1024;
/// The same once nothing new has arrived for a moment.
const AT_REST: usize = 5 * 1024 * 1024;
/// Decodes at a time: art arrives in bursts, and each full render takes a few MB while it is being scaled.
const AT_ONCE: usize = 4;
/// Not drawn for this many frames: scrolled past before it was loaded.
const FORGOTTEN: u64 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// A skin render with its soft shadow.
    Render,
    Contain,
    Cover,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Art { url: String, width: u32, height: u32, look: Look },
    Light { width: u32, height: u32, fill: [u8; 3], color: [u8; 3], stage: bool },
}

#[derive(Clone)]
struct Ready {
    image: Arc<RenderImage>,
    bytes: usize,
    /// Offset and size inside the box, in device pixels.
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    since: Instant,
    /// Came straight from memory or was made at once: no fade.
    instant: bool,
}

enum Slot {
    Loading,
    Ready(Ready),
    Missing { again_after: Option<Instant> },
}

struct Entry {
    slot: Slot,
    drawn: Arc<AtomicU64>,
}

pub struct Pictures {
    store: Arc<ImageStore>,
    rt: tokio::runtime::Handle,
    gate: Arc<Semaphore>,
    entries: HashMap<Key, Entry>,
    bytes: usize,
    clock: Rc<Cell<u64>>,
    /// When the screen last drew itself.
    screen: u64,
    shared_clock: Arc<AtomicU64>,
    /// Shown before in this run: they come back without fading in.
    known: std::collections::HashSet<u64>,
    /// Waits until no more pictures arrive.
    settle: Task<()>,
}

impl Global for Pictures {}

fn mark(key: &Key) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(key)
}

/// What the caller should draw.
pub enum Picture {
    Loading,
    /// No such picture: try the next one.
    Missing,
    Ready(Drawable),
}

#[derive(Clone)]
pub struct Drawable(Ready, bool);

fn render_image(b: Bitmap) -> Arc<RenderImage> {
    let buffer = image::RgbaImage::from_raw(b.width, b.height, b.bgra).expect("a bitmap's size matches its bytes");
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

/// GPUI gives anything larger its own texture. At 60 frames a second that is 60 textures made and dropped, which the
/// graphics driver answered by holding on to 60 MB. Pieces up to this size share one that stays.
const PIECE: u32 = 512;

/// A video frame, in pieces.
pub struct Frame {
    size: (u32, u32),
    pieces: Vec<(u32, u32, Arc<RenderImage>)>,
}

impl Frame {
    pub fn new(b: &Bitmap) -> Self {
        let mut pieces = Vec::new();
        for y in (0..b.height).step_by(PIECE as usize) {
            for x in (0..b.width).step_by(PIECE as usize) {
                let (w, h) = (PIECE.min(b.width - x), PIECE.min(b.height - y));
                let mut bgra = Vec::with_capacity((w * h * 4) as usize);
                for row in y..y + h {
                    let at = ((row * b.width + x) * 4) as usize;
                    bgra.extend_from_slice(&b.bgra[at..at + (w * 4) as usize]);
                }
                pieces.push((x, y, render_image(Bitmap { width: w, height: h, bgra })));
            }
        }
        Self { size: (b.width, b.height), pieces }
    }

    /// Centred in the box and as large as fits, on whole pixels so the pieces meet without a seam.
    /// `corner`: how round the two upper ones are.
    pub fn paint(&self, room: Bounds<Pixels>, corner: Pixels, window: &mut Window) {
        let scale = window.scale_factor();
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let (rw, rh) = (f32::from(room.size.width) * scale, f32::from(room.size.height) * scale);
        let r = (rw / w).min(rh / h);
        // Frames come at the size asked for, so this is 1 but for the moment after a resize.
        let r = if (r - 1.0).abs() < 0.01 { 1.0 } else { r };
        let (left, top) = ((f32::from(room.left()) * scale + (rw - w * r) / 2.0).round(), (f32::from(room.top()) * scale + (rh - h * r) / 2.0).round());
        let edge = |from: f32, v: u32| (from + v as f32 * r).round() / scale;
        for (x, y, image) in &self.pieces {
            let s = image.size(0);
            let (x2, y2) = (x + s.width.0 as u32, y + s.height.0 as u32);
            let at = Bounds::from_corners(point(px(edge(left, *x)), px(edge(top, *y))), point(px(edge(left, x2)), px(edge(top, y2))));
            let round = |here: bool| if here && *y == 0 { corner } else { px(0.0) };
            let corners = Corners { top_left: round(*x == 0), top_right: round(x2 == self.size.0), ..Default::default() };
            _ = window.paint_image(at, at, corners, image.clone(), 0, false);
        }
    }

    /// Centred and large enough to fill the box, cut to its rounded corners.
    pub fn cover(&self, room: Bounds<Pixels>, radius: Pixels, window: &mut Window) {
        let scale = window.scale_factor();
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let r = (f32::from(room.size.width) * scale / w).max(f32::from(room.size.height) * scale / h);
        let c = room.center();
        let (left, top) = ((f32::from(c.x) * scale - w * r / 2.0).round(), (f32::from(c.y) * scale - h * r / 2.0).round());
        let edge = |from: f32, v: u32| px((from + v as f32 * r).round() / scale);
        for (x, y, image) in &self.pieces {
            let s = image.size(0);
            let whole = Bounds::from_corners(point(edge(left, *x), edge(top, *y)), point(edge(left, x + s.width.0 as u32), edge(top, y + s.height.0 as u32)));
            let seen = whole.intersect(&room);
            // Only the pieces in the card's corners are rounded, and only there.
            let (l, t, rt, b) = (seen.left() <= room.left(), seen.top() <= room.top(), seen.right() >= room.right(), seen.bottom() >= room.bottom());
            let at = |on: bool| if on { radius } else { px(0.0) };
            let corners = Corners { top_left: at(l && t), top_right: at(rt && t), bottom_left: at(l && b), bottom_right: at(rt && b) };
            _ = window.paint_image(seen, whole, corners, image.clone(), 0, false);
        }
    }

    pub fn drop_from(&self, cx: &mut App) {
        for (.., image) in &self.pieces {
            cx.drop_image(image.clone(), None);
        }
    }
}

impl Pictures {
    pub fn new(store: Arc<ImageStore>, rt: tokio::runtime::Handle) -> Self {
        Self {
            store,
            rt,
            gate: Arc::new(Semaphore::new(AT_ONCE)),
            entries: HashMap::new(),
            bytes: 0,
            clock: Rc::default(),
            screen: 0,
            shared_clock: Arc::default(),
            known: Default::default(),
            settle: Task::ready(()),
        }
    }

    /// A picture's file, loaded beside the screen.
    pub fn bytes(&self, url: &str) -> impl Future<Output = Option<Arc<Vec<u8>>>> + use<> {
        let (job, rt) = (self.store.bytes(url), self.rt.clone());
        async move { rt.spawn(job).await.ok()?.ok() }
    }

    /// Frames drawn so far.
    #[cfg(feature = "shots")]
    pub fn frames(&self) -> u64 {
        self.clock.get()
    }

    /// Everything asked for has arrived.
    #[cfg(feature = "shots")]
    pub fn is_settled(&self) -> bool {
        !self.entries.is_empty() && !self.entries.values().any(|e| matches!(e.slot, Slot::Loading))
    }

    /// Bytes of pixels held, for the diagnostics and measurements.
    #[cfg(feature = "shots")]
    pub fn held(&self) -> usize {
        self.bytes
    }

    fn insert(&mut self, key: Key, p: Placed, instant: bool) {
        let bytes = p.bitmap.bytes();
        let ready = Ready { bytes, x: p.x, y: p.y, width: p.bitmap.width, height: p.bitmap.height, image: render_image(p.bitmap), since: Instant::now(), instant };
        self.bytes += bytes;
        if let Some(e) = self.entries.get_mut(&key) {
            e.slot = Slot::Ready(ready);
        } else {
            self.entries.insert(key, Entry { slot: Slot::Ready(ready), drawn: Arc::new(AtomicU64::new(self.clock.get())) });
        }
    }

    /// Lets go of what hasn't been drawn for longest until the rest fits. Nothing on screen is ever dropped: a
    /// screen that is reused from the last frame doesn't stamp its pictures, so its own last frame counts as well.
    fn trim(&mut self, most: usize) -> Vec<Arc<RenderImage>> {
        let mut out = Vec::new();
        if self.bytes <= most {
            return out;
        }
        let now = self.clock.get();
        let mut old: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter(|(_, e)| matches!(e.slot, Slot::Ready(_)))
            .map(|(k, e)| (e.drawn.load(Ordering::Relaxed), k.clone()))
            .filter(|(d, _)| *d + 2 < now && *d < self.screen)
            .collect();
        old.sort_unstable_by_key(|(d, _)| *d);
        for (_, k) in old {
            if self.bytes <= most * 3 / 4 {
                break;
            }
            if let Some(Entry { slot: Slot::Ready(r), .. }) = self.entries.remove(&k) {
                self.bytes -= r.bytes;
                out.push(r.image);
            }
        }
        out
    }
}

/// Call once per frame of the main window: the cache's sense of time.
pub fn tick(cx: &mut App) {
    let p = cx.global_mut::<Pictures>();
    p.clock.set(p.clock.get() + 1);
}

/// Call when the screen draws itself anew, before it asks for pictures.
pub fn screen_drawn(cx: &mut App) {
    let p = cx.global_mut::<Pictures>();
    p.screen = p.clock.get();
    p.shared_clock.store(p.screen, Ordering::Relaxed);
}

/// Everything goes: the window went to the tray. Only the checks do that so far.
pub fn clear(cx: &mut App) {
    let p = cx.global_mut::<Pictures>();
    p.bytes = 0;
    let all: Vec<_> = p.entries.drain().filter_map(|(_, e)| if let Slot::Ready(r) = e.slot { Some(r.image) } else { None }).collect();
    all.into_iter().for_each(|i| cx.drop_image(i, None));
}

#[derive(Default)]
struct Touched(Option<Instant>);
impl Global for Touched {}

/// Someone moves, presses or scrolls something in the window.
pub fn touched(cx: &mut App) {
    cx.default_global::<Touched>().0 = Some(Instant::now());
}

pub fn last_touch(cx: &mut App) -> Option<Instant> {
    cx.default_global::<Touched>().0
}

/// A moment after the last upload the graphics driver may give back what it only needed for uploading: tens of megabytes.
/// That takes it up to 50 ms, in which nothing is drawn. So it waits until nothing moves: no hand on the app, no video.
pub fn settled(cx: &mut App) {
    const STILL: std::time::Duration = std::time::Duration::from_millis(1500);
    let job = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(STILL).await;
            let still = cx.update(|cx| cx.default_global::<Touched>().0.is_none_or(|t| t.elapsed() >= STILL) && sv_media::live_players() == 0);
            if still {
                break;
            }
        }
        cx.background_executor().spawn(async { give_back() }).await;
        cx.update(|cx| {
            for old in cx.global_mut::<Pictures>().trim(AT_REST) {
                cx.drop_image(old, None);
            }
            gpui_renderer_d3d11::trim_after_next_frame();
            cx.refresh_windows();
        });
    });
    cx.global_mut::<Pictures>().settle = job;
}

/// A clip is about to need 90 MB: what the screens before it left behind goes first.
pub fn make_room(cx: &mut App) {
    for old in cx.global_mut::<Pictures>().trim(AT_REST) {
        cx.drop_image(old, None);
    }
    cx.background_executor().spawn(async { give_back() }).detach();
}

/// Blocking, some milliseconds. Windows' heaps keep what was freed for next time; loading a screen leaves megabytes of that behind.
pub fn give_back() {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    // HEAP_OPTIMIZE_RESOURCES_INFORMATION: version 1, no flags. Without a heap named it is every heap of this process.
    let v = [1u32, 0];
    _ = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some((&raw const v).cast()), size_of_val(&v)) };
}

fn device(v: Pixels, window: &Window) -> u32 {
    (f32::from(v) * window.scale_factor()).round().max(1.0) as u32
}

/// The picture at `url` for a box of this size.
pub fn picture(url: &str, width: Pixels, height: Pixels, look: Look, window: &mut Window, cx: &mut App) -> Picture {
    let (scale, width, height) = (window.scale_factor(), device(width, window), device(height, window));
    let key = Key::Art { url: url.into(), width, height, look };
    let p = cx.global_mut::<Pictures>();
    let now = p.clock.get();
    if let Some(e) = p.entries.get(&key) {
        e.drawn.store(now, Ordering::Relaxed);
        match &e.slot {
            Slot::Loading => return Picture::Loading,
            Slot::Ready(r) => return Picture::Ready(Drawable(r.clone(), false)),
            Slot::Missing { again_after: None } => return Picture::Missing,
            Slot::Missing { again_after: Some(t) } if *t > Instant::now() => return Picture::Missing,
            Slot::Missing { .. } => {}
        }
    }
    let drawn = Arc::new(AtomicU64::new(now));
    p.entries.insert(key.clone(), Entry { slot: Slot::Loading, drawn: drawn.clone() });
    let (tx, rx) = oneshot::channel::<Option<Result<Placed, NoPicture>>>();
    let (store, gate, clock, url) = (p.store.clone(), p.gate.clone(), p.shared_clock.clone(), url.to_owned());
    p.rt.spawn(async move {
        let _turn = gate.acquire().await;
        // Scrolled away while it waited: don't load what nobody sees.
        if clock.load(Ordering::Relaxed).saturating_sub(drawn.load(Ordering::Relaxed)) > FORGOTTEN {
            _ = tx.send(None);
            return;
        }
        let got = match store.bytes(&url).await {
            Err(e) => Err(e),
            Ok(bytes) => tokio::task::spawn_blocking(move || {
                let shadow = (look == Look::Render).then_some(Shadow { dy: 16.0 * scale, blur: 24.0 * scale, alpha: 0.55 });
                sv_media::art(&bytes, width, height, if look == Look::Cover { Fit::Cover } else { Fit::Contain }, shadow)
            })
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(NoPicture::Refused),
        };
        _ = tx.send(Some(got));
    });
    let view = window.current_view();
    cx.spawn(async move |cx| {
        let got = rx.await.ok().flatten();
        cx.update(|cx| {
            let p = cx.global_mut::<Pictures>();
            match got {
                Some(Ok(placed)) => {
                    let known = !p.known.insert(mark(&key));
                    p.insert(key, placed, known);
                }
                None => _ = p.entries.remove(&key),
                Some(Err(e)) => {
                    let again_after = (e == NoPicture::Unavailable).then(|| Instant::now() + std::time::Duration::from_secs(20));
                    if let Some(e) = p.entries.get_mut(&key) {
                        e.slot = Slot::Missing { again_after };
                    }
                }
            }
            for old in cx.global_mut::<Pictures>().trim(BUDGET) {
                cx.drop_image(old, None);
            }
            settled(cx);
            cx.notify(view);
        });
    })
    .detach();
    Picture::Loading
}

/// The soft light a skin stands on, in its tier's colour. Made at once: a tile's is about a millisecond's work.
pub fn light(width: Pixels, height: Pixels, fill: [u8; 3], color: [u8; 3], stage: bool, window: &mut Window, cx: &mut App) -> Drawable {
    let key = Key::Light { width: device(width, window), height: device(height, window), fill, color, stage };
    let p = cx.global_mut::<Pictures>();
    if !p.entries.contains_key(&key) {
        let Key::Light { width, height, .. } = key else { unreachable!("made above") };
        let bitmap = sv_media::light(width, height, fill, color, if stage { Light::STAGE } else { Light::TILE });
        p.insert(key.clone(), Placed { bitmap, x: 0, y: 0 }, true);
    }
    let e = &p.entries[&key];
    e.drawn.store(p.clock.get(), Ordering::Relaxed);
    let Slot::Ready(r) = &e.slot else { unreachable!("lights are never loading") };
    Drawable(r.clone(), false)
}

impl Drawable {
    /// Without its colours.
    pub fn gray(self) -> Self {
        Self(self.0, true)
    }

    /// How visible it is: pictures that had to load fade in over 240 ms.
    pub fn opacity(&self, window: &Window, cx: &App) -> f32 {
        if self.0.instant { 1.0 } else { crate::motion::entered(self.0.since, 240, crate::motion::ease_out, window, cx) }
    }

    /// Fills the parent (the box it was asked for). `grow` scales it around the middle, `lift` moves it up.
    pub fn element(self, radius: Pixels, grow: f32, lift: f32) -> impl IntoElement {
        self.element_in(Corners::all(radius), grow, lift)
    }

    /// The same with corners of its own: a card cuts its content off straight, not along its round corners.
    pub fn element_in(self, corners: Corners<Pixels>, grow: f32, lift: f32) -> impl IntoElement {
        let Self(r, gray) = self;
        canvas(
            |_, _, _| {},
            move |b: Bounds<Pixels>, (), window, _| {
                let s = window.scale_factor();
                let at = |v: i32| px(v as f32 / s);
                let own = Bounds { origin: b.origin + point(at(r.x), at(r.y)), size: size(at(r.width as i32), at(r.height as i32)) };
                let c = b.center() - point(px(0.0), px(lift));
                let grown = Bounds { origin: point(c.x + (own.origin.x - b.center().x) * grow, c.y + (own.origin.y - b.center().y) * grow), size: size(own.size.width * grow, own.size.height * grow) };
                if let Err(e) = window.paint_image(grown, grown, corners, r.image, 0, gray) {
                    log::warn!("picture: {e}");
                }
            },
        )
        .absolute()
        .size_full()
    }
}
