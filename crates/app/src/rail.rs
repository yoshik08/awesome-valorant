//! The thin scroll bar of `styles.css`: it can be dragged, a click beside it turns a page, and it brightens under the
//! pointer.

use crate::theme::white;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;

/// How wide the strip is that takes the pointer; the bar itself is half of it.
const WIDTH: f32 = 12.0;
const SHORTEST: f32 = 24.0;

/// What the pointer does to one bar. Kept beside its scroll handle.
#[derive(Clone, Default)]
pub struct Pull {
    /// Where on the bar it was picked up.
    grab: Rc<Cell<Option<f32>>>,
    hot: Rc<Cell<bool>>,
    /// A click beside the bar: go here, for areas that glide.
    ask: Rc<Cell<Option<f32>>>,
}

impl Pull {
    pub fn is_held(&self) -> bool {
        self.grab.get().is_some()
    }
    pub fn asked(&self) -> Option<f32> {
        self.ask.take()
    }
}

/// Where the bar starts and how long it is, on a strip as long as what is seen.
fn place(seen: f32, limit: f32, at: f32) -> (f32, f32) {
    let long = (seen * seen / (seen + limit)).max(SHORTEST).min(seen);
    ((seen - long) * (at / limit).clamp(0.0, 1.0), long)
}

/// How far the area is scrolled when the bar starts at `start`.
fn scrolled_to(seen: f32, limit: f32, start: f32) -> f32 {
    let (_, long) = place(seen, limit, 0.0);
    (start / (seen - long).max(1.0)).clamp(0.0, 1.0) * limit
}

/// The bar at the right edge, or along the bottom with `across`. Sits in the same box as the area it scrolls.
pub fn rail(handle: &ScrollHandle, pull: &Pull, across: bool, glides: bool) -> impl IntoElement + use<> {
    let (handle, pull) = (handle.clone(), pull.clone());
    let along = move |p: Point<Pixels>| f32::from(if across { p.x } else { p.y });
    let strip = canvas(
        |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
        move |b, hitbox, window, _| {
            let (limit, at) = (along(handle.max_offset()).abs(), -along(handle.offset()));
            let seen = f32::from(if across { b.size.width } else { b.size.height });
            if limit <= 1.0 || seen <= 1.0 {
                pull.grab.set(None);
                return;
            }
            let (start, long) = place(seen, limit, at);
            let bar = if across {
                Bounds::new(b.origin + point(px(start + 2.0), px(3.0)), size(px(long - 4.0), px(6.0)))
            } else {
                Bounds::new(b.origin + point(px(3.0), px(start + 2.0)), size(px(6.0), px(long - 4.0)))
            };
            let color = if pull.is_held() || pull.hot.get() { 0.26 } else { 0.14 };
            window.paint_quad(fill(bar, white(color)).corner_radii(px(3.0)));

            let (view, from) = (window.current_view(), along(b.origin));
            let put = {
                let handle = handle.clone();
                move |to: f32, cx: &mut App| {
                    let to = px(-to);
                    handle.set_offset(if across { point(to, px(0.0)) } else { point(px(0.0), to) });
                    crate::preview::scrolled(view, cx);
                    cx.notify(view);
                }
            };
            let (p, turn, h) = (pull.clone(), put.clone(), hitbox.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || e.button != MouseButton::Left || !h.is_hovered(window) {
                    return;
                }
                cx.stop_propagation();
                let on = along(e.position) - from;
                if (start..=start + long).contains(&on) {
                    p.grab.set(Some(on - start));
                    p.ask.set(None);
                } else {
                    let to = (at + if on < start { -0.875 } else { 0.875 } * seen).clamp(0.0, limit);
                    if glides { p.ask.set(Some(to)) } else { turn(to, cx) }
                }
                cx.notify(view);
            });
            let p = pull.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                if let Some(grab) = p.grab.get() {
                    if e.dragging() {
                        cx.stop_propagation();
                        return put(scrolled_to(seen, limit, along(e.position) - from - grab), cx);
                    }
                    p.grab.set(None);
                    cx.notify(view);
                }
                let hot = hitbox.is_hovered(window) && bar.dilate(px(3.0)).contains(&e.position);
                if p.hot.replace(hot) != hot {
                    cx.notify(view);
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && pull.grab.take().is_some() {
                    cx.notify(view);
                }
            });
        },
    )
    .absolute();
    if across { strip.bottom_0().left_0().w_full().h(px(WIDTH)) } else { strip.top_0().right_0().h_full().w(px(WIDTH)) }
}

/// An area that scrolls by itself, with its bar: lists in menus, sheets, a row of pictures.
#[derive(IntoElement)]
pub struct Rolling {
    id: ElementId,
    across: bool,
    max_height: Option<Pixels>,
    /// Its place, when somebody else keeps it.
    kept: Option<(ScrollHandle, Pull)>,
    body: AnyElement,
}

pub fn rolling(id: impl Into<ElementId>, body: impl IntoElement) -> Rolling {
    Rolling { id: id.into(), across: false, max_height: None, kept: None, body: body.into_any_element() }
}

impl Rolling {
    pub fn max_height(self, h: Pixels) -> Self {
        Self { max_height: Some(h), ..self }
    }
    pub fn kept(self, by: (ScrollHandle, Pull)) -> Self {
        Self { kept: Some(by), ..self }
    }
    /// Sideways. The wheel stays with the page, as in a browser; Shift and the wheel move it.
    pub fn across(self) -> Self {
        Self { across: true, ..self }
    }
}

impl RenderOnce for Rolling {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let own = window.use_keyed_state((self.id.clone(), "rail"), cx, |_, _| (ScrollHandle::new(), Pull::default())).read(cx).clone();
        let (handle, pull) = self.kept.unwrap_or(own);
        let (to, across) = (handle.clone(), self.across);
        let area = div().id(self.id).track_scroll(&handle).on_key_up(move |e, window, _| {
            let Some(b) = crate::ui::reveal(e) else { return };
            let (view, mut at) = (to.bounds(), to.offset());
            if across {
                at.x -= px(crate::motion::shift((b.left().into(), b.right().into()), (view.left().into(), view.right().into())));
                at.x = at.x.clamp(-to.max_offset().x, px(0.0));
            } else {
                at.y -= px(crate::motion::shift((b.top().into(), b.bottom().into()), (view.top().into(), view.bottom().into())));
                at.y = at.y.clamp(-to.max_offset().y, px(0.0));
            }
            to.set_offset(at);
            window.refresh();
        });
        let area = if self.across {
            // Only a body that may not shrink is measured wider than its box.
            area.flex().w_full().overflow_x_scroll().restrict_scroll_to_axis().child(div().flex_none().child(self.body))
        } else {
            let area = area.child(self.body);
            match self.max_height {
                Some(h) => area.max_h(h).overflow_y_scroll(),
                None => area.size_full().overflow_y_scroll(),
            }
        };
        let around = div().relative().child(area).child(rail(&handle, &pull, self.across, false));
        if self.max_height.is_none() && !self.across { around.size_full() } else { around.w_full() }
    }
}

#[cfg(test)]
mod tests {
    use super::{SHORTEST, place, scrolled_to};

    #[test]
    fn the_bar_goes_from_end_to_end_and_back_to_the_same_place() {
        assert_eq!(place(500.0, 500.0, 0.0), (0.0, 250.0));
        assert_eq!(place(500.0, 500.0, 500.0), (250.0, 250.0));
        // A very long list keeps a bar one can catch.
        assert_eq!(place(500.0, 100_000.0, 0.0).1, SHORTEST);
        for at in [0.0, 120.0, 499.0] {
            assert!((scrolled_to(500.0, 500.0, place(500.0, 500.0, at).0) - at).abs() < 0.01);
        }
        assert_eq!((scrolled_to(500.0, 500.0, -40.0), scrolled_to(500.0, 500.0, 900.0)), (0.0, 500.0));
    }
}
