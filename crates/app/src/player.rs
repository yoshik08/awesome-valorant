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

/// The player that covers the whole display, if one does. The shell draws it over everything.
#[derive(Default)]
struct Screen(Option<Full>);
impl Global for Screen {}

struct Full {
    player: WeakEntity<VideoPlayer>,
    window: AnyWindowHandle,
    /// The player's own focus, and where the keys went before.
    own: FocusHandle,
    back: Option<FocusHandle>,
}

pub fn full(cx: &App) -> Option<Entity<VideoPlayer>> {
    cx.try_global::<Screen>()?.0.as_ref()?.player.upgrade()
}

fn is_full(id: EntityId, cx: &App) -> bool {
    cx.try_global::<Screen>().and_then(|s| s.0.as_ref()).is_some_and(|f| f.player.entity_id() == id)
}

/// Gives the window back as it was. Later, because the caller may be drawing it or letting the player go.
pub fn leave_full(cx: &mut App) {
    let Some(f) = cx.default_global::<Screen>().0.take() else { return };
    cx.defer(move |cx| {
        let alive = f.player.upgrade();
        _ = f.window.update(cx, |_, window, cx| {
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            }
            // Closing what the player was in has already put the focus where it belongs.
            if let Some(back) = f.back.filter(|_| f.own.is_focused(window)) {
                window.focus(&back, cx);
            }
            window.refresh();
        });
        if let Some(p) = alive {
            p.update(cx, |_, cx| cx.notify());
        }
    });
}

/// The clip changes under a full screen: `new` covers the display in `old`'s place, with no way out in between.
pub fn hand_over(old: &Entity<VideoPlayer>, new: &Entity<VideoPlayer>, window: &mut Window, cx: &mut App) {
    if !is_full(old.entity_id(), cx) {
        return;
    }
    let own = new.read(cx).focus.clone();
    let Some(f) = cx.default_global::<Screen>().0.as_mut() else { return };
    let held = std::mem::replace(&mut f.own, own.clone()).is_focused(window);
    f.player = new.downgrade();
    if held {
        window.focus(&own, cx);
    }
}

#[derive(Debug, PartialEq)]
enum Key {
    Toggle,
    Forward,
    Back,
    Sound,
    Full,
    Leave,
}

/// Esc is the player's own only while it is full: otherwise it closes what the player is in.
fn key(name: &str, full: bool) -> Option<Key> {
    Some(match name {
        "space" | "k" => Key::Toggle,
        "right" => Key::Forward,
        "left" => Key::Back,
        "m" => Key::Sound,
        "f" => Key::Full,
        "escape" if full => Key::Leave,
        _ => return None,
    })
}

pub struct VideoPlayer {
    source: String,
    /// With what it plays from: the saved file, or the address the clip arrives at. None yet with Data saver on.
    player: Option<(Player, Option<ClipSource>)>,
    /// `source` is a file on this PC, one of your own clips.
    is_file: bool,
    /// Your kills in it, in seconds.
    marks: Vec<f64>,
    /// How round the upper corners are: those of the dialog it fills the top of.
    corner: f32,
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
        Self::make(source, false, Vec::new(), sound, room, cx)
    }

    /// One of your own clips, with its kills marked.
    pub fn of_file(file: String, marks: Vec<f64>, sound: bool, room: (u32, u32), corner: f32, cx: &mut Context<Self>) -> Self {
        Self { corner, ..Self::make(file, true, marks, sound, room, cx) }
    }

    fn make(source: String, is_file: bool, marks: Vec<f64>, sound: bool, room: (u32, u32), cx: &mut Context<Self>) -> Self {
        let id = cx.entity_id();
        cx.on_release(move |s, cx| {
            if is_full(id, cx) {
                leave_full(cx);
            }
            for f in [s.frame.take(), s.last.take()].into_iter().flatten() {
                f.drop_from(cx);
            }
            crate::shell::video_closed(cx);
            crate::pictures::settled(cx);
        })
        .detach();
        // Data saver: a video starts only when you press play.
        let waits = !is_file && AppModel::global(cx).0.read(cx).backend.settings.bool("dataSaver", false);
        let status = Status { state: if waits { VideoState::Paused } else { VideoState::Loading }, ..Status::default() };
        let mut s = Self {
            source,
            is_file,
            marks,
            corner: 0.0,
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
        crate::pictures::make_room(cx);
        let source = if self.is_file {
            None
        } else {
            let clips = AppModel::global(cx).0.read(cx).backend.clips.clone();
            let Some(source) = clips.open(&self.source, false, fresh) else {
                self.status.state = VideoState::Failed;
                return;
            };
            Some(source)
        };
        let address = source.as_ref().map_or_else(|| self.source.clone(), |s| s.address.clone());
        self.status = Status::default();
        let (tx, mut rx) = unbounded();
        // Checks and screenshots never make a sound.
        let muted = !self.sound || std::env::var_os("AV_MUTE").is_some();
        let player = Player::open(PlayerOptions { source: address, width: self.room.0, height: self.room.1, muted, looped: false, autoplay: true }, move || _ = tx.unbounded_send(()));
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
        let to = to.clamp(0.0, self.status.duration);
        p.seek(to);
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

    /// Closes the file: it is about to get another name, or to go.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.player = None;
        self.status.state = VideoState::Paused;
        cx.notify();
    }

    pub fn change_file(&mut self, file: String, marks: Vec<f64>, cx: &mut Context<Self>) {
        (self.source, self.marks) = (file, marks);
        self.open(false, cx);
        cx.notify();
    }

    /// Stands still at this place.
    pub fn look_at(&mut self, to: f64, cx: &mut Context<Self>) {
        if let Some((p, _)) = &self.player {
            p.pause();
        }
        self.seek(to, cx);
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.open(true, cx);
        cx.notify();
    }

    pub fn toggle_full(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if is_full(cx.entity_id(), cx) {
            return leave_full(cx);
        }
        let full = Full { player: cx.weak_entity(), window: window.window_handle(), own: self.focus.clone(), back: window.focused(cx) };
        cx.set_global(Screen(Some(full)));
        window.focus(&self.focus, cx);
        // A check's window would jump from off-screen onto the real display.
        if !window.is_fullscreen() && !crate::is_off_screen() {
            window.toggle_fullscreen();
        }
        self.poke(cx);
    }

    pub fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(k) = key(&e.keystroke.key, is_full(cx.entity_id(), cx)) else { return };
        match k {
            Key::Toggle => self.toggle(cx),
            Key::Forward => self.seek(self.status.time + 5.0, cx),
            Key::Back => self.seek(self.status.time - 5.0, cx),
            Key::Sound => self.set_sound(!self.sound, cx),
            Key::Full => self.toggle_full(window, cx),
            Key::Leave => leave_full(cx),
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
        // Each kill, so the eye finds it.
        let long = s.duration.max(0.1);
        let marks = self
            .marks
            .iter()
            .filter(|m| s.duration > 0.0 && **m <= long)
            .map(|m| div().absolute().top(px(6.0)).left(relative((m / long) as f32)).ml(px(-4.0)).size(px(8.0)).rounded_full().bg(LOSS).border_1().border_color(alpha(BLACK, 0.6)));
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
                    .children(marks)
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
            .child({
                let me = cx.entity();
                let glyph = if is_full(cx.entity_id(), cx) { "arrows-in-bold" } else { "arrows-out-bold" };
                self.button("full", glyph, click(move |window, cx| me.update(cx, |s, cx| s.toggle_full(window, cx))))
            })
    }
}

impl Render for VideoPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // While full the shell draws it, and its old place waits empty.
        if is_full(cx.entity_id(), cx) { div().into_any_element() } else { self.draw(window, cx).into_any_element() }
    }
}

impl VideoPlayer {
    pub fn draw(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = self.status;
        let playing = s.state == VideoState::Playing;
        let ui = !playing || self.drag.is_some() || self.moved.elapsed() < HIDE_AFTER;
        let shown = self.first_frame.map_or(0.0, |t| entered(t, 420, ease_out, window, cx));
        let picture = self.frame.clone();
        let failed = s.state == VideoState::Failed;
        let waiting = !failed && (!s.started || s.buffering) && matches!(s.state, VideoState::Loading | VideoState::Playing);
        let me = cx.entity();
        let corner = px(if is_full(cx.entity_id(), cx) { 0.0 } else { self.corner });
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
            .child(div().absolute().size_full().rounded_t(corner).bg(STAGE).opacity(shown))
            .children(picture.map(|image| {
                div()
                    .id("picture")
                    .absolute()
                    .size_full()
                    .opacity(shown)
                    .on_click(cx.listener(|s, _, _, cx| s.toggle(cx)))
                    .child(canvas(|_, _, _| {}, move |b: Bounds<Pixels>, (), window, _| image.paint(b, corner, window)).size_full())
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
                        .rounded_t(corner)
                        .bg(alpha(BLACK, 0.6))
                        .child(icon("warning-circle-fill", 26.0, WARN))
                        .child(div().max_w(px(260.0)).text_center().t_sm().text_color(alpha(INK, 0.9)).child(if self.is_file {
                            "This clip can’t be played. Its file may have been moved or deleted."
                        } else {
                            "This video could not be loaded. Check your connection and try again."
                        }))
                        .child(btn("retry", "Retry").tone(Tone::Primary).icon("arrow-clockwise-bold", 15.0).on_click(move |_, cx| me.update(cx, |s, cx| s.retry(cx)))),
                )
            })
            // Data saver: nothing is fetched until this or the small one is pressed.
            .when(self.player.is_none() && s.state == VideoState::Paused, |d| {
                d.child(
                    div().absolute().size_full().flex().items_center().justify_center().child(
                        div()
                            .id("play-video")
                            .flex()
                            .size(px(56.0))
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(white(0.9))
                            .child(icon("play-fill", 22.0, BLACK))
                            .on_click(cx.listener(|s, _, _, cx| s.toggle(cx))),
                    ),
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

#[cfg(test)]
mod tests {
    use super::{Key, key};

    #[test]
    fn escape_is_the_players_only_while_it_is_full() {
        assert_eq!(key("escape", true), Some(Key::Leave));
        assert_eq!(key("escape", false), None);
        assert_eq!((key("f", false), key("f", true)), (Some(Key::Full), Some(Key::Full)));
        assert_eq!(key("q", true), None);
    }
}
