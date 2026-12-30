//! The Live screen (`screens/Live.tsx`): waiting, menus, queue, agent select and the match.
use crate::backend::{Level, Model};
use crate::career::{outcome, trs_tone};
use crate::load::{self, Load};
use crate::mmrchip::mmr_chip;
use crate::motion::{Scroller, ease_out, entered, fade_out};
use crate::pictures::Look;
use crate::shell::{Shell, View};
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::time::{Duration, Instant};
use sv_core::mmr::MmrView;
use sv_shared::career::Lifetime;
use sv_shared::format::clock;
use sv_shared::live::{AgentSelect, Game, Live, MapInfo, Past, Queue, Rank, Ranks, Row, StartSide, form, mains, sv_score, tracker_estimate, tracker_url};

#[path = "agent_cards.rs"]
mod agent_cards;

const ATTACK: Rgba = Rgba { r: 1.0, g: 0.42, b: 0.38, a: 1.0 };
const PARTIES: [u32; 5] = [0xf5c451, 0x5ab0ff, 0xc38cff, 0x5fd39a, 0xff8a5c];

pub struct LiveScreen {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    /// Compact: the one open row per team (yours, theirs). Detailed: the closed ones.
    open: [Option<String>; 2],
    closed: std::collections::HashSet<String>,
    lifetimes: std::collections::HashMap<String, Option<Result<Lifetime, String>>>,
    /// The estimates asked for in opened rows. These and the lifetimes are forgotten with the match.
    chips: std::collections::HashMap<String, Load<MmrView>>,
    of_match: Option<String>,
    /// Since when this match is on screen: its rows come in one after another.
    since: Instant,
    scroll: Scroller,
    _tick: Task<()>,
    _model: Subscription,
}

impl LiveScreen {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        // Only queue and agent select count seconds.
        let _tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let Ok(()) = this.update(cx, |s: &mut Self, cx| {
                    if matches!(*s.model.read(cx).live, Live::Queue(_) | Live::AgentSelect(_)) {
                        cx.notify();
                    }
                }) else {
                    return;
                };
            }
        });
        let _model = cx.observe(&model, |s: &mut Self, m, cx| {
            let now = match_of(&m.read(cx).live).map(String::from);
            if s.of_match != now {
                (s.of_match, s.since) = (now, Instant::now());
                s.lifetimes.clear();
                s.chips.clear();
            }
            cx.notify();
        });
        Self {
            model,
            shell,
            open: [None, None],
            closed: Default::default(),
            lifetimes: Default::default(),
            chips: Default::default(),
            of_match: None,
            since: Instant::now(),
            scroll: Scroller::default(),
            _tick,
            _model,
        }
    }

    fn copy(&self, text: String, said: String) -> Click {
        let model = self.model.clone();
        click(move |_, cx| {
            crate::out::copy(text.clone(), cx);
            model.update(cx, |m, cx| m.toast(Level::Ok, said.clone().into(), cx));
        })
    }

    fn name(&self, r: &Row, id: SharedString) -> AnyElement {
        match &r.name {
            Some((name, tag)) => {
                let full = if tag.is_empty() { name.clone() } else { format!("{name}#{tag}") };
                let on = self.copy(full.clone(), format!("Copied {full}"));
                div()
                    .id(id)
                    .min_w_0()
                    .flex()
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(div().min_w_0().truncate().child(name.clone()))
                    .when(!tag.is_empty(), |d| d.child(div().flex_none().text_color(FAINT).child(format!("#{tag}"))))
                    .press(move |_, w, cx| {
                        cx.stop_propagation();
                        on(w, cx);
                    })
                    .into_any_element()
            }
            // Riot gave no name: the agent stands in for it.
            None if r.no_name => div().child(r.agent.as_ref().map_or_else(|| format!("Player {}", r.number), |a| a.0.clone())).into_any_element(),
            None => div().w(px(112.0)).h(px(14.0)).child(skeleton(id, 7.0)).into_any_element(),
        }
    }

    fn is_detailed(&self, players: usize, window: &Window, cx: &App) -> bool {
        match self.model.read(cx).backend.settings.text("liveDensity").as_deref() {
            Some("detailed") => true,
            Some("compact") => false,
            _ => f32::from(window.viewport_size().width) - 236.0 >= 1100.0 && players < 10,
        }
    }

    fn toggle(&mut self, who: &str, enemy: bool, detailed: bool, cx: &mut Context<Self>) {
        if detailed {
            if self.closed.remove(who) {
                // Closed and opened again: that asks for it, as the original has it.
                self.ask(who.into(), cx);
            } else {
                self.closed.insert(who.into());
            }
        } else {
            let o = &mut self.open[usize::from(enemy)];
            *o = if o.as_deref() == Some(who) { None } else { Some(who.into()) };
            if o.is_some() {
                self.ask(who.into(), cx);
            }
        }
        cx.notify();
    }

    fn ask(&mut self, who: String, cx: &mut Context<Self>) {
        self.lifetime(who.clone(), cx);
        self.chip(who, cx);
    }

    /// One at a time for each player, behind everything on screen.
    fn chip(&mut self, who: String, cx: &mut Context<Self>) {
        if self.chips.contains_key(&who) {
            return;
        }
        let b = self.model.read(cx).backend.clone();
        let (id, key) = (who.clone(), who.clone());
        let job = load::run(
            b,
            cx,
            move |b, show| async move { b.career.estimate(&id, None, true, show).await },
            move |s: &mut Self, got, cx| {
                if let Some(l) = s.chips.get_mut(&key) {
                    match got {
                        Ok(v) => l.v = Some(v),
                        Err(e) => (l.busy, l.err) = (false, e),
                    }
                    cx.notify();
                }
            },
        );
        self.chips.insert(who, Load { v: None, busy: true, err: None, job });
    }

    /// Only for a row somebody opened: a whole roster's would be hundreds of requests.
    fn lifetime(&mut self, who: String, cx: &mut Context<Self>) {
        if self.lifetimes.contains_key(&who) {
            return;
        }
        self.lifetimes.insert(who.clone(), None);
        let b = self.model.read(cx).backend.clone();
        cx.spawn(async move |this, cx| {
            let (c, id) = (b.career.clone(), who.clone());
            let last = std::sync::Arc::new(std::sync::Mutex::new(None));
            let put = last.clone();
            let end = b.rt.spawn(async move { c.lifetime(&id, 20, move |v| *put.lock().unwrap() = Some(v)).await }).await.unwrap_or_else(|_| Err(String::new()));
            let got = last.lock().unwrap().take();
            _ = this.update(cx, |s, cx| {
                // Not there any more: the match it was asked in is over.
                if let Some(l) = s.lifetimes.get_mut(&who) {
                    *l = Some(got.ok_or_else(|| end.err().unwrap_or_default()));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What an opened row says.
    fn detail(&self, r: &Row, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = |k: &str| SharedString::from(format!("{k}-{}", r.puuid));
        let mut half = |k: &'static str, rank: Option<&Rank>, text: String| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(10.0))
                .child(rank_icon(rank.and_then(|r| r.icon.as_ref()), 32.0, window, cx))
                .child(div().min_w_0().child(div().t_2xs().text_color(FAINT).child(k)).child(div().truncate().t_sm().medium().text_color(INK).child(text)))
        };
        let (now, best) = match &r.ranks {
            Ranks::Done { current, rr, peak, act } => (
                half("Current", current.as_ref(), current.as_ref().map_or("Unrated".into(), |c| format!("{} · {rr} RR", title_case(&c.name)))),
                half("Peak", peak.as_ref(), peak.as_ref().map_or("Unrated".into(), |p| format!("{}{}", title_case(&p.name), act.as_ref().map(|a| format!(" · {a}")).unwrap_or_default()))),
            ),
            Ranks::Error => (half("Current", r.rank(), "—".into()), half("Peak", None, "—".into())),
            Ranks::Loading => (half("Current", r.rank(), "…".into()), half("Peak", None, "…".into())),
        };
        let score = match sv_score(r.past.iter().map(|p| &p.line)) {
            Some(s) => div().flex().map(|d| if narrow { d.flex_col().gap(px(4.0)) } else { d.gap(px(12.0)) }).children(
                [
                    ("SV", s.score.to_string()),
                    ("ACS", format!("{:.0}", s.acs)),
                    ("K/D", format!("{:.2}", s.kd)),
                    ("ADR", format!("{:.0}", s.adr)),
                    ("HS%", format!("{:.0}%", s.hs)),
                    ("FB/rd", format!("{:.2}", s.first_kills)),
                    ("W–L", format!("{}–{}", s.won, s.lost)),
                ]
                .map(|(k, v)| {
                    if !narrow {
                        return stat(k, v, INK).flex_1();
                    }
                    let k = match k {
                        "SV" => "SV Score",
                        "FB/rd" => "FB / round",
                        k => k,
                    };
                    div().flex().items_center().justify_between().gap(px(8.0)).child(div().t_xs().text_color(FAINT).child(k)).child(div().t_sm().tabular().text_color(INK).child(v))
                }),
            ),
            None => div().t_xs().text_color(MUTED).child(if r.past_done { "No SV Score: fewer than 3 recent matches with round data." } else { "Loading recent matches…" }),
        };
        let games: Vec<_> = r
            .past
            .iter()
            .map(|p| {
                let l = &p.line;
                let c = outcome(Some(l.result));
                let n = |w: f32, t: String, c: Rgba| div().w(px(w)).flex_none().text_right().tabular().text_color(c).child(t);
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .py(px(4.0))
                    .t_xs()
                    .child(div().w(px(4.0)).h(px(16.0)).flex_none().rounded_full().bg(c))
                    .when(!narrow, |d| d.child(face(p.agent.as_ref().and_then(|a| a.1.as_ref()), 20.0, 6.0, window, cx)))
                    .child(div().flex_1().min_w_0().truncate().text_color(alpha(INK, 0.9)).child(p.map.clone()))
                    .child(n(56.0, format!("{}/{}/{}", l.kills, l.deaths, l.assists), alpha(INK, 0.9)))
                    .when(!narrow, |d| d.child(n(52.0, if l.acs > 0 { format!("{} ACS", l.acs) } else { "–".into() }, MUTED)))
                    .child(n(40.0, l.score.clone(), c))
            })
            .collect();
        let life = match self.lifetimes.get(&r.puuid) {
            Some(Some(Ok(l))) => {
                let t = &l.totals;
                let parts: Vec<String> = [
                    Some(format!("{} matches", l.matches)),
                    l.win_rate().map(|w| format!("{w}% WR")),
                    Some(format!("{:.2} K/D", t.form.kd)),
                    Some(format!("{} ACS", t.form.acs)),
                    t.adr.map(|a| format!("{a} ADR")),
                ]
                .into_iter()
                .flatten()
                .collect();
                div().t_xs().flex().gap(px(4.0)).text_color(FAINT).child("Lifetime").child(div().tabular().text_color(alpha(INK, 0.9)).child(parts.join(" · "))).into_any_element()
            }
            Some(Some(Err(e))) => div().t_xs().text_color(FAINT).child(format!("Lifetime unavailable: {e}")).into_any_element(),
            Some(None) => div().w(px(260.0)).h(px(14.0)).child(skeleton(id("life"), 6.0)).into_any_element(),
            None => {
                let (me, who) = (cx.entity(), r.puuid.clone());
                div()
                    .flex()
                    .child(btn(id("life-ask"), "Show lifetime and estimated MMR").small().on_click(move |_, cx| {
                        let who = who.clone();
                        me.update(cx, |s, cx| {
                            s.ask(who, cx);
                            cx.notify();
                        })
                    }))
                    .into_any_element()
            }
        };
        let seen = self.lifetimes.contains_key(&r.puuid);
        // A failed estimate leaves no chip behind.
        let chip = self.chips.get(&r.puuid).filter(|l| l.busy || l.v.is_some()).map(|l| {
            let icon = l.v.as_ref().and_then(|v| self.model.read(cx).backend.players.content().rank(v.solo.est_tier)).and_then(|r| r.icon);
            mmr_chip(l.v.as_ref(), icon, r.puuid.clone(), self.shell.clone(), window, cx)
        });
        let (shell, who) = (self.shell.clone(), r.puuid.clone());
        let tracker =
            r.name.as_ref().and_then(|(n, t)| tracker_url(n, t)).map(|u| btn(id("tracker"), "tracker.gg").small().icon("arrow-square-out-bold", 12.0).on_click(move |_, cx| crate::out::web(&u, cx)));
        div()
            .mt(px(12.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            // Buttons and numbers in here don't close the row.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().gap(px(12.0)).when(narrow, |d| d.flex_col()).child(now).child(best))
            .child(div().rounded(px(16.0)).bg(white(0.04)).px(px(12.0)).py(px(10.0)).child(score))
            .when(!games.is_empty(), |d| d.child(div().children(games)))
            .child(life)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .children(chip)
                    .when(seen, |d| {
                        d.child(btn(id("profile"), "Full profile").small().icon("arrow-right-bold", 12.0).on_click(move |_, cx| _ = shell.update(cx, |s, cx| s.open_player(who.clone(), cx))))
                    })
                    .children(tracker),
            )
    }

    /// Row `i` of `n` on its way in: readable from the first frame, and all settled in a quarter of a second.
    fn coming_in<E: Styled>(&self, row: E, i: usize, n: usize, window: &Window, cx: &App) -> E {
        let start = self.since + Duration::from_millis(60 * i as u64 / n.max(1) as u64);
        let t = if Instant::now() < start && !cx.reduce_motion() {
            window.request_animation_frame();
            0.0
        } else {
            entered(start, 180, ease_out, window, cx)
        };
        if t >= 1.0 { row } else { row.opacity(0.35 + 0.65 * t).top(px(6.0 * (1.0 - t))) }
    }

    fn row(&self, r: &Row, enemy: bool, detailed: bool, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = if detailed { !self.closed.contains(&r.puuid) } else { self.open[usize::from(enemy)].as_deref() == Some(&r.puuid) };
        let line = self.line(r, enemy, window, cx);
        let detail = open.then(|| self.detail(r, false, window, cx));
        let (me, who) = (cx.entity(), r.puuid.clone());
        div()
            .id(SharedString::from(format!("live-row-{}", r.puuid)))
            .relative()
            .mx(px(8.0))
            .rounded(px(22.0))
            .px(px(10.0))
            .py(px(8.0))
            .when(r.is_me, |d| d.bg(white(0.05)))
            .when(!r.is_me, |d| d.hover(|s| s.bg(white(0.03))))
            .child(line)
            .children(detail)
            .press(move |_, _, cx| me.update(cx, |s, cx| s.toggle(&who, enemy, detailed, cx)))
    }

    fn line(&self, r: &Row, enemy: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = |k: &str| SharedString::from(format!("{k}-{}-{}", r.team, r.puuid));
        let face = r.agent.as_ref().and_then(|a| a.1.clone()).and_then(|i| art(&[i], 36.0, 36.0, Look::Cover, 18.0, 1.0, 0.0, window, cx));
        let (doing, color) = match r.picking.as_deref() {
            None => ("", FAINT),
            Some("locked") => ("Locked · ", DEF),
            Some("selected") => ("Picking · ", FAINT),
            Some(_) => ("Choosing · ", FAINT),
        };
        let agent = match (&r.agent, &r.name) {
            (Some(_), None) if r.no_name => format!("Player {}", r.number),
            (Some(a), _) => a.0.clone(),
            _ => "—".into(),
        };
        let level = r.level.map_or(String::new(), |l| format!(" · Lv {l}"));
        let line = format!("{doing}{agent}{level}");
        let paint = |c: Rgba, bold: bool| HighlightStyle { color: Some(crate::theme::hsla(c)), font_weight: bold.then_some(FontWeight::SEMIBOLD), ..Default::default() };
        let colors = vec![(0..doing.len(), paint(color, color == DEF)), (line.len() - level.len()..line.len(), paint(FAINT, false))];
        let badge = |t: String, fg: Rgba, bg: Rgba| div().flex_none().rounded_full().bg(bg).px(px(8.0)).py(px(2.0)).t_2xs().semibold().text_color(fg).child(t);
        let party = r.party.map(|(n, size)| (rgb(PARTIES[n % PARTIES.len()]), format!("{} {} · {size}", if enemy { "Enemy party" } else { "Party" }, (b'A' + (n % 26) as u8) as char)));
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(12.0))
            .children(party.as_ref().map(|p| div().absolute().left(px(-10.0)).top_0().bottom_0().w(px(3.0)).rounded_full().bg(p.0)))
            .child(div().relative().size(px(36.0)).flex_none().rounded_full().bg(white(0.05)).children(face))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .h(px(18.0))
                            .t_sm()
                            .medium()
                            .text_color(INK)
                            .child(self.name(r, id("name")))
                            .when(r.is_me, |d| d.child(badge("You".into(), INK, white(0.15))))
                            .children(party.map(|(c, t)| badge(t, c, alpha(c, 0.12))))
                            .children((!r.is_me).then(|| crate::met::chip(&r.puuid, id("met"), cx)).flatten()),
                    )
                    .child(div().mt(px(1.0)).flex().min_w_0().t_xs().text_color(MUTED).child(div().min_w_0().truncate().child(StyledText::new(line).with_highlights(colors))).children(self.mains(
                        r,
                        id("mains"),
                        window,
                        cx,
                    ))),
            )
            .child(self.ranks(r, id("rank"), window, cx))
            .child(Self::score(r, id("score")))
            .child(Self::pips(r, &id("pip")))
    }

    fn score(r: &Row, id: SharedString) -> Stateful<Div> {
        let d = div().id(id.clone()).flex().flex_col().flex_none().w(px(36.0)).items_end();
        let estimate = tracker_estimate(r.past.iter().map(|p| &p.line));
        match sv_score(r.past.iter().map(|p| &p.line)) {
            Some(s) => d
                .child(div().t_num(15.0).text_color(if s.score >= 400 { INK } else { MUTED }).child(s.score.to_string()))
                .children(estimate.map(|t| div().t_2xs().tabular().text_color(trs_tone(t as f64)).child(format!("≈{t}"))))
                .tooltip(tooltip(
                    format!(
                        "SV Score {} from {} matches\nACS {:.0} · K/D {:.2} · ADR {:.0}\nHS {:.0}% · first kills {:.2} a round · {}W {}L",
                        s.score, s.matches, s.acs, s.kd, s.adr, s.hs, s.first_kills, s.won, s.lost
                    ) + &estimate.map(|t| format!("\n≈ Tracker Score {t}: an estimate, its formula is private")).unwrap_or_default(),
                )),
            None if !r.past_done => d.child(div().w(px(32.0)).h(px(14.0)).child(skeleton(id, 7.0))),
            None => d.t_sm().text_color(FAINT).child("—").tooltip(tooltip("Fewer than 3 recent matches with round data")),
        }
    }

    fn mains(&self, r: &Row, id: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let m = mains(&r.past);
        let text = m.iter().map(|(n, _, g)| format!("{n} {g}/{}", r.past.len())).collect::<Vec<_>>().join(" · ");
        let faces: Vec<_> = m
            .into_iter()
            .filter_map(|m| m.1)
            .map(|i| div().relative().size(px(16.0)).rounded(px(5.0)).bg(white(0.05)).children(art(&[i], 16.0, 16.0, Look::Cover, 5.0, 1.0, 0.0, window, cx)))
            .collect();
        (!faces.is_empty()).then(|| div().id(id).ml(px(8.0)).flex().flex_none().gap(px(4.0)).children(faces).tooltip(tooltip(format!("Recent mains: {text}"))))
    }

    /// The last five results, newest first.
    fn pips(r: &Row, id: &str) -> Div {
        div().flex().flex_none().w(px(70.0)).gap(px(4.0)).children((0..5).map(|i| {
            let key = SharedString::from(format!("{id}-{i}"));
            let pip = div().id(key.clone()).w(px(10.0)).h(px(20.0)).rounded_full();
            match r.past.get(i) {
                Some(p) => {
                    let l = &p.line;
                    let acs = if l.acs > 0 { format!(" · {} ACS", l.acs) } else { String::new() };
                    let agent = p.agent.as_ref().map_or("—", |a| a.0.as_str());
                    pip.bg(outcome(Some(l.result))).tooltip(tooltip(format!("{} · {} · {}\n{agent} · {} / {} / {}{acs}", p.map, p.queue, l.score, l.kills, l.deaths, l.assists)))
                }
                None if !r.past_done => pip.child(skeleton(key, 5.0)),
                None => pip.border_1().border_color(white(0.12)),
            }
        }))
    }

    fn last_five(&self, r: &Row, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (won, lost, kd, acs) = form(&r.past);
        let line = |p: &Past, window: &mut Window, cx: &mut Context<Self>| {
            let face = p.agent.as_ref().and_then(|a| a.1.clone()).and_then(|i| art(&[i], 40.0, 40.0, Look::Cover, 20.0, 1.0, 0.0, window, cx));
            let l = &p.line;
            let c = outcome(Some(l.result));
            div()
                .flex()
                .items_center()
                .gap(px(14.0))
                .px(px(12.0))
                .py(px(10.0))
                .child(div().w(px(6.0)).h(px(32.0)).rounded_full().bg(c))
                .child(div().relative().size(px(40.0)).flex_none().rounded_full().bg(white(0.05)).children(face))
                .child(div().flex_1().min_w_0().child(div().body(16.0, 22.0).semibold().text_color(INK).child(p.map.clone())).child(div().t_xs().text_color(MUTED).child(format!(
                    "{} · {}",
                    p.agent.as_ref().map_or("—", |a| a.0.as_str()),
                    p.queue
                ))))
                .child(div().w(px(76.0)).text_right().t_sm().tabular().text_color(INK).child(format!("{}/{}/{}", l.kills, l.deaths, l.assists)))
                .child(div().w(px(64.0)).text_right().t_sm().tabular().text_color(MUTED).child(if l.acs > 0 { format!("{} ACS", l.acs) } else { "–".into() }))
                .child(div().w(px(52.0)).text_right().t_num(16.0).text_color(c).child(l.score.clone()))
        };
        let lines: Vec<_> = r.past.iter().map(|p| line(p, window, cx)).collect();
        let part = |t: String, c: Rgba| div().text_color(c).child(t);
        panel()
            .flex_1()
            .min_w_0()
            .px(px(12.0))
            .pb(px(12.0))
            .child(div().flex().items_center().justify_between().px(px(12.0)).pt(px(20.0)).pb(px(8.0)).child(div().t_head(16.0).text_color(INK).child("Last five matches")).when(
                !lines.is_empty(),
                |d| {
                    d.child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .t_sm()
                            .tabular()
                            .child(part(format!("{won}W"), WIN))
                            .child(part(format!("{lost}L"), LOSS))
                            .child(part("· K/D".into(), MUTED))
                            .child(part(format!("{kd:.2}"), INK))
                            .child(part("· ACS".into(), MUTED))
                            .child(part(acs.to_string(), INK)),
                    )
                },
            ))
            .when(lines.is_empty() && r.past_done, |d| d.child(div().px(px(12.0)).py(px(12.0)).t_sm().text_color(MUTED).child("No recent matches.")))
            .when(!r.past_done, |d| d.children((lines.len()..5).map(|i| div().mx(px(12.0)).my(px(10.0)).h(px(40.0)).child(skeleton(("past", i), 12.0)))))
            .children(lines)
    }

    fn ranks(&self, r: &Row, id: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut badge = |rank: Option<&Rank>, size: f32, cx: &mut Context<Self>| {
            let picture = rank.and_then(|r| r.icon.clone()).and_then(|i| art(&[i], size, size, Look::Contain, 0.0, 1.0, 0.0, window, cx));
            div().relative().size(px(size)).flex_none().when(rank.is_none(), |d| d.rounded_full().border_1().border_color(white(0.15))).children(picture)
        };
        let now = r.rank().cloned();
        let box_ = div().id(id.clone()).flex().flex_none().w(px(60.0)).items_center().gap(px(6.0));
        match &r.ranks {
            Ranks::Error if now.is_none() => box_.t_sm().text_color(FAINT).child("—").tooltip(tooltip("Rank unavailable")),
            Ranks::Loading if now.is_none() => box_
                .child(div().size(px(24.0)).child(skeleton(SharedString::from(format!("{id}-now")), 12.0)))
                .child(div().size(px(18.0)).child(skeleton(SharedString::from(format!("{id}-peak")), 9.0))),
            Ranks::Done { rr, peak, act, .. } => {
                let text = now.as_ref().map_or("Unrated".to_owned(), |r| format!("{} · {rr} RR", title_case(&r.name)));
                let best = peak.as_ref().map_or("No peak rank".to_owned(), |p| format!("Peak {}{}", title_case(&p.name), act.as_ref().map(|a| format!(" · {a}")).unwrap_or_default()));
                let up = peak.is_some().then(|| div().absolute().right(px(-4.0)).top(px(-4.0)).rounded_full().bg(BLACK).child(icon("arrow-up-bold", 9.0, INK)));
                box_.child(badge(now.as_ref(), 24.0, cx)).child(badge(peak.as_ref(), 18.0, cx).children(up)).tooltip(tooltip(format!("{text}\n{best}")))
            }
            _ => box_.child(badge(now.as_ref(), 24.0, cx)),
        }
    }

    fn team(&self, title: String, rows: &[Row], enemy: bool, detailed: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let lines: Vec<_> = rows.iter().enumerate().map(|(i, r)| self.row(r, enemy, detailed, window, cx).map(|d| self.coming_in(d, i, rows.len(), window, cx))).collect();
        panel()
            .w(relative(0.5))
            .flex_grow(1.0)
            .min_w_0()
            .pb(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(20.0))
                    .pt(px(20.0))
                    .pb(px(8.0))
                    .child(dot(10.0, if enemy { ATTACK } else { DEF }))
                    .child(div().t_head(16.0).text_color(INK).child(title)),
            )
            .child(
                div()
                    .flex()
                    .px(px(18.0))
                    .py(px(6.0))
                    .gap(px(12.0))
                    .t_xs()
                    .text_color(FAINT)
                    .child(div().flex_1().child("Player"))
                    .child(div().w(px(60.0)).child("Rank"))
                    .child(div().w(px(36.0)).text_right().child("SV"))
                    .child(div().w(px(70.0)).child("Last 5")),
            )
            .children(lines)
            .when(rows.is_empty(), |d| d.child(div().px(px(20.0)).py(px(24.0)).t_sm().text_color(MUTED).child("No players reported.")))
    }

    fn banner(&self, map: Option<&MapInfo>, tall: bool, side: f32, chips: Vec<String>, right: impl IntoElement, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let view = self.scroll.view().size.width;
        let width = f32::from(if view > px(0.0) { view } else { window.viewport_size().width - px(236.0) });
        let height = if tall { (f32::from(window.viewport_size().height) * 0.22).clamp(150.0, 232.0) } else { 120.0 };
        let picture = map.and_then(|m| m.splash.clone()).and_then(|s| art(&[s], width, height, Look::Cover, 0.0, 1.0, 0.0, window, cx));
        let title = map.map_or("Unknown map".to_owned(), |m| m.name.clone());
        let chips = chips
            .into_iter()
            .enumerate()
            .map(|(i, t)| div().rounded_full().px(px(12.0)).py(px(4.0)).t_xs().semibold().bg(if i == 0 { WHITE } else { white(0.12) }).text_color(if i == 0 { BLACK } else { INK }).child(t));
        let chips = div().flex().flex_wrap().items_center().gap(px(8.0)).children(chips);
        let head = div().face("SV Display", if tall { 47.0 } else { 34.0 }, if tall { 48.0 } else { 36.0 }).text_color(INK).child(title);
        div()
            .relative()
            .h(px(height))
            .overflow_hidden()
            .child(div().absolute().size_full().opacity(if tall { 1.0 } else { 0.6 }).children(picture))
            .child(div().absolute().size_full().bg(linear_gradient(90.0, linear_color_stop(BLACK, 0.0), linear_color_stop(alpha(BLACK, 0.45), 1.0))))
            .child(div().absolute().left_0().right_0().bottom_0().h(px(if tall { 112.0 } else { 64.0 })).bg(linear_gradient(
                0.0,
                linear_color_stop(BLACK, 0.0),
                linear_color_stop(alpha(BLACK, 0.0), 1.0),
            )))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_end()
                    .justify_between()
                    .px(px(side))
                    .pb(px(if tall { 28.0 } else { 20.0 }))
                    .map(|d| if tall { d.child(div().min_w_0().child(head).child(div().mt(px(10.0)).child(chips))).child(right) } else { d.child(head).child(chips) }),
            )
    }

    fn agent_select(&self, v: &AgentSelect, side: f32, now: i64, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let left = v.ends_at.map(|e| ((e - now).max(0) + 999) / 1000);
        let large = cards(window.viewport_size());
        let which = v.side.map(|s| {
            let (word, long, c) = if s == StartSide::Attack { ("ATK", "Attack first", ATTACK) } else { ("DEF", "Defense first", DEF) };
            let why = if v.side_verified {
                "Red attacks first, Blue defends first. Checked on competitive matches."
            } else {
                "Red attacks first, Blue defends first. For this queue it is assumed from competitive, unverified."
            };
            if !large {
                let badge = div().id("side").rounded_full().bg(alpha(c, 0.2)).px(px(18.0)).py(px(7.0)).t_title(18.0).text_color(c).child(word);
                return badge.tooltip(tooltip(why));
            }
            div()
                .id("side")
                .flex()
                .flex_col()
                .w(px(152.0))
                .h(px(108.0))
                .items_center()
                .justify_center()
                .rounded(px(26.0))
                .bg(Rgba { r: c.r * 0.18, g: c.g * 0.18, b: c.b * 0.18, a: 0.9 })
                .text_color(c)
                .child(div().t_title(48.0).child(word))
                .child(div().mt(px(4.0)).t_xs().medium().child(long))
                .tooltip(tooltip(why))
        });
        let timer = div().flex().flex_none().items_end().gap(px(28.0)).child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(div().t_num(56.0).line_height(px(56.0)).text_color(left.map_or(FAINT, |l| if l <= 10 { WARN } else { INK })).child(left.map_or("--".to_owned(), |l| l.to_string())))
                .child(div().mt(px(6.0)).t_xs().text_color(MUTED).child("seconds left")),
        );
        let shell = self.shell.clone();
        let loadout =
            btn("to-loadout", "Loadout and skins").small().tone(Tone::Ghost).icon_after("arrow-right-bold", 13.0).on_click(move |_, cx| _ = shell.update(cx, |s, cx| s.go(View::Loadout, cx)));
        let timer = timer.child(div().flex().flex_col().flex_none().items_end().gap(px(10.0)).children(which).child(loadout));
        let ranks = large.then(|| self.enemy_ranks(v, window, cx)).flatten();
        let chips = vec!["Agent select".into(), v.mode.clone(), v.queue.clone(), format!("Team {}", if v.team.is_empty() { "?" } else { &v.team })];
        let banner = self.banner(v.map.as_ref(), true, side, chips, timer, window, cx);
        let detailed = self.is_detailed(v.allies.len(), window, cx);
        let locked = v.allies.iter().filter(|p| p.picking.as_deref() == Some("locked")).count();
        let ours = self.team(format!("Your team · {locked}/{} locked", v.allies.len()), &v.allies, false, detailed, window, cx);
        let theirs = if v.enemies.is_empty() {
            let lock = |i: usize| {
                let on = i < v.enemy_locked;
                div()
                    .flex()
                    .w(px(36.0))
                    .h(px(44.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(18.0))
                    .bg(if on { alpha(ATTACK, 0.2) } else { white(0.05) })
                    .when(on, |d| d.child(icon("lock-fill", 15.0, ATTACK)))
            };
            panel()
                .w(relative(0.5))
                .min_w_0()
                .px(px(24.0))
                .py(px(20.0))
                .child(div().t_head(16.0).text_color(INK).child("Enemy team"))
                .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child("Riot hasn’t shared opponent IDs yet. Ranks will appear when the roster arrives."))
                .child(
                    div().mt(px(16.0)).flex().items_center().justify_between().child(div().flex().gap(px(8.0)).children((0..v.enemy_size.clamp(1, 12)).map(lock))).child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(6.0))
                            .child(div().t_num(26.0).text_color(INK).child(format!("{}/{}", v.enemy_locked, v.enemy_size)))
                            .child(div().mb(px(4.0)).t_xs().text_color(MUTED).child("locked")),
                    ),
                )
        } else {
            self.team(format!("Enemy team · {}/{} locked", v.enemy_locked, v.enemy_size), &v.enemies, true, detailed, window, cx)
        };
        if large {
            let head = div().flex().items_center().justify_between().child(div().t_head(18.0).text_color(INK).child("Your team")).child(self.density(cx));
            let team = self.ally_cards(&v.allies, detailed, window, cx);
            return div()
                .child(banner)
                .children(ranks.map(|r| r.px(px(side)).pt(px(24.0))))
                .child(head.px(px(side)).pt(px(24.0)))
                .child(team.px(px(side)).pt(px(12.0)))
                .child(div().px(px(side)).pt(px(28.0)).flex().child(theirs.flex_grow(1.0)));
        }
        div()
            .child(banner)
            .children(ranks.map(|r| r.px(px(side)).pt(px(24.0))))
            .child(div().px(px(side)).pt(px(24.0)).flex().items_center().justify_between().child(div().t_head(18.0).text_color(INK).child("Agent select")).child(self.density(cx)))
            .child(div().px(px(side)).pt(px(12.0)).flex().items_start().gap(px(16.0)).child(ours).child(theirs))
    }

    /// `EnemyRanks`: the opponents at a glance, on a window big enough for it.
    fn enemy_ranks(&self, v: &AgentSelect, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if v.enemies.is_empty() {
            return None;
        }
        let each: Vec<_> = v
            .enemies
            .iter()
            .map(|p| {
                let rank = p.rank();
                let label = match (rank, &p.ranks) {
                    (Some(r), _) => title_case(&r.name),
                    (None, Ranks::Done { .. }) => "Unrated".into(),
                    (None, Ranks::Error) => "Unavailable".into(),
                    (None, Ranks::Loading) => "Loading…".into(),
                };
                let name = match &p.name {
                    Some((n, t)) if t.is_empty() => n.clone(),
                    Some((n, t)) => format!("{n}#{t}"),
                    None => p.agent.as_ref().map_or_else(|| format!("Player {}", p.number), |a| a.0.clone()),
                };
                let peak = match &p.ranks {
                    Ranks::Done { peak, act, .. } => peak.as_ref().map(|r| (r, act.clone())),
                    _ => None,
                };
                let best = peak.map(|(r, act)| {
                    let line = div().id(SharedString::from(format!("enemy-peak-{}", p.puuid))).mt(px(2.0)).flex().items_center().gap(px(4.0)).t_xs().text_color(MUTED);
                    let line = line.child(rank_icon(r.icon.as_ref(), 16.0, window, cx)).child(format!("Peak {}", title_case(&r.name)));
                    match act {
                        Some(a) => line.tooltip(tooltip(a)),
                        None => line,
                    }
                });
                let (shell, who) = (self.shell.clone(), p.puuid.clone());
                div()
                    .id(SharedString::from(format!("enemy-rank-{}", p.puuid)))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(16.0))
                    .bg(white(0.06))
                    .hover(|s| s.bg(white(0.1)))
                    .cursor_pointer()
                    .px(px(12.0))
                    .py(px(8.0))
                    .children(rank.and_then(|r| r.icon.as_ref()).map(|i| rank_icon(Some(i), 28.0, window, cx)))
                    .child(div().min_w_0().child(div().t_sm().semibold().text_color(INK).child(label)).child(div().max_w(px(200.0)).t_xs().text_color(MUTED).child(name)).children(best))
                    .tooltip(tooltip("Open full profile"))
                    .press(move |_, _, cx| _ = shell.update(cx, |s, cx| s.open_player(who.clone(), cx)))
            })
            .collect();
        let head = div().flex().items_center().justify_between().child(div().t_head(16.0).text_color(INK).child("Enemy ranks"));
        Some(
            div()
                .child(head.child(div().t_xs().text_color(MUTED).child(format!("{}/{} players visible", v.enemies.len(), v.enemy_size))))
                .child(div().mt(px(8.0)).flex().flex_wrap().gap(px(8.0)).children(each)),
        )
    }

    fn in_game(&self, v: &Game, side: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let banner = self.banner(v.map.as_ref(), false, side, vec!["In game".into(), v.mode.clone(), v.queue.clone()], div(), window, cx);
        let ids = |rows: &[Row]| rows.iter().filter_map(|r| r.name.as_ref()).map(|(n, t)| if t.is_empty() { n.clone() } else { format!("{n}#{t}") }).collect::<Vec<_>>();
        let detailed = self.is_detailed(v.mine.len() + v.theirs.len(), window, cx);
        let (a, b) = (ids(&v.mine), ids(&v.theirs));
        let n = a.len() + b.len();
        let all = [a.join("\n"), b.join("\n")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        let copy = self.copy(all, format!("Copied {n} names"));
        let teams = if v.ffa {
            let everyone: Vec<Row> = v.mine.iter().chain(&v.theirs).cloned().collect();
            div().max_w(px(860.0)).mx_auto().flex().child(self.team(format!("Players · {}", everyone.len()), &everyone, false, detailed, window, cx))
        } else {
            div().flex().items_start().gap(px(20.0)).child(self.team("Your team".into(), &v.mine, false, detailed, window, cx)).child(self.team(
                "Enemy team".into(),
                &v.theirs,
                true,
                detailed,
                window,
                cx,
            ))
        };
        div()
            .child(banner)
            .child(
                div()
                    .px(px(side))
                    .pt(px(16.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().t_xs().text_color(FAINT).child("Click a player for ranks, SV Score, their last five, lifetime stats and estimated MMR."))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(btn("copy-names", "Copy names").small().tone(Tone::Ghost).icon("copy-regular", 14.0).disabled(n == 0).on_click(move |w, cx| copy(w, cx)))
                            .child(self.density(cx)),
                    ),
            )
            .child(div().px(px(side)).pt(px(12.0)).child(teams))
    }

    fn density(&self, cx: &mut Context<Self>) -> Segmented {
        const KINDS: [&str; 3] = ["auto", "compact", "detailed"];
        let s = self.model.read(cx).backend.settings.clone();
        let on = s.text("liveDensity").and_then(|d| KINDS.iter().position(|k| *k == d)).unwrap_or(0);
        let me = cx.entity();
        segmented("density", ["Auto", "Compact", "Detailed"], on, move |i, _, cx| {
            s.set("liveDensity", json!(KINDS[i]));
            me.update(cx, |s, cx| {
                s.closed.clear();
                s.open = [None, None];
                cx.notify();
            });
        })
        .small()
    }

    fn queue(q: &Queue, now: i64) -> Div {
        let secs = q.since.map(|s| (now - s).max(0) as f64 / 1000.0);
        let penalty = q.penalty.map(|p| {
            div()
                .id("penalty")
                .rounded_full()
                .bg(alpha(LOSS, 0.14))
                .px(px(10.0))
                .py(px(3.0))
                .t_2xs()
                .semibold()
                .text_color(LOSS)
                .child(format!("RR −{}%", (p * 100.0).round()))
                .tooltip(tooltip("Riot’s RR penalty for this party: every player earns and loses this much less RR."))
        });
        panel()
            .mb(px(24.0))
            .flex()
            .items_center()
            .justify_between()
            .px(px(24.0))
            .py(px(20.0))
            .child(
                div().flex().items_center().gap(px(14.0)).child(dot(10.0, WIN)).child(
                    div()
                        .child(div().flex().items_center().gap(px(10.0)).child(div().t_head(18.0).text_color(INK).child(format!("In queue · {}", q.name))).children(penalty))
                        .child(div().mt(px(2.0)).t_sm().text_color(MUTED).child("Agent select opens here the moment a match is found.")),
                ),
            )
            .child(div().flex().flex_col().items_end().child(div().t_num(40.0).text_color(INK).child(secs.map_or("--".into(), clock))).child(div().t_xs().text_color(MUTED).child("in queue")))
    }

    fn menus(&self, q: Option<&Queue>, side: f32, now: i64, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let name = m.me.as_ref().and_then(|r| r.name.clone()).map(|(n, t)| if t.is_empty() { n } else { format!("{n}#{t}") }).or_else(|| m.account_name()).unwrap_or("Live".into());
        let me = m.me.as_deref().cloned().unwrap_or_default();
        let past = self.last_five(&me, window, cx);
        const SIDES: &str = "Red attacks first, Blue defends first.";
        let win = f32::from(window.viewport_size().width);
        div()
            .max_w(px(1180.0))
            .mx_auto()
            .px(px(side))
            .pt(px(24.0))
            .child(
                div()
                    .mb(px(32.0))
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(32.0))
                    .child(div().t_page(window.viewport_size().width).text_color(INK).child(match &me.name {
                        Some(n) => crate::career::riot_id("live-me", Some(n), "", &self.model),
                        None => name.into_any_element(),
                    }))
                    .child(div().max_w(px(320.0)).text_right().t_sm().text_color(MUTED).child(if q.is_some() {
                        "Searching for a match."
                    } else {
                        "You are in the menus. Agent select and live matches show up here on their own."
                    })),
            )
            .children(q.map(|q| Self::queue(q, now)))
            .child(
                div().flex().items_start().gap(px(if win >= 1280.0 { 24.0 } else { 20.0 })).child(past).child(
                    panel()
                        .w(px((win * 0.26).clamp(260.0, 340.0).floor()))
                        .flex_none()
                        .p(px(24.0))
                        .child(div().t_head(16.0).text_color(INK).child("Starting side"))
                        .child(
                            div().mt(px(8.0)).t_sm().text_color(MUTED).child(
                                StyledText::new(format!("{SIDES} Agent select shows your side, and the overlay can show it over the game."))
                                    .with_highlights([(0..SIDES.len(), HighlightStyle { color: Some(crate::theme::hsla(INK)), ..Default::default() })]),
                            ),
                        )
                        .child(div().mt(px(12.0)).t_xs().text_color(FAINT).child("Checked on competitive matches; other spike queues are assumed to match.")),
                ),
            )
    }

    fn waiting(message: String) -> Div {
        let ring = |size: f32, o: f32| div().absolute().left(px(64.0 - size / 2.0)).top(px(64.0 - size / 2.0)).size(px(size)).rounded_full().border_1().border_color(white(o));
        let ping = div().absolute().rounded_full().border_1().border_color(white(0.5)).with_animation("ping", Animation::new(Duration::from_millis(2400)).repeat().with_max_fps(30.0), |d, t| {
            let s = 20.0 + 90.0 * t;
            d.left(px(64.0 - s / 2.0)).top(px(64.0 - s / 2.0)).size(px(s)).opacity(1.0 - t)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .child(
                div()
                    .relative()
                    .size(px(128.0))
                    .child(ring(111.0, 0.1))
                    .child(ring(73.0, 0.08))
                    .child(ring(34.0, 0.07))
                    .child(ping)
                    .child(div().absolute().left(px(61.0)).top(px(61.0)).size(px(6.0)).rounded_full().bg(WHITE)),
            )
            .child(div().mt(px(32.0)).t_title(30.0).text_color(INK).child("Waiting for Valorant"))
            .child(div().mt(px(10.0)).max_w(px(384.0)).t_base().text_color(MUTED).child(message))
            .child(div().mt(px(6.0)).t_sm().text_color(FAINT).child("Checking every few seconds. Start the game and this page fills in by itself."))
    }
}

const ABOUT: &str = "SV Score is SexyVal’s own 0–1000 rating from the last five matches (ACS, K/D, ADR, HS%, first bloods, wins). ≈ marks an estimated Tracker Score from recent scored matches. SV Score requires at least three matches with round data.";

crate::shell::page!(LiveScreen);

impl Render for LiveScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let (live, now, trouble) = {
            let m = self.model.read(cx);
            (m.live.clone(), m.backend.time.wall_ms(), m.trouble.clone())
        };
        let side = if window.viewport_size().width >= px(1280.0) { 40.0 } else { 24.0 };
        let body = match &*live {
            Live::Closed => {
                let why = trouble.map_or("Valorant is closed. Store and Collection still work.".to_owned(), |t| t.to_string());
                return div().size_full().child(Self::waiting(why));
            }
            Live::Menus => self.menus(None, side, now, window, cx),
            Live::Queue(q) => self.menus(Some(q), side, now, window, cx),
            Live::AgentSelect(v) => self.agent_select(v, side, now, window, cx),
            Live::InGame(v) => self.in_game(v, side, window, cx),
        };
        let page = div().pb(px(40.0)).child(body).when(matches!(&*live, Live::InGame(_)), |d| d.child(div().px(px(side)).pt(px(16.0)).t_xs().text_color(FAINT).child(ABOUT)));
        let bar = self.scroll.bar();
        div()
            .relative()
            .size_full()
            .child(
                div().id("live").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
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
                        .child(page),
                ),
            )
            .children(bar)
    }
}

/// The match on screen: what was asked about its players goes with it.
fn match_of(live: &Live) -> Option<&str> {
    match live {
        Live::AgentSelect(v) => Some(&v.id),
        Live::InGame(v) => Some(&v.id),
        _ => None,
    }
}

/// `CARDS_WIDE`: from this size up the original lays agent select out as cards, with the enemy ranks above.
fn cards(window: Size<Pixels>) -> bool {
    window.width >= px(1500.0) && window.height >= px(860.0)
}

#[cfg(test)]
mod tests {
    use super::{cards, match_of};
    use gpui_kit::{px, size};
    use sv_shared::live::{Game, Live};

    #[test]
    fn enemy_ranks_need_a_window_both_wide_and_tall() {
        assert!(cards(size(px(1500.0), px(860.0))));
        assert!(!cards(size(px(1499.0), px(900.0))) && !cards(size(px(1600.0), px(859.0))));
    }

    #[test]
    fn what_was_asked_goes_when_the_match_does() {
        let game = Live::InGame(Box::new(Game { id: "m1".into(), ..Default::default() }));
        assert_eq!(match_of(&game), Some("m1"));
        assert_eq!(match_of(&Live::Menus), None);
    }
}
