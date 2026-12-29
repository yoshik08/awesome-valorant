//! Hover previews (`components/HoverPreview.tsx`, `lib/hoverControl.ts`): pointing at a skin plays its best level over the
//! artwork, muted and looping. One plays at a time. The card under the pointer is remembered, so a clip starts again by
//! itself once the page stops moving under it.

use crate::backend::AppModel;
use crate::motion::ease_out;
use crate::pictures::Frame;
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::*;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_core::clips::ClipSource;
use sv_media::{Player, PlayerOptions, VideoState};

/// Crossing a grid: the next card waits this long after the last one stopped. A card simply pointed at doesn't wait.
const SKIM: Duration = Duration::from_millis(60);
/// The page is still moving until it has been quiet this long.
const SETTLE: Duration = Duration::from_millis(110);
const FADE_IN: Duration = Duration::from_millis(180);
const FADE_OUT: Duration = Duration::from_millis(130);

/// A card that can preview: its clips best first, and the size of its picture in device pixels.
#[derive(Clone)]
pub struct Card {
    pub id: ElementId,
    pub clips: Vec<String>,
    pub size: (f32, f32),
    /// The screen that draws it.
    pub view: EntityId,
}

#[derive(Default)]
struct Previews {
    under: Option<Card>,
    playing: Option<(Card, Entity<Clip>)>,
    /// Fading back to the artwork.
    closing: Option<(Card, Entity<Clip>)>,
    stopped: Option<Instant>,
    scrolled: Option<Instant>,
    /// Scrolling put another card under the pointer: cards report themselves when next drawn.
    scan: bool,
    /// A skin is open on top.
    blocked: bool,
    /// The screen being scrolled.
    view: Option<EntityId>,
    timer: Option<Task<()>>,
    fade: Option<Task<()>>,
}

impl Global for Previews {}

fn get(cx: &mut App) -> &mut Previews {
    cx.default_global::<Previews>()
}

/// The pointer is on this card.
pub fn enter(card: Card, cx: &mut App) {
    let p = get(cx);
    if p.under.as_ref().is_none_or(|u| u.id != card.id) {
        p.timer = None;
        p.under = Some(card);
    }
    arm(cx);
}

pub fn leave(id: &ElementId, cx: &mut App) {
    let p = get(cx);
    if p.under.as_ref().is_some_and(|u| u.id == *id) {
        p.under = None;
        p.timer = None;
    }
    if p.playing.as_ref().is_some_and(|(c, _)| c.id == *id) {
        stop(cx);
    }
}

/// The page moved. Whatever is under the pointer once it rests plays then.
pub fn scrolled(view: EntityId, cx: &mut App) {
    stop(cx);
    let timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLE).await;
        cx.update(|cx| {
            let p = get(cx);
            p.scan = true;
            if let Some(v) = p.view {
                cx.notify(v);
            }
            // Only this one drawing looks for the pointer.
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                cx.update(|cx| get(cx).scan = false);
            })
            .detach();
        });
    });
    let p = get(cx);
    p.under = None;
    p.scrolled = Some(Instant::now());
    p.view = Some(view);
    p.timer = Some(timer);
}

/// A skin opened on top, or closed again.
pub fn block(on: bool, cx: &mut App) {
    stop(cx);
    let p = get(cx);
    p.blocked = on;
    p.under = None;
    p.timer = None;
    p.scan = false;
}

/// The window came to the front or went behind another.
pub fn window_active(active: bool, cx: &mut App) {
    if active { arm(cx) } else { stop(cx) }
}

fn arm(cx: &mut App) {
    let p = get(cx);
    let Some(card) = &p.under else { return };
    if p.timer.is_some() || p.playing.as_ref().is_some_and(|(c, _)| c.id == card.id) {
        return;
    }
    let left = |since: Option<Instant>, wait: Duration| since.map_or(Duration::ZERO, |t| wait.saturating_sub(t.elapsed()));
    let wait = left(p.stopped, SKIM).max(left(p.scrolled, SETTLE));
    if wait.is_zero() {
        return begin(cx);
    }
    let timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        cx.update(begin);
    });
    get(cx).timer = Some(timer);
}

fn begin(cx: &mut App) {
    let p = get(cx);
    p.timer = None;
    let Some(card) = p.under.clone().filter(|_| !p.blocked) else { return };
    let m = AppModel::global(cx).0.read(cx);
    let wanted = m.backend.settings.bool("hoverPreviews", true) && !m.backend.settings.bool("dataSaver", false) && m.backend.settings.text("perfMode").as_deref() != Some("always");
    // While Valorant runs, only in the window in use (the checks' off-screen one counts): with the game in front nothing is decoded here.
    let busy = m.session.as_ref().is_some_and(|s| s.valorant_running) && cx.active_window().is_none() && !crate::is_off_screen();
    if !wanted || busy || card.clips.is_empty() {
        return;
    }
    stop(cx);
    let clip = cx.new(|cx| Clip::new(card.clips.clone(), card.size, cx));
    let view = card.view;
    get(cx).playing = Some((card, clip));
    cx.notify(view);
}

fn stop(cx: &mut App) {
    let p = get(cx);
    let Some((card, clip)) = p.playing.take() else { return };
    p.stopped = Some(Instant::now());
    let view = card.view;
    clip.update(cx, |c, cx| {
        c.close();
        cx.notify();
    });
    let fade = cx.spawn(async move |cx| {
        cx.background_executor().timer(FADE_OUT).await;
        cx.update(|cx| {
            get(cx).closing = None;
            cx.notify(view);
        });
    });
    let p = get(cx);
    p.closing = Some((card, clip));
    p.fade = Some(fade);
}

/// What a card draws over its artwork.
pub fn layer(id: &ElementId, cx: &mut App) -> Option<Entity<Clip>> {
    let p = get(cx);
    [&p.playing, &p.closing].into_iter().flatten().find(|(c, _)| c.id == *id).map(|(_, clip)| clip.clone())
}

/// Laid over each card's picture: tells which one the pointer rests on after scrolling.
pub fn watcher(card: Card) -> impl IntoElement {
    canvas(
        move |b: Bounds<Pixels>, window, cx| {
            let at = window.mouse_position();
            if get(cx).scan && b.contains(&at) && window.content_mask().bounds.contains(&at) {
                get(cx).scan = false;
                cx.defer(move |cx| enter(card, cx));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// For the checks: whether a clip is on screen, and since when.
#[cfg(feature = "shots")]
pub fn state(cx: &mut App) -> String {
    match get(cx).playing.as_ref().map(|(c, clip)| (c.id.clone(), clip.clone())) {
        None => "nothing plays".into(),
        Some((id, clip)) => {
            let c = clip.read(cx);
            format!(
                "{id} plays {}, {}",
                c.clips.get(c.at).and_then(|u| u.rsplit('/').next()).unwrap_or("nothing"),
                c.first_frame.map_or("no frame yet".into(), |t| format!("first frame after {} ms", (t - c.opened).as_millis()))
            )
        }
    }
}

pub struct Clip {
    clips: Vec<String>,
    at: usize,
    room: (u32, u32),
    /// With what it plays from.
    player: Option<(Player, ClipSource)>,
    frame: Option<Arc<Frame>>,
    /// The frame before, kept until its successor is on screen (see `player.rs`).
    last: Option<Arc<Frame>>,
    #[cfg(feature = "shots")]
    opened: Instant,
    first_frame: Option<Instant>,
    closing: Option<Instant>,
    _wake: Task<()>,
}

impl Clip {
    fn new(clips: Vec<String>, (w, h): (f32, f32), cx: &mut Context<Self>) -> Self {
        cx.on_release(|c, cx| {
            for f in [c.frame.take(), c.last.take()].into_iter().flatten() {
                f.drop_from(cx);
            }
            crate::shell::video_closed(cx);
        })
        .detach();
        // Riot's clips are 16:9: the smallest such frame that covers the card.
        let r = (w / 16.0).max(h / 9.0);
        let mut c = Self {
            clips,
            at: 0,
            room: ((16.0 * r).ceil() as u32, (9.0 * r).ceil() as u32),
            player: None,
            frame: None,
            last: None,
            #[cfg(feature = "shots")]
            opened: Instant::now(),
            first_frame: None,
            closing: None,
            _wake: Task::ready(()),
        };
        c.open(cx);
        c
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        self.player = None;
        let store = AppModel::global(cx).0.read(cx).backend.clips.clone();
        // None of them plays: the artwork stays.
        let Some(source) = self.clips[self.at.min(self.clips.len())..].iter().find_map(|c| store.open(c, true, false)) else { return };
        let (tx, mut rx) = unbounded();
        let (width, height) = self.room;
        let player = Player::open(PlayerOptions { source: source.address.clone(), width, height, muted: true, looped: true, autoplay: true }, move || _ = tx.unbounded_send(()));
        self.player = Some((player, source));
        self._wake = cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                while rx.try_recv().is_ok() {}
                if this.update(cx, |c: &mut Self, cx| c.on_wake(cx)).is_err() {
                    return;
                }
            }
        });
    }

    fn on_wake(&mut self, cx: &mut Context<Self>) {
        let Some((p, _)) = &self.player else { return };
        if p.status().state == VideoState::Failed {
            self.at += 1;
            self.open(cx);
        } else if let Some(b) = p.take_frame() {
            self.first_frame.get_or_insert_with(Instant::now);
            let before = self.frame.replace(Arc::new(Frame::new(&b)));
            if let Some(old) = std::mem::replace(&mut self.last, before) {
                old.drop_from(cx);
            }
            cx.notify();
        }
    }

    /// The connection goes at once; the last frame fades.
    fn close(&mut self) {
        self.player = None;
        self.closing = Some(Instant::now());
    }
}

impl Render for Clip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let part = |t: Instant, d: Duration| (t.elapsed().as_secs_f32() / d.as_secs_f32()).min(1.0);
        let (come, gone) = (self.first_frame.map_or(0.0, |t| part(t, FADE_IN)), self.closing.map_or(0.0, |t| part(t, FADE_OUT)));
        if (come > 0.0 && come < 1.0) || (self.closing.is_some() && gone < 1.0) {
            window.request_animation_frame();
        }
        div()
            .absolute()
            .size_full()
            .opacity(ease_out(come) * (1.0 - gone))
            .children(self.frame.clone().map(|f| canvas(|_, _, _| {}, move |b: Bounds<Pixels>, (), window, _| f.cover(b, px(22.0), window)).size_full()))
    }
}
