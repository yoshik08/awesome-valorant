//! Agent Mastery (`screens/Mastery.tsx`): every agent's levels, and one agent's Act, lifetime, rewards, Agent ID and
//! numbers. Each value says where it comes from. Read-only.

use crate::backend::Model;
use crate::load::{self, Load};
use crate::motion::{Scroller, glide};
use crate::pictures::Look;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::collections::HashSet;
use sv_core::mastery::{AgentDetail, MasteryView};
use sv_shared::format::fmt_num;
use sv_shared::live::queue_name;
use sv_shared::mastery::*;

const TABS: [&str; 6] = ["Overview", "Act", "Lifetime", "Rewards", "Agent ID", "Statistics"];

pub struct MasteryScreen {
    model: Entity<Model>,
    owner: Option<String>,
    view: Load<MasteryView>,
    open: Option<String>,
    detail: Load<AgentDetail>,
    tab: usize,
    sort: Sort,
    scroll: Scroller,
    seen: u64,
    /// Set while hidden too; taken up when next drawn.
    stale: bool,
    again: Task<()>,
    _sub: Subscription,
}

#[derive(Clone, Copy)]
enum From {
    Riot,
    Wiki,
    Saved,
    Ours,
}

/// Where a value comes from.
fn source(id: &'static str, f: From) -> Stateful<Div> {
    let (word, tip, bg, fg) = match f {
        From::Riot => ("Riot", "From Riot’s mastery data (undocumented; what the fields mean comes from community research)".to_owned(), white(0.08), alpha(INK, 0.8)),
        From::Wiki => ("Wiki", format!("From the VALORANT Wiki (community-edited), checked {WIKI_CHECKED}"), alpha(WARN, 0.12), WARN),
        From::Saved => ("Saved", "Only Acts this app saw you play in: the last level it saw".into(), white(0.06), MUTED),
        From::Ours => ("Ours", "Counted by Awesome Valorant from the matches on this PC. Not Riot’s mastery data.".into(), alpha(DEF, 0.12), DEF),
    };
    div().id(id).flex_none().h(px(18.0)).flex().items_center().rounded_full().bg(bg).px(px(6.0)).body(10.0, 14.0).semibold().text_color(fg).child(word).tooltip(tooltip(tip))
}

/// The Act Level with the portrait's accents as a ring.
fn badge(level: Option<i64>, tier: usize, size: f32) -> Div {
    let (bg, fg) = match tier {
        4.. => (WHITE, BLACK),
        3 => (white(0.85), BLACK),
        _ => (alpha(BLACK, 0.6), if tier > 0 { INK } else { MUTED }),
    };
    let d = div().flex().flex_none().size(px(size)).items_center().justify_center().rounded_full().bg(bg).t_num(size * 0.42).text_color(fg).child(level.map_or("–".into(), |l| l.to_string()));
    match tier {
        4.. => d.shadow(vec![BoxShadow { color: crate::theme::hsla(white(0.5)), offset: point(px(0.0), px(0.0)), blur_radius: px(18.0), spread_radius: px(0.0), inset: false }]),
        2 => d.border_2().border_color(white(0.8)),
        1 => d.border_1().border_color(white(0.4)),
        0 => d.border_1().border_color(white(0.1)),
        _ => d,
    }
}

/// The brightest of the agent's colours.
fn light_of(a: &Agent) -> Rgba {
    let bright = |c: &Rgba| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let colors = a.colors.iter().flatten().filter(|c| c.len() >= 6).map(|c| hex(Some(c)));
    colors.max_by(|a, b| bright(a).total_cmp(&bright(b))).unwrap_or(MUTED)
}

fn progress_line(a: &AgentView, height: f32) -> Div {
    let (part, color) = match (a.act_level, a.progress) {
        (_, Some(p)) => (p.into as f64 / p.need as f64, WHITE),
        (Some(l), None) if l >= MAIN_LEVELS => (1.0, white(0.3)),
        _ => (0.0, WHITE),
    };
    bar(part, 1.0, height, color)
}

fn stat_box(label: &'static str, from: Option<(&'static str, From)>, value: String, sub: String) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .child(div().flex().items_center().gap(px(6.0)).t_xs().text_color(MUTED).child(label).children(from.map(|(id, f)| source(id, f))))
        .child(div().mt(px(4.0)).t_num(24.0).text_color(INK).child(value))
        .when(!sub.is_empty(), |d| d.child(div().mt(px(4.0)).t_xs().text_color(MUTED).child(sub)))
}

fn dash(n: Option<i64>) -> String {
    n.map_or("–".into(), fmt_num)
}

fn link(id: &'static str, text: &'static str, url: &'static str) -> Stateful<Div> {
    div().id(id).text_color(INK).underline().child(text).press(move |_, _, cx| crate::out::web(url, cx))
}

impl MasteryScreen {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.observe(&model, |s: &mut Self, m, cx| {
            let m = m.read(cx);
            s.stale |= std::mem::replace(&mut s.seen, m.mastery) != m.mastery;
            // Another account, or the same one just signed in.
            let ready = m.is_connected() && s.view.v.as_ref().is_some_and(|v| !v.live) && !s.view.busy && s.view.err.is_none();
            if s.owner.is_some() && (m.whose() != s.owner || ready) {
                s.show(cx);
            }
            cx.notify();
        });
        let seen = model.read(cx).mastery;
        let sort = match model.read(cx).backend.settings.text("masterySort").as_deref() {
            Some("act") => Sort::Act,
            Some("name") => Sort::Name,
            _ => Sort::Lifetime,
        };
        Self { model, owner: None, view: Load::default(), open: None, detail: Load::default(), tab: 0, sort, scroll: Scroller::default(), seen, stale: false, again: Task::ready(()), _sub }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        let who = self.model.read(cx).whose();
        if who != self.owner {
            (self.view, self.detail, self.open) = (Load::default(), Load::default(), None);
            self.owner = who;
        }
        self.reload(false, cx);
    }

    fn reload(&mut self, now: bool, cx: &mut Context<Self>) {
        let Some(who) = self.owner.clone() else { return };
        let b = self.model.read(cx).backend.clone();
        let signed_in = self.model.read(cx).is_connected();
        load::into(
            b,
            self,
            cx,
            |s| &mut s.view,
            move |b, show| async move {
                show(b.mastery.view(&who).await);
                if signed_in && (now || !b.mastery.is_fresh(&who)) {
                    let r = b.mastery.refresh(&who).await;
                    show(b.mastery.view(&who).await);
                    r?;
                }
                Ok(())
            },
        );
    }

    /// The newly saved numbers take the old ones' place, with nothing shown as loading.
    fn take_saved(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.owner.clone() else { return };
        let b = self.model.read(cx).backend.clone();
        self.again = load::run(
            b,
            cx,
            move |b, show| async move {
                show(b.mastery.view(&who).await);
                Ok(())
            },
            |s: &mut Self, r, cx| {
                if let Ok(v) = r {
                    s.view.v = Some(v);
                    cx.notify();
                }
            },
        );
    }

    fn turn_to(&mut self, agent: Option<String>, cx: &mut Context<Self>) {
        (self.detail, self.tab) = (Load::default(), 0);
        self.scroll.jump(0.0);
        self.open.clone_from(&agent);
        if let (Some(agent), Some(who)) = (agent, self.owner.clone()) {
            let m = self.model.read(cx);
            let (b, catalog) = (m.backend.clone(), m.catalog.clone());
            let owned = m.owned.as_ref().map(|o| o.extras.values().flatten().chain(&o.sets.levels).cloned().collect::<HashSet<String>>());
            load::into(
                b,
                self,
                cx,
                |s| &mut s.detail,
                move |b, show| async move {
                    show(b.mastery.detail(&who, &agent, &catalog, owned.as_ref()).await);
                    Ok(())
                },
            );
        }
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open.is_some() {
            self.turn_to(None, cx);
        }
    }

    #[cfg(feature = "shots")]
    pub fn try_out(&mut self, what: &str, cx: &mut Context<Self>) -> String {
        let (verb, arg) = what.split_once(' ').unwrap_or((what, ""));
        match verb {
            "agent" => {
                let id = self.view.v.as_ref().and_then(|v| v.agents.iter().find(|a| a.agent.name == arg)).map(|a| a.agent.id.clone());
                self.turn_to(id, cx);
            }
            "tab" => self.tab = arg.parse().unwrap_or(0),
            "scroll" => self.scroll.jump(arg.parse().unwrap_or(0.0)),
            _ => {}
        }
        cx.notify();
        let v = self.view.v.as_ref();
        format!(
            "{} agents, {} with progress, live {:?}, queues {}, error {:?}, detail {:?}",
            v.map_or(0, |v| v.agents.len()),
            v.map_or(0, |v| v.agents.iter().filter(|a| a.state == State::Progress).count()),
            v.map(|v| v.live),
            v.map_or(0, |v| v.queues.len()),
            self.view.err,
            self.detail.v.as_ref().map(|d| (d.rewards.iter().filter(|r| r.item.is_some()).count(), d.others.len(), d.stats.len(), d.since_launch.matches))
        )
    }

    fn card(&self, a: &AgentView, w: f32, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let h = (w * 4.0 / 3.0).floor();
        let id = a.agent.id.clone();
        let hovered = window.use_keyed_state(ElementId::Name(format!("over-{id}").into()), cx, |_, _| false);
        let on = *hovered.read(cx);
        let [t] = glide(ElementId::Name(format!("grow-{id}").into()), [f32::from(u8::from(on))], 320, window, cx);
        let none = a.state != State::Progress;
        let light = glow(w, h, SURFACE, if none { rgb(0x2c2c30) } else { light_of(&a.agent) }, false, 28.0, window, cx);
        let size = (w * 0.92).floor();
        let head =
            a.agent.icon.as_ref().and_then(|u| {
                if none { art_gray(u, size, size, Look::Contain, 0.0, window, cx) } else { art(std::slice::from_ref(u), size, size, Look::Contain, 0.0, 1.0 + 0.04 * t, 0.0, window, cx) }
            });
        let sub = match a.state {
            State::Unknown => "No data".into(),
            State::None => "Not played".into(),
            State::Progress => format!("Lifetime {}", a.lifetime_level.unwrap_or(0)),
        };
        let open = id.clone();
        let turn = cx.listener(move |s, _, _, cx| s.turn_to(Some(open.clone()), cx));
        div()
            .id(ElementId::Name(format!("agent-{id}").into()))
            .relative()
            .w(px(w))
            .h(px(h))
            .flex_none()
            .overflow_hidden()
            .rounded(px(28.0))
            .child(light)
            .child(div().absolute().left(px(((w - size) / 2.0).floor())).top(px((h * 0.06).floor())).size(px(size)).when(none, |d| d.opacity(0.4)).children(head))
            .child(div().absolute().left_0().right_0().bottom_0().h(px((h / 2.0).floor())).bg(linear_gradient(0.0, linear_color_stop(BLACK, 0.0), linear_color_stop(alpha(BLACK, 0.0), 1.0))))
            .child(div().absolute().left(px(12.0)).right(px(12.0)).top(px(12.0)).flex().items_start().justify_between().child(badge(a.act_level, a.portrait_tier, 36.0)).when(a.milestones > 0, |d| {
                d.child(div().rounded_full().bg(alpha(BLACK, 0.55)).px(px(8.0)).py(px(2.0)).t_2xs().semibold().text_color(alpha(INK, 0.9)).child(format!("{}/{}", a.milestones, TRACK_LEVELS.len())))
            }))
            .child(
                div()
                    .absolute()
                    .left(px(12.0))
                    .right(px(12.0))
                    .bottom(px(12.0))
                    .child(div().truncate().t_head(17.0).text_color(INK).child(a.agent.name.clone()))
                    .child(
                        div()
                            .mt(px(2.0))
                            .flex()
                            .justify_between()
                            .gap(px(8.0))
                            .t_2xs()
                            .text_color(MUTED)
                            .child(div().truncate().child(a.agent.role.clone().unwrap_or_default()))
                            .child(div().flex_none().tabular().child(sub)),
                    )
                    .child(div().mt(px(8.0)).child(progress_line(a, 4.0))),
            )
            .child(div().absolute().size_full().rounded(px(28.0)).border_1().border_color(white(0.06 + 0.1 * t)))
            .on_hover(move |now, _, cx| {
                hovered.update(cx, |h, cx| {
                    *h = *now;
                    cx.notify();
                })
            })
            .press_card(ElementId::Name(format!("ring-{id}").into()), (28.0, 0.0), window, cx, turn)
    }

    fn act_bar(a: &AgentView) -> Div {
        if a.act_level.is_none() {
            return div().t_xs().text_color(MUTED).child("Act Levels reset with the new Act. Refresh to see this Act’s progress.");
        }
        let words = match (a.progress, a.progress_note) {
            (Some(p), _) => format!("{} / {} MP to Act Level {}", fmt_num(p.into), fmt_num(p.need), p.next_level),
            (_, Some(NoProgress::Mismatch)) => "Riot’s points don’t match the community’s level table for this agent, so there is no progress bar.".into(),
            (_, Some(NoProgress::BeyondTable)) => "Past the levels the community’s table covers.".into(),
            _ if a.state == State::None => "No Mastery Points on this agent yet.".into(),
            _ => String::new(),
        };
        div().child(progress_line(a, 4.0)).child(
            div()
                .mt(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .t_xs()
                .tabular()
                .text_color(MUTED)
                .child(words)
                .when(a.progress.is_some(), |d| d.child(source("bar-wiki", From::Wiki))),
        )
    }

    fn hero(&self, a: &AgentView, act: Option<&String>, w: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let full = self.tab == 0;
        let h = if full { 300.0 } else { 176.0 };
        let left = (w * 0.38).floor();
        let light = glow(w - 2.0, h, SURFACE, light_of(&a.agent), false, 20.0, window, cx);
        let back = a.agent.background.as_ref().and_then(|u| art(std::slice::from_ref(u), h, h, Look::Contain, 0.0, 1.0, 0.0, window, cx));
        let ph = if full { 360.0 } else { 420.0 };
        let portrait = a.agent.portrait.as_ref().and_then(|u| art(std::slice::from_ref(u), ph, ph, Look::Contain, 0.0, 1.0, 0.0, window, cx));
        let act = act.cloned().unwrap_or_else(|| if a.act_level.is_none() { "New Act since the last answer".into() } else { String::new() });
        panel()
            .relative()
            .overflow_hidden()
            .h(px(h))
            .child(light)
            .child(div().absolute().left(px(-10.0)).top_0().size(px(h)).opacity(0.12).children(back))
            .child(div().absolute().left(px((left - ph) / 2.0)).map(|d| if full { d.bottom_0() } else { d.top_0() }).size(px(ph)).children(portrait))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .right(px(24.0))
                    .bottom(px(if full { 28.0 } else { 20.0 }))
                    .when(full, |d| d.child(div().t_sm().text_color(MUTED).child(a.agent.role.clone().unwrap_or_default())))
                    .child(div().t_title(if full { 44.0 } else { 28.0 }).text_color(INK).child(a.agent.name.clone()))
                    .child(
                        div()
                            .mt(px(if full { 24.0 } else { 12.0 }))
                            .flex()
                            .gap(px(20.0))
                            .child(stat_box("Act Level", Some(("s1", From::Riot)), a.act_level.map_or("–".into(), |l| l.to_string()), act))
                            .child(stat_box("Lifetime Level", Some(("s2", From::Riot)), a.lifetime_level.map_or("–".into(), |l| l.to_string()), "Never resets".into()))
                            .child(stat_box("Mastery Points", Some(("s3", From::Riot)), dash(a.points), "This Act".into())),
                    )
                    .when(full, |d| d.child(div().mt(px(20.0)).max_w(px(520.0)).child(Self::act_bar(a)))),
            )
    }

    fn overview(a: &AgentView, d: Option<&AgentDetail>) -> Div {
        let next = TRACK_LEVELS.iter().find(|l| a.lifetime_level.unwrap_or(0) < **l);
        let open = d.map(|d| d.rewards.iter().filter(|r| r.state != Have::Locked).count());
        let portrait = if a.portrait_tier > 0 { PORTRAIT_STEPS[a.portrait_tier - 1].1 } else { "Standard" };
        let away = next.zip(a.lifetime_level).map(|(n, l)| n - l);
        let one = |b: Div| panel().flex_1().min_w_0().p(px(20.0)).child(b);
        div()
            .flex()
            .gap(px(16.0))
            .child(one(stat_box(
                "Portrait",
                None,
                portrait.into(),
                a.previous_act_level.filter(|l| *l > 0).map_or("Upgrades at Act Levels 4, 7 and 10".into(), |l| format!("Best of this Act and last Act (Level {l})")),
            )))
            .child(one(stat_box(
                "Next reward tier",
                None,
                next.map_or("All tiers".into(), |n| format!("Lifetime {n}")),
                away.map_or(String::new(), |n| format!("{n} Act Level{} away", if n == 1 { "" } else { "s" })),
            )))
            .child(one(stat_box("Rewards unlocked", Some(("s4", From::Wiki)), format!("{}/{}", open.map_or("–".into(), |n| n.to_string()), REWARDS.len()), "To buy with Kingdom Credits".into())))
            .child(one(stat_box("Matches on this PC", Some(("s5", From::Ours)), d.map_or("–".into(), |d| d.since_launch.matches.to_string()), "On this agent since 13.06".into())))
    }

    fn act(a: &AgentView, d: Option<&AgentDetail>, act: Option<&String>) -> Div {
        let level = a.act_level.unwrap_or(0);
        let known = a.act_level.is_some();
        let steps = (1..=MAIN_LEVELS).map(|s| {
            let (done, here) = (known && level >= s, known && level + 1 == s);
            let accent = PORTRAIT_STEPS.iter().find(|p| p.0 == s).map(|p| p.1);
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(8.0))
                .child(div().w_full().h(px(8.0)).rounded_full().bg(if done {
                    WHITE
                } else if here {
                    white(0.3)
                } else {
                    white(0.08)
                }))
                .child(div().t_2xs().tabular().text_color(if done { INK } else { FAINT }).child(s.to_string()))
                .children(accent.map(|t| div().text_center().body(10.0, 12.0).text_color(if done { alpha(INK, 0.8) } else { FAINT }).child(t)))
        });
        let history = match d.filter(|d| !d.history.is_empty()) {
            Some(d) => div().mt(px(8.0)).flex().flex_col().gap(px(4.0)).children(d.history.iter().map(|(n, l)| {
                div().flex().justify_between().t_sm().child(div().truncate().text_color(alpha(INK, 0.9)).child(n.clone())).child(div().tabular().text_color(MUTED).child(format!("Level {l}")))
            })),
            None => div().mt(px(8.0)).t_sm().text_color(MUTED).child("None recorded yet. The last level seen in each Act is kept from now on."),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                panel()
                    .p(px(24.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().t_head(18.0).text_color(INK).child(act.cloned().unwrap_or("This Act".into())))
                            .child(div().t_xs().text_color(MUTED).child("Act Levels reset for every agent when a new Act starts")),
                    )
                    .child(div().mt(px(24.0)).flex().items_start().gap(px(6.0)).children(steps))
                    .when(level > MAIN_LEVELS, |d| d.child(div().mt(px(16.0)).t_sm().text_color(MUTED).child(format!("Overlevelled: Act Level {level}, {} past the main track.", level - MAIN_LEVELS))))
                    .child(div().mt(px(24.0)).max_w(px(560.0)).child(Self::act_bar(a))),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(16.0))
                    .child(panel().flex_1().p(px(20.0)).child(stat_box(
                        "Last Act",
                        Some(("s6", From::Riot)),
                        a.previous_act_level.map_or("–".into(), |l| l.to_string()),
                        "Its portrait upgrades stay for this Act".into(),
                    )))
                    .child(panel().flex_1().p(px(20.0)).child(div().flex().items_center().gap(px(6.0)).t_xs().text_color(MUTED).child("Earlier Acts").child(source("s7", From::Saved))).child(history)),
            )
            .child(note(
                "",
                &format!("MP per level comes from the VALORANT Wiki: Riot hasn’t published it. Level 1 needs {} MP, Level 10 {} in total.", fmt_num(level_total(1)), fmt_num(level_total(10))),
            ))
    }

    fn lifetime(a: &AgentView) -> Div {
        let (level, max) = (a.lifetime_level.unwrap_or(0), 30);
        let at = |l: i64| relative(l as f32 / max as f32);
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                panel()
                    .p(px(24.0))
                    .child(div().flex().items_end().justify_between().gap(px(24.0)).child(stat_box("Lifetime Level", Some(("s8", From::Riot)), a.lifetime_level.map_or("–".into(), |l| l.to_string()), "Goes up with every Act Level and never resets".into())).child(div().t_xs().text_color(MUTED).child(if level >= max { "Every reward tier unlocked".to_owned() } else { format!("Reward tiers every 5 Lifetime Levels, up to {max}") })))
                    .child(
                        div().relative().mt(px(32.0)).mx(px(8.0)).child(bar(level as f64, max as f64, 8.0, WHITE)).children(TRACK_LEVELS.map(|l| {
                            let done = level >= l;
                            div()
                                .absolute()
                                .top(px(-4.0))
                                .left(at(l))
                                .ml(px(-8.0))
                                .child(svg().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M8 1 15 8 8 15 1 8Z" fill="#000" stroke="#000" stroke-width="2" stroke-linejoin="round"/></svg>"##).size(px(16.0)).text_color(if done { WHITE } else { rgb(0x2a2a2e) }))
                                .child(div().mt(px(6.0)).w(px(16.0)).text_center().t_2xs().tabular().text_color(if done { INK } else { FAINT }).child(l.to_string()))
                        })),
                    )
                    .child(div().h(px(20.0)))
                    .when(level > max, |d| d.child(div().mt(px(12.0)).t_sm().text_color(MUTED).child(format!("Lifetime {level}: past the last reward tier.")))),
            )
            .child(note("", "Riot started everyone at zero with patch 13.06 and doesn’t carry older playtime over. Player Support can’t change or erase Lifetime Mastery."))
    }

    /// The picture of a reward: the real art when the item is known, else a drawing of what kind it is. Never something
    /// that passes for the real art.
    fn reward_art(r: &Reward, a: &AgentView, w: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let d = div().relative().size(px(w)).overflow_hidden();
        let light = light_of(&a.agent);
        let small = |t: &'static str| div().t_2xs().semibold().text_color(MUTED).child(t);
        let middle = || div().absolute().size_full().flex().flex_col().items_center().justify_center();
        let locked = r.state == Have::Locked;
        let show = |u: &String, pw: f32, ph: f32, look: Look, window: &mut Window, cx: &mut Context<Self>| {
            if locked { art_gray(u, pw, ph, look, 0.0, window, cx) } else { art(std::slice::from_ref(u), pw, ph, look, 0.0, 1.0, 0.0, window, cx) }
        };
        if let (Category::Card, Some(u)) = (r.category, r.item.as_ref().and_then(|i| i.art.as_ref())) {
            // Cards are tall; their faces are at the top.
            let h = (w * 640.0 / 268.0).floor();
            return d.child(div().absolute().top_0().left_0().w(px(w)).h(px(h)).children(show(u, w, h, Look::Cover, window, cx)));
        }
        let d = d.child(glow(w, w, rgb(0x070708), if locked { rgb(0x3a3a3c) } else { light }, false, 0.0, window, cx));
        if let (Category::Spray | Category::Buddy | Category::Skin, Some(u)) = (r.category, r.item.as_ref().and_then(|i| i.art.as_ref().or(i.icon.as_ref()))) {
            let (pw, ph) = if r.category == Category::Skin { ((w * 0.86).floor(), (w * 0.46).floor()) } else { ((w * 0.66).floor(), (w * 0.66).floor()) };
            return d.child(middle().child(div().relative().w(px(pw)).h(px(ph)).children(show(u, pw, ph, Look::Contain, window, cx))));
        }
        match r.category {
            Category::Title => {
                let words = r.item.as_ref().and_then(|i| i.text.clone());
                let known = words.is_some();
                d.child(
                    middle().child(
                        div()
                            .max_w(px(w - 24.0))
                            .truncate()
                            .rounded(px(8.0))
                            .bg(alpha(BLACK, 0.55))
                            .border_1()
                            .border_color(white(0.12))
                            .px(px(10.0))
                            .py(px(8.0))
                            .t_sm()
                            .semibold()
                            .text_color(if known { INK } else { FAINT })
                            .child(words.unwrap_or("Title".into()).to_uppercase()),
                    ),
                )
            }
            Category::Stat => d.child(middle().gap(px(4.0)).child(small("STAT")).child(div().t_head(20.0).text_center().text_color(INK).child(r.name.trim_end_matches(" stat"))).child(icon(
                "chart-line-regular",
                20.0,
                alpha(INK, 0.6),
            ))),
            Category::Quote => d.child(middle().gap(px(8.0)).child(div().t_title(56.0).line_height(px(36.0)).text_color(alpha(INK, 0.85)).child("“")).child(small("VOICE LINE"))),
            Category::Frame => {
                let tier = ["Level I ", "Level II ", "Level III ", "Level IV "].iter().position(|t| r.name.starts_with(t)).unwrap_or(1) + 1;
                const FRAMES: [&[u8]; 3] = [
                    br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none" stroke="#000"><rect x="22" y="22" width="56" height="56" rx="6" transform="rotate(45 50 50)" stroke-width="2.4"/><rect x="17" y="17" width="66" height="66" rx="8" transform="rotate(45 50 50)" stroke-width="1.2" opacity=".78"/></svg>"##,
                    br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none" stroke="#000"><rect x="24" y="24" width="52" height="52" rx="6" transform="rotate(45 50 50)" stroke-width="2.4"/><rect x="20" y="20" width="60" height="60" rx="8" transform="rotate(45 50 50)" stroke-width="1.2" opacity=".78"/><rect x="16" y="16" width="68" height="68" rx="10" transform="rotate(45 50 50)" stroke-width="1.2" opacity=".56"/></svg>"##,
                    br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none" stroke="#000"><rect x="26" y="26" width="48" height="48" rx="6" transform="rotate(45 50 50)" stroke-width="2.4"/><rect x="22.5" y="22.5" width="55" height="55" rx="8" transform="rotate(45 50 50)" stroke-width="1.2" opacity=".78"/><rect x="19" y="19" width="62" height="62" rx="10" transform="rotate(45 50 50)" stroke-width="1.2" opacity=".56"/><rect x="15.5" y="15.5" width="69" height="69" rx="12" transform="rotate(45 50 50)" stroke-width="1.2" opacity=".34"/></svg>"##,
                ];
                d.child(middle().child(svg().data(FRAMES[tier.clamp(2, 4) - 2]).size(px((w * 0.8).floor())).text_color(INK)))
                    .child(middle().child(div().t_head(17.0).text_color(INK).child(["I", "II", "III", "IV"][tier.clamp(1, 4) - 1])))
            }
            Category::Background => {
                let back = a.agent.background.as_ref().and_then(|u| show(u, w, w, Look::Cover, window, cx));
                let s = (w * 0.34).floor();
                let role = a.agent.role_icon.as_ref().filter(|_| r.name.contains("Role")).and_then(|u| show(u, s, s, Look::Contain, window, cx));
                d.child(div().absolute().size_full().opacity(0.3).children(back)).child(middle().child(div().relative().size(px(s)).opacity(0.8).children(role))).child(
                    div().absolute().left_0().right_0().bottom(px(8.0)).text_center().t_2xs().semibold().text_color(alpha(INK, 0.7)).child(r.name.trim_end_matches(" background").to_uppercase()),
                )
            }
            Category::Pose => {
                let shape = a.agent.portrait.as_ref().and_then(|u| art_gray(u, w * 1.15, w * 1.15, Look::Contain, 0.0, window, cx));
                d.child(div().absolute().left(px(-w * 0.075)).top(px(0.0)).size(px(w * 1.15)).opacity(0.25).children(shape))
            }
            _ => {
                let name = match r.category {
                    Category::Spray => "paint-brush-regular",
                    Category::Card => "identification-card-regular",
                    Category::Buddy => "cube-regular",
                    _ => "crosshair-regular",
                };
                d.child(middle().child(icon(name, 28.0, MUTED)))
            }
        }
    }

    fn chip(id: ElementId, s: Have) -> Stateful<Div> {
        let (word, bg, fg, tip) = match s {
            Have::Owned => ("Owned", alpha(WIN, 0.16), WIN, "In what you own (from Riot)"),
            Have::Available => ("Not owned", white(0.1), INK, "Your Lifetime Level unlocked it, and Riot’s list of what you own doesn’t have it"),
            Have::Unknown => ("Unlocked", white(0.06), MUTED, "Your Lifetime Level unlocked it. Nothing from Riot says whether you bought it."),
            Have::Locked => ("Locked", white(0.04), FAINT, "Needs a higher Lifetime Level"),
        };
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .rounded_full()
            .bg(bg)
            .px(px(8.0))
            .py(px(2.0))
            .t_2xs()
            .semibold()
            .text_color(fg)
            .when(s == Have::Locked, |d| d.child(icon("lock-simple-bold", 10.0, fg)))
            .when(s == Have::Owned, |d| d.child(icon("check-bold", 10.0, fg)))
            .child(word)
            .tooltip(tooltip(tip))
    }

    fn rewards(a: &AgentView, d: &AgentDetail, w: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let cell = ((w - 34.0 - 4.0 * 12.0) / 5.0).floor();
        let mut tiers = Vec::new();
        for l in TRACK_LEVELS {
            let mut tiles = Vec::new();
            for (i, r) in d.rewards.iter().enumerate().filter(|(_, r)| r.level == l) {
                let kind = match r.category {
                    Category::Spray => "Spray",
                    Category::Title => "Player title",
                    Category::Card if r.level == 30 => "Mastery card",
                    Category::Card => "Player card",
                    Category::Stat => "Agent ID stat",
                    Category::Quote => "Quote",
                    Category::Frame => "Frame",
                    Category::Background => "Background",
                    Category::Skin => "Sidearm skin",
                    Category::Buddy => "Gun buddy",
                    Category::Pose => "Pose",
                };
                let picture = Self::reward_art(r, a, cell - 2.0, window, cx);
                tiles.push(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(cell))
                        .overflow_hidden()
                        .rounded(px(12.0))
                        .bg(white(0.04))
                        .border_1()
                        .border_color(if r.state == Have::Owned { alpha(WIN, 0.4) } else { white(0.06) })
                        .child(picture.when(r.state == Have::Locked, |d| d.opacity(0.45)))
                        .child(
                            div()
                                .p(px(10.0))
                                .child(div().truncate().t_sm().text_color(alpha(INK, 0.9)).child(r.item.as_ref().map_or(r.name.to_owned(), |i| i.name.clone())))
                                .child(div().truncate().t_2xs().tabular().text_color(FAINT).child(format!("{kind} · {} KC", fmt_num(r.kc))))
                                .child(div().mt(px(6.0)).flex().child(Self::chip(("have", i).into(), r.state))),
                        ),
                );
            }
            let reached = a.lifetime_level.map(|n| if n >= l { div().t_2xs().text_color(WIN).child("Reached") } else { div().t_2xs().tabular().text_color(FAINT).child(format!("{} to go", l - n)) });
            tiers.push(
                panel()
                    .p(px(16.0))
                    .child(div().mb(px(12.0)).flex().items_center().justify_between().child(div().t_head(15.0).text_color(INK).child(format!("Lifetime {l}"))).children(reached))
                    .child(div().flex().flex_wrap().gap(px(12.0)).children(tiles)),
            );
        }
        let mut out = div().flex().flex_col().gap(px(16.0)).children(tiers);
        if !d.others.is_empty() {
            let mut items = Vec::new();
            for (i, (item, have)) in d.others.iter().enumerate() {
                let picture = face(item.icon.as_ref(), 40.0, 8.0, window, cx);
                items.push(
                    div()
                        .flex()
                        .w(px(((w - 42.0 - 16.0) / 3.0).floor()))
                        .items_center()
                        .gap(px(10.0))
                        .rounded(px(12.0))
                        .bg(white(0.04))
                        .p(px(8.0))
                        .child(picture)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().t_sm().text_color(alpha(INK, 0.9)).child(item.name.clone()))
                                .child(div().t_2xs().text_color(FAINT).child(title_case(item.kind))),
                        )
                        .child(match have {
                            Some(true) => Self::chip(("other", i).into(), Have::Owned).into_any_element(),
                            Some(false) => div().t_2xs().text_color(FAINT).child("Not owned").into_any_element(),
                            None => div().t_2xs().text_color(FAINT).child("?").into_any_element(),
                        }),
                );
            }
            out = out.child(
                panel()
                    .p(px(20.0))
                    .child(div().t_head(15.0).text_color(INK).child("More of this agent’s items"))
                    .child(div().mt(px(2.0)).mb(px(12.0)).t_xs().text_color(MUTED).child("Agent Gear items without a clear place on the track."))
                    .child(div().flex().flex_wrap().gap(px(8.0)).children(items)),
            );
        }
        out.child(note("", &format!("The layout and Kingdom Credits prices are from the VALORANT Wiki (checked {WIKI_CHECKED}). Sprays, cards, titles, the gun buddy and the sidearm skin are this agent’s Agent Gear items and mastery card in the wiki’s order; whether you own them comes from Riot. Frames, backgrounds, the pose, quotes and stats are drawings: Riot publishes no list of them, so whether you own them isn’t known. A Lifetime Level unlocks a reward; you still buy it. Nothing here buys or equips anything.")))
            .child(div().flex().child(link("wiki", "Open the wiki page", WIKI_URL).t_xs()))
    }

    fn agent_id(a: &AgentView, d: Option<&AgentDetail>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const W: f32 = 300.0;
        const H: f32 = 440.0;
        let level = a.lifetime_level.unwrap_or(0);
        let light = glow(W, H, STAGE, light_of(&a.agent), true, 28.0, window, cx);
        let back = a.agent.background.as_ref().and_then(|u| art(std::slice::from_ref(u), W, H, Look::Cover, 28.0, 1.0, 0.0, window, cx));
        let portrait = a.agent.portrait.as_ref().and_then(|u| art(std::slice::from_ref(u), 344.0, 344.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
        let frame = div().absolute().top(px(8.0)).left(px(8.0)).right(px(8.0)).bottom(px(8.0)).rounded(px(22.0));
        let frame = match level {
            30.. => frame.border_2().border_color(WHITE),
            20.. => frame.border_2().border_color(white(0.6)),
            10.. => frame.border_1().border_color(white(0.45)),
            _ => frame.border_1().border_color(white(0.15)),
        };
        let slots = d.map(|d| d.stats.as_slice()).unwrap_or_default();
        let numbers = (0..3).map(|i| {
            let s = slots.get(i);
            div()
                .flex_1()
                .min_w_0()
                .rounded(px(12.0))
                .bg(white(0.07))
                .px(px(8.0))
                .py(px(6.0))
                .child(div().truncate().t_sm().semibold().tabular().text_color(INK).child(s.map_or("–".into(), |s| fmt_num(s.value as i64))))
                .child(div().truncate().body(10.0, 14.0).text_color(MUTED).child(if s.is_some_and(|s| s.stat_id.is_some()) { "Unnamed stat" } else { "Empty" }))
        });
        let slot = |name: &'static str, id: &Option<String>, none: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .border_b_1()
                .border_color(white(0.06))
                .py(px(10.0))
                .child(div().t_sm().text_color(alpha(INK, 0.9)).child(name))
                .child(div().t_xs().text_color(MUTED).child(id.as_ref().map_or(none.to_owned(), |i| format!("Equipped · unnamed item {}", i.get(..8).unwrap_or(i)))))
        };
        div()
            .flex()
            .items_start()
            .gap(px(16.0))
            .child(
                div()
                    .relative()
                    .w(px(W))
                    .h(px(H))
                    .flex_none()
                    .overflow_hidden()
                    .rounded(px(28.0))
                    .child(light)
                    .child(div().absolute().size_full().opacity(0.18).children(back))
                    .child(div().absolute().left(px((W - 344.0) / 2.0)).bottom(px(60.0)).size(px(344.0)).children(portrait))
                    .child(div().absolute().left_0().right_0().bottom_0().h(px(170.0)).bg(linear_gradient(0.0, linear_color_stop(BLACK, 0.35), linear_color_stop(alpha(BLACK, 0.0), 1.0))))
                    .child(frame)
                    .child(div().absolute().left(px(20.0)).top(px(20.0)).child(badge(a.lifetime_level, (level / 8).clamp(0, 4) as usize, 36.0)))
                    .child(div().absolute().left(px(20.0)).right(px(20.0)).bottom(px(20.0)).child(div().t_head(18.0).text_color(INK).child(a.agent.name.clone())).child(div().mt(px(8.0)).flex().gap(px(8.0)).children(numbers))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(16.0))
                    .child(panel().px(px(20.0)).py(px(8.0)).child(slot("Background", &a.slots.background, "Standard (nothing set)")).child(slot("Frame", &a.slots.border, "Level I (nothing set)")).child(slot("Pose or quote (Riot slot “Hype”)", &a.slots.hype, "Default (nothing set)")).child(slot("Pose or quote (Riot slot “Clip”)", &a.slots.clip, "Default (nothing set)").border_b_0()))
                    .child(note("", "What Riot reports as equipped, to look at only. Riot publishes no names or art for Agent ID items, so they show by their number, and the preview uses the agent’s standard art with the frame your Lifetime Level allows (I to IV). Change your Agent ID in the game; nothing is ever sent from here."))
                    .children(d.and_then(|d| d.stats_error.clone()).map(|e| error_note(format!("Stat slots: {e}")))),
            )
    }

    fn statistics(a: &AgentView, d: &AgentDetail, act: Option<&String>, now: i64) -> Div {
        let slots = if d.stats.is_empty() {
            div().t_sm().text_color(MUTED).child(d.stats_error.as_ref().map_or("Riot sent no stat slots for this agent.".into(), |e| format!("Couldn’t load: {e}")))
        } else {
            div().flex().gap(px(12.0)).children(d.stats.iter().map(|s| {
                div()
                    .flex_1()
                    .rounded(px(16.0))
                    .bg(white(0.05))
                    .p(px(16.0))
                    .child(div().t_num(24.0).text_color(INK).child(fmt_num(s.value as i64)))
                    .child(div().mt(px(4.0)).t_xs().text_color(MUTED).child(s.stat_id.as_ref().map_or("Empty slot".into(), |i| format!("Unnamed stat · {}", i.get(..8).unwrap_or(i)))))
            }))
        };
        let chips = stats().enumerate().map(|(i, (name, need))| {
            let open = need.is_none() || a.lifetime_level.is_some_and(|l| Some(l) >= need);
            let tip = match need {
                None => "Everyone has it".to_owned(),
                Some(n) if open => format!("Your Lifetime Level unlocks it (Lifetime {n}); it still has to be bought"),
                Some(n) => format!("Needs Lifetime {n} (VALORANT Wiki)"),
            };
            div()
                .id(("stat-chip", i))
                .flex()
                .items_center()
                .gap(px(4.0))
                .rounded_full()
                .px(px(10.0))
                .py(px(4.0))
                .t_2xs()
                .medium()
                .bg(white(if open { 0.08 } else { 0.03 }))
                .text_color(if open { alpha(INK, 0.9) } else { FAINT })
                .when(!open, |d| d.child(icon("lock-simple-bold", 9.0, FAINT)))
                .child(name)
                .children(need.map(|n| div().text_color(FAINT).child(format!("L{n}"))))
                .tooltip(tooltip(tip))
        });
        let row = |label: &'static str, v: String| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(white(0.06))
                .py(px(8.0))
                .t_sm()
                .child(div().text_color(MUTED).child(label))
                .child(div().tabular().text_color(INK).child(v))
        };
        let block = |title: String, x: &Own| {
            let some = |v: Option<f64>, f: fn(f64) -> String| v.map_or("–".into(), f);
            div()
                .flex_1()
                .min_w_0()
                .child(div().mb(px(4.0)).t_xs().text_color(MUTED).child(title))
                .child(row("Matches", x.matches.to_string()))
                .child(row("Games won", x.wins.to_string()))
                .child(row("Win rate", some(x.win_rate, |v| format!("{}%", (v * 100.0).round()))))
                .child(row("Kills / deaths / assists", format!("{} / {} / {}", fmt_num(x.kills), fmt_num(x.deaths), fmt_num(x.assists))))
                .child(row("K/D", some(x.kd, |v| format!("{v:.2}"))))
                .child(row("Headshot %", some(x.hs_pct, |v| format!("{}%", v.round()))))
                .child(row("First bloods", some(x.first_bloods, |v| fmt_num(v as i64))))
                .child(row("Damage", dash(x.damage)))
                .child(row("Hours played", format!("{:.1}", x.hours)))
        };
        let ours = if d.since_launch.matches == 0 {
            div().t_sm().text_color(MUTED).child("No matches on this agent since 13.06 on this PC.")
        } else {
            div()
                .flex()
                .gap(px(24.0))
                .child(block("Since Agent Mastery launched (13.06)".into(), &d.since_launch))
                .children(d.this_act.as_ref().map(|x| block(act.cloned().unwrap_or("This Act".into()), x)))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                panel()
                    .p(px(20.0))
                    .child(
                        div()
                            .mb(px(12.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().t_head(15.0).text_color(INK).child("Agent ID stats"))
                            .child(source("s9", From::Riot))
                            .children(d.stats_at.map(|t| div().t_xs().text_color(MUTED).child(format!("· {}", ago(t, now))))),
                    )
                    .child(slots)
                    .child(div().mt(px(16.0)).flex().flex_wrap().gap(px(6.0)).children(chips)),
            )
            .child(
                panel()
                    .p(px(20.0))
                    .child(div().mb(px(12.0)).flex().items_center().gap(px(8.0)).child(div().t_head(15.0).text_color(INK).child("From your matches")).child(source("s10", From::Ours)))
                    .child(ours)
                    .child(div().mt(px(12.0)).t_xs().text_color(FAINT).child(format!(
                        "From the {} matches on this PC since 13.06 in modes that earn Mastery Points ({}). A lower bound, not Riot’s numbers, and never used to guess points.",
                        d.matches,
                        queues(&d.queues)
                    ))),
            )
    }
}

/// Riot's list also names the console's queues.
fn queues(l: &[String]) -> String {
    l.iter().filter(|q| !q.starts_with("console_")).map(|q| queue_name(q)).collect::<Vec<_>>().join(", ")
}

crate::shell::page!(MasteryScreen);

impl Render for MasteryScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.stale) {
            self.take_saved(cx);
        }
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let m = self.model.read(cx);
        let (now, connected, settings) = (m.backend.time.wall_ms(), m.is_connected(), m.backend.settings.clone());
        let (width, _) = page_width(&self.scroll, 1180.0, window);
        let v = self.view.v.clone();
        let me = cx.entity();
        let opened = self.open.as_ref().and_then(|id| v.as_ref()?.agents.iter().find(|a| a.agent.id == *id)).cloned();
        let mut head = page_head("Agent Mastery", window);
        if let Some(v) = &v {
            let line = match (self.view.busy, v.synced_at) {
                (true, _) if connected => "Asking Riot…".to_owned(),
                (_, None) => "No answer yet".into(),
                (_, Some(t)) if self.view.err.is_some() => format!("Riot can’t be reached · saved {}", ago(t, now)),
                (_, Some(t)) if !v.live => format!("Saved copy · {}", ago(t, now)),
                (_, Some(t)) => format!("Synced {}", ago(t, now)),
            };
            let (pick, again) = (me.clone(), me.clone());
            head = head.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().t_xs().text_color(MUTED).child(line))
                    .when(opened.is_none(), |d| {
                        d.child(
                            segmented("mastery-sort", ["Act", "Lifetime", "Name"], self.sort as usize, move |i, _, cx| {
                                settings.set("masterySort", json!(["act", "lifetime", "name"][i]));
                                pick.update(cx, |s, cx| {
                                    s.sort = [Sort::Act, Sort::Lifetime, Sort::Name][i];
                                    cx.notify();
                                });
                            })
                            .small(),
                        )
                    })
                    .when(connected, |d| {
                        d.child(round_button(
                            "mastery-refresh",
                            "arrow-clockwise-bold",
                            14.0,
                            "Ask Riot again",
                            (!self.view.busy).then(|| click(move |_, cx| again.update(cx, |s, cx| s.reload(true, cx)))),
                        ))
                    }),
            );
        }
        let mut body = div().flex().flex_col().gap(px(16.0)).child(head.mb(px(8.0)));
        let Some(v) = v else {
            body = body.child(if self.owner.is_none() {
                note("Needs your account. ", "Start the Riot Client or sign in from Settings. Valorant can stay closed.")
            } else {
                div().h(px(420.0)).child(skeleton("mastery", 20.0))
            });
            return page("mastery", &self.scroll, |s: &mut Self| &mut s.scroll, 1180.0, body, window, cx);
        };
        if !connected && let Some(t) = v.synced_at {
            body = body.child(note("Offline. ", &format!("This is the copy saved {}.", when::moment(t))));
        }
        if let Some(a) = &v.old_act {
            body = body.child(note("", &format!("A new Act started since the last answer ({a}). Riot reset every Act Level; Lifetime Levels carry over.")));
        }
        if let Some(e) = &self.view.err {
            body = body.child(error_note(match v.synced_at {
                Some(t) => format!("Riot didn’t answer ({e}). This is the copy saved {}.", ago(t, now)),
                None => e.clone(),
            }));
        }
        let act = v.act.as_ref().map(|a| &a.0);
        if let Some(a) = opened {
            let d = self.detail.v.clone().filter(|d| d.who == v.who && d.agent == a.agent.id);
            let (back, pick) = (me.clone(), me);
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(btn("all-agents", "All agents").icon("caret-left-bold", 14.0).tone(Tone::Ghost).on_click(move |_, cx| back.update(cx, |s, cx| s.close(cx))))
                        .child(
                            segmented("mastery-tab", TABS, self.tab, move |i, _, cx| {
                                pick.update(cx, |s, cx| {
                                    s.tab = i;
                                    cx.notify();
                                })
                            })
                            .small(),
                        ),
                )
                .child(self.hero(&a, act, width, window, cx));
            if a.state == State::Unknown {
                body = body.child(note("", "No mastery data for this account yet. It appears after the first answer from Riot."));
            }
            body = body.child(match (self.tab, &d) {
                (0, d) => Self::overview(&a, d.as_ref()),
                (1, d) => Self::act(&a, d.as_ref(), act),
                (2, _) => Self::lifetime(&a),
                (3, Some(d)) => Self::rewards(&a, d, width, window, cx),
                (4, d) => Self::agent_id(&a, d.as_ref(), window, cx),
                (5, Some(d)) => Self::statistics(&a, d, act, now),
                _ => div().h(px(288.0)).child(skeleton("mastery-detail", 20.0)),
            });
        } else {
            let mut list = v.agents.clone();
            sort(&mut list, self.sort);
            if v.synced_at.is_some() {
                let played = list.iter().filter(|a| a.state == State::Progress).count();
                body = body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(20.0))
                        .gap_y(px(4.0))
                        .t_sm()
                        .text_color(MUTED)
                        .children(v.act.as_ref().map(|a| div().text_color(alpha(INK, 0.9)).child(a.0.clone())))
                        .children(v.act.as_ref().map(|a| div().child(format!("Ends {}", when::day(a.1)))))
                        .child(format!("{played} of {} agents played", list.len()))
                        .when(!v.queues.is_empty(), |d| d.child(format!("Earns MP in {}", queues(&v.queues)))),
                );
            }
            let columns = ((width + 10.0) / 168.0).floor().max(1.0);
            let w = ((width - 10.0 * (columns - 1.0)) / columns).floor();
            let mut cards = Vec::new();
            for a in &list {
                cards.push(self.card(a, w, window, cx));
            }
            let none = cards.is_empty();
            body = body
                .child(div().flex().flex_wrap().gap(px(10.0)).children(cards))
                .when(none, |d| d.child(note("", "The list of agents isn’t loaded yet (valorant-api.com).")))
                .child(div().flex().flex_wrap().gap(px(4.0)).t_xs().text_color(FAINT).child("Levels and Mastery Points come from Riot’s own service. Riot doesn’t document it, so what the fields mean follows community research, and every answer is checked. How points are earned:").child(link("guide", "Riot’s guide", GUIDE_URL)));
        }
        page("mastery", &self.scroll, |s: &mut Self| &mut s.scroll, 1180.0, body, window, cx)
    }
}
