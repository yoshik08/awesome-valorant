//! Estimated MMR (`screens/Mmr.tsx`, `components/squad.tsx`, `screens/Insights.tsx`): the solo and team views, who you
//! play with, and what stands out in your own history. All of it is our own estimate.

use crate::backend::{Level, Model};
use crate::career::{percent, riot_id};
use crate::charts::{self, Series};
use crate::load::{self, Load};
use crate::motion::{Scroller, glide};
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::collections::HashSet;
use sv_core::mmr::{HistoryView, MmrView};
use sv_shared::career::tier_name;
use sv_shared::format::fmt_num;
use sv_shared::insights::{HistoryGroup, Kind};
use sv_shared::live::{Live, Names};
use sv_shared::mmr::{Confidence, Estimate, MatchRow, TeamSummary, climb_sentence};
use sv_shared::rounds::{fmt_swing, round};
use sv_shared::team::{PremadeStatus, SquadRow, Stack, StackRow};

const LINES: [u32; 4] = [0x7b7be0, 0xb87a1e, 0x29a894, 0x3987e5];
/// Solo to 5-stack.
const RAMP: [u32; 4] = [0x5c5c5c, 0x8a8a8a, 0xb8b8b8, 0xececec];

fn signed(n: f64, digits: usize) -> String {
    format!(
        "{}{:.digits$}",
        if n > 0.0 {
            "+"
        } else if n < 0.0 {
            "−"
        } else {
            ""
        },
        n.abs()
    )
}
fn tone(n: f64) -> Rgba {
    if n > 0.0 {
        WIN
    } else if n < 0.0 {
        LOSS
    } else {
        MUTED
    }
}
fn name(t: f64) -> String {
    tier_name(t, false)
}
fn stack_name(s: Stack) -> &'static str {
    match s {
        Some(1) => "Solo",
        Some(2) => "Duo",
        Some(3) => "Trio",
        Some(4) => "4-stack",
        Some(5) => "5-stack",
        _ => "No party data",
    }
}
fn stack_icon(s: Stack) -> &'static str {
    match s {
        Some(1) => "user-regular",
        Some(2) => "users-regular",
        Some(3) => "users-three-regular",
        Some(4 | 5) => "users-four-regular",
        _ => "warning-circle-regular",
    }
}
fn results(r: &str) -> (&'static str, Rgba) {
    match r {
        "W" => ("Win", WIN),
        "L" => ("Loss", LOSS),
        _ => ("Draw", MUTED),
    }
}
fn boxed(title: &'static str) -> Div {
    panel().p(px(20.0)).child(div().t_xs().text_color(FAINT).child(title))
}
fn head(t: impl Into<SharedString>) -> Div {
    div().t_head(18.0).text_color(INK).child(t.into())
}

pub struct MmrScreen {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    target: Option<String>,
    owner: Option<String>,
    view: Load<MmrView>,
    history: Load<Option<HistoryView>>,
    all_queues: bool,
    /// Whose shared games are open.
    open: HashSet<String>,
    lookup: Entity<InputState>,
    finding: bool,
    scroll: Scroller,
    _subs: Vec<Subscription>,
}

impl MmrScreen {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lookup = cx.new(|cx| InputState::new(window, cx).placeholder("Name#TAG"));
        let subs = vec![
            cx.observe(&model, |s: &mut Self, _, cx| {
                let me = s.model.read(cx).whose();
                if me != s.owner {
                    s.owner = me;
                    if s.view.v.is_some() || s.view.busy {
                        s.reset(cx);
                    }
                }
                cx.notify();
            }),
            cx.subscribe_in(&lookup, window, |s, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.find(window, cx);
                }
            }),
        ];
        Self {
            model,
            shell,
            target: None,
            owner: None,
            view: Load::default(),
            history: Load::default(),
            all_queues: false,
            open: HashSet::new(),
            lookup,
            finding: false,
            scroll: Scroller::default(),
            _subs: subs,
        }
    }

    pub fn show(&mut self, who: Option<String>, cx: &mut Context<Self>) {
        let me = self.model.read(cx).whose();
        let who = who.filter(|w| Some(w) != me.as_ref());
        self.owner = me;
        if who != self.target {
            self.target = who;
            return self.reset(cx);
        }
        let old = self.view.v.as_ref().is_none_or(|v| self.model.read(cx).backend.time.wall_ms() - v.at > 5 * 60_000);
        if old && !self.view.busy {
            self.load(cx);
        }
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.view = Load::default();
        self.history = Load::default();
        self.open.clear();
        self.scroll.jump(0.0);
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.target.clone().or_else(|| self.model.read(cx).whose()) else { return cx.notify() };
        let b = self.model.read(cx).backend.clone();
        let penalty = b.live.penalty();
        load::into(b, self, cx, |s| &mut s.view, move |b, show| async move { b.career.estimate(&who, penalty, false, show).await });
        if self.target.is_none() {
            self.load_history(cx);
        }
    }

    fn load_history(&mut self, cx: &mut Context<Self>) {
        let (b, queue) = (self.model.read(cx).backend.clone(), if self.all_queues { "" } else { "competitive" });
        load::into(
            b,
            self,
            cx,
            |s| &mut s.history,
            move |b, show| async move {
                show(b.career.my_history(queue).await);
                Ok(())
            },
        );
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.lookup.read(cx).value().trim().to_owned();
        if q.is_empty() || std::mem::replace(&mut self.finding, true) {
            return;
        }
        let b = self.model.read(cx).backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            let c = b.career.clone();
            let got = b.rt.spawn(async move { c.resolve(&q).await }).await.unwrap_or_else(|_| Err("Something went wrong. Try again.".into()));
            _ = this.update_in(cx, |s, window, cx| {
                s.finding = false;
                match got {
                    Ok(p) => {
                        s.lookup.update(cx, |i, cx| i.set_value("", window, cx));
                        s.show(Some(p), cx);
                    }
                    Err(e) => b.toast(Level::Error, e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn export(&self, csv: bool, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let docs = std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Documents")).unwrap_or_default();
        let picked = crate::out::save_as(&docs, if csv { "valorant-history.csv" } else { "valorant-history.json" }, cx);
        cx.spawn(async move |_, _| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let c = b.career.clone();
            let done = b.rt.spawn(async move { c.export_history(csv).await.and_then(|t| sv_core::files::write_atomic(&path, t.as_bytes()).map_err(|e| e.to_string())) }).await;
            match done {
                Ok(Ok(())) => b.toast(Level::Ok, "History exported"),
                Ok(Err(e)) => b.toast(Level::Error, format!("Not exported: {e}")),
                Err(_) => {}
            }
        })
        .detach();
    }

    #[cfg(feature = "shots")]
    pub fn pick(&mut self, team: bool, cx: &mut Context<Self>) {
        self.model.read(cx).backend.settings.set("mmrView", json!(if team { "team" } else { "solo" }));
        cx.notify();
    }
    #[cfg(feature = "shots")]
    pub fn jump(&mut self, top: f32, cx: &mut Context<Self>) {
        self.scroll.jump(top);
        cx.notify();
    }
    #[cfg(feature = "shots")]
    pub fn summary(&self) -> String {
        let v = self.view.v.as_ref();
        format!(
            "solo {:?} team {:?} from {:?}, squad {}, lookups {:?}, busy {}, error {:?}, history {}",
            v.map(|v| v.solo.est_tier_decimal),
            v.map(|v| v.team.est_tier_decimal),
            v.map(|v| v.solo.usable),
            v.and_then(|v| v.team.team.as_ref()).map_or(0, |t| t.squad.len()),
            v.map(|v| v.lookups),
            self.view.busy,
            self.view.err,
            self.history.v.as_ref().and_then(Option::as_ref).map_or(0, |h| h.matches)
        )
    }

    // ---------- drawing ----------

    fn headline(&self, v: &MmrView, e: &Estimate, names: &Names, under: Option<String>, extra: Option<Div>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let icon = |t: i64| names.rank(t).and_then(|r| r.icon);
        let yours = if v.is_me { "your" } else { "their" };
        let gap = (e.usable > 0 && e.my_tier >= 3).then(|| {
            let d = e.est_tier - e.my_tier;
            let (c, glyph) = match d {
                1.. => (WIN, "arrow-up-bold"),
                0 => (MUTED, "minus-bold"),
                _ => (LOSS, "arrow-down-bold"),
            };
            let text = if d == 0 { format!("at {yours} rank") } else { format!("{} division{} {} {yours} rank", d.abs(), if d.abs() == 1 { "" } else { "s" }, if d > 0 { "above" } else { "below" }) };
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .rounded_full()
                .bg(if d == 0 { white(0.08) } else { alpha(c, 0.14) })
                .px(px(12.0))
                .py(px(5.0))
                .t_sm()
                .semibold()
                .text_color(c)
                .child(crate::ui::icon(glyph, 13.0, c))
                .child(text)
        });
        let bars = match e.confidence {
            Confidence::Low => 1,
            Confidence::Medium => 2,
            Confidence::High => 3,
        };
        let sure = (e.usable > 0).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded_full()
                .bg(white(0.08))
                .px(px(12.0))
                .py(px(5.0))
                .t_sm()
                .text_color(MUTED)
                .child(div().flex().gap(px(2.0)).children((0..3).map(|i| div().w(px(4.0)).h(px(10.0)).rounded_full().bg(if i < bars { INK } else { white(0.2) }))))
                .child(div().text_color(INK).child(format!("{:?} confidence", e.confidence)))
                .child(format!("· based on {} match{}", e.usable, if e.usable == 1 { "" } else { "es" }))
        });
        let range = e.spread.map(|s| {
            let (low, high) = (name((e.est_tier_decimal - s).max(3.0)), name((e.est_tier_decimal + s).min(27.0)));
            let text = if low == high { format!("Likely {low}") } else { format!("Likely {low} to {high}") };
            let why = "Four times out of five, going by how much these matches differ from each other.\nRiot’s formula is private, so the estimate itself may be off as well.";
            div().id("mmr-range").flex().items_center().rounded_full().bg(white(0.08)).px(px(12.0)).py(px(5.0)).t_sm().text_color(MUTED).child(text).tooltip(tooltip(why))
        });
        let played = e.performance.as_ref().map(|p| {
            let n = |k: &'static str, t: String, c: Rgba| div().text_right().child(div().t_2xs().text_color(FAINT).child(k)).child(div().t_num(16.0).text_color(c).child(t));
            let before = p.base_rank_gap.map(|g| format!(" ({}{g} vs rank)", if g > 0.0 { "+" } else { "" })).unwrap_or_default();
            div()
                .mt(px(20.0))
                .flex()
                .justify_between()
                .gap(px(24.0))
                .rounded(px(20.0))
                .bg(white(0.04))
                .p(px(16.0))
                .child(
                    div().min_w_0().child(div().t_sm().medium().text_color(INK).child("Round-by-round performance")).child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(p.note.clone())).child(
                        div()
                            .mt(px(4.0))
                            .t_2xs()
                            .text_color(FAINT)
                            .child(format!("Before it: {}{before}. Every kill, death, plant and defuse priced by how much it moved the round. See Career › Rounds.", name(p.base_tier_decimal))),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(px(20.0))
                        .child(n("Impact / round", fmt_swing(p.swing), if p.swing >= 0.0 { WIN } else { LOSS }))
                        .child(n("≈ Tracker", p.trs.to_string(), INK))
                        .child(n("Adjust", format!("{}{} div", if p.offset > 0.0 { "+" } else { "" }, p.offset), INK)),
                )
        });
        panel()
            .p(px(24.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(24.0))
                    .child(
                        div().flex().flex_1().min_w_0().items_center().gap(px(16.0)).child(rank_icon(if e.usable > 0 { icon(e.est_tier) } else { None }.as_ref(), 76.0, window, cx)).child(
                            div()
                                .min_w_0()
                                .when(!v.is_me, |d| d.child(div().t_sm().text_color(MUTED).child(riot_id("mmr-name", v.name.as_ref(), "Player", &self.model))))
                                .child(div().t_title(34.0).text_color(INK).child(if e.usable > 0 { format!("Estimated MMR · {}", name(e.est_tier as f64)) } else { "No estimate yet".into() }))
                                .children(under.map(|t| div().mt(px(4.0)).t_sm().text_color(MUTED).child(t))),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(12.0))
                            .rounded(px(20.0))
                            .bg(white(0.05))
                            .px(px(16.0))
                            .py(px(12.0))
                            .child(rank_icon(if e.my_tier >= 3 { icon(e.my_tier) } else { None }.as_ref(), 36.0, window, cx))
                            .child(
                                div().child(div().t_xs().text_color(FAINT).child(if v.is_me { "Your rank" } else { "Rank" })).child(
                                    div()
                                        .flex()
                                        .t_sm()
                                        .medium()
                                        .text_color(INK)
                                        .child(name(e.my_tier as f64))
                                        .when(e.my_tier >= 3, |d| d.child(div().tabular().text_color(MUTED).child(format!(" · {} RR", e.my_rr)))),
                                ),
                            ),
                    ),
            )
            .child(div().mt(px(20.0)).flex().flex_wrap().gap(px(10.0)).children(gap).children(range).children(sure))
            .children(extra)
            .child(div().mt(px(16.0)).max_w(px(672.0)).body(15.0, 22.0).text_color(MUTED).child(climb_sentence(e)))
            .children(played)
    }

    fn signals(&self, v: &MmrView, names: &Names, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let e = &v.solo;
        let max = e.win.max(e.loss).max(30.0);
        let mut bar = |id: &'static str, label: &'static str, value: f64, raw: f64, c: Rgba| {
            let [w] = glide(id, [(value / max).max(0.03) as f32], 420, window, cx);
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(div().w(px(80.0)).t_sm().text_color(MUTED).child(label))
                .child(div().flex_1().h(px(10.0)).rounded_full().bg(white(0.06)).child(div().h_full().w(relative(w)).rounded_full().bg(c)))
                .child(div().w(px(44.0)).text_right().t_sm().tabular().text_color(INK).child(if value > 0.0 { value.to_string() } else { "–".into() }))
                .tooltip(tooltip(format!("{label}: {value} RR after cleaning · {raw} RR raw average")))
        };
        let (win, loss) = (bar("avg-win", "Avg win", e.win, e.win_raw, WIN), bar("avg-loss", "Avg loss", e.loss, e.loss_raw, LOSS));
        let g = e.gap_divisions;
        let lobby = e.lobby_avg.and_then(|l| names.rank(round(l) as i64)).and_then(|r| r.icon);
        let rate = |r: Option<f64>, l: &'static str| div().child(div().t_num(28.0).text_color(INK).child(r.map_or("–".into(), |r| format!("{r}%")))).child(div().t_xs().text_color(MUTED).child(l));
        div()
            .flex()
            .gap(px(20.0))
            .child(
                boxed("RR split")
                    .flex_1()
                    .min_w_0()
                    .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(if e.method == "regression" {
                        "Cleaned of round margin and performance."
                    } else {
                        "Raw averages (not enough matches to clean them yet)."
                    }))
                    .child(div().mt(px(16.0)).flex().flex_col().gap(px(10.0)).child(win).child(loss))
                    .when(e.win > 0.0 && e.loss > 0.0, |d| {
                        d.child(div().mt(px(12.0)).t_xs().text_color(MUTED).child(if g.abs() < 0.5 {
                            "On its own this points at the current rank. The estimate also weighs lobbies.".to_owned()
                        } else {
                            format!("On its own this points about {} divisions {} it. The estimate also weighs lobbies.", g.abs(), if g > 0.0 { "above" } else { "below" })
                        }))
                    }),
            )
            .child(boxed("Lobby average").flex_1().min_w_0().child(div().mt(px(12.0)).flex().items_center().gap(px(12.0)).child(rank_icon(lobby.as_ref(), 44.0, window, cx)).child(
                div().min_w_0().t_sm().text_color(MUTED).child(match e.lobby_avg {
                    Some(l) => format!(
                        "{} lobbies average {} vs {} {}.",
                        if v.is_me { "Your" } else { "Their" },
                        name(l),
                        if v.is_me { "your" } else { "their" },
                        if e.my_tier >= 3 { name(e.my_tier as f64) } else { "rank".into() }
                    ),
                    None => "No ranked players in these matches yet.".into(),
                }),
            )))
            .child(
                boxed("Win rate")
                    .flex_1()
                    .min_w_0()
                    .child(div().mt(px(8.0)).flex().gap(px(24.0)).child(rate(e.win_rate10, "last 10")).child(rate(e.win_rate20, "last 20")))
                    .child(div().mt(px(12.0)).t_xs().text_color(FAINT).child(if v.is_me { "About 50% means you’re where you belong." } else { "About 50% means they’re where they belong." })),
            )
    }

    fn graph(&self, e: &Estimate, v: &MmrView, names: &Names, team: bool) -> Div {
        let rows: Vec<&MatchRow> = e.matches.iter().filter(|m| m.excluded.as_deref() != Some("other act")).collect();
        let of = |label: &'static str, i: usize, dashed: bool, f: &dyn Fn(&MatchRow) -> Option<f64>| Series {
            label: label.into(),
            color: rgb(LINES[i]),
            values: rows.iter().map(|m| f(m)).collect(),
            dashed,
        };
        let mut series = vec![
            of("Your rank", 0, false, &|m| (m.tier_after >= 3).then(|| m.tier_after as f64 + m.rr_after.min(99) as f64 / 100.0)),
            of("Lobby average", 1, true, &|m| m.lobby_avg),
            of(if team { "Estimated MMR (team-adjusted)" } else { "Estimated MMR" }, 2, false, &|m| m.est_after),
        ];
        if team {
            series.push(of("Team-adjusted signal", 3, true, &|m| m.team_after));
        }
        let labels = rows
            .iter()
            .map(|m| {
                let map = m.map_id.as_deref().and_then(|m| names.map(m)).map_or("Unknown map".into(), |m| m.name);
                let mates: Vec<String> = m.premades.iter().map(|p| v.names.get(p).map_or("Teammate".into(), |n| n.0.clone())).collect();
                let who = if team && m.stack.is_some() {
                    format!("\n{}{}", stack_name(m.stack), if mates.is_empty() { String::new() } else { format!(" with {}", mates.join(", ")) })
                } else {
                    String::new()
                };
                format!("{map} · {} {}\n{} · {} RR{who}", results(&m.result).0, m.score.clone().unwrap_or_default(), when::day(m.start_time), signed(m.rr_earned as f64, 0))
            })
            .collect();
        let mut chart = charts::lines(if team { "team-graph" } else { "solo-graph" }, "Rank, lobby average and estimated MMR", series, labels, |t| tier_name(t, true))
            .height(if team { 250.0 } else { 230.0 })
            .ticks((3..=27).map(f64::from).collect());
        if team {
            let color = |s: Stack| s.map(|n| rgb(RAMP[usize::from(n.min(4) - 1)]));
            chart = chart.dots(
                rows.iter().map(|m| color(m.stack)).collect(),
                vec![("Solo".into(), rgb(RAMP[0])), ("Duo".into(), rgb(RAMP[1])), ("Trio".into(), rgb(RAMP[2])), ("5-stack".into(), rgb(RAMP[3]))],
            );
        }
        panel()
            .p(px(20.0))
            .child(div().mb(px(8.0)).t_xs().text_color(FAINT).child(if team {
                "This act, one point per competitive match; dots show who was queued with"
            } else {
                "This act, one point per competitive match"
            }))
            .child(chart)
    }

    /// What climbing takes: arithmetic on the RR of these matches, with nothing guessed about Riot's formula.
    fn climb(&self, e: &Estimate, v: &MmrView, names: &Names, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let f = &e.forecast;
        let (even, p, each) = (f.break_even?, f.win_chance?, f.per_game?);
        let (you, your) = if v.is_me { ("You", "your") } else { ("They", "their") };
        let next = f.next_tier.map(|t| name(t as f64));
        let small = |t: String| div().mt(px(2.0)).t_xs().text_color(MUTED).child(t);
        let big = |t: String, c: Rgba| div().t_num(24.0).text_color(c).child(t);
        let part = || div().flex_1().min_w_0();
        let good = if p > even { WIN } else { LOSS };
        let [at, mark] = glide("climb-rate", [p as f32 / 100.0, even as f32 / 100.0], 420, window, cx);
        // The own win rate as a bar, with a mark where it holds the rank.
        let bar = div()
            .relative()
            .mt(px(14.0))
            .h(px(8.0))
            .rounded_full()
            .bg(white(0.06))
            .child(div().h_full().w(relative(at)).rounded_full().bg(good))
            .child(div().absolute().top(px(-4.0)).left(relative(mark)).ml(px(-1.0)).w(px(2.0)).h(px(16.0)).rounded_full().bg(WHITE));
        let to_next = next.as_ref().zip(f.wins_to_next).map(|(n, w)| {
            let chance = f.chance.map_or("–".into(), |c| format!("{}%", c.clamp(1.0, 99.0)));
            let icon = f.next_tier.and_then(|t| names.rank(t)).and_then(|r| r.icon);
            part().flex().gap(px(12.0)).child(rank_icon(icon.as_ref(), 40.0, window, cx)).child(
                div().min_w_0().child(big(chance, INK)).child(small(format!("to reach {n} within 10 games"))).child(small(format!("{w} win{} away without a loss", if w == 1 { "" } else { "s" }))),
            )
        });
        let sentence = if p > even {
            format!("{you} win about {p}%. {even}% is enough to hold {your} rank, so {} climb{}.", you.to_lowercase(), if v.is_me { "" } else { " over time" })
        } else {
            format!("{you} win about {p}%, and it takes {even}% to hold {your} rank.")
        };
        Some(
            panel()
                .p(px(20.0))
                .child(div().flex().justify_between().child(div().t_xs().text_color(FAINT).child("Climbing")).child(div().t_xs().text_color(FAINT).child("From the last 20 games and this act’s RR")))
                .child(
                    div()
                        .mt(px(12.0))
                        .flex()
                        .gap(px(24.0))
                        .children(to_next)
                        .child(part().child(big(format!("{} RR", signed(each, 1)), if each >= 0.0 { WIN } else { LOSS })).child(small("in an average game".into())).child(small(format!(
                            "a win {} · a loss {}",
                            signed(e.win_raw, 0),
                            signed(-e.loss_raw, 0)
                        ))))
                        .child(part().child(big(format!("{even}%"), INK)).child(small(format!("wins hold {your} rank"))).child(small(format!("{your} rate is about {p}%")))),
                )
                .child(bar)
                .child(div().mt(px(12.0)).t_sm().text_color(MUTED).child(sentence)),
        )
    }

    fn forecast(&self, e: &Estimate) -> Option<Div> {
        let f = &e.forecast;
        let pill = || div().flex().gap(px(4.0)).rounded(px(18.0)).bg(white(0.06)).px(px(16.0)).py(px(12.0)).t_sm().text_color(INK);
        (f.skip_possible || f.rr_factor.is_some()).then(|| {
            div().flex().flex_wrap().gap(px(12.0)).when(f.skip_possible, |d| d.child(pill().bg(alpha(WIN, 0.12)).semibold().text_color(WIN).child("Division skip possible"))).children(f.rr_factor.map(
                |x| {
                    pill()
                        .bg(alpha(LOSS, 0.1))
                        .child("With your current party:")
                        .child(div().semibold().text_color(LOSS).child(format!("RR ×{x:.2}")))
                        .child(div().text_color(FAINT).child("(already in these numbers)"))
                },
            ))
        })
    }

    fn table(&self, e: &Estimate, v: &MmrView, names: &Names, team: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let line = || div().flex().items_center().gap(px(12.0)).px(px(20.0));
        let cell = |w: f32| div().w(px(w)).flex_none().truncate();
        let header = line()
            .py(px(10.0))
            .border_b_1()
            .border_color(white(0.08))
            .t_xs()
            .text_color(FAINT)
            .child(cell(56.0).child("Date"))
            .child(cell(86.0).child("Map"))
            .child(cell(110.0).child("Agent"))
            .child(cell(84.0).child("Result"))
            .child(cell(44.0).text_right().child("RR"));
        let header =
            if team { header.child(cell(44.0).child("Stack")).child(cell(84.0).child("Enemy stacks")).child(cell(150.0).child("Team vs enemy")) } else { header.child(cell(100.0).child("Lobby")) }
                .child(div().flex_1().child("Why"));
        let rows: Vec<_> = e
            .matches
            .iter()
            .rev()
            .enumerate()
            .map(|(i, m)| {
                let agent = m.character_id.as_ref().and_then(|c| names.agent(&json!(c)));
                let (word, c) = results(&m.result);
                let short = |t: Option<f64>| t.map_or("–".into(), |t| tier_name(t, true));
                let lobby = m.lobby_avg.and_then(|l| names.rank(round(l) as i64)).and_then(|r| r.icon);
                let mates: Vec<String> = m.premades.iter().map(|p| v.names.get(p).map_or("Teammate".into(), |n| if n.1.is_empty() { n.0.clone() } else { format!("{}#{}", n.0, n.1) })).collect();
                let id = m.match_id.clone();
                let shell = self.shell.clone();
                let d = line()
                    .id(("mmr-row", i))
                    .h(px(41.0))
                    .t_sm()
                    .when(i > 0, |d| d.border_t_1().border_color(white(0.06)))
                    .when(m.excluded.is_some(), |d| d.opacity(0.45))
                    .hover(|s| s.bg(white(0.03)))
                    .press(move |_, w, cx| _ = shell.update(cx, |s, cx| s.open_match(id.clone(), w, cx)))
                    .child(cell(56.0).tabular().text_color(MUTED).child(when::day(m.start_time)))
                    .child(cell(86.0).text_color(INK).child(m.map_id.as_deref().and_then(|m| names.map(m)).map_or("–".into(), |m| m.name)))
                    .child(
                        cell(110.0)
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .text_color(MUTED)
                            .children(agent.as_ref().map(|a| face(a.1.as_ref(), 24.0, 6.0, window, cx)))
                            .child(agent.map_or("–".into(), |a| a.0)),
                    )
                    .child(cell(84.0).tabular().text_color(c).child(format!("{word} {}", m.score.clone().unwrap_or_default())))
                    .child(cell(44.0).text_right().tabular().text_color(tone(m.rr_earned as f64)).child(signed(m.rr_earned as f64, 0)));
                let d = if team {
                    d.child(
                        cell(44.0)
                            .id(("mmr-stack", i))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_color(MUTED)
                            .child(crate::ui::icon(stack_icon(m.stack), 15.0, MUTED))
                            .child(m.stack.map_or("?".into(), |s| s.to_string()))
                            .tooltip(tooltip(if m.stack.is_none() {
                                "No party data for this match".into()
                            } else if mates.is_empty() {
                                "Solo".into()
                            } else {
                                format!("With {}", mates.join(", "))
                            })),
                    )
                    .child(cell(84.0).t_xs().text_color(MUTED).child(m.enemy_stacks.clone().unwrap_or("–".into())))
                    .child(cell(150.0).t_xs().text_color(MUTED).child(format!("{} vs {}", short(m.team_avg_tier), short(m.enemy_avg_tier))))
                } else {
                    d.child(
                        cell(100.0)
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_color(MUTED)
                            .when(m.lobby_avg.is_some(), |d| d.child(rank_icon(lobby.as_ref(), 20.0, window, cx)))
                            .child(short(m.lobby_avg)),
                    )
                };
                d.child(div().flex_1().min_w_0().truncate().t_xs().text_color(MUTED).child(m.tag.clone()))
            })
            .collect();
        panel().overflow_hidden().child(header).children(rows)
    }

    fn tiles(&self, t: &TeamSummary, penalty: Option<f64>) -> Div {
        let shown: Vec<&StackRow> = t.stacks.iter().filter(|s| s.stack.is_some() && (s.stack != Some(4) || s.games > 0)).collect();
        let enough: Vec<&&StackRow> = shown.iter().filter(|s| s.games >= 2).collect();
        let best = (enough.len() > 1).then(|| enough.iter().max_by(|a, b| a.rr_per_game.unwrap_or(f64::MIN).total_cmp(&b.rr_per_game.unwrap_or(f64::MIN))).map(|s| s.stack)).flatten();
        let tile = |s: &&StackRow| {
            let top = best == Some(s.stack);
            let rr = s.rr_per_game.unwrap_or(0.0);
            let d = div()
                .flex()
                .flex_1()
                .flex_col()
                .gap(px(12.0))
                .rounded(px(20.0))
                .p(px(20.0))
                .bg(white(if top { 0.07 } else { 0.035 }))
                .border_1()
                .border_color(white(if top { 0.14 } else { 0.0 }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().flex().items_center().gap(px(8.0)).t_sm().medium().text_color(INK).child(crate::ui::icon(stack_icon(s.stack), 15.0, MUTED)).child(stack_name(s.stack)))
                        .when(top, |d| d.child(div().t_2xs().medium().text_color(MUTED).child("Best for you"))),
                );
            if s.games == 0 {
                return d.child(div().t_sm().text_color(FAINT).child("Never this act"));
            }
            let draws = if s.draws > 0 { format!("–{}", s.draws) } else { String::new() };
            d.child(div().child(div().t_num(30.0).text_color(if rr == 0.0 { INK } else { tone(rr) }).child(signed(rr, 1))).child(div().t_xs().text_color(MUTED).child("RR per game")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(12.0))
                        .t_xs()
                        .tabular()
                        .text_color(MUTED)
                        .child(div().text_color(INK).child(format!("{} game{}", s.games, if s.games == 1 { "" } else { "s" })))
                        .child(format!("{}–{}{draws}", s.wins, s.losses))
                        .children(s.win_rate.map(|w| format!("{}% won", round(w)))),
                )
                .child(div().t_xs().tabular().text_color(FAINT).child(format!("win {} · loss {}", s.avg_win.map_or("–".into(), |w| signed(w, 0)), s.avg_loss.map_or("–".into(), |l| signed(l, 0)))))
                .children(t.five.filter(|_| s.stack == Some(5)).map(|f| {
                    let cut = f < 0.85;
                    div().flex().child(
                        div()
                            .rounded_full()
                            .px(px(10.0))
                            .py(px(2.0))
                            .t_2xs()
                            .semibold()
                            .bg(if cut { alpha(LOSS, 0.14) } else { white(0.08) })
                            .text_color(if cut { LOSS } else { MUTED })
                            .child(if cut { format!("RR ×{f:.2} seen") } else { "No RR penalty seen".into() }),
                    )
                }))
        };
        div()
            .child(
                div()
                    .mb(px(12.0))
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(head("How you queue"))
                    .child(div().t_xs().text_color(FAINT).child(format!("Last {} competitive matches this act", t.window))),
            )
            .child(div().flex().gap(px(12.0)).children(shown.iter().map(tile)))
            .children(penalty.map(|p| {
                div()
                    .mt(px(12.0))
                    .flex()
                    .gap(px(4.0))
                    .t_sm()
                    .text_color(INK)
                    .child("Your current party:")
                    .child(div().semibold().text_color(LOSS).child(format!("RR −{}", percent(p))))
                    .child(div().text_color(FAINT).child("(Riot’s number for this party)"))
            }))
            .when(t.no_party_data > 0, |d| {
                d.child(div().mt(px(8.0)).t_sm().text_color(MUTED).child(format!(
                    "{} match{} without party data, left out of the party numbers",
                    t.no_party_data,
                    if t.no_party_data == 1 { "" } else { "es" }
                )))
            })
    }

    /// Good to the right, bad to the left, with how sure it is as a thin line.
    fn diverging(value: Option<f64>, range: Option<(f64, f64)>) -> Div {
        let at = |v: f64| (0.5 + v.clamp(-12.0, 12.0) / 24.0) as f32;
        let d = div().relative().h(px(8.0)).rounded_full().bg(white(0.06));
        let Some(v) = value else { return d };
        let (a, b) = (at(v.min(0.0)), at(v.max(0.0)));
        d.child(div().absolute().left(relative(0.5)).top(px(-3.0)).bottom(px(-3.0)).w(px(1.0)).bg(white(0.25)))
            .children(range.map(|(lo, hi)| div().absolute().top(px(3.5)).h(px(1.0)).bg(white(0.4)).left(relative(at(lo))).w(relative((at(hi) - at(lo)).max(0.005)))))
            .child(div().absolute().top_0().bottom_0().rounded_full().bg(if v >= 0.0 { WIN } else { LOSS }).left(relative(a)).w(relative((b - a).max(0.015))))
    }

    fn mate(&self, r: &SquadRow, v: &MmrView, names: &Names, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = |k: &str| SharedString::from(format!("{k}-{}", r.puuid));
        let who = v.names.get(&r.puuid).or(r.name.as_ref());
        let (label, color, strength) = match r.verdict.as_str() {
            "biggest drain" => ("Biggest drain", LOSS, 0.18),
            "costs you RR" => ("Costs you RR", LOSS, 0.09),
            "helps you" => ("Helps you", WIN, 0.09),
            "best partner" => ("Best partner", WIN, 0.18),
            "neutral" => ("Neutral", MUTED, 0.08),
            _ => ("Not enough games", FAINT, 0.05),
        };
        let icon = |t: Option<f64>| t.and_then(|t| names.rank(round(t) as i64)).and_then(|r| r.icon);
        let card = r.card_id.as_ref().and_then(|c| v.cards.get(c));
        let initials = who.map(|n| n.0.chars().take(2).collect::<String>().to_uppercase()).unwrap_or("?".into());
        let metric = |k: &'static str, title: &'static str, value: String, hint: String, bar: Div| {
            div()
                .id(id(k))
                .flex_1()
                .min_w_0()
                .child(div().flex().justify_between().child(div().t_xs().text_color(MUTED).child(title)).child(div().t_sm().tabular().text_color(INK).child(value)))
                .child(div().mt(px(10.0)).child(bar))
                .tooltip(tooltip(hint))
        };
        let bits = match r.status {
            PremadeStatus::Loading => "Looking up their rank and MMR…".to_owned(),
            PremadeStatus::Unavailable => "RR data unavailable for them; numbers use your RR in shared games.".into(),
            PremadeStatus::Skipped if r.games >= 2 => "Not looked up: only the 6 players you queue with most are.".into(),
            PremadeStatus::Skipped => "Not looked up (1 game together).".into(),
            PremadeStatus::Ready => {
                let far = r.mmr_gap_vs_you.filter(|g| g.abs() >= 0.5).map(|g| {
                    let n = round(g.abs());
                    format!("{n} division{} {} you", if n == 1.0 { "" } else { "s" }, if g > 0.0 { "under" } else { "over" })
                });
                let l: Vec<String> = [
                    r.their_tier.map(|t| format!("Their rank {}", name(t))),
                    r.their_est_mmr.map(|m| format!("their MMR ~{}{}", name(m), r.their_gap_label.as_ref().map(|l| format!(" ({l})")).unwrap_or_default())),
                    far,
                    r.penalty_risk.then(|| "5-stack penalty risk".into()),
                ]
                .into_iter()
                .flatten()
                .collect();
                if l.is_empty() { "No rank data this act".into() } else { l.join(" · ") }
            }
        };
        let open = self.open.contains(&r.puuid);
        let (me, key) = (cx.entity(), r.puuid.clone());
        let games: Vec<_> = if open {
            r.shared
                .iter()
                .map(|g| {
                    let (word, c) = results(&g.result);
                    let n = |w: f32, t: String, c: Rgba| div().w(px(w)).flex_none().text_right().tabular().text_color(c).child(t);
                    let agent = g.their_agent.as_ref().and_then(|a| names.agent(&json!(a))).and_then(|a| a.1);
                    let top = if g.their_place == 1 {
                        Some("They top")
                    } else if g.your_place == 1 {
                        Some("You top")
                    } else {
                        None
                    };
                    let low = if g.bottom_frag.as_ref() == Some(&r.puuid) {
                        Some("They bottom")
                    } else if g.your_place == 5 {
                        Some("You bottom")
                    } else {
                        None
                    };
                    let frags: Vec<&str> = [top, low].into_iter().flatten().collect();
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .px(px(16.0))
                        .py(px(6.0))
                        .border_t_1()
                        .border_color(white(0.06))
                        .t_xs()
                        .child(div().w(px(52.0)).text_color(MUTED).child(when::day(g.start_time)))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(px(8.0))
                                .text_color(INK)
                                .child(face(agent.as_ref(), 20.0, 6.0, window, cx))
                                .child(g.map_id.as_deref().and_then(|m| names.map(m)).map_or("–".into(), |m| m.name)),
                        )
                        .child(div().w(px(80.0)).tabular().text_color(c).child(format!("{word} {}", g.score.clone().unwrap_or_default())))
                        .child(n(60.0, signed(g.your_rr, 0), tone(g.your_rr)))
                        .child(n(60.0, g.their_rr.map_or("–".into(), |r| signed(r, 0)), g.their_rr.map_or(FAINT, tone)))
                        .child(n(100.0, format!("{} / {}", g.their_acs, g.your_acs), MUTED))
                        .child(div().w(px(130.0)).text_color(MUTED).child(if frags.is_empty() { "–".into() } else { frags.join(" · ") }))
                })
                .collect()
        } else {
            Vec::new()
        };
        let cost = r.rr_cost_estimate.filter(|_| r.eligible).map(|c| {
            div()
                .flex()
                .gap(px(4.0))
                .child(if c < 0.0 { "· cost you about" } else { "· gained you about" })
                .child(div().semibold().text_color(if c < 0.0 { LOSS } else { WIN }).child(format!("{} RR", signed(c, 0))))
        });
        let draws = if r.draws > 0 { format!("–{}", r.draws) } else { String::new() };
        div()
            .flex()
            .items_start()
            .gap(px(16.0))
            .border_b_1()
            .border_color(white(0.06))
            .px(px(20.0))
            .py(px(16.0))
            .child(if card.is_some() {
                face(card, 44.0, 12.0, window, cx)
            } else {
                div().flex().size(px(44.0)).flex_none().items_center().justify_center().rounded(px(12.0)).bg(white(0.08)).t_sm().semibold().text_color(MUTED).child(initials)
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(div().min_w_0().body(16.0, 22.0).semibold().text_color(INK).child(riot_id(id("mate-name"), who, "Teammate", &self.model)))
                            .when(r.their_tier.is_some(), |d| d.child(rank_icon(icon(r.their_tier).as_ref(), 24.0, window, cx)))
                            .when(r.their_est_mmr.is_some(), |d| d.child(div().t_xs().text_color(FAINT).child("est.")).child(rank_icon(icon(r.their_est_mmr).as_ref(), 20.0, window, cx)))
                            .child(
                                div()
                                    .ml_auto()
                                    .flex_none()
                                    .rounded_full()
                                    .bg(if color == MUTED || color == FAINT { white(strength) } else { alpha(color, strength) })
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .t_2xs()
                                    .semibold()
                                    .text_color(color)
                                    .child(label),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .flex()
                            .gap(px(4.0))
                            .t_sm()
                            .tabular()
                            .text_color(MUTED)
                            .child(format!("{} game{} together · {}–{}{draws}", r.games, if r.games == 1 { "" } else { "s" }, r.wins, r.losses))
                            .children(cost),
                    )
                    .when(!r.eligible, |d| d.child(div().mt(px(4.0)).t_xs().text_color(FAINT).child(format!("{} of 3 games needed to rank them.", r.games))))
                    .when(r.eligible && r.thin_baseline, |d| {
                        d.child(div().mt(px(4.0)).t_xs().text_color(FAINT).child(format!(
                            "In nearly every match with you ({} without them), so “with vs without” is left out; ranked on the adjusted impact, their play in your losses and the MMR gap.",
                            r.without_games
                        )))
                    })
                    .when(r.eligible, |d| {
                        let delta = r.shrunk_delta.filter(|_| !r.thin_baseline);
                        d.child(
                            div()
                                .mt(px(16.0))
                                .flex()
                                .gap(px(24.0))
                                .child(metric(
                                    "beta",
                                    "Adjusted impact",
                                    r.beta.map_or("–".into(), |b| format!("{} RR/game", signed(b, 1))),
                                    "Your RR per game with them, with other premades, 5-stacks and lobby difficulty held fixed.".into(),
                                    Self::diverging(r.beta, None),
                                ))
                                .child(metric(
                                    "delta",
                                    "With vs without",
                                    if r.thin_baseline { "too few without".into() } else { delta.map_or("–".into(), |d| format!("{} RR/game", signed(d, 1))) },
                                    format!(
                                        "Your RR per game with them minus without them, pulled towards zero for few games.{}",
                                        r.interval.map(|(a, b)| format!(" 80% interval {} to {}.", signed(a, 1), signed(b, 1))).unwrap_or_default()
                                    ),
                                    Self::diverging(delta, r.interval.filter(|_| delta.is_some())),
                                ))
                                .child(metric(
                                    "losses",
                                    "In your losses",
                                    r.mean_z_losses.map_or("no losses".into(), |z| format!("ACS z {}", signed(z, 2))),
                                    format!(
                                        "Their ACS against the whole lobby in the games you lost together (0 = lobby average). Lowest ACS on your team in {} of them.",
                                        r.bottom_frag_losses.map_or("–".into(), percent)
                                    ),
                                    Self::diverging(r.mean_z_losses.map(|z| z * 8.0), None),
                                )),
                        )
                    })
                    .child(div().mt(px(12.0)).t_xs().text_color(MUTED).child(bits))
                    .child(
                        div()
                            .id(id("mate-open"))
                            .mt(px(8.0))
                            .t_xs()
                            .medium()
                            .text_color(MUTED)
                            .hover(|s| s.text_color(INK))
                            .child(format!("{} {} game{}", if open { "Hide" } else { "Show" }, r.games, if r.games == 1 { "" } else { "s" }))
                            .press(move |_, _, cx| {
                                me.update(cx, |s, cx| {
                                    if !s.open.remove(&key) {
                                        s.open.insert(key.clone());
                                    }
                                    cx.notify();
                                })
                            }),
                    )
                    .when(open, |d| {
                        d.child(
                            div()
                                .mt(px(12.0))
                                .rounded(px(16.0))
                                .bg(white(0.03))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(12.0))
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .t_2xs()
                                        .text_color(FAINT)
                                        .child(div().w(px(52.0)).child("Date"))
                                        .child(div().flex_1().child("Map"))
                                        .child(div().w(px(80.0)).child("Result"))
                                        .child(div().w(px(60.0)).text_right().child("Your RR"))
                                        .child(div().w(px(60.0)).text_right().child("Their RR"))
                                        .child(div().w(px(100.0)).text_right().child("ACS them / you"))
                                        .child(div().w(px(130.0)).child("Frags")),
                                )
                                .children(games),
                        )
                    }),
            )
    }

    fn squad(&self, v: &MmrView, t: &TeamSummary, names: &Names, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let rows: Vec<_> = t.squad.iter().map(|r| self.mate(r, v, names, window, cx)).collect();
        let r = &t.randoms;
        let parts: Vec<String> = [
            Some(format!("{} across {} games", r.appearances, r.games)),
            r.mean_tier.map(|m| format!("average {}{}", name(m), if r.your_tier >= 3.0 { format!(" (you {})", name(r.your_tier)) } else { String::new() })),
            r.mean_z.map(|z| format!("ACS z {}", signed(z, 2))),
            r.bottom_frag_losses.map(|b| format!("bottom frag {} of the time in losses", percent(b))),
            r.solo_rr.map(|s| format!("your solo queue {} RR/game", signed(s, 1))),
        ]
        .into_iter()
        .flatten()
        .collect();
        div()
            .child(div().mb(px(12.0)).flex().items_end().justify_between().child(head("Squad")).child(div().t_xs().text_color(FAINT).child(if v.lookups.0 >= v.lookups.1 {
                "Ranked by estimated RR cost · 3+ games together to be ranked"
            } else {
                "Looking up your regulars…"
            })))
            .child(panel().overflow_hidden().children(rows).when(r.appearances > 0, |d| {
                d.child(
                    div()
                        .flex()
                        .gap(px(16.0))
                        .bg(white(0.02))
                        .px(px(20.0))
                        .py(px(16.0))
                        .child(div().flex().size(px(44.0)).flex_none().items_center().justify_center().rounded(px(12.0)).bg(white(0.05)).child(icon("users-three-regular", 18.0, FAINT)))
                        .child(
                            div()
                                .child(div().body(16.0, 22.0).semibold().text_color(INK).child("Random teammates"))
                                .child(div().mt(px(4.0)).t_sm().tabular().text_color(MUTED).child(parts.join(" · ")))
                                .child(div().mt(px(4.0)).t_xs().text_color(FAINT).child("Aggregate only. Randoms are never named.")),
                        ),
                )
            }))
    }

    fn group_table(title: &'static str, rows: &[HistoryGroup], rr: bool) -> Option<Div> {
        const COLS: [&str; 8] = ["Games", "W–L", "Win", "K/D", "ACS", "ATK rounds", "DEF rounds", "RR"];
        if rows.is_empty() {
            return None;
        }
        let n = if rr { 8 } else { 7 };
        let share = |s: (i64, i64)| if s.1 > 0 { percent(s.0 as f64 / s.1 as f64) } else { "—".into() };
        let cell = |t: String, c: Rgba| div().w(px(82.0)).flex_none().text_right().tabular().text_color(c).child(t);
        let lines = rows.iter().take(14).map(|g| {
            let cells = [
                (g.games.to_string(), INK),
                (format!("{}–{}", g.wins, g.losses), MUTED),
                (share((g.wins as i64, (g.wins + g.losses) as i64)), if g.games < 8 { FAINT } else { INK }),
                (format!("{:.2}", g.kd), INK),
                (if g.acs > 0.0 { g.acs.to_string() } else { "—".into() }, INK),
                (share(g.atk), MUTED),
                (share(g.def), MUTED),
                (signed(g.rr as f64, 0), tone(g.rr as f64)),
            ];
            div()
                .flex()
                .items_center()
                .px(px(16.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(white(0.05))
                .t_sm()
                .child(div().flex_1().min_w_0().truncate().text_color(INK).child(g.label.clone()))
                .children(cells.into_iter().take(n).map(|(t, c)| cell(t, c)))
        });
        Some(
            div().child(div().mb(px(8.0)).px(px(4.0)).t_head(14.0).text_color(INK).child(title)).child(
                panel()
                    .overflow_hidden()
                    .child(div().flex().px(px(16.0)).py(px(8.0)).t_2xs().child(div().flex_1().text_color(FAINT).child(title)).children(COLS.iter().take(n).map(|c| cell((*c).into(), FAINT))))
                    .children(lines),
            ),
        )
    }

    fn insights(&self, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let export = |id: &'static str, label: &'static str, csv: bool| {
            let me = me.clone();
            btn(id, label).small().tone(Tone::Ghost).on_click(move |_, cx| me.update(cx, |s, cx| s.export(csv, cx)))
        };
        let pick = me.clone();
        let top = div()
            .mt(px(40.0))
            .flex()
            .items_end()
            .justify_between()
            .child(
                div()
                    .child(div().t_title(20.0).text_color(INK).child("Your history and insights"))
                    .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child("From matches stored on this PC. Nothing here is Riot’s hidden MMR.")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        segmented("history-queue", ["Competitive", "All queues"], usize::from(self.all_queues), move |i, _, cx| {
                            pick.update(cx, |s, cx| {
                                s.all_queues = i == 1;
                                s.load_history(cx);
                            })
                        })
                        .small(),
                    )
                    .child(export("csv", "Export CSV", true))
                    .child(export("json", "JSON", false)),
            );
        let d = div().flex().flex_col().gap(px(24.0)).child(top);
        let Some(h) = self.history.v.as_ref().and_then(Option::as_ref) else { return d.when(self.history.busy, |d| d.child(div().h(px(256.0)).child(skeleton("history", 20.0)))) };
        let ranked = !self.all_queues;
        let missing = h.gaps.map(|(n, a, b)| {
            div().text_color(WARN).child(format!(
                " · {n} ranked match{} between {} and {} have RR records but no stored details (shown as a gap, not filled in)",
                if n == 1 { "" } else { "es" },
                when::date(a),
                when::date(b)
            ))
        });
        let cards = h.insights.iter().map(|i| {
            let (c, label) = match i.kind {
                Kind::Strength => (WIN, "Strength"),
                Kind::Weakness => (LOSS, "Weakness"),
                Kind::TrendUp => (WIN, "Improving"),
                Kind::TrendDown => (WARN, "Declining"),
                Kind::Info => (DEF, "Pattern"),
            };
            panel()
                .w(relative(0.49))
                .p(px(20.0))
                .child(div().flex().items_center().gap(px(8.0)).t_2xs().text_color(FAINT).child(dot(8.0, c)).child(format!("{label} · {} {} · {} confidence", fmt_num(i.n), i.unit, i.confidence)))
                .child(div().mt(px(8.0)).t_head(15.0).text_color(INK).child(i.title.clone()))
                .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(i.detail.clone()))
                .child(div().mt(px(8.0)).t_2xs().text_color(FAINT).child(i.method.clone()))
        });
        let small = |t: &'static str| div().mb(px(8.0)).px(px(4.0)).t_head(14.0).text_color(INK).child(t);
        let rank = h.updates.iter().map(|u| (u.tier_after as f64 * 100.0 + u.rr_after as f64, format!("{} · {} RR", when::date(u.start_time), signed(u.rr_earned as f64, 0)))).collect();
        let months: Vec<(f64, String)> =
            h.months.iter().map(|m| (if m.wins + m.losses > 0 { round(m.wins as f64 / (m.wins + m.losses) as f64 * 100.0) } else { 0.0 }, format!("{} · {} games", m.key, m.games))).collect();
        d.child(
            div()
                .flex()
                .flex_wrap()
                .t_xs()
                .tabular()
                .text_color(FAINT)
                .child(format!("{} {}matches · {} – {}", fmt_num(h.matches as i64), if ranked { "competitive " } else { "" }, when::date(h.first), when::date(h.last)))
                .children(missing),
        )
        .child(
            div()
                .child(small("Insights"))
                .child(if h.insights.is_empty() {
                    panel().px(px(24.0)).py(px(20.0)).t_sm().text_color(MUTED).child("No difference in your stored matches is big enough to call out yet. That is a result, not a missing feature.")
                } else {
                    div().flex().flex_wrap().gap(px(12.0)).children(cards)
                })
                .child(div().mt(px(8.0)).px(px(4.0)).flex().flex_col().t_xs().text_color(FAINT).children(h.notes.iter().map(|n| div().child(format!("• {n}"))))),
        )
        .when(h.updates.len() > 1, |d| {
            d.child(
                panel()
                    .p(px(20.0))
                    .child(div().mb(px(8.0)).t_xs().text_color(FAINT).child("Rank over time"))
                    .child(charts::line("history-rank", "Rank over time", rank, |x| format!("{} {}", tier_name((x / 100.0).floor(), true), round(x % 100.0)))),
            )
        })
        .when(months.len() > 1, |d| {
            d.child(
                panel()
                    .p(px(20.0))
                    .child(div().mb(px(8.0)).t_xs().text_color(FAINT).child("Win rate by month"))
                    .child(charts::line("history-months", "Win rate by month", months, |x| format!("{}%", round(x))).baseline(50.0)),
            )
        })
        .children(Self::group_table("Maps", &h.maps, ranked))
        .children(Self::group_table("Agents", &h.agents, ranked))
        .children(Self::group_table("Acts", &h.acts, ranked))
        .child(note("How it’s counted. ", "Rounds by side use Riot’s round results (Red attacks rounds 1–12). Win rates under 8 games are greyed out."))
    }

    fn body(&self, v: &MmrView, team: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let names = self.model.read(cx).backend.players.content();
        let column = || div().flex().flex_col().gap(px(20.0));
        let me = v.is_me;
        if !team {
            let e = &v.solo;
            return column()
                .child(self.headline(v, e, &names, None, None, window, cx))
                .when(e.usable > 0, |d| d.children(self.climb(e, v, &names, window, cx)).children(self.forecast(e)).child(self.signals(v, &names, window, cx)).child(self.graph(e, v, &names, false)))
                .when(!e.matches.is_empty(), |d| d.child(self.table(e, v, &names, false, window, cx)))
                .child(div().t_xs().text_color(FAINT).child(format!("Estimate from {} RR changes and lobby ranks. Riot doesn’t show real MMR.", if me { "your" } else { "their" })));
        }
        let e = &v.team;
        let Some(t) = &e.team else { return column() };
        let foot = div().t_xs().text_color(FAINT).child(format!(
            "Estimate from {} RR, lobby ranks and who {} queued with. Riot doesn’t show real MMR. Teammate impact over 25 matches is a rough signal, not a verdict.",
            if me { "your" } else { "their" },
            if me { "you" } else { "they" }
        ));
        let say = |a: &'static str, b: String| panel().p(px(24.0)).child(head(a)).child(div().mt(px(4.0)).max_w(px(672.0)).t_sm().text_color(MUTED).child(b));
        if !t.stacks.iter().any(|s| s.stack.is_some_and(|n| n > 1) && s.games > 0) {
            return column().child(self.tiles(t, v.penalty)).child(say("Only solo games this act", "With no premades there is nothing to adjust for: the lobbies already say it, and the Solo view has the estimate. Queue with friends and this view shows how they move your lobbies and your RR.".into())).child(foot);
        }
        if e.usable < 5 {
            let fives = e.matches.iter().filter(|m| m.excluded.as_deref() == Some("5-stack")).count();
            let why = if fives >= 3 {
                format!("{fives} of the recent matches were 5-stacks. Their RR penalty can only be measured against solo, duo and trio games, so play a few outside a 5-stack to get a team estimate.")
            } else {
                "Play a few more competitive matches this act to get a team estimate.".into()
            };
            return column().child(self.tiles(t, v.penalty)).child(say("Not enough matches yet", why)).child(self.squad(v, t, &names, window, cx)).child(foot);
        }
        let apart = t.lobby_avg_solo.zip(t.lobby_avg_stacked).filter(|(a, b)| (a - b).abs() >= 0.5);
        let under = format!(
            "Team estimate: lobbies corrected for who {} queued with.{}",
            if me { "you" } else { "they" },
            if v.solo.usable > 0 { format!(" Solo estimate: {}.", name(v.solo.est_tier as f64)) } else { String::new() }
        );
        let their = if me { ("Your", "your") } else { ("Their", "their") };
        let extra = div()
            .child(div().mt(px(12.0)).flex().gap(px(16.0)).t_sm().tabular().text_color(MUTED).child(format!("Split {} · Team lobbies {}", percent(t.w_split_used), percent(t.w_team_used))).children(
                t.team_signal.map(|s| div().text_color(FAINT).child(format!("Team-adjusted lobby signal ~{}{}", name(s), t.team_signal_se.map(|e| format!(" (±{e} div.)")).unwrap_or_default()))),
            ))
            .children(apart.map(|(solo, stacked)| {
                let seen = self.model.read(cx).backend.players.content().rank(stacked.round() as i64).and_then(|r| r.icon);
                div().mt(px(12.0)).flex().items_center().gap(px(8.0)).t_sm().text_color(INK).child(rank_icon(seen.as_ref(), 24.0, window, cx)).child(div().min_w_0().child(format!(
                    "{} stacked lobbies average {}, {} solo lobbies {}. {} party pulls {} lobbies {}.",
                    their.0,
                    name(stacked),
                    their.1,
                    name(solo),
                    their.0,
                    their.1,
                    if stacked < solo { "down" } else { "up" }
                )))
            }));
        column()
            .child(self.headline(v, e, &names, Some(under), Some(extra), window, cx))
            .child(self.tiles(t, v.penalty))
            .child(self.squad(v, t, &names, window, cx))
            .children(self.climb(e, v, &names, window, cx))
            .children(self.forecast(e))
            .child(self.graph(e, v, &names, true))
            .child(self.table(e, v, &names, true, window, cx))
            .child(foot)
    }
}

crate::shell::page!(MmrScreen);

impl Render for MmrScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let win = window.viewport_size().width;
        let me = cx.entity();
        let m = self.model.read(cx);
        let (settings, signed_in) = (m.backend.settings.clone(), m.whose().is_some());
        let team = settings.text("mmrView").as_deref() == Some("team");
        let now = m.backend.time.wall_ms();
        let picks: Vec<(String, (String, String))> = match &*m.live {
            Live::InGame(g) => g.mine.iter().chain(&g.theirs).filter(|r| !r.is_me).filter_map(|r| Some((r.puuid.clone(), r.name.clone()?))).collect(),
            Live::AgentSelect(a) => a.allies.iter().chain(&a.enemies).filter(|r| !r.is_me).filter_map(|r| Some((r.puuid.clone(), r.name.clone()?))).collect(),
            _ => Vec::new(),
        };
        let act = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let me = me.clone();
            move |w: &mut Window, cx: &mut App| me.update(cx, |s, cx| f(s, w, cx))
        };
        let shell = self.shell.clone();
        let mine = self.target.is_none();
        let top = div()
            .mb(px(20.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .when(!mine, |d| d.child(round_button("mmr-back", "caret-left-bold", 16.0, "Back (Alt+Left)", Some(click(move |_, cx| _ = shell.update(cx, |s, cx| s.back(cx)))))))
                    .child(div().t_page(win).text_color(INK).child("Estimated MMR")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .h(px(36.0))
                            .w(px(224.0))
                            .items_center()
                            .rounded_full()
                            .bg(white(0.08))
                            .px(px(14.0))
                            .t_sm()
                            .text_color(INK)
                            .reached()
                            .child(Input::new(&self.lookup).text_size(px(13.0)).px_0().appearance(false)),
                    )
                    .child(btn("mmr-find", if self.finding { "Looking…" } else { "Look up" }).disabled(self.finding).on_click(act(Self::find)))
                    .when(signed_in, |d| d.child(btn("mmr-me", "Me").on_click(act(|s, _, cx| s.show(None, cx))))),
            );
        let v = self.view.v.as_ref();
        let pick = {
            let me = me.clone();
            segmented("mmr-view", ["Solo view", "Team view"], usize::from(team), move |i, _, cx| {
                settings.set("mmrView", json!(if i == 1 { "team" } else { "solo" }));
                me.update(cx, |_, cx| cx.notify());
            })
        };
        let body = match v {
            _ if !signed_in && mine => panel()
                .px(px(24.0))
                .py(px(40.0))
                .text_center()
                .child(head("Your Estimated MMR shows here"))
                .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child("Start the Riot Client, or sign in under Settings › Accounts.")),
            Some(v) => self.body(v, team, window, cx),
            None if self.view.busy => div()
                .flex()
                .flex_col()
                .gap(px(20.0))
                .child(div().h(px(188.0)).child(skeleton("mmr-1", 20.0)))
                .child(div().h(px(150.0)).child(skeleton("mmr-2", 20.0)))
                .child(div().h(px(280.0)).child(skeleton("mmr-3", 20.0))),
            None => div(),
        };
        let shown = v.map(|v| v.puuid.clone());
        let lobby = (!picks.is_empty()).then(|| {
            div().mb(px(20.0)).flex().flex_wrap().items_center().gap(px(8.0)).child(div().t_xs().text_color(FAINT).child("In your match")).children(picks.into_iter().map(|(p, (n, t))| {
                let on = shown.as_ref() == Some(&p);
                let me = me.clone();
                div()
                    .id(SharedString::from(format!("pick-{p}")))
                    .flex()
                    .rounded_full()
                    .px(px(12.0))
                    .py(px(4.0))
                    .t_xs()
                    .medium()
                    .bg(if on { WHITE } else { white(0.08) })
                    .text_color(if on { BLACK } else { INK })
                    .child(n)
                    .child(div().text_color(if on { alpha(BLACK, 0.5) } else { FAINT }).child(format!("#{t}")))
                    .press(move |_, _, cx| me.update(cx, |s, cx| s.show(Some(p.clone()), cx)))
            }))
        });
        let refresh = act(|s, _, cx| s.load(cx));
        let page = div()
            .child(top)
            .when(v.is_some(), |d| {
                d.child(div().mb(px(20.0)).flex().items_center().gap(px(12.0)).child(pick).child(
                    btn("mmr-again", if self.view.busy { "Refreshing…" } else { "Refresh" }).small().tone(Tone::Ghost).icon("arrow-clockwise-bold", 14.0).disabled(self.view.busy).on_click(refresh),
                ))
            })
            .children(lobby)
            .children(self.view.err.clone().map(|e| div().mb(px(16.0)).child(error_note(e))))
            .children(v.filter(|v| now - v.at > 10 * 60_000).map(|v| div().mb(px(12.0)).child(saved_note(v.at, now))))
            .child(body)
            .when(mine && v.is_some(), |d| d.child(self.insights(cx)));
        let bar = self.scroll.bar();
        div()
            .relative()
            .size_full()
            .child(
                div().id("mmr").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
                    div()
                        .on_key_up(cx.listener(|s, e, _, cx| {
                            if s.scroll.reveal(e) {
                                cx.notify();
                            }
                        }))
                        .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                            if s.scroll.wheel(e) {
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .pr(px(GUTTER))
                        .child(div().max_w(px(1180.0)).mx_auto().px(px(32.0)).pt(px(28.0)).pb(px(64.0)).child(page)),
                ),
            )
            .children(bar)
    }
}
