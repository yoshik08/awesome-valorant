//! Your party and the queue (`screens/Party.tsx`). Everything is a button you press; what Riot documents no way for is
//! said to be missing instead of guessed.

use crate::backend::Model;
use crate::load::{self, Load};
use crate::motion::Scroller;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::{Duration, Instant};
use sv_shared::live::{queue_name, queue_tag};
use sv_shared::social::{Party, PartyAction};

pub struct PartyScreen {
    model: Entity<Model>,
    /// The inner `None`: no party.
    view: Load<Option<Party>>,
    busy: bool,
    error: Option<String>,
    invite: Entity<InputState>,
    code: Entity<InputState>,
    queues: Option<Instant>,
    /// Looks again every five seconds while the screen is open.
    poll: Task<()>,
    scroll: Scroller,
    _subs: Vec<Subscription>,
}

fn label(t: impl Into<SharedString>) -> Div {
    div().t_xs().medium().text_color(MUTED).child(t.into())
}

/// The top line of a panel.
fn head(t: impl Into<SharedString>) -> Div {
    div().border_b_1().border_color(white(0.08)).px(px(20.0)).py(px(12.0)).child(label(t))
}

impl PartyScreen {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let invite = cx.new(|cx| InputState::new(window, cx).placeholder("Name#TAG"));
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("CODE"));
        let enter = |s: &mut Self, i: &Entity<InputState>, e: &InputEvent, _: &mut Window, cx: &mut Context<Self>| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                if *i == s.invite { s.send_invite(cx) } else { s.join(cx) }
            }
        };
        let subs = vec![cx.observe(&model, |_, _, cx| cx.notify()), cx.subscribe_in(&invite, window, enter), cx.subscribe_in(&code, window, enter)];
        Self { model, view: Load::default(), busy: false, error: None, invite, code, queues: None, poll: Task::ready(()), scroll: Scroller::default(), _subs: subs }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.poll = cx.spawn(async move |this, cx| {
            loop {
                let Ok(()) = this.update(cx, |s, cx| s.look(cx)) else { return };
                cx.background_executor().timer(Duration::from_secs(5)).await;
            }
        });
    }

    pub fn hide(&mut self) {
        self.poll = Task::ready(());
        self.queues = None;
    }

    fn is_open(&self, cx: &App) -> bool {
        let m = self.model.read(cx);
        m.is_connected() && m.session.as_ref().is_some_and(|s| s.valorant_running)
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if !self.is_open(cx) {
            self.view = Load::default();
            return cx.notify();
        }
        if self.view.busy {
            return;
        }
        let b = self.model.read(cx).backend.clone();
        load::into(
            b,
            self,
            cx,
            |s| &mut s.view,
            |b, show| async move {
                show(b.social.party().await?);
                Ok(())
            },
        );
    }

    fn act(&mut self, a: PartyAction, cx: &mut Context<Self>) {
        let party = self.view.v.as_ref().and_then(Option::as_ref).map(|p| p.party_id.clone()).unwrap_or_default();
        if self.busy || (party.is_empty() && !matches!(a, PartyAction::JoinCode(_))) {
            return;
        }
        (self.busy, self.error, self.queues) = (true, None, None);
        let b = self.model.read(cx).backend.clone();
        let social = b.social.clone();
        let job = b.rt.spawn(async move { social.act(&party, &a).await });
        cx.spawn(async move |this, cx| {
            let r = job.await.unwrap_or(Err("Something went wrong. Try again.".into()));
            _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.error = r.err();
                s.view.busy = false;
                s.look(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn send_invite(&mut self, cx: &mut Context<Self>) {
        let who = self.invite.read(cx).value().trim().to_owned();
        if who.contains('#') {
            self.act(PartyAction::Invite(who), cx);
        }
    }

    fn join(&mut self, cx: &mut Context<Self>) {
        let code = self.code.read(cx).value().trim().to_uppercase();
        if !code.is_empty() {
            self.act(PartyAction::JoinCode(code), cx);
        }
    }

    #[cfg(feature = "shots")]
    pub fn try_out(&mut self, what: &str, cx: &mut Context<Self>) -> String {
        match what {
            "start" => self.act(PartyAction::Start, cx),
            "stop" => self.act(PartyAction::Stop, cx),
            "code" => self.act(PartyAction::JoinCode("NOPE".into()), cx),
            "ready" => self.act(PartyAction::Ready(true), cx),
            _ => {}
        }
        format!(
            "{:?}, error {:?} {:?}",
            self.view.v.as_ref().map(|p| p.as_ref().map(|p| (p.members.len(), p.state.clone(), p.is_owner, p.eligible_queues.len(), p.requests.len()))),
            self.view.err,
            self.error
        )
    }

    fn members(&self, p: &Party, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let (b, catalog) = (m.backend.clone(), m.catalog.clone());
        let content = b.players.content();
        let mut rows = Vec::new();
        for (i, x) in p.members.iter().enumerate() {
            let card = catalog.cards.iter().find(|c| c.id == x.card).and_then(|c| c.icon.clone());
            let picture = face(card.as_ref(), 44.0, 10.0, window, cx);
            let rank = rank_badge(content.rank(x.tier).as_ref(), window, cx);
            let name = b.players.name(&x.puuid);
            let ping = x.pings.iter().map(|p| p.1).filter(|p| *p > 0).min();
            let kick = x.puuid.clone();
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .border_b_1()
                    .border_color(white(0.08))
                    .px(px(20.0))
                    .py(px(12.0))
                    .child(picture)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .t_sm()
                                    .medium()
                                    .child(match name {
                                        Some(n) => div().flex().min_w_0().text_color(INK).child(crate::career::riot_id(("member-name", i), Some(&n), "", &self.model)),
                                        None => div().text_color(MUTED).child("Name unavailable"),
                                    })
                                    .when(x.is_owner, |d| d.child(div().t_head(11.0).text_color(WARN).child("Owner")))
                                    .when(x.is_me, |d| d.child(div().t_head(11.0).text_color(INK).child("You"))),
                            )
                            .child(div().truncate().t_xs().tabular().text_color(MUTED).child(format!(
                                "Level {} · best ping {}",
                                x.level.map_or("–".into(), |l| l.to_string()),
                                ping.map_or("–".into(), |p| format!("{p} ms"))
                            ))),
                    )
                    .child(rank)
                    .child(div().w(px(64.0)).flex_none().text_right().t_head(12.0).text_color(if x.is_ready { WIN } else { FAINT }).child(if x.is_ready { "Ready" } else { "Not ready" }))
                    .when(p.is_owner && !x.is_me, |d| d.child(btn(("kick", i), "Kick").small().tone(Tone::Danger).disabled(self.busy).on_click(self.press(PartyAction::Kick(kick), cx)))),
            );
        }
        let button = |id: &'static str, t: &'static str, a: PartyAction, cx: &mut Context<Self>| btn(id, t).disabled(self.busy).on_click(self.press(a, cx));
        panel()
            .child(div().flex().items_center().justify_between().border_b_1().border_color(white(0.08)).px(px(20.0)).py(px(12.0)).child(label(format!("Members · {}", p.members.len()))).child(button(
                "pings",
                "Refresh pings",
                PartyAction::RefreshPings,
                cx,
            )))
            .children(rows)
            .child(div().flex().justify_end().px(px(20.0)).py(px(12.0)).child(button("leave-party", "Leave party", PartyAction::Leave, cx)))
    }

    fn press(&self, a: PartyAction, cx: &mut Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let me = cx.entity();
        move |_, cx| me.update(cx, |s, cx| s.act(a.clone(), cx))
    }

    fn queue(&self, p: &Party, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let queueing = p.is_queueing();
        let can = p.is_owner && !queueing && !self.busy;
        let now = p.queue_id.clone().unwrap_or_default();
        let mut list = vec![now.clone()];
        list.extend(p.eligible_queues.iter().filter(|q| **q != now).cloned());
        list.retain(|q| !q.is_empty());
        let options = list.into_iter().map(|q| (queue_name(&q).into(), None, q == now, click(self.press(PartyAction::Queue(q), cx)))).collect();
        let (open, shut) = (cx.entity(), cx.entity());
        let picker = Select { id: "party-queue", label: queue_name(&now).into(), width: 220.0, open: self.queues.filter(|_| can), options }.show_as(
            180.0,
            36.0,
            move |_, cx| {
                open.update(cx, |s, cx| {
                    s.queues = if s.queues.is_some() || !can { None } else { Some(Instant::now()) };
                    cx.notify();
                })
            },
            move |_, cx| {
                shut.update(cx, |s, cx| {
                    s.queues = None;
                    cx.notify();
                })
            },
            window,
            cx,
        );
        let ready = p.members.iter().find(|m| m.is_me).is_some_and(|m| m.is_ready);
        let state = if queueing { format!("In queue · {}", queue_tag(p.queue_id.as_deref())) } else { p.state.clone().unwrap_or("—".into()) };
        panel()
            .p(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(16.0))
                    .child(div().flex().flex_col().gap(px(4.0)).child(label("Queue")).child(picker.when(!can, |d| d.opacity(0.5))))
                    .child(if queueing {
                        btn("stop-queue", "Leave queue").tone(Tone::Danger).disabled(self.busy).on_click(self.press(PartyAction::Stop, cx))
                    } else {
                        btn("start-queue", "Start queue").tone(Tone::Primary).disabled(self.busy || !p.is_owner).on_click(self.press(PartyAction::Start, cx))
                    })
                    .child(btn("ready", if ready { "Set not ready" } else { "Set ready" }).disabled(self.busy).on_click(self.press(PartyAction::Ready(!ready), cx)))
                    .child(div().flex_1())
                    .children(p.rr_penalty.map(|v| {
                        div()
                            .id("penalty")
                            .rounded_full()
                            .bg(alpha(LOSS, 0.14))
                            .px(px(10.0))
                            .py(px(4.0))
                            .t_2xs()
                            .semibold()
                            .text_color(LOSS)
                            .child(format!("RR −{}%", (v * 100.0).round()))
                            .tooltip(tooltip("Riot’s RR penalty for this party (SkillDisparityRRPenalty): every player earns and loses this much less RR"))
                    }))
                    .child(div().t_head(13.0).text_color(if queueing { WARN } else { MUTED }).child(state)),
            )
            .when(!p.is_owner, |d| d.child(div().mt(px(12.0)).t_xs().text_color(FAINT).child("Only the party owner can change the queue or start matchmaking.")))
    }

    fn servers(p: &Party, width: f32) -> Div {
        let mut pods: Vec<&String> = Vec::new();
        for (pod, _) in p.members.iter().flat_map(|m| &m.pings) {
            if !pods.contains(&pod) {
                pods.push(pod);
            }
        }
        let mine = p.members.iter().find(|m| m.is_me);
        let w = ((width - 2.0) / ((width - 2.0) / 150.0).floor()).floor();
        let one = |pod: &&String| {
            let ping = mine.and_then(|m| m.pings.iter().find(|x| x.0 == **pod)).map(|x| x.1);
            let name = pod.rsplit('.').next().unwrap_or(pod).replace("-gp-", " · ");
            div().w(px(w)).border_b_1().border_color(white(0.08)).px(px(16.0)).py(px(12.0)).child(div().truncate().t_sm().text_color(INK).child(name)).child(
                div()
                    .flex()
                    .gap(px(7.0))
                    .t_xs()
                    .tabular()
                    .text_color(MUTED)
                    .child(ping.map_or("–".into(), |p| format!("{p} ms")))
                    .when(p.preferred_pods.contains(pod), |d| d.child(div().text_color(WIN).child("· preferred"))),
            )
        };
        panel()
            .child(head("Servers (ping per region)"))
            .child(div().flex().flex_wrap().children(pods.iter().map(one)))
            .child(div().px(px(20.0)).py(px(12.0)).t_xs().text_color(FAINT).child("Choosing servers isn’t possible here: Riot’s docs list no endpoint for setting preferred servers. Shown read-only."))
    }

    fn side(&self, p: &Party, width: f32, cx: &mut Context<Self>) -> Div {
        let field = |i: &Entity<InputState>| {
            div().flex().flex_1().min_w_0().h(px(36.0)).items_center().rounded_full().bg(white(0.08)).px(px(14.0)).child(Input::new(i).text_size(px(13.0)).px_0().appearance(false))
        };
        let access = |id: &'static str, t: &'static str, open: bool, cx: &mut Context<Self>| {
            let on = p.accessibility.as_deref() == Some(if open { "OPEN" } else { "CLOSED" });
            btn(id, t).tone(if on { Tone::Primary } else { Tone::Default }).disabled(!p.is_owner || self.busy).on_click(self.press(PartyAction::Open(open), cx))
        };
        let (invite, join) = (cx.entity(), cx.entity());
        let code = match &p.invite_code {
            Some(_) => btn("code-off", "Disable").disabled(self.busy).on_click(self.press(PartyAction::DropCode, cx)),
            None => btn("code-on", "Generate").disabled(self.busy || !p.is_owner).on_click(self.press(PartyAction::MakeCode, cx)),
        };
        let requests: Vec<_> = p
            .requests
            .iter()
            .enumerate()
            .map(|(i, (id, n))| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .when(i > 0, |d| d.border_t_1().border_color(white(0.08)))
                    .px(px(20.0))
                    .py(px(10.0))
                    .t_sm()
                    .text_color(INK)
                    .child(format!("{n} player{}", if *n == 1 { "" } else { "s" }))
                    .child(div().flex_1())
                    .child(btn(("accept", i), "Accept").disabled(true).tip("No documented endpoint to accept a request"))
                    .child(btn(("decline", i), "Decline").tone(Tone::Danger).disabled(self.busy).on_click(self.press(PartyAction::Decline(id.clone()), cx)))
            })
            .collect();
        let none = requests.is_empty();
        div()
            .flex()
            .flex_col()
            .w(px(width))
            .flex_none()
            .gap(px(20.0))
            .child(
                panel()
                    .p(px(20.0))
                    .child(label("Access"))
                    .child(div().mt(px(8.0)).flex().gap(px(8.0)).child(access("open", "Open", true, cx)).child(access("closed", "Closed", false, cx)))
                    .child(label("Party code").mt(px(20.0)))
                    .child(
                        div()
                            .mt(px(8.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .h(px(36.0))
                                    .items_center()
                                    .rounded(px(10.0))
                                    .border_1()
                                    .border_color(white(0.08))
                                    .bg(alpha(BLACK, 0.2))
                                    .px(px(12.0))
                                    .t_num(16.0)
                                    .text_color(INK)
                                    .child(p.invite_code.clone().unwrap_or("——".into())),
                            )
                            .child(code),
                    ),
            )
            .child(
                panel()
                    .p(px(20.0))
                    .child(label("Invite by Name#Tag"))
                    .child(
                        div()
                            .mt(px(8.0))
                            .flex()
                            .gap(px(8.0))
                            .child(field(&self.invite))
                            .child(btn("invite", "Invite").disabled(self.busy || !self.invite.read(cx).value().contains('#')).on_click(move |_, cx| invite.update(cx, |s, cx| s.send_invite(cx)))),
                    )
                    .child(label("Join by code").mt(px(20.0)))
                    .child(
                        div()
                            .mt(px(8.0))
                            .flex()
                            .gap(px(8.0))
                            .child(field(&self.code))
                            .child(btn("join", "Join").disabled(self.busy || self.code.read(cx).value().trim().is_empty()).on_click(move |_, cx| join.update(cx, |s, cx| s.join(cx)))),
                    ),
            )
            .child(
                panel()
                    .child(head(format!("Join requests · {}", requests.len())))
                    .children(requests)
                    .when(none, |d| d.child(div().px(px(20.0)).py(px(12.0)).t_sm().text_color(MUTED).child("None."))),
            )
            .child(note("", "Not available: accepting invites or join requests, and transferring party leadership. Riot’s docs list no endpoints for these, so Awesome Valorant doesn’t guess. Use the game client."))
    }
}

crate::shell::page!(PartyScreen);

impl Render for PartyScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let (width, _) = page_width(&self.scroll, 1180.0, window);
        let connected = self.model.read(cx).is_connected();
        let open = self.is_open(cx);
        let mut body =
            div().flex().flex_col().gap(px(16.0)).child(page_head("Party & matchmaking", window).mb(px(8.0)).child(unverified("Party endpoints are from valapidocs; not run against the live game")));
        if let Some(e) = self.error.as_ref().or(self.view.err.as_ref().filter(|_| open)) {
            body = body.child(error_note(e.clone()));
        }
        body = match self.view.v.clone() {
            _ if !connected => body.child(error_note("Needs tokens: start the Riot Client or sign in.")),
            _ if !open => body.child(note("", "Valorant is closed. Riot’s party service only tracks players who are online in Valorant, so there’s nothing to manage until the game is open.")),
            None if self.view.err.is_none() => body.child(div().h(px(256.0)).child(skeleton("party", 20.0))),
            None => body,
            Some(None) => body.child(note("No party found. ", "Riot’s party service only knows players who are in the game’s menus or a match.")),
            Some(Some(p)) => {
                let (side, gap) = side_column(window);
                let left = width - side - gap;
                let (queue, members, side) = (self.queue(&p, window, cx), self.members(&p, window, cx), self.side(&p, side, cx));
                body.child(div().flex().items_start().gap(px(gap)).child(div().w(px(left)).flex().flex_col().gap(px(20.0)).child(queue).child(members).child(Self::servers(&p, left))).child(side))
            }
        };
        page("party", &self.scroll, |s: &mut Self| &mut s.scroll, 1180.0, body, window, cx)
    }
}
