//! The Collection (`screens/Collection.tsx`): every skin, buddy, spray, card and title, filtered, sorted and drawn only
//! where it can be seen.

use crate::backend::{Model, Owned};
use crate::motion::{Scroller, glide};
use crate::pictures::Look;
use crate::shell::{OpenSkin, Shell, SkinContext};
use crate::theme::white;
use crate::theme::*;
use crate::tile::Tile;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use sv_shared::collection::{Counts, OwnedFilter, SkinFilter, SkinSort, TIER_REWARD, TIER_STANDARD, count_skins, extra_owned, filter_extras, filter_skins, is_skin_owned};
use sv_shared::format::{fmt_num, locale_key};
use sv_shared::pricing::PriceMap;
use sv_shared::skin_art::catalog_skin_art;
use sv_shared::types::{Catalog, CatalogExtra, CatalogStatus, ExtraKind};

const KINDS: [Option<ExtraKind>; 5] = [None, Some(ExtraKind::Buddy), Some(ExtraKind::Spray), Some(ExtraKind::Card), Some(ExtraKind::Title)];
const TITLES: [&str; 5] = ["Weapon skins", "Buddies", "Sprays", "Player cards", "Titles"];
const SORTS: [(SkinSort, &str); 6] = [
    (SkinSort::Owned, "Owned first"),
    (SkinSort::Tier, "Tier"),
    (SkinSort::Name, "Name"),
    (SkinSort::Newest, "Newest seen"),
    (SkinSort::PriceDesc, "Price: high to low"),
    (SkinSort::PriceAsc, "Price: low to high"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Filters,
    Weapon,
    Theme,
    Sort,
}

/// The lists, worked out once per change instead of per frame.
#[derive(Default)]
struct Lists {
    shown: Vec<usize>,
    counts: Counts,
    tiers: HashMap<String, usize>,
    themes: Vec<(String, SharedString)>,
    owned: usize,
    total: usize,
    owned_vp: i64,
}

pub struct Collection {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    pub tab: usize,
    pub filter: SkinFilter,
    lists: Arc<Lists>,
    /// What `lists` was made from: the catalog, the prices, what is owned, the tab and the filter.
    counted: Option<Counted>,
    search: Entity<InputState>,
    menu: Option<(Menu, Instant)>,
    pub scroll: Scroller,
    _subs: [Subscription; 2],
}

type Counted = (Arc<Catalog>, Arc<PriceMap>, Option<Arc<Owned>>, usize, SkinFilter);

fn extras(m: &Model, k: ExtraKind) -> &[CatalogExtra] {
    match k {
        ExtraKind::Buddy => &m.catalog.buddies,
        ExtraKind::Spray => &m.catalog.sprays,
        ExtraKind::Card => &m.catalog.cards,
        ExtraKind::Title => &m.catalog.titles,
    }
}

impl Collection {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subs = [
            cx.observe(&model, |s: &mut Self, _, cx| s.recount(cx)),
            cx.subscribe(&search, |s, input, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.filter.search = input.read(cx).value().to_string();
                    s.changed(cx);
                }
            }),
        ];
        let filter = SkinFilter { exclude_bp: true, ..Default::default() };
        let mut s = Self { model, shell, tab: 0, filter, lists: Arc::default(), counted: None, search, menu: None, scroll: Scroller::default(), _subs: subs };
        s.recount(cx);
        s
    }

    /// Another list: from its top.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.scroll.jump(0.0);
        self.recount(cx);
    }

    pub fn show(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.tab = tab.min(KINDS.len() - 1);
        self.changed(cx);
    }

    pub fn set_search(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.set_value(text.to_owned(), window, cx));
        self.filter.search = text.into();
        self.changed(cx);
    }

    fn recount(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        // The app says something new every few seconds; hardly ever is it about this list.
        let owned = |a: &Option<Arc<Owned>>| a.as_ref().map(Arc::as_ptr);
        if self.counted.as_ref().is_some_and(|c| Arc::ptr_eq(&c.0, &m.catalog) && Arc::ptr_eq(&c.1, &m.prices) && owned(&c.2) == owned(&m.owned) && c.3 == self.tab && c.4 == self.filter) {
            return;
        }
        self.counted = Some((m.catalog.clone(), m.prices.clone(), m.owned.clone(), self.tab, self.filter.clone()));
        let sets = m.owned.as_ref().map(|o| &o.sets);
        let mut l = Lists::default();
        match KINDS[self.tab] {
            None => {
                let skins = &m.catalog.skins;
                l.shown = filter_skins(skins, &self.filter, sets, &m.catalog.tiers, |id| m.prices.get(id).and_then(|q| q.vp()));
                l.counts = count_skins(skins, sets);
                (l.owned, l.total) = (l.counts.all.owned, l.counts.all.total);
                for s in skins {
                    *l.tiers.entry(sv_shared::collection::tier_key(s).to_owned()).or_default() += 1;
                    if s.source.is_some() && s.tier_id.is_some() {
                        *l.tiers.entry(TIER_REWARD.into()).or_default() += 1;
                    }
                }
                l.themes = m.catalog.themes.iter().filter(|(id, _)| l.counts.by_theme.contains_key(*id)).map(|(id, n)| (id.clone(), n.clone().into())).collect();
                l.themes.sort_by_cached_key(|t| locale_key(&t.1));
                if let Some(o) = sets {
                    l.owned_vp = skins.iter().filter(|s| s.source.is_none() && is_skin_owned(s, o)).filter_map(|s| m.prices.get(&s.id)?.vp()).sum();
                }
            }
            Some(k) => {
                let (items, mine) = (extras(m, k), m.owned.as_ref().and_then(|o| o.extras.get(&k)));
                l.shown = filter_extras(items, self.filter.owned, &self.filter.search, mine);
                l.total = items.len();
                l.owned = mine.map_or(0, |o| items.iter().filter(|i| extra_owned(i, o)).count());
            }
        }
        self.lists = Arc::new(l);
        cx.notify();
    }

    fn open_menu(&mut self, m: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu.is_some_and(|o| o.0 == m) { None } else { Some((m, Instant::now())) };
        cx.notify();
    }

    fn select(&mut self, f: impl FnOnce(&mut SkinFilter), cx: &mut Context<Self>) {
        f(&mut self.filter);
        self.menu = None;
        self.changed(cx);
    }

    fn list_menu(&self, m: Menu, width: f32, cx: &mut Context<Self>, rows: Vec<Row>) -> Option<AnyElement> {
        let (open, at) = self.menu?;
        let me = cx.entity();
        (open == m).then(|| menu_of(width, 320.0, at, move |_, cx| me.update(cx, |s, cx| s.close_menu(cx)), rows).into_any_element())
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    /// Clicking a menu's own button while it is open closes it once, not twice.
    fn menu_button(&self, m: Menu, id: &'static str, label: SharedString, cx: &mut Context<Self>) -> Stateful<Div> {
        let me = cx.entity();
        let open = self.menu.is_some_and(|o| o.0 == m);
        menu_button(id, label, open, move |_, cx| me.update(cx, |s, cx| if open { s.close_menu(cx) } else { s.open_menu(m, cx) }))
            .when(open, |d| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
    }

    fn option(&self, label: SharedString, hint: Option<SharedString>, on: bool, cx: &mut Context<Self>, set: impl Fn(&mut SkinFilter) + 'static) -> Row {
        let me = cx.entity();
        Row { label, hint, on, pick: click(move |_, cx| me.update(cx, |s, cx| s.select(|f| set(f), cx))) }
    }

    fn filters_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (Menu::Filters, at) = self.menu? else { return None };
        let me = cx.entity();
        let keep = move |f: fn(&mut SkinFilter, &str), v: String| {
            let me = me.clone();
            click(move |_, cx| {
                me.update(cx, |s, cx| {
                    f(&mut s.filter, &v);
                    s.changed(cx);
                })
            })
        };
        let small = |t: &'static str| div().px(px(10.0)).pb(px(6.0)).pt(px(4.0)).t_xs().medium().text_color(FAINT).child(t);
        let price = |id: &'static str, label: &'static str, glyph: &'static str, sort: SkinSort, on: Click| {
            let picked = self.filter.sort == sort;
            div()
                .id(id)
                .flex()
                .flex_1()
                .h(px(36.0))
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .rounded(px(22.0))
                .bg(if picked { WHITE } else { white(0.07) })
                .t_sm()
                .medium()
                .text_color(if picked { BLACK } else { INK })
                .child(icon(glyph, 13.0, if picked { BLACK } else { INK }))
                .child(label)
                .press(move |_, w, cx| on(w, cx))
        };
        fn flip(f: &mut SkinFilter, to: SkinSort) {
            f.sort = if f.sort == to { SkinSort::Owned } else { to };
        }
        fn tier(f: &mut SkinFilter, id: &str) {
            if let Some(i) = f.tier_ids.iter().position(|t| t == id) {
                f.tier_ids.remove(i);
            } else {
                f.tier_ids.push(id.into());
                // Picking the rewards only makes sense with them shown.
                f.exclude_bp &= id != TIER_REWARD;
            }
        }
        let m = self.model.read(cx);
        let mut tiers: Vec<_> = m.catalog.tiers.iter().map(|t| (t.rank, t.id.clone(), t.name.clone(), Some(hex(t.color.as_deref())))).collect();
        tiers.sort_by_key(|t| t.0);
        tiers.push((99, TIER_REWARD.into(), "Battle Pass & rewards".into(), None));
        if self.lists.tiers.contains_key(TIER_STANDARD) {
            tiers.push((99, TIER_STANDARD.into(), "Standard (free)".into(), None));
        }
        let check = |(_, id, name, color): (i64, String, String, Option<Rgba>)| {
            let on = self.filter.tier_ids.contains(&id);
            let pick = keep(tier, id.clone());
            div()
                .id(SharedString::from(id.clone()))
                .flex()
                .items_center()
                .gap(px(10.0))
                .rounded(px(22.0))
                .px(px(10.0))
                .py(px(8.0))
                .t_sm()
                .hover(|s| s.bg(white(0.07)))
                .child(
                    div()
                        .flex()
                        .size(px(18.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if on { WHITE } else { white(0.25) })
                        .when(on, |d| d.bg(WHITE).child(icon("check-bold", 11.0, BLACK))),
                )
                .children(color.map(|c| dot(10.0, c)))
                .child(div().flex_1().truncate().text_color(INK).child(name))
                .children(self.lists.tiers.get(&id).map(|n| div().t_xs().tabular().text_color(FAINT).child(fmt_num(*n as i64))))
                .press(move |_, w, cx| pick(w, cx))
        };
        let line = || div().mx(px(10.0)).my(px(8.0)).h(px(1.0)).bg(white(0.08));
        let any = !self.filter.tier_ids.is_empty() || matches!(self.filter.sort, SkinSort::PriceAsc | SkinSort::PriceDesc);
        let body = div()
            .p(px(2.0))
            .child(small("Price (VP)"))
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .px(px(4.0))
                    .child(price("high", "High to low", "arrow-down-bold", SkinSort::PriceDesc, keep(|f, _| flip(f, SkinSort::PriceDesc), String::new())))
                    .child(price("low", "Low to high", "arrow-up-bold", SkinSort::PriceAsc, keep(|f, _| flip(f, SkinSort::PriceAsc), String::new()))),
            )
            .child(line())
            .child(small("Tiers"))
            .children(tiers.into_iter().map(check))
            .child(line())
            .child(small("Battle Pass items"))
            .child({
                let me = cx.entity();
                div().flex().px(px(4.0)).pb(px(4.0)).child(
                    segmented("bp", ["Exclude", "Include"], usize::from(!self.filter.exclude_bp), move |i, _, cx| {
                        me.update(cx, |s, cx| {
                            s.filter.exclude_bp = i == 0;
                            s.changed(cx);
                        })
                    })
                    .small(),
                )
            })
            .when(any, |d| {
                let reset = keep(
                    |f, _| {
                        f.tier_ids.clear();
                        f.sort = SkinSort::Owned;
                    },
                    String::new(),
                );
                d.child(
                    div()
                        .id("reset")
                        .mt(px(4.0))
                        .rounded(px(22.0))
                        .px(px(10.0))
                        .py(px(8.0))
                        .t_sm()
                        .text_color(MUTED)
                        .hover(|s| s.bg(white(0.07)).text_color(INK))
                        .child("Reset filters")
                        .press(move |_, w, cx| reset(w, cx)),
                )
            });
        let me = cx.entity();
        Some(menu(300.0, 560f32.min(f32::from(window.viewport_size().height) * 0.8), at, move |_, cx| me.update(cx, |s, cx| s.close_menu(cx)), body).into_any_element())
    }

    fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let owned = segmented("owned", ["All", "Owned", "Not owned"], self.filter.owned as usize, {
            let me = me.clone();
            move |i, _, cx| me.update(cx, |s, cx| s.select(|f| f.owned = [OwnedFilter::All, OwnedFilter::Owned, OwnedFilter::NotOwned][i], cx))
        })
        .small();
        let skins = self.tab == 0;
        let bp = self.filter.exclude_bp;
        let chip = div()
            .id("exclude-bp")
            .flex()
            .flex_none()
            .h(px(32.0))
            .items_center()
            .gap(px(6.0))
            .rounded_full()
            .px(px(12.0))
            .t_sm()
            .medium()
            .bg(if bp { WHITE } else { white(0.08) })
            .text_color(if bp { BLACK } else { MUTED })
            .when(bp, |d| d.child(icon("check-bold", 13.0, BLACK)))
            .child("Exclude BP")
            .tooltip(tooltip(if bp { "Battle Pass, Event Pass and agent-gear rewards are hidden. Click to show them." } else { "Hide Battle Pass, Event Pass and agent-gear rewards" }))
            .press(cx.listener(move |s, _, _, cx| {
                s.select(
                    |f| {
                        f.exclude_bp = !bp;
                        if !bp {
                            f.tier_ids.retain(|t| t != TIER_REWARD);
                        }
                    },
                    cx,
                )
            }));
        let active = self.filter.tier_ids.len() + usize::from(matches!(self.filter.sort, SkinSort::PriceAsc | SkinSort::PriceDesc));
        let open = self.menu.is_some_and(|m| m.0 == Menu::Filters);
        let fg = if active > 0 { BLACK } else { INK };
        let filters = div()
            .id("filters")
            .flex()
            .flex_none()
            .h(px(36.0))
            .items_center()
            .gap(px(8.0))
            .rounded_full()
            .pl(px(12.0))
            .pr(px(14.0))
            .t_sm()
            .medium()
            .bg(if active > 0 { WHITE } else { white(if open { 0.14 } else { 0.08 }) })
            .text_color(fg)
            .when(active == 0, |d| d.hover(|s| s.bg(white(0.12))))
            .child(icon(if active > 0 { "funnel-fill" } else { "funnel-bold" }, 15.0, fg))
            .child("Filters")
            .when(active > 0, |d| d.child(div().rounded_full().bg(alpha(BLACK, 0.15)).px(px(6.0)).t_xs().child(active.to_string())))
            .when(open, |d| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
            .press(cx.listener(move |s, _, _, cx| if open { s.close_menu(cx) } else { s.open_menu(Menu::Filters, cx) }));

        let m = self.model.read(cx);
        let known = m.owned.is_some();
        let count = |c: Option<&sv_shared::collection::Counter>| c.filter(|_| known).map(|c| SharedString::from(format!("{}/{}", c.owned, c.total)));
        let weapons: Vec<_> = m.catalog.weapons.iter().map(|w| (w.id.clone(), SharedString::from(w.name.clone()), count(self.lists.counts.by_weapon.get(&w.id)))).collect();
        let themes: Vec<_> = self.lists.themes.iter().map(|(id, n)| (id.clone(), n.clone(), count(self.lists.counts.by_theme.get(id)))).collect();
        let named = |list: &[(String, SharedString, Option<SharedString>)], id: &Option<String>, all: &'static str| {
            id.as_ref().and_then(|id| list.iter().find(|x| x.0 == *id)).map_or(all.into(), |x| x.1.clone())
        };
        let (weapon, theme) = (named(&weapons, &self.filter.weapon_id, "All weapons"), named(&themes, &self.filter.theme_id, "All collections"));
        let sort = SORTS.iter().find(|s| s.0 == self.filter.sort).map_or("Owned first", |s| s.1);

        let backend = m.backend.clone();
        // Rows are only made for the menu that is open.
        let rows = match self.menu.map(|m| m.0) {
            Some(Menu::Weapon) => std::iter::once((None, SharedString::from("All weapons"), None))
                .chain(weapons.into_iter().map(|(i, n, h)| (Some(i), n, h)))
                .map(|(id, n, h)| self.option(n, h, self.filter.weapon_id == id, cx, move |f| f.weapon_id = id.clone()))
                .collect(),
            Some(Menu::Theme) => std::iter::once((None, SharedString::from("All collections"), None))
                .chain(themes.into_iter().map(|(i, n, h)| (Some(i), n, h)))
                .map(|(id, n, h)| self.option(n, h, self.filter.theme_id == id, cx, move |f| f.theme_id = id.clone()))
                .collect(),
            Some(Menu::Sort) => SORTS.iter().map(|(s, n)| self.option((*n).into(), None, self.filter.sort == *s, cx, move |f| f.sort = *s)).collect(),
            _ => Vec::new(),
        };
        let mut rows = Some(rows);
        let mut hang = |menu: Menu, width: f32, b: Stateful<Div>, cx: &mut Context<Self>| {
            let list = if self.menu.is_some_and(|m| m.0 == menu) { self.list_menu(menu, width, cx, rows.take().unwrap_or_default()) } else { None };
            div().flex().flex_col().flex_none().child(b).children(list)
        };
        div()
            .mt(px(12.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.0))
            .child(owned)
            .when(skins, |d| {
                let w = self.menu_button(Menu::Weapon, "weapon", weapon, cx);
                let t = self.menu_button(Menu::Theme, "theme", theme, cx);
                let s = self.menu_button(Menu::Sort, "sort", sort.into(), cx);
                d.child(chip)
                    .child(div().flex().flex_col().flex_none().child(filters).children(self.filters_menu(window, cx)))
                    .child(hang(Menu::Weapon, 200.0, w, cx))
                    .child(hang(Menu::Theme, 280.0, t, cx))
                    .child(hang(Menu::Sort, 200.0, s, cx))
            })
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.0))
                    .t_sm()
                    .text_color(MUTED)
                    .child(div().tabular().child(format!("{} shown", fmt_num(self.lists.shown.len() as i64))))
                    .child(btn("refresh-owned", "Refresh").small().tone(Tone::Ghost).icon("arrow-clockwise-bold", 14.0).on_click(move |_, _| backend.refresh_owned())),
            )
    }

    fn skin(&self, n: usize, width: f32, height: f32, cx: &Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let s = &m.catalog.skins[n];
        let tier = s.tier_id.as_ref().and_then(|t| m.catalog.tiers.iter().find(|x| x.id == *t));
        let weapon = m.catalog.weapons.iter().find(|w| w.id == s.weapon_id).map(|w| w.name.as_str());
        let (shell, skin) = (self.shell.clone(), s.id.clone());
        Tile {
            id: ElementId::Name(s.id.clone().into()),
            width,
            height,
            name: s.name.clone().into(),
            sub: [weapon, tier.map(|t| t.name.as_str())].into_iter().flatten().collect::<Vec<_>>().join(" · ").into(),
            art: catalog_skin_art(s),
            color: hex(tier.and_then(|t| t.color.as_deref())),
            owned: m.owned.as_ref().is_some_and(|o| is_skin_owned(s, &o.sets)),
            watched: false,
            discount: None,
            price: price_tag(m.prices.get(&s.id), 13.0).into_any_element(),
            clips: sv_shared::collection::level_videos(s),
            on_open: Some(click(move |w, cx| _ = shell.update(cx, |s, cx| s.open_skin(OpenSkin { skin: skin.clone(), ctx: SkinContext::default() }, w, cx)))),
        }
        .into_any_element()
    }

    fn extra(&self, k: ExtraKind, n: usize, width: f32, height: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let i = extras(m, k)[n].clone();
        let mine = m.owned.as_ref().and_then(|o| o.extras.get(&k)).is_some_and(|o| extra_owned(&i, o));
        let source = if k == ExtraKind::Card { i.large.clone().or(i.icon.clone()) } else { i.icon.clone() };
        let (w, h) = (width - 32.0, height - 32.0 - 34.0);
        let picture = if k == ExtraKind::Title { None } else { art(&source.into_iter().collect::<Vec<_>>(), w, h, Look::Render, 0.0, 1.0, 0.0, window, cx) };
        div()
            .id(ElementId::Name(i.id.clone().into()))
            .flex()
            .flex_col()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(22.0))
            .bg(SURFACE)
            .border_1()
            .border_color(white(0.06))
            .hover(|s| s.border_color(white(0.16)))
            .child(match k {
                ExtraKind::Title => div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .p(px(16.0))
                    .child(div().w_full().text_center().line_clamp(2).t_head(20.0).text_color(INK).child(i.text.clone().unwrap_or_default())),
                _ => div().relative().m(px(16.0)).w(px(w)).h(px(h)).children(picture),
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(16.0))
                    .pb(px(14.0))
                    .child(div().flex_1().min_w_0().truncate().t_sm().medium().text_color(INK).child(i.name))
                    .when(i.anim.is_some(), |d| d.child(div().id("anim").flex_none().child(icon("sparkle-fill", 13.0, FAINT)).tooltip(tooltip("Animated"))))
                    .when(mine, |d| d.child(owned_mark(20.0))),
            )
            .into_any_element()
    }
}

crate::shell::page!(Collection, |s| s.tab);

impl Render for Collection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let win = window.viewport_size();
        let side = if win.width >= px(1280.0) { 40.0 } else { 24.0 };
        let l = self.lists.clone();
        let m = self.model.read(cx);
        let (connected, known, error) = (m.is_connected(), m.owned.is_some(), m.owned_error.clone());
        let (status, catalog_error, empty) = (m.catalog.status, m.catalog.error.clone(), m.catalog.skins.is_empty());
        let under = match (&error, connected, known) {
            (Some(e), ..) => div().text_color(LOSS).child(e.clone()),
            (_, false, false) => div().child("The full catalog works without signing in. Start the Riot Client to see what you own."),
            (_, true, false) => div().child("Checking what you own…"),
            _ => div(),
        };
        // A copy from the last quarter of an hour is simply the answer, unless asking again failed.
        let now = m.backend.time.wall_ms();
        let saved = m.owned.as_ref().map(|o| o.at).filter(|&at| at > 0 && (now - at >= 15 * 60_000 || error.is_some()));
        let [n] = glide(("owned-count", self.tab), [l.owned as f32], 700, window, cx);
        let me = cx.entity();
        let header = div()
            .flex_none()
            .pl(px(side))
            .pr(px(side + GUTTER))
            .pt(px(24.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(32.0))
                    .child(
                        div()
                            .child(div().t_page(win.width).text_color(INK).child(TITLES[self.tab]))
                            .children(saved.map(|at| saved_note(at, now)))
                            .child(div().mt(px(6.0)).h(px(20.0)).t_sm().text_color(MUTED).child(under)),
                    )
                    .when(known, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .child(
                                    div()
                                        .flex()
                                        .items_end()
                                        .gap(px(6.0))
                                        .child(div().t_num((f32::from(win.width) * 0.011 + 13.0).clamp(26.0, 34.0)).text_color(INK).child(fmt_num(n.round() as i64)))
                                        .child(div().mb(px(3.0)).t_num(16.0).text_color(FAINT).child(format!("of {}", fmt_num(l.total as i64)))),
                                )
                                .child(div().mt(px(6.0)).t_xs().tabular().text_color(MUTED).child(if l.owned_vp > 0 { format!("owned · {} VP", fmt_num(l.owned_vp)) } else { "owned".into() })),
                        )
                    }),
            )
            .child(
                div()
                    .mt(px(24.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(segmented("kinds", ["Skins", "Buddies", "Sprays", "Cards", "Titles"], self.tab, move |i, _, cx| me.update(cx, |s, cx| s.show(i, cx))))
                    .child(
                        div()
                            .flex()
                            .h(px(36.0))
                            .w(px(224.0))
                            .items_center()
                            .rounded_full()
                            .bg(white(0.08))
                            .pl(px(14.0))
                            .pr(px(8.0))
                            .gap(px(8.0))
                            .child(icon("magnifying-glass-bold", 15.0, FAINT))
                            .child(div().flex_1().t_sm().text_color(INK).reached().child(Input::new(&self.search).text_size(px(13.0)).px_0().appearance(false).cleanable(true))),
                    ),
            )
            .child(self.toolbar(window, cx));

        let kind = KINDS[self.tab];
        let (min, row, gap) = match kind {
            None => (236.0, 284.0, 22.0),
            Some(ExtraKind::Card) => (170.0, 340.0, 20.0),
            Some(ExtraKind::Title) => (260.0, 112.0, 20.0),
            Some(_) => (190.0, 200.0, 20.0),
        };
        let view = self.scroll.view().size;
        let width = f32::from(if view.width > px(0.0) { view.width } else { win.width - px(236.0) }) - side * 2.0 - GUTTER * 2.0;
        let height = f32::from(if view.height > px(0.0) { view.height } else { win.height });
        let cols = (((width + gap) / (min + gap)).floor() as usize).max(1);
        let col = ((width - gap * (cols - 1) as f32) / cols as f32).floor();
        let stride = row + gap;
        let count = l.shown.len().div_ceil(cols);
        let top = self.scroll.top();
        // One row ahead in each direction, so a picture is on its way before its row is.
        let first = ((top / stride).floor() as usize).saturating_sub(1);
        let last = (((top + height) / stride).ceil() as usize + 1).min(count);
        let mut cells = Vec::new();
        for r in first..last {
            for c in 0..cols {
                let Some(n) = l.shown.get(r * cols + c) else { break };
                let cell = match kind {
                    None => self.skin(*n, col, row, cx),
                    Some(k) => self.extra(k, *n, col, row, window, cx),
                };
                cells.push(div().absolute().left(px(side + c as f32 * (col + gap))).top(px(r as f32 * stride)).child(cell));
            }
        }
        let filtered = self.filter != SkinFilter { sort: self.filter.sort, ..Default::default() };
        let body = if empty && status == CatalogStatus::Error {
            div().px(px(side)).child(error_note(format!("The catalog could not be loaded: {}", catalog_error.unwrap_or_default()))).into_any_element()
        } else if empty {
            div().flex().flex_wrap().gap(px(24.0)).px(px(side)).children((0..8).map(|i| div().w(px(col)).h(px(290.0)).child(skeleton(("skin", i as usize), 22.0)))).into_any_element()
        } else if l.shown.is_empty() {
            div()
                .mt(px(64.0))
                .flex()
                .flex_col()
                .items_center()
                .child(icon("magnifying-glass-regular", 30.0, FAINT))
                .child(div().mt(px(12.0)).t_head(20.0).text_color(INK).child("Nothing matches"))
                .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(if filtered { "Try a different search or clear the filters." } else { "There is nothing in this list yet." }))
                .when(filtered, |d| {
                    let me = cx.entity();
                    d.child(div().mt(px(16.0)).child(btn("clear", "Clear filters").on_click(move |w, cx| {
                        me.update(cx, |s, cx| {
                            s.filter = SkinFilter { sort: s.filter.sort, ..Default::default() };
                            s.set_search("", w, cx);
                        })
                    })))
                })
                .into_any_element()
        } else {
            div().relative().w_full().h(px(count as f32 * stride - gap + 40.0)).children(cells).into_any_element()
        };
        let bar = self.scroll.bar();
        div().flex().flex_col().size_full().child(header).child(
            div()
                .relative()
                .mt(px(16.0))
                .flex_1()
                .min_h_0()
                .child(
                    div().id("grid").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
                        div()
                            .min_h_full()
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
                            .child(body),
                    ),
                )
                .children(bar),
        )
    }
}
