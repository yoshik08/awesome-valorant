//! A skin's small picture that plays its clip while pointed at: archive rows, loadout tiles.

use crate::pictures::Look;
use crate::preview::{self, Card};
use crate::theme::white;
use crate::theme::*;
use crate::ui::art;
use gpui_kit::*;
use sv_shared::skin_art::catalog_skin_art;
use sv_shared::types::{Catalog, CatalogSkin};

/// A skin's picture on its tier's tint, playing its best clip while `id` is pointed at.
pub fn thumb(id: Option<&ElementId>, skin: Option<&CatalogSkin>, other: Option<&String>, tint: Rgba, (w, h): (f32, f32), radius: f32, window: &mut Window, cx: &mut App) -> Div {
    let sources = skin.map(catalog_skin_art).unwrap_or_else(|| other.cloned().into_iter().collect());
    let (aw, ah) = ((w * 0.85).floor(), (h * 0.84).floor());
    let picture = art(&sources, aw, ah, Look::Contain, 0.0, 1.0, 0.0, window, cx);
    let clip = id.and_then(|id| preview::layer(id, cx));
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .overflow_hidden()
        .rounded(px(radius))
        .bg(tint)
        .child(div().absolute().left(px(((w - aw) / 2.0).floor())).top(px(((h - ah) / 2.0).floor())).w(px(aw)).h(px(ah)).children(picture))
        .children(clip)
        .children(id.zip(skin).map(|(id, s)| preview::watcher(card(id, s, (w, h), window))))
}

pub fn card(id: &ElementId, skin: &CatalogSkin, (w, h): (f32, f32), window: &Window) -> Card {
    let scale = window.scale_factor();
    Card { id: id.clone(), clips: sv_shared::collection::level_videos(skin), size: (w * scale, h * scale), view: window.current_view() }
}

/// Pointing at it plays the clip in its picture, like a store tile.
pub fn previewed(d: Stateful<Div>, id: ElementId, skin: Option<&CatalogSkin>, size: (f32, f32), window: &Window) -> Stateful<Div> {
    let Some(card) = skin.map(|s| card(&id, s, size, window)) else { return d };
    d.on_hover(move |now, _, cx| if *now { preview::enter(card.clone(), cx) } else { preview::leave(&id, cx) })
}

pub fn tint_of(c: &Catalog, skin: Option<&CatalogSkin>, strength: f32) -> Rgba {
    let tier = skin.and_then(|s| s.tier_id.as_ref()).and_then(|t| c.tiers.iter().find(|x| x.id == *t));
    tier.map_or(white(0.03), |t| alpha(hex(t.color.as_deref()), strength))
}
