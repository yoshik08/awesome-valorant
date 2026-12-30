//! One finished match (`Scoreboard` in `Profiles.tsx`, `RoundBreakdown.tsx`): the table, why it went the way it did, and
//! every round.

use crate::backend::Model;
use crate::career::{WHAT, percent, rating_tone, reasons, riot_id, swing_tone, trs_tone};
use crate::motion::{Scroller, ease_drawer, entered};
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::base::FocusTrapElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Instant;
use sv_core::career::MatchView;
use sv_core::players::priority;
use sv_shared::live::{Ranks, queue_tag};
use sv_shared::rounds::{Buy, EventKind, Reason, RoundAnalysis, fmt_swing, round};

pub struct MatchSheet {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    view: Option<Result<MatchView, String>>,
    round: Option<usize>,
    since: Instant,
    scroll: Scroller,
    focus: FocusHandle,
    _job: Task<()>,
    _model: Subscription,
}

impl MatchSheet {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, id: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let b = model.read(cx).backend.clone();
        let _job = cx.spawn(async move |this, cx| {
            let c = b.career.clone();
            let got = b.rt.spawn(async move { c.match_view(&id).await }).await.unwrap_or_else(|_| Err("Something went wrong. Try again.".into()));
            if let Ok(v) = &got {
                // Peaks come from each player's own record: after the table is up.
                let _in = b.rt.enter();
                v.d.players.iter().for_each(|p| b.players.want_rank(&p.subject, priority::VIEW));
            }
            _ = this.update(cx, |s: &mut Self, cx| {
                s.view = Some(got);
                cx.notify();
            });
        });
        let _model = cx.observe(&model, |_, _, cx| cx.notify());
        Self { model, shell, view: None, round: None, since: Instant::now(), scroll: Scroller::default(), focus, _job, _model }
    }

    #[cfg(feature = "shots")]
    pub fn show_round(&mut self, n: usize, top: f32, cx: &mut Context<Self>) {
        self.round = Some(n);
        self.scroll.jump(top);
        cx.notify();
    }

    fn close(&self) -> Click {
        let shell = self.shell.clone();
        click(move |_, cx| _ = shell.update(cx, |s, cx| s.close_match(cx)))
    }

    fn table(&self, v: &MatchView, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const COLS: [(&str, f32); 10] = [("Rank", 56.0), ("Peak", 48.0), ("K", 40.0), ("D", 40.0), ("A", 40.0), ("ACS", 52.0), ("ADR", 52.0), ("HS%", 52.0), ("FB", 40.0), ("Avg loadout", 88.0)];
        let mut order: Vec<usize> = (0..v.d.players.len()).collect();
        let acs = |i: usize| {
            let p = &v.d.players[i];
            if p.rounds_played >= 3 { round(p.score / p.rounds_played as f64) as i64 } else { 0 }
        };
        order.sort_by(|a, b| v.d.players[*a].team_id.cmp(&v.d.players[*b].team_id).then(acs(*b).cmp(&acs(*a))));
        let players = self.model.read(cx).backend.players.clone();
        let mut last: Option<&str> = None;
        let rows: Vec<_> = order
            .iter()
            .map(|&i| {
                let p = &v.d.players[i];
                let won = v.d.teams.iter().any(|t| t.team_id == p.team_id && t.won);
                let split = last.replace(&p.team_id).is_some_and(|t| t != p.team_id);
                let cell = |n: usize, t: String, c: Rgba| div().w(px(COLS[n].1)).flex_none().text_right().tabular().text_color(c).child(t);
                let some = |x: Option<f64>, u: &str| x.map_or("–".to_owned(), |x| format!("{x}{u}"));
                let (peak, tip) = match players.rank(&p.subject) {
                    Some(Ranks::Done { peak: Some(r), act, .. }) => {
                        (rank_icon(r.icon.as_ref(), 22.0, window, cx).into_any_element(), format!("Peak {}{}", title_case(&r.name), act.map(|a| format!(" · {a}")).unwrap_or_default()))
                    }
                    Some(Ranks::Done { .. }) => (div().text_color(FAINT).child("–").into_any_element(), "No ranked games".into()),
                    Some(Ranks::Error) => (div().text_color(FAINT).child("–").into_any_element(), "Rank lookup failed".into()),
                    _ => (div().size(px(22.0)).child(skeleton(("peak", i), 11.0)).into_any_element(), "Loading".into()),
                };
                let (shell, who) = (self.shell.clone(), p.subject.clone());
                let open = click(move |_, cx| _ = shell.update(cx, |s, cx| s.open_player(who.clone(), cx)));
                let rank = v.ranks[i].as_ref();
                div()
                    .flex()
                    .items_center()
                    .h(px(42.0))
                    .px(px(20.0))
                    .border_t_1()
                    .border_color(white(if split { 0.2 } else { 0.06 }))
                    .when(Some(i) == v.me, |d| d.bg(white(0.05)))
                    .t_sm()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().w(px(3.0)).h(px(24.0)).flex_none().rounded_full().bg(if won { WIN } else { LOSS }))
                            .child(face(v.agents[i].as_ref().and_then(|a| a.1.as_ref()), 28.0, 6.0, window, cx))
                            .child(div().min_w_0().text_color(INK).child(riot_id(("board-name", i), v.names[i].as_ref(), if Some(i) == v.me { "You" } else { "Name unavailable" }, &self.model)))
                            .children((Some(i) != v.me).then(|| crate::met::chip_in(&v.d.match_id, &p.subject, ("board-met", i), cx)).flatten())
                            .child(
                                div()
                                    .id(("board-open", i))
                                    .flex_none()
                                    .p(px(4.0))
                                    .rounded_full()
                                    .hover(|s| s.bg(white(0.1)))
                                    .child(icon("arrow-right-bold", 12.0, FAINT))
                                    .tooltip(tooltip("Open profile"))
                                    .press(move |_, w, cx| open(w, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id(("board-rank", i))
                            .w(px(COLS[0].1))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .child(rank_icon(rank.and_then(|r| r.icon.as_ref()), 22.0, window, cx))
                            .tooltip(tooltip(rank.map_or("Unrated".into(), |r| title_case(&r.name)))),
                    )
                    .child(div().id(("board-peak", i)).w(px(COLS[1].1)).flex_none().flex().justify_end().child(peak).tooltip(tooltip(tip)))
                    .child(cell(2, p.kills.to_string(), INK))
                    .child(cell(3, p.deaths.to_string(), INK))
                    .child(cell(4, p.assists.to_string(), INK))
                    .child(cell(5, Some(acs(i)).filter(|a| *a > 0).map_or("–".into(), |a| a.to_string()), INK))
                    .child(cell(6, some(p.adr, ""), INK))
                    .child(cell(7, some(p.hs_pct, "%"), INK))
                    .child(cell(8, some(p.first_bloods, ""), INK))
                    .child(cell(9, some(p.avg_loadout, ""), MUTED))
            })
            .collect();
        div()
            .child(div().flex().px(px(20.0)).py(px(8.0)).t_2xs().text_color(FAINT).child(div().flex_1().child("Player")).children(COLS.map(|(t, w)| div().w(px(w)).flex_none().text_right().child(t))))
            .children(rows)
            .child(div().px(px(20.0)).py(px(12.0)).t_xs().text_color(FAINT).child("Click a name to copy it; the arrow opens the profile. Peak is the player’s highest rank across acts. ADR, HS%, first bloods and economy come from per-round data; “–” means the match had none."))
    }

    fn round_detail(&self, v: &MatchView, r: &RoundAnalysis, mine: &str) -> Div {
        let name = |p: Option<usize>| p.and_then(|p| v.names[p].as_ref()).map_or("Player".to_owned(), |n| n.0.clone());
        let attack = r.attackers == mine;
        let ours = |wp: f64| if attack { wp } else { 1.0 - wp };
        let won = r.winner.as_deref() == Some(mine);
        let points: Vec<f64> = std::iter::once(r.wp_start).chain(r.events.iter().map(|e| e.wp)).map(ours).collect();
        let color = if won { WIN } else { LOSS };
        let line = points.clone();
        let chart = canvas(
            |_, _, _| {},
            move |b: Bounds<Pixels>, (), window, _| {
                let at = |i: usize, v: f64| point(b.left() + b.size.width * (i as f32 / (line.len() - 1).max(1) as f32), b.top() + px(1.0) + (b.size.height - px(2.0)) * (1.0 - v as f32));
                window.paint_quad(fill(Bounds::new(point(b.left(), b.center().y), size(b.size.width, px(1.0))), white(0.1)));
                let mut p = PathBuilder::stroke(px(2.0));
                for (i, v) in line.iter().enumerate() {
                    if i == 0 { p.move_to(at(i, *v)) } else { p.line_to(at(i, *v)) }
                }
                if let Ok(p) = p.build() {
                    window.paint_path(p, color);
                }
            },
        )
        .size_full();
        let buy = |b: Buy| match b {
            Buy::Pistol => "pistol",
            Buy::Eco => "eco",
            Buy::Force => "force",
            Buy::Full => "full",
        };
        let buys: Vec<String> = r.buys.iter().map(|(t, b)| format!("{} {}", if t == mine { "you" } else { "them" }, buy(*b))).collect();
        let events = r.events.iter().map(|e| {
            let good = if attack { e.delta >= 0.0 } else { e.delta <= 0.0 };
            let what = match e.kind {
                EventKind::Kill => format!("{} killed {}", name(e.actor), name(e.victim)),
                EventKind::Plant => format!("{} planted", name(e.actor)),
                EventKind::Defuse => format!("{} defused", name(e.actor)),
                EventKind::End if won => "Round won".into(),
                EventKind::End => "Round lost".into(),
            };
            div()
                .flex()
                .justify_between()
                .gap(px(12.0))
                .t_sm()
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .gap(px(8.0))
                        .child(div().w(px(28.0)).flex_none().t_2xs().tabular().text_color(FAINT).child(if e.kind == EventKind::End { String::new() } else { format!("{}s", round(e.t / 1000.0)) }))
                        .child(div().min_w_0().truncate().text_color(alpha(INK, 0.9)).child(what)),
                )
                .child(div().flex_none().t_xs().tabular().text_color(if good { WIN } else { LOSS }).child(format!(
                    "{}{}% → {}",
                    if good { "+" } else { "−" },
                    round(e.delta * 100.0).abs(),
                    percent(ours(e.wp))
                )))
        });
        let mut players: Vec<_> = r.players.iter().collect();
        players.sort_by(|a, b| b.swing.total_cmp(&a.swing));
        let lines = players.into_iter().map(|p| {
            let tags: Vec<_> = p.tags.iter().take(2).map(|t| t.label()).collect();
            div()
                .w(relative(0.49))
                .flex()
                .justify_between()
                .gap(px(8.0))
                .t_xs()
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .text_color(if p.team == mine { INK } else { MUTED })
                        .child(name(Some(p.p)))
                        .when(!tags.is_empty(), |d| d.child(div().min_w_0().truncate().text_color(FAINT).child(format!(" · {}", tags.join(", "))))),
                )
                .child(div().flex_none().tabular().text_color(swing_tone(p.swing)).child(fmt_swing(p.swing)))
        });
        div()
            .mt(px(12.0))
            .rounded(px(16.0))
            .bg(white(0.03))
            .p(px(16.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().t_sm().medium().text_color(INK).child(format!("Round {} · {} · {}", r.n + 1, if won { "won" } else { "lost" }, if attack { "attack" } else { "defense" })))
                    .child(div().t_xs().text_color(FAINT).child(format!("Buys: {}", buys.join(" · ")))),
            )
            .child(div().mt(px(12.0)).h(px(64.0)).child(chart))
            .child(div().mt(px(8.0)).flex().flex_col().gap(px(4.0)).child(div().t_xs().text_color(FAINT).child(format!("Start: your side {} to win", percent(points[0])))).children(events))
            .child(div().mt(px(12.0)).flex().flex_wrap().justify_between().gap_y(px(4.0)).children(lines))
    }

    fn breakdown(&self, v: &MatchView, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(a) = &v.analysis else { return div().child(error_note("This match has no round data (Deathmatch and some modes don’t).")) };
        let mine = v.me.map(|m| v.d.players[m].team_id.clone()).unwrap_or_else(|| a.rounds.first().map(|r| r.attackers.clone()).unwrap_or_default());
        let won = v.d.teams.iter().find(|t| t.team_id == mine).map(|t| t.won).filter(|_| v.me.is_some());
        let head = |t: &'static str| div().t_head(16.0).text_color(INK).child(t);
        let story: &[Reason] = a.story.get(&mine).map_or(&[], Vec::as_slice);
        let me = cx.entity();
        let squares = a.rounds.iter().enumerate().map(|(i, r)| {
            let won = r.winner.as_deref() == Some(&mine);
            let c = if won { WIN } else { LOSS };
            let me = me.clone();
            let who = r.mvp.and_then(|m| v.names[m].as_ref()).map(|n| format!(" · biggest swing: {}", n.0)).unwrap_or_default();
            div()
                .id(("round", i))
                .flex()
                .flex_col()
                .w(px(36.0))
                .h(px(44.0))
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(alpha(c, 0.15))
                .border_2()
                .border_color(if self.round == Some(i) { white(0.4) } else { CLEAR })
                .t_2xs()
                .tabular()
                .text_color(c)
                .child((r.n + 1).to_string())
                .when(r.mvp.is_some() && r.mvp == v.me, |d| d.child(icon("star-fill", 8.0, c)))
                .tooltip(tooltip(format!("Round {}{who}", r.n + 1)))
                .press(move |_, _, cx| {
                    me.update(cx, |s, cx| {
                        s.round = if s.round == Some(i) { None } else { Some(i) };
                        cx.notify();
                    })
                })
        });
        let mut order: Vec<_> = a.players.iter().collect();
        order.sort_by(|x, y| (x.team != mine).cmp(&(y.team != mine)).then(y.swing.total_cmp(&x.swing)));
        let cards: Vec<_> = order
            .into_iter()
            .map(|p| {
                let four = |l: Vec<Div>| div().mt(px(10.0)).flex().gap(px(8.0)).children(l.into_iter().map(|d| d.flex_1()));
                div()
                    .w(relative(0.49))
                    .rounded(px(16.0))
                    .bg(white(0.04))
                    .border_1()
                    .border_color(if Some(p.p) == v.me { white(0.2) } else { CLEAR })
                    .p(px(16.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(face(v.agents[p.p].as_ref().and_then(|a| a.1.as_ref()), 36.0, 8.0, window, cx))
                            .child(div().flex_1().min_w_0().child(div().t_sm().medium().text_color(INK).child(riot_id(("card-name", p.p), v.names[p.p].as_ref(), "Player", &self.model))).child(
                                div().t_xs().text_color(MUTED).child(format!("{} · {}/{}/{} · {} ACS", v.agents[p.p].as_ref().map_or("—", |a| a.0.as_str()), p.kills, p.deaths, p.assists, p.acs)),
                            ))
                            .child(rank_icon(v.ranks[p.p].as_ref().and_then(|r| r.icon.as_ref()), 24.0, window, cx)),
                    )
                    .child(four(vec![
                        stat("Round impact", fmt_swing(p.swing), swing_tone(p.swing)),
                        stat("Rating", format!("{:.2}", p.rating), rating_tone(p.rating)),
                        stat("≈ Tracker", p.trs.to_string(), trs_tone(p.trs)),
                        stat("KAST", percent(p.kast), INK),
                    ]))
                    .child(four(vec![
                        stat("Opening W–L", format!("{}–{}", p.opening_wins, p.opening_losses), INK),
                        stat("Dmg Δ/round", format!("{}{}", if p.ddelta >= 0.0 { "+" } else { "" }, p.ddelta), if p.ddelta >= 0.0 { INK } else { LOSS }),
                        stat("Clutches", format!("{}/{}", p.clutches_won, p.clutches_won + p.clutches_lost), INK),
                        stat("Util / round", p.casts_per_round.map_or("–".into(), |c| format!("{c:.1}")), INK),
                    ]))
                    .child(div().mt(px(12.0)).flex().flex_col().gap(px(8.0)).child(reasons(p.praise.iter().take(3), true)).child(reasons(p.blame.iter().take(3), false)))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .when(!story.is_empty(), |d| {
                d.child(
                    panel()
                        .p(px(20.0))
                        .child(head(match won {
                            Some(true) => "Why you won",
                            Some(false) => "Why you lost",
                            None => "How it went",
                        }))
                        .child(
                            div()
                                .mt(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(reasons(story.iter().filter(|r| r.weight > 0.0).take(4), true))
                                .child(reasons(story.iter().filter(|r| r.weight < 0.0).take(4), false)),
                        ),
                )
            })
            .child(
                panel()
                    .p(px(20.0))
                    .child(div().flex().justify_between().child(head("Rounds")).child(div().t_xs().text_color(FAINT).child("Click a round · star = your biggest swing")))
                    .child(div().mt(px(12.0)).flex().flex_wrap().gap(px(6.0)).children(squares))
                    .children(self.round.and_then(|r| a.rounds.get(r)).map(|r| self.round_detail(v, r, &mine))),
            )
            .child(div().flex().flex_wrap().justify_between().gap_y(px(12.0)).children(cards))
            .child(div().t_2xs().text_color(FAINT).child(WHAT))
    }
}

impl Render for MatchSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scroll.follow(window, cx);
        let t = entered(self.since, 320, ease_drawer, window, cx);
        let v = window.viewport_size();
        let (w, h) = ((f32::from(v.width) - 64.0).min(1160.0), f32::from(v.height) - 88.0);
        let title = match &self.view {
            Some(Ok(v)) => {
                // Yours first, as the match lists write it.
                let mut teams: Vec<_> = v.d.teams.iter().collect();
                let mine = v.me.map(|m| &v.d.players[m].team_id);
                teams.sort_by_key(|t| Some(&t.team_id) != mine);
                let score: Vec<String> = teams.iter().map(|t| t.rounds_won.to_string()).collect();
                div().child(div().t_xs().text_color(MUTED).child(format!("Match · {} · {}", queue_tag(v.d.queue_id.as_deref()), when::moment(v.d.start_time)))).child(
                    div().flex().gap(px(10.0)).t_head(18.0).text_color(INK).child(v.map.clone()).child(div().tabular().text_color(MUTED).child(if score.len() == 2 {
                        score.join(" – ")
                    } else {
                        String::new()
                    })),
                )
            }
            _ => div().child(div().t_xs().text_color(MUTED).child("Match")).child(div().t_head(18.0).text_color(INK).child("…")),
        };
        let copy = match &self.view {
            Some(Ok(v)) => {
                let mut teams: Vec<(&str, Vec<String>)> = Vec::new();
                for (p, n) in v.d.players.iter().zip(&v.names) {
                    let Some((n, t)) = n else { continue };
                    let id = if t.is_empty() { n.clone() } else { format!("{n}#{t}") };
                    match teams.iter_mut().find(|x| x.0 == p.team_id) {
                        Some(x) => x.1.push(id),
                        None => teams.push((&p.team_id, vec![id])),
                    }
                }
                let n: usize = teams.iter().map(|t| t.1.len()).sum();
                let text = teams.into_iter().map(|t| t.1.join("\n")).collect::<Vec<_>>().join("\n\n");
                let model = self.model.clone();
                (n > 0).then(|| {
                    btn("board-copy", "Copy names").small().tone(Tone::Ghost).icon("copy-regular", 14.0).on_click(move |_, cx| {
                        crate::out::copy(text.clone(), cx);
                        model.update(cx, |m, cx| m.toast(crate::backend::Level::Ok, format!("Copied {n} names").into(), cx));
                    })
                })
            }
            _ => None,
        };
        let body = match self.view.take() {
            None => div().p(px(20.0)).child(div().h(px(420.0)).child(skeleton("board", 16.0))),
            Some(Err(e)) => {
                let d = div().p(px(20.0)).child(error_note(e.clone()));
                self.view = Some(Err(e));
                d
            }
            Some(Ok(v)) => {
                let d = div().child(self.table(&v, window, cx)).child(div().border_t_1().border_color(white(0.08)).p(px(20.0)).child(self.breakdown(&v, window, cx)));
                self.view = Some(Ok(v));
                d
            }
        };
        let (close, away) = (self.close(), self.close());
        let bar = self.scroll.bar();
        div().id("match-back").absolute().size_full().occlude().flex().items_center().justify_center().pt(px(28.0)).bg(alpha(BLACK, 0.7 * t)).on_click(move |_, w, cx| away(w, cx)).child(
            div()
                .id("match-sheet")
                .occlude()
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" {
                        cx.stop_propagation();
                        _ = s.shell.update(cx, |s, cx| s.close_match(cx));
                    }
                }))
                .on_click(|_, _, cx| cx.stop_propagation())
                .relative()
                .top(px(24.0 * (1.0 - t)))
                .opacity(t.max(0.01))
                .flex()
                .flex_col()
                .w(px(w))
                .max_h(px(h))
                .overflow_hidden()
                .rounded(px(24.0))
                .bg(SURFACE)
                .border_1()
                .border_color(white(0.12))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .px(px(20.0))
                        .py(px(12.0))
                        .border_b_1()
                        .border_color(white(0.08))
                        .child(title)
                        .child(div().flex().gap(px(8.0)).children(copy).child(btn("board-close", "Close").small().on_click(move |w, cx| close(w, cx)))),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div().id("match-scroll").max_h(px(h - 64.0)).overflow_y_scroll().track_scroll(&self.scroll.handle).child(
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
                                    .child(body),
                            ),
                        )
                        .children(bar),
                )
                .focus_trap("match-sheet", &self.focus),
        )
    }
}
