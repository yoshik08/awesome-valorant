//! What VALORANT has cost (`screens/Spending.tsx`): payments from Riot's own purchase history, pasted or added by hand,
//! totals in rupees, and a rule of thumb for the account's worth.

use crate::backend::{Level, Model};
use crate::date_field::date_field;
use crate::load::{self, Load};
use crate::modal::{self, Frame};
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Instant;
use sv_core::spending::{SpendingService, SpendingView, ZONE};
use sv_shared::archive::iso;
use sv_shared::format::fmt_num;
use sv_shared::pricing::PriceQuote;
use sv_shared::spending::{self, CURRENCY, PACK, PER_VP, Purchase, Source, account_value, method_label, money, summarize};

const CURRENCIES: [&str; 16] = ["INR", "USD", "EUR", "GBP", "CAD", "AUD", "SGD", "PHP", "IDR", "MYR", "THB", "JPY", "KRW", "BRL", "TRY", "MXN"];
/// Riot's list is read again on opening the tab when it is older than this.
const STALE_MS: i64 = 6 * 3_600_000;

pub struct Spending {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    view: Load<SpendingView>,
    /// The purchases' number this was read at, and for whom.
    at: (u64, Option<String>),
    asked: bool,
    date: Option<String>,
    vp: Entity<InputState>,
    amount: Entity<InputState>,
    currency: usize,
    menu: Option<Instant>,
    passes: Option<Entity<InputState>>,
    clearing: bool,
    pub width: f32,
    fetch: Task<()>,
    _sub: Subscription,
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', "").parse().ok().filter(|n: &f64| n.is_finite())
}

fn field(input: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .h(px(36.0))
        .items_center()
        .rounded_full()
        .bg(white(0.08))
        .px(px(14.0))
        .t_sm()
        .text_color(INK)
        .reached()
        .child(Input::new(input).text_size(px(13.0)).px_0().appearance(false))
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

impl Spending {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let (vp, amount) = (input("VP (e.g. 1000)"), input("Paid (optional)"));
        let _sub = cx.observe(&model, |s: &mut Self, _, cx| {
            if s.view.v.is_some() || s.view.busy {
                s.look(cx);
            }
            cx.notify();
        });
        Self {
            model,
            shell,
            view: Load::default(),
            at: (0, None),
            asked: false,
            date: None,
            vp,
            amount,
            currency: 0,
            menu: None,
            passes: None,
            clearing: false,
            width: 0.0,
            fetch: Task::ready(()),
            _sub,
        }
    }

    /// The tab was opened.
    pub fn enter(&mut self, cx: &mut Context<Self>) {
        self.asked = false;
        if self.date.is_none() {
            let (y, m, d) = (ZONE.date)(self.model.read(cx).backend.time.wall_ms());
            self.date = Some(iso(y, m, d));
        }
        self.at = (u64::MAX, None);
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        let now = (m.spending, m.session.as_ref().and_then(|s| s.puuid.clone()));
        if self.at == now {
            return;
        }
        if self.at.1 != now.1 {
            self.asked = false;
        }
        self.at = now;
        let b = m.backend.clone();
        load::into(
            b,
            self,
            cx,
            |s| &mut s.view,
            |b, show| async move {
                show(b.spending.view().await);
                Ok(())
            },
        );
    }

    /// `quiet`: opening the tab; what went wrong stays on its line instead of popping up.
    fn fetch(&mut self, quiet: bool, visible: bool, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let job = b.rt.spawn({
            let b = b.clone();
            async move { b.spending.fetch(visible).await }
        });
        self.fetch = cx.spawn(async move |_, _| match job.await {
            Ok(Ok(())) if !quiet => b.toast(Level::Info, "Purchase history read from Riot"),
            Ok(Err(e)) if !quiet => b.toast(Level::Error, e),
            _ => {}
        });
    }

    /// Something the service answers at once.
    fn act(&self, r: Result<(), String>, cx: &App) {
        if let Err(e) = r {
            self.model.read(cx).backend.toast(Level::Error, e);
        }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = |i: &Entity<InputState>| i.read(cx).value().trim().to_owned();
        let (date, vp, amount) = (self.date.clone().unwrap_or_default(), read(&self.vp), read(&self.amount));
        // Noon: the same day wherever it is looked at.
        let at = spending::parse_date(&date, false, &ZONE).map(|t| t + 12 * 3_600_000);
        let amount = if amount.is_empty() { Ok(None) } else { number(&amount).map(Some).ok_or("The amount isn’t a number") };
        let r = match (at, number(&vp), amount) {
            (None, ..) => Err("Pick a date first".into()),
            (_, None, _) => Err("Needs a VP amount".into()),
            (_, _, Err(e)) => Err(e.into()),
            (Some(at), Some(vp), Ok(a)) => self.model.read(cx).backend.spending.add(at, vp.round() as i64, a, CURRENCIES[self.currency]),
        };
        if r.is_ok() {
            for i in [&self.vp, &self.amount] {
                i.update(cx, |i, cx| i.set_value("", window, cx));
            }
        }
        self.act(r, cx);
    }

    fn export(&self, list: &[Purchase], v: &SpendingView, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let docs = std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Documents")).unwrap_or_default();
        let picked = crate::out::save_as(&docs, "valorant-purchases.csv", cx);
        let text = format!("\u{feff}{}", spending::csv(list, &v.fx));
        cx.spawn(async move |_, _| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            match sv_core::files::write_atomic(&path, text.as_bytes()) {
                Ok(()) => b.toast(Level::Ok, "Purchases exported"),
                Err(e) => b.toast(Level::Error, format!("Not exported: {e}")),
            }
        })
        .detach();
    }

    fn paste(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (model, shell, focus) = (self.model.clone(), self.shell.clone(), cx.focus_handle());
        let keys = focus.clone();
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("Nov 14, 2026   1,000 VP   $9.99\n2026-10-02   5,350 VP   ₹3,999"));
        let view = cx.new(|_| Paste { model, shell, focus, since: Instant::now(), text, day_first: false, found: None });
        _ = self.shell.update(cx, |s, cx| s.open_over(view.into(), &keys, window, cx));
    }

    #[cfg(feature = "shots")]
    pub fn summary(&self) -> String {
        self.view
            .v
            .as_ref()
            .map_or("nothing yet".into(), |v| format!("{} purchases, passes {:?}, rates of {}, error {:?}, fetching {}", v.purchases.len(), v.battle_passes, v.fx.date, v.error, v.fetching))
    }
    #[cfg(feature = "shots")]
    pub fn try_paste(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let rows = SpendingService::read_text(text, false);
        let (model, shell, focus) = (self.model.clone(), self.shell.clone(), cx.focus_handle());
        let keys = focus.clone();
        let text = cx.new(|cx| TextareaState::new(window, cx));
        let view = cx.new(|_| Paste { model, shell, focus, since: Instant::now(), text, day_first: false, found: Some(rows) });
        _ = self.shell.update(cx, |s, cx| s.open_over(view.into(), &keys, window, cx));
    }

    fn row(&self, p: &Purchase, v: &SpendingView, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = |s: &'static str| ElementId::Name(format!("{s}-{}", p.id).into());
        let from = match p.vp_from.as_deref() {
            Some("price-list") => "VP from the price of this pack (Riot’s VP log doesn’t go back this far)",
            Some(_) => "VP from Riot’s wallet log",
            None if p.vp == 0 => "Riot has the payment but no VP record this old, and the price isn’t a standard pack",
            None => "As you entered it",
        };
        let kind = match p.source {
            Source::Riot => p.method.as_deref().map_or("Riot", method_label).to_owned(),
            Source::Paste => "pasted".into(),
            Source::Manual => "added by hand".into(),
        };
        let foreign = p.currency.as_deref().is_some_and(|c| c != CURRENCY);
        let paid = match (p.amount.zip(p.currency.as_deref()), p.converted(&v.fx)) {
            (Some((a, c)), Some(r)) if foreign => div().flex().items_end().gap(px(6.0)).child(div().t_xs().text_color(FAINT).child(format!("{} =", money(a, c)))).child(money(r, CURRENCY)),
            (Some((a, c)), _) => div().child(money(a, c)),
            _ => div().text_color(FAINT).child(format!("≈ {}", money(p.vp as f64 * PER_VP, CURRENCY))),
        };
        let (key, refunded) = (p.id.clone(), p.is_refunded());
        let (one, two) = (cx.entity(), cx.entity());
        let gone = p.id.clone();
        div()
            .id(id("purchase"))
            .group("purchase")
            .flex()
            .items_center()
            .gap(px(16.0))
            .border_b_1()
            .border_color(white(0.06))
            .px(px(20.0))
            .py(px(8.0))
            .t_sm()
            .when(refunded, |d| d.opacity(0.45))
            .child(div().w(px(100.0)).flex_none().text_color(MUTED).child(when::date(p.at)))
            .child(
                div()
                    .id(id("vp"))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_end()
                    .gap(px(8.0))
                    .tooltip(tooltip(from))
                    .child(if p.vp > 0 { div().tabular().text_color(INK).child(format!("{} VP", fmt_num(p.vp))) } else { div().text_color(FAINT).child("VP not on record") })
                    .when(refunded, |d| d.child(div().t_2xs().semibold().text_color(LOSS).child("REFUNDED")))
                    .child(div().min_w_0().truncate().t_2xs().text_color(FAINT).child(kind)),
            )
            .child(paid.flex_none().tabular().text_color(INK))
            .child(
                div()
                    .flex()
                    .w(px(112.0))
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(px(4.0))
                    .opacity(0.0)
                    .group_hover("purchase", |s| s.opacity(1.0))
                    .child(
                        div()
                            .id(id("refund"))
                            .rounded_full()
                            .px(px(8.0))
                            .py(px(4.0))
                            .t_2xs()
                            .text_color(MUTED)
                            .hover(|s| s.bg(white(0.08)).text_color(INK))
                            .child(if refunded { "Not refunded" } else { "Refunded" })
                            .press(move |_, _, cx| one.update(cx, |s, cx| s.act(s.model.read(cx).backend.spending.set_refunded(&key, !refunded), cx))),
                    )
                    .child(
                        div()
                            .id(id("delete"))
                            .rounded_full()
                            .p(px(6.0))
                            .hover(|s| s.bg(alpha(LOSS, 0.15)))
                            .tooltip(tooltip("Delete"))
                            .child(icon("trash-regular", 13.0, FAINT))
                            .press(move |_, _, cx| two.update(cx, |s, cx| s.act(s.model.read(cx).backend.spending.remove(&gone), cx))),
                    ),
            )
    }

    fn side(&self, v: &SpendingView, by_year: &[spending::Year], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let label = |t: &'static str| div().t_xs().medium().text_color(MUTED).child(t);
        let pick = |i: usize| {
            let me = me.clone();
            click(move |_, cx| {
                me.update(cx, |s, cx| {
                    (s.currency, s.menu) = (i, None);
                    cx.notify();
                })
            })
        };
        let options = CURRENCIES.iter().enumerate().map(|(i, c)| (SharedString::from(*c), None, i == self.currency, pick(i))).collect();
        let (open, shut) = (me.clone(), me.clone());
        let currency = Select { id: "currency", label: CURRENCIES[self.currency].into(), width: 120.0, open: self.menu, options }.show(
            move |_, cx| {
                open.update(cx, |s, cx| {
                    s.menu = if s.menu.is_some() { None } else { Some(Instant::now()) };
                    cx.notify();
                })
            },
            move |_, cx| {
                shut.update(cx, |s, cx| {
                    s.menu = None;
                    cx.notify();
                })
            },
        );
        let (add, dated) = (me.clone(), me.clone());
        let form = panel()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .child(label("Add a purchase"))
            .child(date_field("bought-on", self.date.clone(), move |d, _, cx| {
                dated.update(cx, |s, cx| {
                    s.date = d;
                    cx.notify();
                })
            }))
            .child(div().flex().child(field(&self.vp)))
            .child(div().flex().gap(px(8.0)).child(field(&self.amount)).child(currency))
            .child(div().t_2xs().text_color(FAINT).child("A US VP card on an Indian account? Pick USD: it’s converted at today’s rate."))
            .child(
                btn("add-purchase", "Add")
                    .icon("plus-bold", 14.0)
                    .tone(Tone::Primary)
                    .disabled(self.vp.read(cx).value().trim().is_empty() || self.date.is_none())
                    .on_click(move |w, cx| add.update(cx, |s, cx| s.add(w, cx))),
            );
        let passes = match &self.passes {
            None => {
                let me = me.clone();
                let n = v.battle_passes.unwrap_or(0);
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .t_sm()
                    .text_color(MUTED)
                    .child(div().t_num(28.0).text_color(INK).child(v.battle_passes.map_or("—".into(), |n| n.to_string())))
                    .child(div().flex_1().min_w_0().child("× 1,000 VP, left out of the account value"))
                    .child(div().id("edit-passes").t_xs().hover(|s| s.text_color(INK)).child("Edit").press(move |_, w, cx| {
                        let input = cx.new(|cx| InputState::new(w, cx));
                        input.update(cx, |i, cx| i.set_value(n.to_string(), w, cx));
                        me.update(cx, |s, cx| {
                            s.passes = Some(input);
                            cx.notify();
                        });
                    }))
            }
            Some(input) => {
                let set = |id: &'static str, text: &'static str, yours: bool| {
                    let (me, input) = (me.clone(), input.clone());
                    btn(id, text).small().tone(if yours { Tone::Default } else { Tone::Ghost }).on_click(move |_, cx| {
                        let n = if yours { number(&input.read(cx).value()).map(|n| n as i64) } else { None };
                        me.update(cx, |s, cx| {
                            s.passes = None;
                            s.act(s.model.read(cx).backend.spending.set_battle_passes(n), cx);
                        });
                    })
                };
                div().flex().items_center().gap(px(8.0)).child(field(input).max_w(px(80.0))).child(set("save-passes", "Save", true)).when(v.by_you, |d| d.child(set("detected", "Use detected", false)))
            }
        };
        let hint = match (&v.battle_pass_error, v.by_you) {
            (Some(e), _) => format!("Couldn’t read them: {e}."),
            (_, true) => format!("Set by you (detected: {}).", v.detected.map_or("—".into(), |n| n.to_string())),
            _ => "Detected from the premium passes on your account.".into(),
        };
        let most = by_year.iter().map(|y| y.spent).fold(1.0, f64::max);
        div()
            .flex()
            .flex_col()
            .w(px(side_column(window).0))
            .flex_none()
            .gap(px(20.0))
            .child(form)
            .child(panel().flex().flex_col().gap(px(8.0)).p(px(20.0)).child(label("Battle Passes")).child(passes).child(div().t_2xs().text_color(FAINT).child(hint)))
            .when(!by_year.is_empty(), |d| {
                d.child(panel().flex().flex_col().gap(px(10.0)).p(px(20.0)).child(label("By year")).children(by_year.iter().map(|y| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .t_sm()
                        .tabular()
                        .child(div().w(px(36.0)).text_color(MUTED).child(y.year.to_string()))
                        .child(div().flex_1().h(px(6.0)).rounded_full().bg(white(0.08)).child(div().h_full().w(relative((y.spent / most) as f32)).rounded_full().bg(WHITE)))
                        .child(div().text_color(INK).child(money(y.spent, CURRENCY)))
                })))
            })
    }
}

fn number_box(label: &'static str, value: String, sub: String, color: Rgba) -> Div {
    panel()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(20.0))
        .child(div().t_xs().medium().text_color(MUTED).child(label))
        .child(div().t_num(30.0).text_color(color).child(value))
        .child(div().t_xs().text_color(FAINT).child(sub))
}

impl Render for Spending {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(v) = self.view.v.clone() else { return div().h(px(288.0)).child(skeleton("spending", 20.0)) };
        let m = self.model.read(cx);
        let now = m.backend.time.wall_ms();
        // Once for each visit.
        if !self.asked && !v.fetching && v.signed_in {
            self.asked = true;
            if v.fetched_at.is_none_or(|t| now - t > STALE_MS) {
                cx.defer_in(window, |s, _, cx| s.fetch(true, false, cx));
            }
        }
        let m = self.model.read(cx);
        let wallet = m.shop.wallet.map(|w| w.vp);
        let collection = m.owned.as_ref().map(|o| {
            let mine = m.catalog.skins.iter().filter(|k| k.tier_id.is_some() && k.source.is_none() && sv_shared::collection::is_skin_owned(k, &o.sets));
            mine.fold((0, 0), |(vp, none), k| match m.prices.get(&k.id) {
                Some(PriceQuote::Exact { vp: p, .. } | PriceQuote::Approx { vp: p, .. }) if *p > 0 => (vp + p, none),
                _ => (vp, none + 1),
            })
        });
        let s = summarize(&v.purchases, &v.fx, &ZONE);
        let passes = v.battle_passes.unwrap_or(0);
        let some = s.count > 0;
        let unspent = wallet.unwrap_or(0);
        let from_skins = collection.filter(|c| c.0 > 0).map(|c| (c.0 + unspent) as f64 * PER_VP);
        let worth = if some { Some(account_value(s.spent, passes)) } else { from_skins.map(|m| account_value(m, 0)) };

        let mut spent = format!("{} payment{}", s.count, plural(s.count));
        if s.converted > 0 {
            spent += &format!(" · {} paid in another currency, counted in ₹ at today’s rate", s.converted);
        }
        if s.priced_from_vp > 0 {
            spent += &format!(" · {} priced from VP", s.priced_from_vp);
        }
        let second = if some {
            let known = if s.vp_unknown > 0 {
                format!("{} older payment{} no VP on record", s.vp_unknown, if s.vp_unknown == 1 { " has" } else { "s have" })
            } else {
                "Every payment matched to its VP".into()
            };
            number_box("VP bought", fmt_num(s.vp), format!("{known}{}", wallet.map_or(String::new(), |w| format!(" · {} VP unspent", fmt_num(w)))), INK)
        } else {
            let sub = match collection {
                Some((vp, none)) if vp > 0 => format!(
                    "{} VP of skins{} · {PACK}{}",
                    fmt_num(vp),
                    if unspent > 0 { format!(" + {} VP unspent", fmt_num(unspent)) } else { String::new() },
                    if none > 0 { format!(" · {none} owned skins have no price") } else { String::new() }
                ),
                _ => "Needs the Riot Client to read what you own".into(),
            };
            number_box("Estimated spend from your collection", from_skins.map_or("—".into(), |m| money(m, CURRENCY)), sub, INK)
        };
        let boxes = div()
            .flex()
            .gap(px(16.0))
            .child(number_box(
                "Spent on VP",
                if some { money(s.spent, CURRENCY) } else { "—".into() },
                if some {
                    spent
                } else if v.fetching {
                    "Fetching from Riot…".into()
                } else {
                    "No purchases yet".into()
                },
                INK,
            ))
            .child(second)
            .child(number_box(
                "Estimated account value",
                worth.map_or("—".into(), |w| money(w.1, CURRENCY)),
                worth.map_or(String::new(), |w| {
                    format!(
                        "({}{}) ÷ 3 · from your {}",
                        money(w.0, CURRENCY),
                        if some && passes > 0 { format!(" after {passes} Battle Pass{}", if passes == 1 { "" } else { "es" }) } else { String::new() },
                        if some { "purchases" } else { "collection" }
                    )
                }),
                WIN,
            ));

        let riot = v.purchases.iter().filter(|p| p.source == Source::Riot).count();
        let line = if v.fetching {
            "Fetching your payments from Riot…".to_owned()
        } else if let Some(e) = &v.error {
            e.clone()
        } else if let Some(t) = v.fetched_at {
            format!("Updated {} · {riot} payment{}", ago(t, now), plural(riot))
        } else if v.signed_in {
            "Not fetched yet".into()
        } else {
            "Needs the Riot Client or a sign-in".into()
        };
        let act = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let me = cx.entity();
            move |w: &mut Window, cx: &mut App| me.update(cx, |s, cx| f(s, w, cx))
        };
        let source = panel()
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(20.0))
            .py(px(16.0))
            .child(icon("receipt-regular", 18.0, MUTED))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().t_sm().text_color(INK).child("Riot purchase history"))
                    .child(div().t_xs().text_color(if v.error.is_some() && !v.fetching { LOSS } else { FAINT }).child(line)),
            )
            .when(v.needs_sign_in && !v.fetching, |d| {
                d.child(btn("riot-page", "Sign in on Riot’s page").small().icon("arrow-square-out-bold", 12.0).tone(Tone::Primary).on_click(act(|s, _, cx| s.fetch(false, true, cx))))
            })
            .child(
                btn("riot-read", if v.fetched_at.is_some() { "Refresh" } else { "Fetch from Riot" })
                    .small()
                    .icon("arrows-clockwise-bold", 13.0)
                    .tone(if v.needs_sign_in { Tone::Default } else { Tone::Primary })
                    .disabled(v.fetching || !v.signed_in)
                    .on_click(act(|s, _, cx| s.fetch(false, false, cx))),
            )
            .child(btn("paste", "Paste text").small().icon("clipboard-text-regular", 14.0).tone(Tone::Ghost).on_click(act(|s, w, cx| s.paste(w, cx))));

        let rows: Vec<_> = v.purchases.iter().map(|p| self.row(p, &v, cx)).collect();
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .border_b_1()
            .border_color(white(0.06))
            .px(px(20.0))
            .py(px(12.0))
            .child(div().mr_auto().t_xs().medium().text_color(MUTED).child(format!("Purchases · {}", rows.len())));
        if !rows.is_empty() {
            let word = |id: &'static str, t: &'static str, c: Rgba| div().id(id).t_xs().text_color(c).hover(|s| s.text_color(INK)).child(t);
            let (list, view) = (v.purchases.clone(), v.clone());
            head = head.child(word("export-purchases", "Export CSV", MUTED).press(cx.listener(move |s, _, _, cx| s.export(&list, &view, cx))));
            head = if self.clearing {
                let end = |go: bool| {
                    cx.listener(move |s: &mut Self, _: &ClickEvent, _, cx| {
                        s.clearing = false;
                        if go {
                            s.act(s.model.read(cx).backend.spending.clear(), cx);
                        }
                        cx.notify();
                    })
                };
                head.child(div().t_xs().text_color(MUTED).child("Remove every purchase?"))
                    .child(word("clear-yes", "Remove all", LOSS).press(end(true)))
                    .child(word("clear-no", "Keep", MUTED).press(end(false)))
            } else {
                head.child(word("clear-all", "Clear all", FAINT).press(cx.listener(|s, _, _, cx| {
                    s.clearing = true;
                    cx.notify();
                })))
            };
        }
        let none = rows.is_empty().then(|| {
            div().px(px(20.0)).py(px(24.0)).t_sm().text_color(MUTED).child(if v.fetching {
                "Fetching your payments from Riot…"
            } else if v.fetched_at.is_some() {
                "Riot has no VALORANT payments on this account."
            } else {
                "No purchases yet. Fetch them from Riot, or add one on the right."
            })
        });
        let side = self.side(&v, &s.by_year, window, cx);
        let rates = if v.fx.fallback == Some(true) { " (built-in rates: live ones couldn’t load)".to_owned() } else { format!(" from {}", v.fx.date) };
        div()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .child(div().max_w(px(720.0)).t_sm().text_color(MUTED).child("Your real VALORANT payments, from Riot’s own purchase history (the list behind “Get my purchase history” on Riot Support). It is read with your saved Riot sign-in and kept on this PC."))
            .child(boxes)
            .child(source)
            .child(div().flex().items_start().gap(px(20.0)).child(panel().flex_1().min_w_0().overflow_hidden().child(head).children(rows).children(none)).child(side))
            .child(note("", &format!("Other currencies are converted with European Central Bank rates{rates}. Amounts are exactly what Riot charged. VP comes from Riot’s wallet log; payments older than that log take the VP of the standard pack at that price. Account value is a rule of thumb: what went into the account, minus Battle Passes, divided by 3.")))
    }
}

/// Text from a receipt or another account's page, and what was found in it.
struct Paste {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    since: Instant,
    text: Entity<TextareaState>,
    day_first: bool,
    found: Option<Vec<Purchase>>,
}

impl Paste {
    fn commit(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        match b.spending.commit(self.found.take().unwrap_or_default()) {
            Ok(0) => b.toast(Level::Info, "All of them were already in your list"),
            Ok(n) => b.toast(Level::Ok, format!("Added {n} purchase{}", plural(n))),
            Err(e) => b.toast(Level::Error, e),
        }
        _ = self.shell.update(cx, |s, cx| s.close_over(cx));
    }
}

impl Render for Paste {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.shell.clone();
        let cancel = btn("cancel", "Cancel").tone(Tone::Ghost).on_click(move |_, cx| _ = shell.update(cx, |s, cx| s.close_over(cx)));
        let me = cx.entity();
        let body =
            match &self.found {
                None => {
                    let pick = me.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .p(px(24.0))
                        .child(modal::title(
                            "Paste your purchase history",
                            "For purchases Riot’s list doesn’t have (another account, a receipt email). Each one needs a date and a VP amount; the price and currency are read when they’re there.",
                            self.shell.clone(),
                        ))
                        .child(
                            div().flex().items_center().gap(px(8.0)).t_xs().text_color(MUTED).child("Dates").child(
                                segmented("day-order", ["M/D/Y", "D/M/Y"], usize::from(self.day_first), move |i, _, cx| {
                                    pick.update(cx, |s, cx| {
                                        s.day_first = i == 1;
                                        cx.notify();
                                    })
                                })
                                .small(),
                            ),
                        )
                        .child(div().rounded(px(20.0)).bg(white(0.06)).p(px(12.0)).child(Textarea::new(&self.text).h(px(200.0)).text_size(px(12.0)).appearance(false)))
                        .child(div().flex().justify_end().gap(px(8.0)).child(cancel).child(btn("read-text", "Read purchases").tone(Tone::Primary).on_click(move |_, cx| {
                            me.update(cx, |s, cx| {
                                s.found = Some(SpendingService::read_text(&s.text.read(cx).value(), s.day_first));
                                cx.notify();
                            })
                        })))
                }
                Some(rows) => {
                    let n = rows.len();
                    let list = rows.iter().map(|r| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(16.0))
                            .border_b_1()
                            .border_color(white(0.06))
                            .py(px(10.0))
                            .t_sm()
                            .when(r.is_refunded(), |d| d.opacity(0.5))
                            .child(div().flex_1().text_color(MUTED).child(format!("{}{}", when::date(r.at), if r.is_refunded() { " · refunded" } else { "" })))
                            .child(div().tabular().text_color(INK).child(format!("{} VP", fmt_num(r.vp))))
                            .child(div().w(px(112.0)).text_right().tabular().text_color(MUTED).child(r.amount.zip(r.currency.as_deref()).map_or("—".into(), |(a, c)| money(a, c))))
                    });
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .p(px(24.0))
                        .child(modal::title(
                            if n > 0 { format!("Found {n} purchase{}", plural(n)) } else { "No purchases found".into() },
                            "Check them before adding. Ones already in your list are skipped.",
                            self.shell.clone(),
                        ))
                        .child(div().children(list))
                        .when(n == 0, |d| {
                            d.child(
                                div()
                                    .py(px(12.0))
                                    .t_sm()
                                    .text_color(MUTED)
                                    .child("Nothing that looks like a VP purchase (a date and a VP amount). Try the other date order, or check that the text has the dates and VP in it."),
                            )
                        })
                        .child(div().flex().justify_end().gap(px(8.0)).child(cancel).child(
                            btn("add-found", if n > 0 { format!("Add {n}") } else { "Add".into() }).tone(Tone::Primary).disabled(n == 0).on_click(move |_, cx| me.update(cx, |s, cx| s.commit(cx))),
                        ))
                }
            };
        Frame { id: "paste-sheet", focus: self.focus.clone(), since: self.since, width: 640.0, shell: self.shell.clone() }.show(body, |_, _, _| {}, window, cx)
    }
}
