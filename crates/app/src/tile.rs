//! A skin as a product shot (`components/SkinTile.tsx`): the render floats on a soft light in its tier's colour, name and
//! price underneath.

use crate::motion::glide;
use crate::pictures::Look;
use crate::preview::{self, Card};
use crate::theme::white;
use crate::theme::*;
use crate::ui::{Click, Press, art, glow, icon, owned_mark};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

#[derive(IntoElement)]
pub struct Tile {
    pub id: ElementId,
    pub width: f32,
    pub height: f32,
    pub name: SharedString,
    pub sub: SharedString,
    pub art: Vec<String>,
    pub color: Rgba,
    pub owned: bool,
    pub watched: bool,
    pub discount: Option<i64>,
    pub price: AnyElement,
    /// Clips to play while the pointer is on it, best first.
    pub clips: Vec<String>,
    pub on_open: Option<Click>,
}

const CAPTION: f32 = 50.0;

impl RenderOnce for Tile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = window.use_keyed_state((self.id.clone(), "hover"), cx, |_, _| false);
        let on = *hovered.read(cx);
        let [t] = glide((self.id.clone(), "lift"), [f32::from(u8::from(on))], 420, window, cx);
        // Too narrow for name and price side by side: the price goes under the name.
        let stacked = self.width < 270.0;
        let caption = if stacked { CAPTION + 20.0 } else { CAPTION };
        let (w, h) = (self.width.floor(), (self.height - caption).floor());
        let (aw, ah) = ((w * 0.86).floor(), (h * 0.7).floor());
        let scale = window.scale_factor();
        let card = Card { id: self.id.clone(), clips: self.clips, size: (w * scale, h * scale), view: window.current_view() };
        let clip = preview::layer(&self.id, cx);
        let (pointed, id) = (card.clone(), self.id.clone());
        let picture = art(&self.art, aw, ah, Look::Render, 0.0, 1.0 + 0.045 * t, 4.0 * t, window, cx);
        let light = glow(w, h, SURFACE, self.color, false, 22.0, window, cx);
        let words = div().min_w_0().flex_1().child(div().truncate().t_base().semibold().text_color(INK).child(self.name)).child(div().mt(px(1.0)).truncate().t_xs().text_color(MUTED).child(self.sub));
        let id2 = self.id.clone();
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .w(px(self.width))
            .h(px(self.height))
            .on_hover(move |now, _, cx| {
                hovered.update(cx, |h, cx| {
                    *h = *now;
                    cx.notify();
                });
                if *now { preview::enter(pointed.clone(), cx) } else { preview::leave(&id, cx) }
            })
            .child(
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .flex_none()
                    .overflow_hidden()
                    .child(light)
                    .child(div().absolute().left(px((w * 0.07).floor())).top(px((h * 0.1).floor())).w(px(aw)).h(px(ah)).children(picture))
                    .children(clip)
                    .child(preview::watcher(card))
                    .child(div().absolute().size_full().rounded(px(22.0)).border_1().border_color(white(0.06 + 0.1 * t)))
                    .child(
                        div()
                            .absolute()
                            .left(px(12.0))
                            .top(px(12.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .children(self.discount.map(|d| div().rounded_full().bg(WHITE).px(px(8.0)).py(px(2.0)).t_xs().font_weight(FontWeight::BOLD).text_color(BLACK).child(format!("-{d}%"))))
                            .when(self.watched, |d| {
                                d.child(div().flex().size(px(24.0)).items_center().justify_center().rounded_full().bg(alpha(BLACK, 0.5)).child(icon("bell-ringing-fill", 13.0, WARN)))
                            }),
                    )
                    .when(self.owned, |d| d.child(owned_mark(20.0).absolute().right(px(12.0)).top(px(12.0)))),
            )
            .child(
                div()
                    .flex()
                    .when(stacked, |d| d.flex_col())
                    .gap(px(if stacked { 2.0 } else { 12.0 }))
                    .items_start()
                    .justify_between()
                    .px(px(6.0))
                    .pt(px(12.0))
                    .child(words)
                    .child(div().flex_none().pt(px(1.0)).child(self.price)),
            )
            .when_some(self.on_open, |d, f| d.press_card(id2, (22.0, 7.0), window, cx, move |_, w, cx| f(w, cx)))
    }
}
