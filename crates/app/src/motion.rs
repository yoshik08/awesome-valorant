//! The app's one easing curve, and the two things built on it: values that glide to a new target, and scrolling that
//! follows the wheel smoothly (GPUI jumps a line at a time).

use gpui_kit::{App, Bounds, Context, ElementId, Pixels, Point, Render, ScrollDelta, ScrollEvent, ScrollHandle, Window, point, px};
use std::time::{Duration, Instant};

/// `cubic-bezier(0.23, 1, 0.32, 1)`: quick to answer, long to settle.
pub fn ease_out(t: f32) -> f32 {
    bezier(t, 0.23, 1.0, 0.32, 1.0)
}
/// GSAP's `power2.out`: a flash that lingers.
pub fn fade_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
/// `cubic-bezier(0.32, 0.72, 0, 1)`: sheets.
pub fn ease_drawer(t: f32) -> f32 {
    bezier(t, 0.32, 0.72, 0.0, 1.0)
}

fn bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if t <= 0.0 || t >= 1.0 {
        return t.clamp(0.0, 1.0);
    }
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..14 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    at(y1, y2, lo)
}

struct Glide<const N: usize> {
    from: [f32; N],
    to: [f32; N],
    start: Option<Instant>,
}

impl<const N: usize> Glide<N> {
    fn now(&self, ms: u64) -> ([f32; N], bool) {
        let Some(start) = self.start else { return (self.to, false) };
        let t = start.elapsed().as_secs_f32() * 1000.0 / ms as f32;
        if t >= 1.0 {
            return (self.to, false);
        }
        let e = ease_out(t);
        (std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * e), true)
    }
}

/// Where a value that moves to `target` over `ms` is right now. The first target is taken at once; a new one starts from
/// wherever the value is. Keeps frames coming only while something moves.
pub fn glide<const N: usize>(id: impl Into<ElementId>, target: [f32; N], ms: u64, window: &mut Window, cx: &mut App) -> [f32; N] {
    let state = window.use_keyed_state(id, cx, |_, _| Glide { from: target, to: target, start: None });
    let still = cx.reduce_motion();
    let (value, moving) = state.update(cx, |g, _| {
        if g.to != target {
            g.from = g.now(ms).0;
            g.to = target;
            g.start = (!still).then(Instant::now);
        }
        let (v, moving) = g.now(ms);
        if !moving {
            g.start = None;
        }
        (v, moving)
    });
    if moving {
        window.request_animation_frame();
    }
    value
}

/// How far an entrance that began at `start` has come.
pub fn entered(start: Instant, ms: u64, ease: fn(f32) -> f32, window: &Window, cx: &App) -> f32 {
    let t = start.elapsed().as_secs_f32() * 1000.0 / ms as f32;
    if t >= 1.0 || cx.reduce_motion() {
        return 1.0;
    }
    window.request_animation_frame();
    ease(t)
}

/// A wheel notch moves this many pixels, like Chromium at Windows' default of three lines.
const NOTCH: f32 = 100.0;
const LINES_PER_NOTCH: f32 = 3.0;
/// Time constant of the approach: about 95 % there after 150 ms.
const FOLLOW: f32 = 0.05;

/// One scrolling area. The wheel moves a target; the page follows it.
#[derive(Default)]
pub struct Scroller {
    pub handle: ScrollHandle,
    target: Option<f32>,
    last: Option<Instant>,
    /// Back to here as soon as the page is that long again, or never after a moment.
    want: Option<(f32, Instant)>,
    pull: crate::rail::Pull,
}

impl Scroller {
    pub fn top(&self) -> f32 {
        -f32::from(self.handle.offset().y)
    }
    pub fn limit(&self) -> f32 {
        f32::from(self.handle.max_offset().y).abs()
    }
    pub fn view(&self) -> Bounds<Pixels> {
        self.handle.bounds()
    }
    /// Its scroll bar, when there is something to scroll.
    pub fn bar(&self) -> Option<impl gpui_kit::IntoElement + use<>> {
        (self.limit() > 1.0).then(|| crate::rail::rail(&self.handle, &self.pull, false, true))
    }
    /// Back to where a page was: its rows may take a moment to arrive.
    pub fn restore(&mut self, top: f32) {
        self.want = (top > 0.0).then(|| (top, Instant::now() + Duration::from_millis(1500)));
    }
    pub fn jump(&mut self, top: f32) {
        self.target = None;
        self.want = None;
        self.handle.set_offset(point(px(0.0), px(-top)));
    }
    /// True when the wheel did something here.
    pub fn wheel(&mut self, e: &ScrollEvent) -> bool {
        self.want = None;
        let limit = self.limit();
        match e.delta {
            // A touchpad is already smooth.
            ScrollDelta::Pixels(d) => {
                let to = (self.top() - f32::from(d.y)).clamp(0.0, limit);
                self.jump(to);
            }
            ScrollDelta::Lines(Point { y, .. }) => {
                let from = self.target.unwrap_or(self.top());
                self.target = Some((from - y / LINES_PER_NOTCH * NOTCH).clamp(0.0, limit));
            }
        }
        limit > 0.0
    }
    /// Tab went to a control in here: true when it has to come into sight first.
    pub fn reveal(&mut self, e: &gpui_kit::KeyUpEvent) -> bool {
        let Some(b) = crate::ui::reveal(e) else { return false };
        let view = self.view();
        let by = shift((b.top().into(), b.bottom().into()), (view.top().into(), view.bottom().into()));
        self.want = None;
        self.target = (by != 0.0).then(|| (self.top() + by).clamp(0.0, self.limit()));
        by != 0.0
    }
    /// Moves one frame closer to the target. Call from `render`.
    pub fn follow<V: Render>(&mut self, window: &Window, cx: &mut Context<V>) {
        if let Some((top, until)) = self.want {
            if top <= self.limit() + 1.0 || Instant::now() > until {
                self.jump(top.min(self.limit()));
            } else {
                window.request_animation_frame();
            }
        }
        if self.pull.is_held() {
            (self.target, self.last) = (None, None);
        }
        if let Some(to) = self.pull.asked() {
            (self.target, self.last) = (Some(to), None);
        }
        let Some(target) = self.target else { return };
        let now = Instant::now();
        let dt = self.last.replace(now).map_or(Duration::from_millis(8), |l| now - l).min(Duration::from_millis(50));
        let gap = target - self.top();
        if gap.abs() < 0.5 || cx.reduce_motion() {
            self.jump(target);
            self.last = None;
            return;
        }
        crate::preview::scrolled(cx.entity_id(), cx);
        let next = self.top() + gap * (1.0 - (-dt.as_secs_f32() / FOLLOW).exp());
        self.handle.set_offset(point(px(0.0), px(-next)));
        window.request_animation_frame();
    }
}

/// How far to scroll until all of `it` is in `view`, with a little air. What is higher than the view shows its top.
pub fn shift(it: (f32, f32), view: (f32, f32)) -> f32 {
    const AIR: f32 = 24.0;
    let (over, under) = (it.0 - AIR - view.0, it.1 + AIR - view.1);
    if over < 0.0 || it.1 - it.0 + 2.0 * AIR > view.1 - view.0 { over } else { under.max(0.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_tab_reaches_comes_into_sight() {
        let view = (100.0, 500.0);
        assert_eq!(shift((200.0, 240.0), view), 0.0);
        assert_eq!(shift((490.0, 530.0), view), 54.0);
        assert_eq!(shift((60.0, 100.0), view), -64.0);
        assert_eq!(shift((300.0, 900.0), view), 176.0);
    }

    #[test]
    fn curves_start_and_end_where_they_should() {
        for f in [ease_out, ease_drawer, fade_out] {
            assert_eq!((f(0.0), f(1.0)), (0.0, 1.0));
            assert!(f(0.3) > 0.3 && f(0.3) < f(0.6));
        }
    }
}
