//! The skin sheet (`components/SkinDetail.tsx`): the skin on its stage, its price, levels, variants and clips.

use crate::backend::Model;
use crate::motion::{Scroller, ease_drawer, ease_out, entered};
use crate::pictures::Look;
use crate::player::{PlayerEvent, VideoPlayer};
use crate::shell::{OpenSkin, Shell};
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::base::FocusTrapElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::collections::HashSet;
use std::time::Instant;
use sv_shared::collection::{best_level, chroma_owned, is_skin_owned, level_owned, lower_level};
use sv_shared::format::fmt_num;
use sv_shared::pricing::{ApproxBasis, PriceQuote, PriceSource};
use sv_shared::skin_art::catalog_skin_art;
use sv_shared::types::{CatalogChroma, CatalogLevel, CatalogSkin};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selected {
    Level(usize),
    Variant(usize),
}

pub struct Sheet {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    open: OpenSkin,
    selected: Selected,
    pub player: Option<Entity<VideoPlayer>>,
    /// Clips that wouldn't play. Until a level is chosen by hand, the next best one takes over.
    failed: HashSet<String>,
    chosen: bool,
    sequence: bool,
    since: Instant,
    scroll: Scroller,
    pub focus: FocusHandle,
    /// How often the captured stores had it.
    seen: Option<sv_shared::archive::Sighting>,
    _subs: Vec<Subscription>,
}

fn level_label(l: &CatalogLevel, i: usize) -> String {
    if i == 0 {
        return "Base".into();
    }
    // "SoundEffects" -> "Sound Effects"
    let raw = l.item.clone().unwrap_or_else(|| format!("Level {}", i + 1));
    let mut out = String::new();
    let mut lower = false;
    for c in raw.chars() {
        if lower && c.is_ascii_uppercase() {
            out.push(' ');
        }
        lower = c.is_ascii_lowercase();
        out.push(c);
    }
    out
}

/// "Elderflame Judge Level 4 (Variant 1 Red)" -> "Red".
fn variant_label(c: &CatalogChroma, skin: &str, i: usize) -> String {
    if let Some((inside, _)) = c.name.split_once('(').and_then(|(_, r)| r.split_once(')')) {
        let short = inside.strip_prefix("Variant").map_or(inside, |r| r.trim_start().trim_start_matches(|c: char| c.is_ascii_digit())).trim();
        return if short.is_empty() { inside.into() } else { short.into() };
    }
    match c.name.replace(skin, "").trim() {
        _ if i == 0 => "Default".into(),
        "" => format!("Variant {i}"),
        rest => rest.into(),
    }
}

/// The day a price list was made: "5 Nov 2026".
fn day(date: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let p: Vec<u32> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    match p[..] {
        [y, m @ 1..=12, d] => format!("{d} {} {y}", MONTHS[m as usize - 1]),
        _ => date.into(),
    }
}

fn caption(q: Option<&PriceQuote>, tier: &str, listed: &str) -> String {
    match q {
        None => String::new(),
        Some(PriceQuote::Reward { .. }) => "This one is earned, not bought.".into(),
        Some(PriceQuote::Exact { source: PriceSource::Offers, .. }) => "Price from the store offers list.".into(),
        Some(PriceQuote::Exact { source: PriceSource::List, .. }) => format!("From the Valorant wiki price list ({}). Your store’s price replaces it when the skin shows up there.", day(listed)),
        Some(PriceQuote::Exact { .. }) => "Price as shown in your store.".into(),
        Some(PriceQuote::Approx { basis: ApproxBasis::Collection, .. }) => {
            "Approximate: newer than the price list, so this is what the rest of its collection costs. The real price replaces it when the skin appears in your store.".into()
        }
        Some(PriceQuote::Approx { .. }) => format!("Approximate: newer than the price list, so this is the usual {tier} price. The real price replaces it when the skin appears in your store."),
        Some(PriceQuote::NotSold) => "Not in the store offers list: it comes in a bundle or is not sold on its own.".into(),
        Some(PriceQuote::Unavailable) => "No exact price yet. Once this skin appears in your store, its price is saved here.".into(),
    }
}

impl Sheet {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, open: OpenSkin, seen: Option<sv_shared::archive::Sighting>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let start = model.read(cx).skin_at.get(&open.skin).map_or(0, |i| best_level(&model.read(cx).catalog.skins[*i]));
        let first = open.ctx.start.as_ref().and_then(|(level, chroma)| {
            let m = model.read(cx);
            let variant = m.catalog.skins[*m.skin_at.get(&open.skin)?].chromas.iter().position(|c| c.id == *chroma).filter(|i| *i > 0);
            Some(variant.map_or(Selected::Level(*level), Selected::Variant))
        });
        let subs = vec![cx.observe(&model, |_, _, cx| cx.notify())];
        let mut s = Self {
            model,
            shell,
            open,
            selected: first.unwrap_or(Selected::Level(start)),
            player: None,
            failed: HashSet::new(),
            chosen: first.is_some(),
            sequence: false,
            since: Instant::now(),
            scroll: Scroller::default(),
            focus,
            seen,
            _subs: subs,
        };
        s.play(window, cx);
        s
    }

    fn skin(&self, cx: &App) -> Option<CatalogSkin> {
        let m = self.model.read(cx);
        m.skin_at.get(&self.open.skin).map(|i| m.catalog.skins[*i].clone())
    }

    /// The sheet's own size, and the stage's inside it.
    fn measure(window: &Window) -> (f32, f32, f32) {
        let v = window.viewport_size();
        let (vw, vh) = (f32::from(v.width), f32::from(v.height));
        let (w, h) = ((vw - 48.0).min(1240.0), (vh * 0.88).min(800.0));
        (w, h, w - (vw * 0.32).clamp(340.0, 400.0))
    }

    fn clip(&self, skin: &CatalogSkin) -> Option<String> {
        match self.selected {
            Selected::Level(i) => skin.levels.get(i)?.video.clone(),
            Selected::Variant(i) => skin.chromas.get(i)?.video.clone(),
        }
    }

    /// Opens the clip of what is selected. The one before it is closed first: one plays at a time.
    fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.player.take();
        let Some(clip) = self.skin(cx).and_then(|s| self.clip(&s)) else {
            crate::player::leave_full(cx);
            return cx.notify();
        };
        let sound = self.model.read(cx).backend.settings.bool("soundOn", true);
        let (_, h, stage) = Self::measure(window);
        let scale = window.scale_factor();
        let player = cx.new(|cx| VideoPlayer::new(clip.clone(), sound, ((stage * scale) as u32, (h * scale) as u32), cx));
        let sub = cx.subscribe_in(&player, window, move |s, _, e: &PlayerEvent, window, cx| match e {
            PlayerEvent::Ended => s.next(window, cx),
            PlayerEvent::Failed => s.fall_back(&clip, window, cx),
            PlayerEvent::Sound(on) => s.model.read(cx).backend.settings.set("soundOn", json!(on)),
        });
        self._subs.truncate(1);
        self._subs.push(sub);
        if let Some(old) = &old {
            crate::player::hand_over(old, &player, window, cx);
        }
        self.player = Some(player);
        cx.notify();
    }

    fn select(&mut self, to: Selected, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = true;
        self.sequence = false;
        self.selected = to;
        self.play(window, cx);
    }

    fn play_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = self.skin(cx).and_then(|s| s.levels.iter().position(|l| l.video.is_some())) else { return };
        self.chosen = true;
        self.sequence = true;
        self.selected = Selected::Level(first);
        self.play(window, cx);
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (true, Selected::Level(now), Some(skin)) = (self.sequence, self.selected, self.skin(cx)) else { return };
        match (now + 1..skin.levels.len()).find(|i| skin.levels[*i].video.is_some()) {
            Some(i) => {
                self.selected = Selected::Level(i);
                self.play(window, cx);
            }
            None => {
                self.sequence = false;
                cx.notify();
            }
        }
    }

    fn fall_back(&mut self, clip: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.failed.insert(clip.into());
        if let (false, Selected::Level(i), Some(skin)) = (self.chosen, self.selected, self.skin(cx))
            && let Some(lower) = lower_level(&skin, i, &self.failed)
        {
            self.selected = Selected::Level(lower);
            self.play(window, cx);
        }
    }

    fn close(&self, cx: &mut App) {
        _ = self.shell.update(cx, |s, cx| s.close_skin(cx));
    }

    fn stage(&self, skin: &CatalogSkin, w: f32, h: f32, color: Rgba, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let chosen = match self.selected {
            Selected::Level(i) => skin.levels.get(i).and_then(|l| l.icon.clone()).into_iter().collect::<Vec<_>>(),
            Selected::Variant(i) => skin.chromas.get(i).into_iter().flat_map(|c| [c.render.clone(), c.icon.clone()]).flatten().collect(),
        };
        let stills: Vec<String> = chosen.into_iter().chain(catalog_skin_art(skin)).collect();
        let (aw, ah) = ((w * 0.84).floor(), (h * 0.7).floor());
        let still = art(&stills, aw, ah, Look::Render, 0.0, 1.0, 0.0, window, cx);
        let none = matches!(self.selected, Selected::Variant(_));
        div()
            .relative()
            .w(px(w))
            .h(px(h))
            .flex_none()
            .overflow_hidden()
            .child(glow(w, h, STAGE, color, true, 0.0, window, cx))
            .child(div().absolute().left(px((w * 0.08).floor())).top(px((h * 0.12).floor())).w(px(aw)).h(px(ah)).children(still))
            .map(|d| match &self.player {
                Some(p) => d.child(p.clone()),
                None => d.child(
                    div().absolute().left(px(24.0)).bottom(px(20.0)).t_xs().text_color(FAINT).child(format!("Riot has not published a video for this {}.", if none { "variant" } else { "level" })),
                ),
            })
    }

    fn info(&mut self, skin: &CatalogSkin, w: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let win = window.viewport_size().width;
        let m = self.model.read(cx);
        let sets = m.owned.as_ref().map(|o| &o.sets);
        let tier = skin.tier_id.as_ref().and_then(|t| m.catalog.tiers.iter().find(|x| x.id == *t)).cloned();
        let theme = skin.theme_id.as_ref().and_then(|t| m.catalog.themes.get(t)).cloned();
        let weapon = m.catalog.weapons.iter().find(|x| x.id == skin.weapon_id).map_or("Weapon".to_owned(), |x| x.name.clone());
        let quote = m.prices.get(&skin.id).cloned();
        let owned = sets.map(|s| is_skin_owned(skin, s));
        let levels: Vec<Option<bool>> = (0..skin.levels.len()).map(|i| sets.map(|s| level_owned(skin, i, s))).collect();
        let variants: Vec<Option<bool>> = (0..skin.chromas.len()).map(|i| sets.map(|s| chroma_owned(skin, i, s))).collect();
        let c = self.open.ctx.clone();
        let color = hex(tier.as_ref().and_then(|t| t.color.as_deref()));
        let gem = tier.as_ref().and_then(|t| t.icon.clone()).and_then(|i| art(&[i], 14.0, 14.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
        let soft = || div().text_color(FAINT).child("·");
        let title = div().child(div().pr(px(40.0)).t_page(win).text_color(INK).child(skin.name.clone())).child(
            div()
                .mt(px(8.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .t_sm()
                .text_color(MUTED)
                .child(weapon)
                .when_some(theme, |d, t| d.child(soft()).child(t))
                .when_some(tier.clone(), |d, t| {
                    d.child(div().ml(px(4.0)).flex().items_center().gap(px(6.0)).t_xs().medium().text_color(color).child(div().relative().size(px(14.0)).children(gem)).child(t.name))
                }),
        );
        let price = match c.price {
            Some(p) => div()
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(12.0))
                        .child(div().t_num(36.0).text_color(INK).child(fmt_num(p)))
                        .child(div().mb(beside(36.0, 13.0, 18.0)).t_sm().semibold().text_color(FAINT).child("VP"))
                        .children(c.base_price.filter(|b| *b != p).map(|b| div().mb(beside(36.0, 13.0, 18.0)).t_sm().tabular().line_through().text_color(FAINT).child(fmt_num(b))))
                        .children(
                            c.discount.map(|d| div().mb(px(4.0)).rounded_full().bg(WHITE).px(px(8.0)).py(px(2.0)).t_xs().font_weight(FontWeight::BOLD).text_color(BLACK).child(format!("-{d}%"))),
                        ),
                )
                .children(c.source.map(|s| div().mt(px(8.0)).t_sm().text_color(MUTED).child(if c.past { s.to_string() } else { format!("In your store · {s}") }))),
            None => {
                let text = caption(quote.as_ref(), tier.as_ref().map_or("", |t| &t.name), "2026-11-05");
                div().child(price_tag(quote.as_ref(), 36.0)).when(!text.is_empty(), |d| d.child(div().mt(px(8.0)).t_sm().text_color(MUTED).child(text)))
            }
        };
        let mine = owned.map(|yes| {
            let fg = if yes { WIN } else { MUTED };
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .rounded_full()
                .px(px(12.0))
                .py(px(6.0))
                .t_sm()
                .medium()
                .bg(if yes { alpha(WIN, 0.14) } else { white(0.07) })
                .text_color(fg)
                .child(icon(if yes { "check-bold" } else { "lock-bold" }, 14.0, fg))
                .child(if yes { "In your collection" } else { "Not owned" })
        });
        let m = self.model.read(cx);
        let (watching, quiet) = (m.watch.contains(&skin.id), !m.backend.settings.bool("notifications", true));
        let watch = {
            let (model, id) = (self.model.clone(), skin.id.clone());
            let text = if watching && quiet {
                "Watching · notifications are off"
            } else if watching {
                "Watching"
            } else {
                "Watch"
            };
            btn("watch", text)
                .icon(if watching { "bell-ringing-fill" } else { "bell-bold" }, 15.0)
                .tone(if watching { Tone::Primary } else { Tone::Default })
                .on_click(move |_, cx| model.update(cx, |m, cx| m.toggle_watch(&id, cx)))
        };
        let times = watching.then(|| {
            let (last, told) = m.whose().map_or((None, None), |p| m.backend.watch.times(&p, &skin.id));
            let mut text = if quiet { String::new() } else { "You get one notification each time it appears in this account’s store (daily, bundle or Night Market). ".to_owned() };
            text += &last.map_or("Not seen in your store since you started watching.".into(), |t| format!("Last in your store {}.", crate::when::date(t)));
            if let Some(t) = told {
                text += &format!(" Last alert {}.", crate::when::date(t));
            }
            div().mt(px(8.0)).t_xs().text_color(FAINT).child(text)
        });
        let seen = self.seen.as_ref().map(|s| div().mt(px(8.0)).t_xs().text_color(FAINT).child(format!("Seen in {} · last {}", s.text(), crate::past::short_day(&s.last))));
        let clips = skin.levels.iter().filter(|l| l.video.is_some()).count();
        let sequence = self.sequence;
        let level = |(i, l): (usize, &CatalogLevel)| {
            let on = self.selected == Selected::Level(i);
            div()
                .id(("level", i))
                .flex()
                .items_center()
                .gap(px(12.0))
                .rounded(px(22.0))
                .px(px(14.0))
                .py(px(10.0))
                .map(|d| if on { d.bg(white(0.12)) } else { d.hover(|s| s.bg(white(0.06))) })
                .child(div().w(px(20.0)).t_sm().tabular().text_color(FAINT).child((i + 1).to_string()))
                .child(div().flex_1().min_w_0().truncate().t_sm().medium().text_color(INK).child(level_label(l, i)))
                .when(l.video.is_some(), |d| d.child(icon("play-fill", 11.0, if on { INK } else { FAINT })))
                .children(levels[i].map(|o| dot(6.0, if o { WIN } else { white(0.2) })))
                .press(cx.listener(move |s, _, w, cx| s.select(Selected::Level(i), w, cx)))
        };
        let level_rows: Vec<_> = skin.levels.iter().enumerate().map(level).collect();
        let head = div().mb(px(12.0)).flex().items_center().justify_between().child(div().t_head(16.0).text_color(INK).child("Levels")).when(clips > 1, |d| {
            d.child(
                div()
                    .id("play-all")
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .t_sm()
                    .medium()
                    .text_color(if sequence { FAINT } else { MUTED })
                    .child(icon("play-fill", 12.0, if sequence { FAINT } else { MUTED }))
                    .child(if sequence { "Playing all" } else { "Play all" })
                    .when(!sequence, |d| d.hover(|s| s.text_color(INK)).press(cx.listener(|s, _, w, cx| s.play_all(w, cx)))),
            )
        });
        let mut swatches = Vec::new();
        for (i, v) in skin.chromas.iter().enumerate() {
            let on = self.selected == Selected::Variant(i);
            let picture = v.swatch.clone().and_then(|s| art(&[s], 36.0, 36.0, Look::Cover, 18.0, 1.0, 0.0, window, cx));
            let named = variant_label(v, &skin.name, i);
            swatches.push(
                div()
                    .id(("variant", i))
                    .relative()
                    .flex()
                    .size(px(56.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(28.0))
                    .bg(white(0.06))
                    .map(|d| if on { d.border_2().border_color(WHITE) } else { d.border_1().border_color(white(0.1)).hover(|s| s.border_color(white(0.3))) })
                    .child(if v.swatch.is_some() { div().relative().size(px(36.0)).children(picture) } else { div().t_xs().text_color(MUTED).child((i + 1).to_string()) })
                    .children(variants[i].map(|o| {
                        dot(16.0, SHEET).absolute().right(px(-4.0)).top(px(-4.0)).p(px(2.0)).child(dot(12.0, if o { WIN } else { Rgba { a: 1.0, ..white(0.0) } }).when(!o, |d| d.bg(rgb(0x454546))))
                    }))
                    .tooltip(tooltip(named))
                    .press(cx.listener(move |s, _, w, cx| s.select(Selected::Variant(i), w, cx))),
            );
        }
        let which = match self.selected {
            Selected::Variant(i) => skin.chromas.get(i).map_or(String::new(), |v| variant_label(v, &skin.name, i)),
            _ => "Choose a variant to preview it.".into(),
        };
        div()
            .w(px(w))
            .flex()
            .flex_col()
            .gap(px(28.0))
            .p(px(if win >= px(1280.0) { 32.0 } else { 24.0 }))
            .child(title)
            .child(price.children(seen).child(div().mt(px(16.0)).flex().items_center().justify_between().child(div().children(mine)).child(watch)).children(times))
            .child(div().child(head).child(div().flex().flex_col().gap(px(4.0)).children(level_rows)))
            .when(skin.chromas.len() > 1, |d| {
                d.child(
                    div()
                        .child(div().mb(px(12.0)).t_head(16.0).text_color(INK).child("Variants"))
                        .child(div().flex().flex_wrap().gap(px(10.0)).children(swatches))
                        .child(div().mt(px(10.0)).t_sm().text_color(MUTED).child(which)),
                )
            })
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scroll.follow(window, cx);
        let scrim = entered(self.since, 220, ease_out, window, cx);
        let t = entered(self.since, 380, ease_drawer, window, cx);
        let (w, h, stage) = Self::measure(window);
        let body = match self.skin(cx) {
            None => div().p(px(40.0)).t_sm().text_color(MUTED).child("This skin is not in the catalog yet."),
            Some(skin) => {
                let color = hex(skin.tier_id.as_ref().and_then(|t| self.model.read(cx).catalog.tiers.iter().find(|x| x.id == *t)).and_then(|t| t.color.as_deref()));
                let left = self.stage(&skin, stage, h, color, window, cx);
                let right = self.info(&skin, w - stage, window, cx);
                let wheel = cx.listener(|s: &mut Self, e: &ScrollEvent, _, cx| {
                    if s.scroll.wheel(e) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                });
                div().flex().size_full().child(left).child(
                    div()
                        .relative()
                        .w(px(w - stage))
                        .h_full()
                        .child(
                            div().id("info").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
                                div()
                                    .on_key_up(cx.listener(|s, e, _, cx| {
                                        if s.scroll.reveal(e) {
                                            cx.notify()
                                        }
                                    }))
                                    .on_scroll(wheel)
                                    .child(right),
                            ),
                        )
                        .children(self.scroll.bar()),
                )
            }
        };
        let me = cx.entity();
        div()
            .id("sheet")
            .key_context("Sheet")
            .occlude()
            .absolute()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, window, cx| {
                // The clip's keys work wherever the focus is in the sheet.
                if e.keystroke.key != "escape" {
                    if let Some(p) = &s.player {
                        p.update(cx, |p, cx| p.on_key(e, window, cx));
                    }
                } else {
                    cx.stop_propagation();
                    s.close(cx);
                }
            }))
            .child(div().id("scrim").absolute().size_full().bg(alpha(BLACK, 0.75)).opacity(scrim).on_click(cx.listener(|s, _, _, cx| s.close(cx))))
            .child(
                div()
                    .id("card")
                    .occlude()
                    .relative()
                    .mt(px(14.0 * (1.0 - t)))
                    .w(px(w))
                    .h(px(h))
                    .overflow_hidden()
                    .rounded(px(32.0))
                    .bg(SHEET)
                    .opacity(t)
                    .child(body)
                    .child(div().absolute().size_full().rounded(px(32.0)).border_1().border_color(white(0.1)))
                    .child(div().absolute().right(px(16.0)).top(px(16.0)).child(round_button("close", "x-bold", 16.0, "Close (Esc)", Some(click(move |_, cx| me.update(cx, |s, cx| s.close(cx))))))),
            )
            .focus_trap("sheet", &self.focus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // GPUI's glob brings a `test` of its own.
    use core::prelude::v1::test;

    #[test]
    fn names_levels_and_variants_like_the_original() {
        let l = |item: Option<&str>| CatalogLevel { item: item.map(Into::into), ..Default::default() };
        assert_eq!([level_label(&l(Some("VFX")), 0), level_label(&l(Some("SoundEffects")), 1), level_label(&l(Some("VFX")), 2), level_label(&l(None), 3)], ["Base", "Sound Effects", "VFX", "Level 4"]);
        let v = |name: &str| CatalogChroma { name: name.into(), ..Default::default() };
        assert_eq!(variant_label(&v("Elderflame Judge Level 4 (Variant 1 Red)"), "Elderflame Judge", 1), "Red");
        assert_eq!(variant_label(&v("X (Variant 2)"), "X", 2), "Variant 2");
        assert_eq!(variant_label(&v("X"), "X", 0), "Default");
        assert_eq!(variant_label(&v("X Gold"), "X", 1), "Gold");
        assert_eq!(day("2026-11-05"), "5 Nov 2026");
    }
}
