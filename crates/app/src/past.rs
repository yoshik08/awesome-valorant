//! Every bundle and every store seen so far (`screens/StoreArchive.tsx`): past bundles with their prices, and a calendar.

use crate::backend::Model;
use crate::modal::{self, Frame};
use crate::pictures::Look;
use crate::shell::{OpenSkin, Shell, SkinContext};
use crate::theme::white;
use crate::theme::*;
use crate::thumb::{previewed, thumb, tint_of};
use crate::ui::*;
use crate::when;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;
use sv_shared::archive::*;
use sv_shared::format::fmt_num;
use sv_shared::types::{Catalog, CatalogExtra};

/// "Dec 29"
pub fn short_day(date: &str) -> String {
    let (_, m, d) = parts(date);
    format!("{} {d}", when::month(m as u16))
}

const WEEK: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn long_day(date: &str) -> String {
    let (y, m, d) = parts(date);
    format!("{}, {} {d}, {y}", WEEK[weekday(date) as usize], MONTHS[(m - 1).clamp(0, 11) as usize])
}

fn vp(n: Option<i64>, size: f32) -> Div {
    match n.filter(|n| *n > 0) {
        Some(n) => div()
            .flex()
            .items_end()
            .gap(px(4.0))
            .whitespace_nowrap()
            .child(div().t_num(size).text_color(INK).child(fmt_num(n)))
            .child(div().mb(beside(size, 11.0, 14.0)).t_2xs().semibold().text_color(FAINT).child("VP")),
        None => div().t_sm().text_color(FAINT).child("–"),
    }
}

fn empty(text: &'static str) -> Div {
    div().rounded(px(28.0)).bg(SURFACE).border_1().border_color(white(0.06)).px(px(32.0)).py(px(64.0)).text_center().t_sm().text_color(MUTED).child(text)
}

pub struct Past {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    /// What the lists were made from; made again when it changes.
    made: Option<(Arc<Catalog>, Arc<Vec<ShopDay>>)>,
    /// Which list an extra is in, and where.
    extras: HashMap<String, (u8, u32)>,
    days: Arc<Vec<ShopDay>>,
    account: Option<String>,
    date: String,
    search: Entity<InputState>,
    grid: FocusHandle,
    /// The calendar; otherwise past bundles.
    pub calendar: bool,
    pub width: f32,
    /// What is on screen of the page this is in, from its top.
    pub seen: (f32, f32),
    _subs: Vec<Subscription>,
}

fn lists(c: &Catalog) -> [&[CatalogExtra]; 4] {
    [&c.buddies, &c.sprays, &c.cards, &c.titles]
}

impl Past {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find a skin"));
        let subs = vec![cx.observe(&model, |_, _, cx| cx.notify()), cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())];
        let date = shop_date_at(model.read(cx).backend.time.wall_ms());
        Self {
            model,
            shell,
            made: None,
            extras: HashMap::new(),
            days: Arc::default(),
            account: None,
            date,
            search,
            grid: cx.focus_handle().tab_stop(true),
            calendar: false,
            width: 0.0,
            seen: (0.0, 0.0),
            _subs: subs,
        }
    }

    fn refresh(&mut self, cx: &App) {
        let m = self.model.read(cx);
        if self.made.as_ref().is_some_and(|(c, d)| Arc::ptr_eq(c, &m.catalog) && Arc::ptr_eq(d, &m.days)) {
            return;
        }
        let c = &m.catalog;
        self.extras = lists(c).iter().zip(0u8..).flat_map(|(l, n)| l.iter().zip(0u32..).flat_map(move |(x, i)| x.own_ids.iter().map(move |id| (id.clone(), (n, i))))).collect();
        self.days = Arc::new(resolve(m.days.iter().cloned(), &c.skins, &m.skin_at));
        self.made = Some((c.clone(), m.days.clone()));
    }

    /// Every captured store this skin was in, all accounts together.
    pub fn sighting(&mut self, skin: &str, cx: &App) -> Option<Sighting> {
        self.refresh(cx);
        sightings(&self.days.iter().collect::<Vec<_>>(), true).into_iter().find(|s| s.skin_id == skin)
    }

    #[cfg(feature = "shots")]
    pub fn summary(&self, cx: &App) -> String {
        format!("{} bundles, {} days, {} watched", self.model.read(cx).bundles.len(), self.days.len(), self.model.read(cx).watch.len())
    }

    fn open_skin(&self, skin: &str, price: Option<i64>, base: Option<i64>, off: Option<i64>, source: String) -> Click {
        let (shell, skin) = (self.shell.clone(), skin.to_owned());
        click(move |w, cx| {
            let ctx = SkinContext { price: price.filter(|p| *p > 0), base_price: base, discount: off, source: Some(source.clone().into()), past: true, start: None };
            _ = shell.update(cx, |s, cx| s.open_skin(OpenSkin { skin: skin.clone(), ctx }, w, cx));
        })
    }

    fn bundle(&self, b: &ArchivedBundle, now: i64, columns: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let (c, at) = (m.catalog.clone(), m.skin_at.clone());
        let name = b.name.clone().unwrap_or(UNNAMED.into());
        let here = b.ends_at.is_some_and(|e| e > now);
        let (first, last) = (shop_date_at(b.first_seen), shop_date_at(b.last_seen));
        let mut when = format!("Seen {}", short_day(&first));
        if last != first {
            when += &format!(" – {}", short_day(&last));
        }
        if let Some(e) = b.ends_at {
            when += &format!(" · {} {}", if here { "ends" } else { "ended" }, short_day(&shop_date_at(e)));
        }
        if !b.seen_by.is_empty() {
            when += &format!(" · {}", b.seen_by.join(", "));
        }
        let cover = b.icon.as_ref().and_then(|i| art(std::slice::from_ref(i), 144.0, 80.0, Look::Cover, 16.0, 1.0, 0.0, window, cx));
        let head = div()
            .flex()
            .items_center()
            .gap(px(20.0))
            .p(px(20.0))
            .child(div().relative().w(px(144.0)).h(px(80.0)).flex_none().rounded(px(16.0)).bg(white(0.04)).children(cover))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().min_w_0().truncate().t_title(20.0).text_color(INK).child(name.clone()))
                            .when(here, |d| d.child(div().flex_none().rounded_full().bg(alpha(WIN, 0.14)).px(px(8.0)).py(px(2.0)).t_2xs().semibold().text_color(WIN).child("In the store"))),
                    )
                    .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(when)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_end()
                    .child(vp(b.total, 22.0))
                    .children(b.total_base.filter(|t| Some(*t) != b.total).map(|t| div().t_sm().tabular().line_through().text_color(FAINT).child(fmt_num(t))))
                    .children(b.discount_percent.filter(|d| *d > 0).map(|d| div().t_xs().text_color(MUTED).child(format!("−{d}%")))),
            );
        let w = ((self.width - 2.0 - (columns - 1) as f32) / columns as f32).floor();
        let size = (w - 24.0, 96.0);
        let mut cells = Vec::new();
        let wide = self.width.floor() - 2.0 - (columns - 1) as f32 * (w + 1.0);
        // GPUI cuts off at a straight edge, not at the panel's round corners.
        let bottom = b.items.len().saturating_sub(1) / columns * columns;
        for (nth, i) in b.items.iter().enumerate() {
            let skin = (i.kind == "skin").then(|| i.skin_id.as_ref().and_then(|s| at.get(s)).or_else(|| at.get(&i.item_id)).map(|n| &c.skins[*n])).flatten();
            let extra = self.extras.get(&i.item_id).filter(|_| skin.is_none()).and_then(|(l, n)| lists(&c)[usize::from(*l)].get(*n as usize));
            let id = ElementId::Name(format!("past-{}-{}", b.id, i.item_id).into());
            let label = skin.map(|s| s.name.clone()).or_else(|| extra.map(|e| e.name.clone())).unwrap_or(title_case(&i.kind));
            let price = i.discounted_price.or(i.base_price);
            let cell = div()
                .id(id.clone())
                // The last one takes what rounding left over, so no second line shows beside it.
                .w(px(if nth % columns == columns - 1 { wide } else { w }))
                .bg(SURFACE)
                .when(nth == bottom, |d| d.rounded_bl(px(19.0)))
                .when(nth + 1 == bottom + columns, |d| d.rounded_br(px(19.0)))
                .p(px(12.0))
                .child(thumb(skin.map(|_| &id), skin, extra.and_then(|e| e.icon.as_ref()), tint_of(&c, skin, 0.12), size, 12.0, window, cx))
                .child(div().mt(px(8.0)).truncate().t_sm().text_color(INK).child(label))
                .child(
                    div()
                        .mt(px(2.0))
                        .flex()
                        .items_end()
                        .gap(px(8.0))
                        .child(vp(price, 13.0))
                        .children(i.base_price.filter(|b| i.discounted_price.is_some_and(|d| d != *b)).map(|b| div().t_xs().tabular().line_through().text_color(FAINT).child(fmt_num(b))))
                        .child(div().ml_auto().t_2xs().text_color(FAINT).child(title_case(&i.kind))),
                );
            cells.push(match skin {
                Some(s) => {
                    let open = self.open_skin(&s.id, i.discounted_price, i.base_price, None, format!("Bundle: {name}"));
                    previewed(cell, id, skin, size, window).hover(|s| s.bg(rgb(0x141416))).press(move |_, w, cx| open(w, cx))
                }
                None => cell,
            });
        }
        let short = (columns - b.items.len() % columns) % columns;
        panel().overflow_hidden().child(head).child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(1.0))
                .border_t_1()
                .border_color(white(0.07))
                .rounded_b(px(19.0))
                .bg(white(0.07))
                .children(cells)
                .when(short > 0, |d| d.child(div().flex_1().bg(SURFACE).rounded_br(px(19.0)))),
        )
    }

    fn bundles(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let (all, now) = (m.bundles.clone(), m.backend.time.wall_ms());
        if all.is_empty() {
            return empty("No bundles seen yet. Every featured bundle in any signed-in account’s store is kept here, with exact prices, after it leaves the store.");
        }
        let columns = (((self.width + 1.0) / 191.0).floor() as usize).max(1);
        // Only what is near the screen is drawn: this list never stops growing.
        let mut y = 0.0;
        let mut out = Vec::new();
        for b in all.iter() {
            let rows = b.items.len().div_ceil(columns).max(1) as f32;
            let h = 123.0 + rows * 162.0 + (rows - 1.0);
            let near = y + h > self.seen.0 - 500.0 && y < self.seen.1 + 500.0;
            out.push(if near { self.bundle(b, now, columns, window, cx).h(px(h)) } else { panel().h(px(h)) });
            y += h + 20.0;
        }
        div().flex().flex_col().gap(px(20.0)).children(out).child(div().t_xs().text_color(FAINT).child("A bundle is kept when Awesome Valorant runs signed in at least once while it is in the store."))
    }

    fn turn_to(&mut self, date: String, cx: &mut Context<Self>) {
        self.date = date;
        cx.notify();
    }

    fn accounts(&self, cx: &App) -> Vec<(String, String)> {
        let me = self.model.read(cx).whose();
        let mut all: Vec<(String, String)> = Vec::new();
        for d in self.days.iter() {
            match all.iter_mut().find(|a| a.0 == d.account) {
                Some(a) => {
                    if let Some(l) = &d.label {
                        a.1.clone_from(l);
                    }
                }
                None => all.push((d.account.clone(), d.label.clone().unwrap_or_else(|| d.account.chars().take(8).collect()))),
            }
        }
        all.sort_by_key(|a| Some(&a.0) != me.as_ref());
        all
    }

    fn mine(&self, cx: &App) -> Vec<&ShopDay> {
        let all = self.accounts(cx);
        let who = self.account.as_ref().filter(|a| all.iter().any(|x| x.0 == **a)).or(all.first().map(|a| &a.0));
        self.days.iter().filter(|d| Some(&d.account) == who).collect()
    }

    fn open_day(&mut self, date: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.grid.focus(window, cx);
        self.date = date.into();
        cx.notify();
        let Some(day) = self.mine(cx).into_iter().find(|d| d.date == date).cloned() else { return };
        let (model, shell, focus) = (self.model.clone(), self.shell.clone(), cx.focus_handle());
        let keys = focus.clone();
        let view = cx.new(|_| DaySheet { model, shell, day, focus, since: Instant::now() });
        _ = self.shell.update(cx, |s, cx| s.open_over(view.into(), &keys, window, cx));
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (y, m, _) = parts(&self.date);
        let to = match e.keystroke.key.as_str() {
            "left" => add_days(&self.date, -1),
            "right" => add_days(&self.date, 1),
            "up" => add_days(&self.date, -7),
            "down" => add_days(&self.date, 7),
            "pageup" => add_months(&self.date, -1),
            "pagedown" => add_months(&self.date, 1),
            "home" => iso(y, m, 1),
            "end" => iso(y, m, days_in(y, m)),
            "enter" | "space" => {
                cx.stop_propagation();
                let d = self.date.clone();
                return self.open_day(&d, window, cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        self.turn_to(to, cx);
    }

    fn calendar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        if self.days.is_empty() {
            return empty("No stores seen yet. Every daily store and Night Market is saved from now on, for every account.");
        }
        let accounts = self.accounts(cx);
        let days = self.mine(cx);
        let m = self.model.read(cx);
        let (c, at, watch) = (m.catalog.clone(), m.skin_at.clone(), m.watch.clone());
        let today = shop_date_at(m.backend.time.wall_ms());
        let skin = |id: &str| at.get(id).map(|n| &c.skins[*n]);
        let numbers = stats(&days, &watch);

        let q = self.search.read(cx).value().trim().to_lowercase();
        let mut found: Vec<(Sighting, String)> = Vec::new();
        if q.chars().count() >= 2 {
            found = sightings(&days, true).into_iter().filter_map(|s| skin(&s.skin_id).map(|k| k.name.clone()).filter(|n| n.to_lowercase().contains(&q)).map(|n| (s, n))).collect();
            found.sort_by_key(|f| std::cmp::Reverse(f.0.count));
            found.truncate(6);
        }
        let hits: HashSet<&String> = found.iter().flat_map(|f| &f.0.dates).collect();
        let who = days.first().map(|d| d.account.clone());
        let picked = accounts.iter().position(|a| Some(&a.0) == who.as_ref()).unwrap_or(0);
        let (ids, labels): (Vec<String>, Vec<String>) = accounts.into_iter().unzip();
        let choose = me.clone();
        let top = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .when(ids.len() > 1, |d| {
                d.child(
                    segmented("calendar-account", labels, picked, move |i, _, cx| {
                        choose.update(cx, |s, cx| {
                            s.account = ids.get(i).cloned();
                            cx.notify();
                        })
                    })
                    .small(),
                )
            })
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .h(px(36.0))
                    .w(px(240.0))
                    .items_center()
                    .gap(px(8.0))
                    .rounded_full()
                    .bg(white(0.08))
                    .px(px(14.0))
                    .child(icon("magnifying-glass-regular", 14.0, FAINT))
                    .reached()
                    .child(Input::new(&self.search).text_size(px(13.0)).px_0().appearance(false)),
            );
        let chips: Vec<_> = found
            .iter()
            .enumerate()
            .map(|(i, (s, name))| {
                let (last, me) = (s.last.clone(), me.clone());
                div()
                    .id(("found", i))
                    .flex()
                    .gap(px(4.0))
                    .rounded_full()
                    .bg(white(0.08))
                    .px(px(12.0))
                    .py(px(6.0))
                    .t_xs()
                    .text_color(INK)
                    .hover(|s| s.bg(white(0.14)))
                    .child(name.clone())
                    .child(div().text_color(MUTED).child(format!("· {} · last {}", s.text(), short_day(&s.last))))
                    .press(move |_, _, cx| me.update(cx, |s, cx| s.turn_to(last.clone(), cx)))
            })
            .collect();
        let none = q.chars().count() >= 2 && found.is_empty();
        let nights = numbers.night_markets;
        let top_skin = numbers.most_repeated.as_ref().and_then(|s| Some(format!("{} · {}×", skin(&s.skin_id)?.name, s.count)));
        let boxes = [
            ("Days captured", format!("{}{}", numbers.captured, if nights > 0 { format!(" · {nights} Night Market{}", if nights == 1 { "" } else { "s" }) } else { String::new() })),
            ("Most repeated in the daily store", top_skin.unwrap_or("–".into())),
            ("Highest-value day", numbers.best.as_ref().map_or("–".into(), |(d, n)| format!("{} · {} VP", short_day(d), fmt_num(*n)))),
            ("Watchlist days", numbers.watch_days.to_string()),
        ]
        .map(|(k, v)| {
            div()
                .flex_1()
                .min_w_0()
                .rounded(px(16.0))
                .bg(white(0.04))
                .px(px(16.0))
                .py(px(12.0))
                .child(div().t_xs().text_color(FAINT).child(k))
                .child(div().mt(px(4.0)).truncate().t_sm().medium().text_color(INK).child(v))
        });

        let (y, month, _) = parts(&self.date);
        let lead = weekday(&iso(y, month, 1));
        let count = days_in(y, month);
        let by_date: HashMap<&str, &ShopDay> = days.iter().map(|d| (d.date.as_str(), *d)).collect();
        const GAP: f32 = 6.0;
        let w = ((self.width - 42.0 - GAP * 6.0) / 7.0).floor();
        let small = (((w - 12.0 - 4.0) / 2.0).floor(), 26.0);
        let focused = self.grid.contains_focused(window, cx);
        let mut cells = Vec::new();
        for n in 0..(lead + count + 6) / 7 * 7 {
            let d = n - lead + 1;
            if d < 1 || d > count {
                cells.push(div().id(("pad", n as usize)).w(px(w)).h(px(104.0)));
                continue;
            }
            let date = iso(y, month, d);
            let day = by_date.get(date.as_str()).copied();
            let (now, hit) = (date == today, hits.contains(&date));
            let star = day.is_some_and(|d| d.has_any(&watch));
            let head = div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(2.0))
                .child(div().t_xs().tabular().when(now, |d| d.semibold()).text_color(if now { INK } else { MUTED }).child(d.to_string()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .when(day.is_some_and(ShopDay::has_night), |d| d.child(icon("sparkle-fill", 11.0, DEF)))
                        .when(star, |d| d.child(icon("star-fill", 11.0, WARN))),
                );
            let body = match day {
                None => div().flex().flex_1().items_center().justify_center().text_color(alpha(FAINT, 0.5)).child("–"),
                Some(day) => {
                    let mut four = Vec::new();
                    for i in day.daily.iter().take(4) {
                        let s = skin(&i.level_id);
                        four.push(thumb(None, s, None, tint_of(&c, s, 0.2), small, 6.0, window, cx));
                    }
                    div()
                        .child(div().mt(px(4.0)).flex().flex_wrap().gap(px(4.0)).children(four))
                        .child(div().mt(px(4.0)).px(px(2.0)).t_2xs().tabular().text_color(MUTED).child(format!("{} VP", fmt_num(day.total()))))
                }
            };
            let border = if hit {
                alpha(DEF, 0.7)
            } else if focused && date == self.date {
                white(0.7)
            } else if now {
                white(0.5)
            } else {
                CLEAR
            };
            let (known, open) = (day.is_some(), me.clone());
            cells.push(
                div()
                    .id(ElementId::Name(date.clone().into()))
                    .flex()
                    .flex_col()
                    .w(px(w))
                    .h(px(104.0))
                    .overflow_hidden()
                    .rounded(px(12.0))
                    .p(px(5.0))
                    .border_1()
                    .border_color(border)
                    .bg(white(if hit {
                        0.1
                    } else if known {
                        0.04
                    } else {
                        0.015
                    }))
                    .when(!hits.is_empty() && !hit, |d| d.opacity(0.35))
                    .when(known, |d| d.hover(|s| s.bg(white(0.08))))
                    .child(head)
                    .child(body)
                    .press(move |_, w, cx| open.update(cx, |s, cx| s.open_day(&date, w, cx))),
            );
        }
        let turn = |id: &'static str, name: &'static str, tip: &'static str, by: i64| {
            let me = me.clone();
            round_button(id, name, 14.0, tip, Some(click(move |_, cx| me.update(cx, |s, cx| s.turn_to(add_months(&s.date, by), cx))))).size(px(32.0))
        };
        let back = me.clone();
        let month_panel = panel()
            .p(px(20.0))
            .child(
                div().mb(px(16.0)).flex().items_center().justify_between().child(div().t_head(18.0).text_color(INK).child(format!("{} {y}", MONTHS[(month - 1).clamp(0, 11) as usize]))).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(turn("month-back", "caret-left-bold", "Previous month", -1))
                        .child(btn("today", "Today").small().on_click(move |_, cx| back.update(cx, |s, cx| s.turn_to(today.clone(), cx))))
                        .child(turn("month-next", "caret-right-bold", "Next month", 1)),
                ),
            )
            .child(div().mb(px(6.0)).flex().gap(px(GAP)).children(WEEK.map(|d| div().w(px(w)).text_center().t_2xs().text_color(FAINT).child(&d[..3]))))
            .child(div().id("calendar").track_focus(&self.grid).on_key_down(cx.listener(Self::on_key)).flex().flex_wrap().gap(px(GAP)).children(cells))
            .child(
                div()
                    .mt(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .t_2xs()
                    .text_color(FAINT)
                    .child(div().flex().items_center().gap(px(4.0)).child(icon("sparkle-fill", 11.0, DEF)).child("Night Market"))
                    .child(div().flex().items_center().gap(px(4.0)).child(icon("star-fill", 11.0, WARN)).child("Watchlist skin"))
                    .child("– not captured")
                    .child(div().ml_auto().child("Arrow keys move between days, Page Up / Down between months")),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(top)
            .when(!chips.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(8.0)).children(chips)))
            .when(none, |d| d.child(div().t_xs().text_color(FAINT).child(format!("No captured store had a skin matching “{q}”."))))
            .child(div().flex().gap(px(16.0)).children(boxes))
            .child(month_panel)
    }
}

impl Render for Past {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        if self.calendar { self.calendar(window, cx) } else { self.bundles(window, cx) }
    }
}

/// One day's store, over the window.
struct DaySheet {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    day: ShopDay,
    focus: FocusHandle,
    since: Instant,
}

impl Render for DaySheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let (c, at, owned) = (m.catalog.clone(), m.skin_at.clone(), m.owned.clone());
        let mut row = |i: &DayItem, n: usize, night: bool, cx: &mut Context<Self>| {
            let skin = at.get(&i.level_id).map(|n| &c.skins[*n]);
            let id = ElementId::Name(format!("day-{night}-{n}-{}", i.level_id).into());
            let size = (114.0, 64.0);
            let picture = thumb(skin.map(|_| &id), skin, None, tint_of(&c, skin, 0.14), size, 6.0, window, cx);
            let mine = owned.as_ref().map(|o| o.sets.levels.contains(&i.level_id));
            let d =
                div()
                    .id(id.clone())
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .rounded(px(16.0))
                    .p(px(8.0))
                    .child(picture)
                    .child(div().min_w_0().flex_1().child(div().truncate().t_base().text_color(INK).child(skin.map_or("Unknown skin".into(), |s| s.name.clone()))).children(mine.map(|yes| {
                        let d = div().mt(px(2.0)).flex().items_center().gap(px(4.0)).t_xs();
                        if yes { d.text_color(WIN).child(icon("check-bold", 12.0, WIN)).child("You own it") } else { d.text_color(FAINT).child("Not owned") }
                    })))
                    .child(div().flex().flex_col().items_end().child(vp(Some(i.vp), 15.0)).children(i.base_vp.filter(|_| night).map(|b| {
                        div().flex().gap(px(4.0)).t_xs().tabular().text_color(FAINT).child(div().line_through().child(fmt_num(b))).child(format!("· −{}%", i.discount_percent.unwrap_or(0)))
                    })));
            let Some(s) = skin else { return d };
            let (shell, skin_id) = (self.shell.clone(), s.id.clone());
            let ctx = SkinContext {
                price: Some(i.vp).filter(|p| *p > 0),
                base_price: i.base_vp,
                discount: i.discount_percent,
                source: Some(format!("{} · {}", if night { "Night Market" } else { "Daily Store" }, short_day(&self.day.date)).into()),
                past: true,
                start: None,
            };
            previewed(d, id, skin, size, window)
                .hover(|s| s.bg(white(0.04)))
                .press(move |_, w, cx| _ = shell.update(cx, |s, cx| s.open_skin(OpenSkin { skin: skin_id.clone(), ctx: ctx.clone() }, w, cx)))
        };
        let day = self.day.clone();
        let daily: Vec<_> = day.daily.iter().enumerate().map(|(n, i)| row(i, n, false, cx)).collect();
        let night: Vec<_> = day.night.iter().flatten().enumerate().map(|(n, i)| row(i, n, true, cx)).collect();
        let sub = div()
            .flex()
            .gap(px(4.0))
            .child(format!("{} · daily total", day.label.as_deref().unwrap_or("Account")))
            .child(div().tabular().text_color(INK).child(format!("{} VP", fmt_num(day.total()))));
        let body =
            div().p(px(24.0)).child(modal::title(long_day(&day.date), sub, self.shell.clone()).mb(px(16.0))).child(div().flex().flex_col().gap(px(4.0)).children(daily)).when(!night.is_empty(), |d| {
                d.child(div().mt(px(20.0)).mb(px(8.0)).flex().items_center().gap(px(8.0)).child(icon("sparkle-fill", 15.0, DEF)).child(div().t_head(15.0).text_color(INK).child("Night Market")))
                    .child(div().flex().flex_col().gap(px(4.0)).children(night))
            });
        Frame { id: "day-sheet", focus: self.focus.clone(), since: self.since, width: 620.0, shell: self.shell.clone() }.show(body, |_, _, _| {}, window, cx)
    }
}
