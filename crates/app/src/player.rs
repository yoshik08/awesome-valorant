//! The skin video player (`components/VideoPlayer.tsx`): the still render is always underneath and the clip fades in on
//! its first frame, so there is never an empty box.

use crate::backend::AppModel;
use crate::motion::{ease_out, entered};
use crate::pictures::Frame;
use crate::theme::white;
use crate::theme::*;
use crate::ui::{Click, Tone, btn, click, icon};
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_core::clips::ClipSource;
use sv_media::{Player, PlayerOptions, Status, VideoState};
use sv_shared::format::clock;

/// Controls go away this long after the pointer last moved.
const HIDE_AFTER: Duration = Duration::from_millis(2400);

pub enum PlayerEvent {
    Ended,
    Failed,
    Sound(bool),
}

pub struct VideoPlayer {
    source: String,
    /// With what it plays from: the saved file, or the address the clip arrives at. None yet with Data saver on.
    player: Option<(Player, ClipSource)>,
    status: Status,
    frame: Option<Arc<Frame>>,
    /// The frame before. It goes once its successor is on screen, so their shared texture is never empty and stays.
    last: Option<Arc<Frame>>,
    first_frame: Option<Instant>,
    sound: bool,
    moved: Instant,
    /// Where the scrubber is being dragged to.
    drag: Option<f32>,
    track: Rc<Cell<Bounds<Pixels>>>,
    room: (u32, u32),
    pub focus: FocusHandle,
    _wake: Task<()>,
    _hide: Task<()>,
}

impl EventEmitter<PlayerEvent> for VideoPlayer {}

impl VideoPlayer {
    pub fn new(source: String, sound: bool, room: (u32, u32), cx: &mut Context<Self>) -> Self {
        cx.on_release(|s, cx| {
            for f in [s.frame.take(), s.last.take()].into_iter().flatten() {
                f.drop_from(cx);
            }
            crate::shell::video_closed(cx);
        })
        .detach();
        // Data saver: a video starts only when you press play.
        let waits = AppModel::global(cx).0.read(cx).backend.settings.bool("dataSaver", false);
        let status = Status { state: if waits { VideoState::Paused } else { VideoState::Loading }, ..Status::default() };
        let mut s = Self {
            source,
            player: None,
            _wake: Task::ready(()),
            status,
            frame: None,
            last: None,
            first_frame: None,
            sound,
            moved: Instant::now(),
            drag: None,
            track: Rc::default(),
            room,
            focus: cx.focus_handle(),
            _hide: Task::ready(()),
        };
        if !waits {
            s.open(false, cx);
        }
        s
    }

    /// `fresh`: the saved copy is suspect, so the clip is downloaded again.
    fn open(&mut self, fresh: bool, cx: &mut Context<Self>) {
        self.player = None;
        let clips = AppModel::global(cx).0.read(cx).backend.clips.clone();
        let Some(source) = clips.open(&self.source, false, fresh) else {
            self.status.state = VideoState::Failed;
            return;
        };
        self.status = Status::default();
        let (tx, mut rx) = unbounded();
        // Checks and screenshots never make a sound.
        let muted = !self.sound || std::env::var_os("AV_MUTE").is_some();
        let player = Player::open(PlayerOptions { source: source.address.clone(), width: self.room.0, height: self.room.1, muted, looped: false, autoplay: true }, move || _ = tx.unbounded_send(()));
        self.player = Some((player, source));
        self._wake = cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                while rx.try_recv().is_ok() {}
                if this.update(cx, |s: &mut Self, cx| s.on_wake(cx)).is_err() {
                    return;
                }
            }
        });
    }

    fn on_wake(&mut self, cx: &mut Context<Self>) {
        let Some((player, _)) = &self.player else { return };
        let before = self.status.state;
        self.status = player.status();
        if let Some(b) = player.take_frame() {
            self.first_frame.get_or_insert_with(Instant::now);
            let before = self.frame.replace(Arc::new(Frame::new(&b)));
            if let Some(old) = std::mem::replace(&mut self.last, before) {
                old.drop_from(cx);
            }
        }
        if before != self.status.state {
            match self.status.state {
                VideoState::Ended => cx.emit(PlayerEvent::Ended),
                VideoState::Failed => cx.emit(PlayerEvent::Failed),
                VideoState::Playing => self.poke(cx),
                _ => {}
            }
        }
        cx.notify();
    }

    #[cfg(feature = "shots")]
    pub fn status(&self) -> Status {
        self.status
    }

    fn poke(&mut self, cx: &mut Context<Self>) {
        self.moved = Instant::now();
        self._hide = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_AFTER + Duration::from_millis(20)).await;
            _ = this.update(cx, |_, cx| cx.notify());
        });
        cx.notify();
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        match &self.player {
            Some((p, _)) if self.status.state == VideoState::Playing => p.pause(),
            Some((p, _)) => p.play(),
            None => self.open(false, cx),
        }
        self.poke(cx);
    }

    pub fn seek(&mut self, to: f64, cx: &mut Context<Self>) {
        let Some((p, _)) = &self.player else { return };
        p.seek(to.clamp(0.0, self.status.duration));
        self.status.time = to;
        self.poke(cx);
    }

    fn set_sound(&mut self, on: bool, cx: &mut Context<Self>) {
        self.sound = on;
        if let Some((p, _)) = &self.player {
            p.set_muted(!on || std::env::var_os("AV_MUTE").is_some());
        }
        cx.emit(PlayerEvent::Sound(on));
        self.poke(cx);
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.open(true, cx);
        cx.notify();
    }

    pub fn on_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "space" | "k" => self.toggle(cx),
            "right" => self.seek(self.status.time + 5.0, cx),
            "left" => self.seek(self.status.time - 5.0, cx),
            "m" => self.set_sound(!self.sound, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn at(&self, x: Pixels) -> f32 {
        let t = self.track.get();
        (f32::from(x - t.left()) / f32::from(t.size.width).max(1.0)).clamp(0.0, 1.0)
    }

    fn button(&self, id: &'static str, glyph: &'static str, on: Click) -> impl IntoElement {
        div().id(id).flex().size(px(32.0)).flex_none().items_center().justify_center().rounded_full().hover(|s| s.bg(white(0.15))).child(icon(glyph, 18.0, WHITE)).on_click(move |_, w, cx| on(w, cx))
    }

    fn controls(&self, cx: &mut Context<Self>) -> Div {
        let s = self.status;
        let me = cx.entity();
        let act = move |f: fn(&mut Self, &mut Context<Self>)| {
            let me = me.clone();
            click(move |_, cx| me.update(cx, f))
        };
        let part = self.drag.unwrap_or(if s.duration > 0.0 { (s.time / s.duration) as f32 } else { 0.0 }).clamp(0.0, 1.0);
        let shown = if self.drag.is_some() { f64::from(part) * s.duration } else { s.time };
        let track = self.track.clone();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(16.0))
            .pt(px(40.0))
            .pb(px(14.0))
            .bg(linear_gradient(0.0, linear_color_stop(alpha(BLACK, 0.75), 0.0), linear_color_stop(alpha(BLACK, 0.0), 1.0)))
            .child(self.button("play", if s.state == VideoState::Playing { "pause-fill" } else { "play-fill" }, act(Self::toggle)))
            .child(
                div()
                    .id("scrub")
                    .relative()
                    .flex()
                    .flex_1()
                    .h(px(20.0))
                    .items_center()
                    .child(canvas(move |b, _, _| track.set(b), |_, (), _, _| {}).absolute().size_full())
                    .child(div().relative().w_full().h(px(if self.drag.is_some() { 6.0 } else { 4.0 })).rounded_full().bg(white(0.28)).child(div().h_full().w(relative(part)).rounded_full().bg(WHITE)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, e: &MouseDownEvent, _, cx| {
                            let to = s.at(e.position.x);
                            s.drag = Some(to);
                            s.seek(f64::from(to) * s.status.duration, cx);
                        }),
                    ),
            )
            .child(div().w(px(78.0)).flex_none().text_right().t_xs().tabular().text_color(white(0.8)).child(format!("{} / {}", clock(shown), clock(s.duration))))
            .child(self.button("sound", if self.sound { "speaker-high-fill" } else { "speaker-slash-fill" }, act(|s, cx| s.set_sound(!s.sound, cx))))
    }
}

impl Render for VideoPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.status;
        let playing = s.state == VideoState::Playing;
        let ui = !playing || self.drag.is_some() || self.moved.elapsed() < HIDE_AFTER;
        let shown = self.first_frame.map_or(0.0, |t| entered(t, 420, ease_out, window, cx));
        let picture = self.frame.clone();
        let failed = s.state == VideoState::Failed;
        let waiting = !failed && (!s.started || s.buffering) && matches!(s.state, VideoState::Loading | VideoState::Playing);
        let me = cx.entity();
        div()
            .id("player")
            .track_focus(&self.focus)
            .absolute()
            .size_full()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.drag.is_some() {
                    if e.pressed_button == Some(MouseButton::Left) {
                        let to = s.at(e.position.x);
                        s.drag = Some(to);
                        s.seek(f64::from(to) * s.status.duration, cx);
                    } else {
                        s.drag = None;
                    }
                }
                s.poke(cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    if s.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(div().absolute().size_full().bg(STAGE).opacity(shown))
            .children(picture.map(|image| {
                div()
                    .id("picture")
                    .absolute()
                    .size_full()
                    .opacity(shown)
                    .on_click(cx.listener(|s, _, _, cx| s.toggle(cx)))
                    .child(canvas(|_, _, _| {}, move |b: Bounds<Pixels>, (), window, _| image.paint(b, window)).size_full())
            }))
            .when(waiting, |d| {
                d.child(
                    div().absolute().size_full().flex().items_center().justify_center().child(icon("circle-notch-bold", 32.0, white(0.8)).with_animation(
                        "wait",
                        Animation::new(Duration::from_millis(800)).repeat(),
                        |i, t| i.with_transformation(Transformation::rotate(radians(t * std::f32::consts::TAU))),
                    )),
                )
            })
            .when(failed, |d| {
                d.child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(12.0))
                        .bg(alpha(BLACK, 0.6))
                        .child(icon("warning-circle-fill", 26.0, WARN))
                        .child(div().max_w(px(260.0)).text_center().t_sm().text_color(alpha(INK, 0.9)).child("This video could not be loaded. Check your connection and try again."))
                        .child(btn("retry", "Retry").tone(Tone::Primary).icon("arrow-clockwise-bold", 15.0).on_click(move |_, cx| me.update(cx, |s, cx| s.retry(cx)))),
                )
            })
            .when(s.state == VideoState::Ended, |d| {
                d.child(
                    div().absolute().size_full().flex().items_center().justify_center().child(
                        div()
                            .id("replay")
                            .flex()
                            .size(px(56.0))
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(white(0.9))
                            .child(icon("arrow-clockwise-bold", 22.0, BLACK))
                            .on_click(cx.listener(|s, _, _, cx| s.toggle(cx))),
                    ),
                )
            })
            .when(ui && !failed, |d| d.child(self.controls(cx)))
    }
}
