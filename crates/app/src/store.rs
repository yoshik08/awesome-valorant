//! The store (`screens/Shop.tsx`): daily, bundles and Night Market. Past bundles, history and spending are in `past.rs` and `spend.rs`.

use crate::backend::Model;
use crate::motion::{Scroller, glide};
use crate::past::Past;
use crate::pictures::Look;
use crate::shell::{OpenSkin, Shell, SkinContext};
use crate::spend::Spending;
use crate::theme::white;
use crate::theme::*;
use crate::tile::Tile;
use crate::ui::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Duration;
use sv_shared::format::{cache_label, countdown, fmt_num};
use sv_shared::types::{ShopBundle, ShopItem, ShopStatus};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Daily,
    Bundles,
    Night,
    Past,
    History,
    Spending,
}

impl Tab {
    pub const ALL: [Self; 6] = [Self::Daily, Self::Bundles, Self::Night, Self::Past, Self::History, Self::Spending];
}

pub struct Store {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    pub tab: Tab,
    pub past: Entity<Past>,
    pub spending: Entity<Spending>,
    pub scroll: Scroller,
    _tick: Task<()>,
    _model: Subscription,
}

impl Store {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The countdown shows minutes from an hour up, so a look every second only matters near the reset.
        let _tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(()) = this.update(cx, |s: &mut Self, cx| {
                    let m = s.model.read(cx);
                    let left = m.shop.daily_ends_at.map_or(0, |e| e - m.backend.time.wall_ms());
                    if left < 3_600_000 || left % 60_000 >= 59_000 {
                        cx.notify();
                    }
                }) else {
                    return;
                };
            }
        });
        let _model = cx.observe(&model, |_, _, cx| cx.notify());
        let past = cx.new(|cx| Past::new(model.clone(), shell.clone(), window, cx));
        let spending = cx.new(|cx| Spending::new(model.clone(), shell.clone(), window, cx));
        Self { model, shell, tab: Tab::Daily, past, spending, scroll: Scroller::default(), _tick, _model }
    }

    pub fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab == Tab::Spending {
            self.spending.update(cx, |s, cx| s.enter(cx));
        }
        self.scroll.jump(0.0);
        cx.notify();
    }

    fn balance(&self, id: &'static str, value: i64, label: &'static str, color: Rgba, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let [v] = glide((ElementId::from("wallet"), id), [value as f32], 700, window, cx);
        // f32 can't hold every large number exactly: the resting value is always the real one.
        let shown = if (v - value as f32).abs() < 0.5 { value } else { v as i64 };
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(dot(6.0, color))
            .child(div().flex().items_end().gap(px(6.0)).child(div().t_num(20.0).text_color(INK).child(fmt_num(shown))).child(div().mb(beside(20.0, 12.0, 16.0)).t_xs().text_color(MUTED).child(label)))
    }

    fn tile(&self, i: &ShopItem, source: SharedString, sale: bool, width: f32, height: f32, cx: &Context<Self>) -> Tile {
        let m = self.model.read(cx);
        let skin = i.skin_id.as_ref().and_then(|id| m.skin_at.get(id)).map(|n| &m.catalog.skins[*n]);
        let weapon = skin.and_then(|s| m.catalog.weapons.iter().find(|w| w.id == s.weapon_id)).map(|w| w.name.as_str());
        let tier = i.tier.as_ref();
        let sub = if i.pending == Some(true) { "Just released · details soon".to_owned() } else { [weapon, tier.map(|t| t.name.as_str())].into_iter().flatten().collect::<Vec<_>>().join(" · ") };
        let mut art: Vec<String> = i.icon.iter().chain(i.icon_alts.iter().flatten()).cloned().collect();
        art.extend(skin.map(sv_shared::skin_art::catalog_skin_art).unwrap_or_default());
        art.dedup();
        let owned = m.owned.as_ref().is_some_and(|o| i.level_id.as_ref().is_some_and(|l| o.sets.levels.contains(l)));
        let was = i.base_cost.filter(|b| sale && *b != i.cost);
        let free = i.cost == 0 && was.is_some() && i.discount_percent.unwrap_or(0) >= 100;
        let price = div()
            .flex()
            .flex_col()
            .items_end()
            .child(if free {
                div().t_num(16.0).text_color(INK).child("Free")
            } else {
                div()
                    .flex()
                    .items_end()
                    .gap(px(4.0))
                    .child(div().t_num(16.0).text_color(INK).child(if i.cost > 0 { fmt_num(i.cost) } else { "—".into() }))
                    .child(div().mb(beside(16.0, 11.0, 14.0)).t_2xs().semibold().text_color(FAINT).child("VP"))
            })
            .children(was.map(|w| div().t_xs().tabular().line_through().text_color(FAINT).child(fmt_num(w))));
        let ctx = SkinContext { price: (i.cost > 0).then_some(i.cost), base_price: i.base_cost, discount: i.discount_percent, source: Some(source), ..Default::default() };
        Tile {
            id: ElementId::Name(i.offer_id.clone().into()),
            width,
            height,
            name: i.name.clone().into(),
            sub: sub.into(),
            art,
            color: hex(tier.and_then(|t| t.color.as_deref())),
            owned,
            watched: i.skin_id.as_ref().is_some_and(|s| m.watch.contains(s)),
            discount: i.discount_percent.filter(|_| sale),
            price: price.into_any_element(),
            clips: skin.map(sv_shared::collection::level_videos).unwrap_or_default(),
            on_open: i.skin_id.clone().map(|skin| {
                let shell = self.shell.clone();
                click(move |w, cx| _ = shell.update(cx, |s, cx| s.open_skin(OpenSkin { skin: skin.clone(), ctx: ctx.clone() }, w, cx)))
            }),
        }
    }

    fn grid(&self, id: &str, items: &[ShopItem], source: SharedString, sale: bool, columns: usize, width: f32, height: f32, gap: (f32, f32), cx: &Context<Self>) -> Div {
        let w = ((width - gap.0 * (columns - 1) as f32) / columns as f32).floor();
        div().id(SharedString::from(id.to_owned())).flex().flex_wrap().gap_x(px(gap.0)).gap_y(px(gap.1)).children(items.iter().map(|i| self.tile(i, source.clone(), sale, w, height, cx))).into_div()
    }

    fn bundle(&self, b: &ShopBundle, width: f32, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let now = self.model.read(cx).backend.time.wall_ms();
        let cover = b.icon.as_ref().and_then(|i| art(std::slice::from_ref(i), 64.0, 64.0, Look::Cover, 28.0, 1.0, 0.0, window, cx));
        let n = b.items.len();
        let ends = b.ends_at.map(|e| format!(" · ends in {}", countdown(e - now))).unwrap_or_default();
        div()
            .child(
                div()
                    .mb(px(20.0))
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(24.0))
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(16.0))
                            .when(b.icon.is_some(), |d| d.child(div().relative().size(px(64.0)).flex_none().rounded(px(28.0)).bg(white(0.04)).children(cover)))
                            .child(
                                div()
                                    .min_w_0()
                                    .child(div().truncate().t_title(24.0).text_color(INK).child(b.name.clone()))
                                    .child(div().mt(px(4.0)).t_sm().tabular().text_color(MUTED).child(format!("{n} skin{}{ends}", if n == 1 { "" } else { "s" })))
                                    .when(b.items.iter().any(|i| i.pending == Some(true)), |d| {
                                        d.child(div().mt(px(6.0)).max_w(px(576.0)).t_xs().text_color(FAINT).child(
                                            "Riot just released this bundle. Pictures fill in automatically once valorant-api.com adds them; Awesome Valorant checks every 30 minutes. With a HenrikDev key (Settings) the names show right away.",
                                        ))
                                    }),
                            ),
                    )
                    .children(b.total.map(|t| {
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .items_end()
                            .child(
                                div()
                                    .flex()
                                    .items_end()
                                    .gap(px(6.0))
                                    .child(div().t_num(26.0).text_color(INK).child(fmt_num(t)))
                                    .child(div().mb(beside(26.0, 12.0, 16.0)).t_xs().semibold().text_color(FAINT).child("VP")),
                            )
                            .children(b.total_base.filter(|x| *x != t).map(|x| div().t_sm().tabular().line_through().text_color(FAINT).child(fmt_num(x))))
                    })),
            )
            .child(self.grid(&b.id, &b.items, format!("Bundle: {}", b.name).into(), true, if wide { 4 } else { 3 }, width, if wide { 318.0 } else { 260.0 }, (20.0, 28.0), cx))
    }
}

/// `Stateful<Div>` back to a plain child.
trait IntoDiv {
    fn into_div(self) -> Div;
}
impl IntoDiv for Stateful<Div> {
    fn into_div(self) -> Div {
        div().child(self)
    }
}

crate::shell::page!(Store, |s| s.tab as usize);

impl Render for Store {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let shop = self.model.read(cx).shop.clone();
        let (now, connected) = {
            let m = self.model.read(cx);
            (m.backend.time.wall_ms(), m.is_connected())
        };
        let bundles: Vec<ShopBundle> = shop.bundles.iter().flatten().filter(|b| !b.items.is_empty()).cloned().collect();
        let mut tabs = vec![(Tab::Daily, "Daily".to_owned())];
        if !bundles.is_empty() {
            tabs.push((Tab::Bundles, if bundles.len() > 1 { format!("Bundles · {}", bundles.len()) } else { "Bundle".into() }));
        }
        if shop.night.is_some() {
            tabs.push((Tab::Night, "Night Market".into()));
        }
        tabs.extend([(Tab::Past, "Past bundles".to_owned()), (Tab::History, "History".into()), (Tab::Spending, "Spending".into())]);
        let tab = tabs.iter().find(|t| t.0 == self.tab).map_or(Tab::Daily, |t| t.0);

        let night = shop.night.clone().unwrap_or_default();
        let (title, ends) = match tab {
            Tab::Daily => ("Daily Store", shop.daily_ends_at),
            Tab::Bundles => ("Bundles", bundles.first().and_then(|b| b.ends_at)),
            Tab::Night => ("Night Market", night.ends_at),
            Tab::Past => ("Past bundles", None),
            Tab::History => ("Store history", None),
            Tab::Spending => ("Spending", None),
        };
        let sum = |l: &[ShopItem]| l.iter().map(|i| i.cost).sum::<i64>();
        let line = match tab {
            Tab::Daily if !shop.daily.is_empty() => {
                let m = self.model.read(cx);
                let mine = shop.daily.iter().filter(|i| m.owned.as_ref().is_some_and(|o| i.level_id.as_ref().is_some_and(|l| o.sets.levels.contains(l)))).count();
                format!(" · {} VP for all {}{}", fmt_num(sum(&shop.daily)), shop.daily.len(), if mine > 0 { format!(" · {mine} owned") } else { String::new() })
            }
            Tab::Night if !night.items.is_empty() => {
                let off: i64 = night.items.iter().map(|i| (i.base_cost.unwrap_or(0) - i.cost).max(0)).sum();
                format!(" · {} VP for all · {} VP off", fmt_num(sum(&night.items)), fmt_num(off))
            }
            Tab::Past | Tab::History => "Every store Awesome Valorant has seen, kept after it rotates.".into(),
            Tab::Spending => "VP purchases, money spent and what the account is worth.".into(),
            _ => String::new(),
        };
        let loading = shop.status == ShopStatus::Loading || (shop.status == ShopStatus::Idle && connected);
        let view = self.scroll.view();
        let full = f32::from(if view.size.width > px(0.0) { view.size.width } else { window.viewport_size().width - px(236.0) });
        let side = if window.viewport_size().width >= px(1280.0) { 40.0 } else { 24.0 };
        let width = (full - GUTTER).min(1240.0) - side * 2.0;
        let fit = ((f32::from(window.viewport_size().height) - 252.0) / 2.0).clamp(196.0, 400.0);
        let refresh = (connected && !loading).then(|| {
            let b = self.model.read(cx).backend.clone();
            click(move |_, _| b.refresh_shop())
        });
        let wallet =
            shop.wallet.map(|w| [self.balance("vp", w.vp, "VP", WHITE, window, cx), self.balance("rad", w.rad, "Radianite", DEF, window, cx), self.balance("kc", w.kc, "Kingdom", WARN, window, cx)]);

        let body = match tab {
            Tab::Past | Tab::History => {
                let seen = (self.scroll.top() - 170.0, self.scroll.top() - 170.0 + f32::from(view.size.height));
                self.past.update(cx, |p, _| (p.calendar, p.width, p.seen) = (tab == Tab::History, width, seen));
                self.past.clone().into_any_element()
            }
            Tab::Spending => {
                self.spending.update(cx, |s, _| s.width = width);
                self.spending.clone().into_any_element()
            }
            _ if shop.daily.is_empty() && shop.status == ShopStatus::Error => error_note(shop.error.clone().unwrap_or_default()).into_any_element(),
            _ if shop.daily.is_empty() && loading => div()
                .flex()
                .flex_wrap()
                .gap_x(px(20.0))
                .gap_y(px(24.0))
                .children((0..4).map(|i| div().w(px(((width - 20.0) / 2.0).floor())).h(px(fit)).child(skeleton(("offer", i as usize), 22.0))))
                .into_any_element(),
            _ if shop.daily.is_empty() => div()
                .mt(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .rounded(px(28.0))
                .bg(SURFACE)
                .border_1()
                .border_color(white(0.06))
                .px(px(32.0))
                .py(px(80.0))
                .child(icon("storefront-duotone", 36.0, FAINT))
                .child(div().mt(px(16.0)).t_head(20.0).text_color(INK).child("Your store needs the Riot Client"))
                .child(div().mt(px(6.0)).max_w(px(384.0)).text_center().t_sm().text_color(MUTED).child("Start the Riot Client, or sign in from Settings. Valorant itself does not need to be open."))
                .into_any_element(),
            Tab::Bundles => {
                let wide = window.viewport_size().width >= px(1536.0);
                div().flex().flex_col().gap(px(56.0)).children(bundles.iter().map(|b| self.bundle(b, width, wide, window, cx)).collect::<Vec<_>>()).into_any_element()
            }
            Tab::Night => self.grid("night", &night.items, "Night Market".into(), true, 3, width, fit, (20.0, 24.0), cx).into_any_element(),
            Tab::Daily => self.grid("daily", &shop.daily, "Daily Store".into(), false, 2, width, fit, (20.0, 24.0), cx).into_any_element(),
        };
        let selected = tabs.iter().position(|t| t.0 == tab).unwrap_or(0);
        let ids: Vec<Tab> = tabs.iter().map(|t| t.0).collect();
        let me = cx.entity();
        let page = div()
            .w_full()
            .max_w(px(1240.0))
            .mx_auto()
            .px(px(side))
            .pt(px(24.0))
            .pb(px(80.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(32.0))
                    .child(
                        div().child(div().t_page(window.viewport_size().width).text_color(INK).child(title)).child(
                            div()
                                .mt(px(6.0))
                                .h(px(20.0))
                                .flex()
                                .t_sm()
                                .tabular()
                                .text_color(MUTED)
                                .children(ends.map(|e| format!("Resets in {}", countdown(e - now))))
                                .child(div().text_color(if tab as usize >= Tab::Past as usize { MUTED } else { FAINT }).child(line))
                                .when(shop.cached == Some(true), |d| d.child(div().text_color(WARN).child(format!(" · Saved store, {}", cache_label(shop.fetched_at, now).to_lowercase())))),
                        ),
                    )
                    .child(div().flex().flex_none().items_center().gap(px(28.0)).children(wallet.into_iter().flatten()).child(round_button(
                        "refresh-store",
                        "arrow-clockwise-bold",
                        16.0,
                        "Refresh store",
                        refresh,
                    ))),
            )
            .child(div().mt(px(24.0)).flex().child(segmented("store-tabs", tabs.into_iter().map(|t| t.1), selected, move |i, _, cx| me.update(cx, |s, cx| s.show(ids[i], cx)))))
            .child(div().mt(px(24.0)).child(body));
        let bar = self.scroll.bar();
        div()
            .relative()
            .size_full()
            .child(
                div().id("store").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
                    div()
                        .on_key_up(cx.listener(|s, e, _, cx| {
                            if s.scroll.reveal(e) {
                                cx.notify();
                            }
                        }))
                        .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                            if s.scroll.wheel(e) {
                                crate::preview::scrolled(cx.entity_id(), cx);
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .pr(px(GUTTER))
                        .child(page),
                ),
            )
            .children(bar)
    }
}
