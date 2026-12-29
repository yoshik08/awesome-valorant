//! Missions, passes and agent contracts (`screens/Progress.tsx`).

use crate::backend::{Level, Model};
use crate::date_field::date_field;
use crate::load::{self, Load};
use crate::motion::Scroller;
use crate::pictures::Look;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use sv_core::spending::ZONE;
use sv_shared::archive::iso;
use sv_shared::format::{countdown, fmt_num};
use sv_shared::mastery::reward_item;
use sv_shared::progression::{CHECKPOINT, Contract, Mission, Progression};

pub struct Missions {
    model: Entity<Model>,
    /// (whose, what, from last time)
    view: Load<(String, Progression, bool)>,
    owner: Option<String>,
    date: String,
    future: Load<Vec<Mission>>,
    activating: Option<String>,
    scroll: Scroller,
    _sub: Subscription,
}

fn label(t: impl Into<SharedString>) -> Div {
    div().t_xs().medium().text_color(MUTED).child(t.into())
}
fn line(d: Div) -> Div {
    d.border_t_1().border_color(white(0.08))
}
fn quiet(t: &'static str) -> Div {
    line(div()).px(px(20.0)).py(px(16.0)).t_sm().text_color(MUTED).child(t)
}

impl Missions {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.observe(&model, |s: &mut Self, m, cx| {
            let m = m.read(cx);
            let ready = m.is_connected() && s.view.v.as_ref().is_some_and(|v| v.2) && !s.view.busy && s.view.err.is_none();
            if s.owner.is_some() && (m.whose() != s.owner || ready) {
                s.show(cx);
            }
            cx.notify();
        });
        let (y, m, d) = (ZONE.date)(model.read(cx).backend.time.wall_ms() + 7 * 86_400_000);
        Self { model, view: Load::default(), owner: None, date: iso(y, m, d), future: Load::default(), activating: None, scroll: Scroller::default(), _sub }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        let who = self.model.read(cx).whose();
        if who != self.owner {
            self.view = Load::default();
            self.owner = who;
        }
        self.reload(cx);
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let (first, owner) = (self.view.v.is_none(), self.owner.clone());
        load::into(
            b,
            self,
            cx,
            |s| &mut s.view,
            move |b, show| async move {
                if first && let (Some(who), Some(p)) = (owner, b.saved_view::<Progression>("Missions", "missions").await) {
                    show((who, p, true));
                }
                let (who, p) = b.progression.read().await?;
                b.keep_view("Missions", "missions", who.clone(), p.clone()).await;
                show((who, p, false));
                Ok(())
            },
        );
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let Some(at) = sv_shared::spending::parse_date(&self.date, false, &ZONE) else { return b.toast(Level::Error, "Pick a date first") };
        load::into(
            b,
            self,
            cx,
            |s| &mut s.future,
            move |b, show| async move {
                show(b.progression.future(at + 12 * 3_600_000).await);
                Ok(())
            },
        );
    }

    fn activate(&mut self, contract: String, cx: &mut Context<Self>) {
        let Some(who) = self.view.v.as_ref().map(|v| v.0.clone()) else { return };
        let b = self.model.read(cx).backend.clone();
        self.activating = Some(contract.clone());
        let job = b.rt.spawn({
            let b = b.clone();
            async move { b.progression.activate(&who, &contract).await }
        });
        cx.spawn(async move |this, cx| {
            let r = job.await;
            _ = this.update(cx, |s, cx| {
                s.activating = None;
                match r {
                    Ok(Ok(())) => s.reload(cx),
                    Ok(Err(e)) => b.toast(Level::Error, e),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    #[cfg(feature = "shots")]
    pub fn summary(&self) -> String {
        self.view.v.as_ref().map_or(format!("nothing, {:?}", self.view.err), |(_, p, saved)| {
            format!(
                "saved {saved}, {} weeklies, {} queued, {} contracts, pass {:?}, ticket {:?}",
                p.weeklies.len(),
                p.queued_weeklies.len(),
                p.agent_contracts.len(),
                p.battlepass.as_ref().map(|b| (b.level, b.max_level)),
                p.daily_ticket.as_ref().map(|t| &t.milestones)
            )
        })
    }
    #[cfg(feature = "shots")]
    pub fn jump(&mut self, top: f32, cx: &mut Context<Self>) {
        self.scroll.jump(top);
        self.preview(cx);
    }

    fn mission(m: &Mission) -> Div {
        line(div())
            .flex()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(12.0))
            .child(div().w(px(8.0)).flex_none().flex().justify_center().child(icon("diamond-fill", 13.0, if m.complete { WIN } else { white(0.2) })))
            .child(div().flex_1().min_w_0().child(div().truncate().t_sm().text_color(INK).child(m.title.clone())).child(div().mt(px(6.0)).max_w(px(360.0)).child(bar(
                m.progress as f64,
                m.target.max(1) as f64,
                6.0,
                if m.complete { WIN } else { WHITE },
            ))))
            .child(div().w(px(100.0)).text_right().t_sm().tabular().text_color(MUTED).child(format!("{}/{}", fmt_num(m.progress.min(m.target)), fmt_num(m.target))))
            .child(div().w(px(96.0)).text_right().t_sm().tabular().text_color(INK).child(format!("{} XP", fmt_num(m.xp))))
    }

    fn pass(&self, title: &'static str, c: Option<&Contract>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(c) = c else { return panel().flex_1().min_w_0().p(px(20.0)).t_sm().text_color(MUTED).child("No event pass active.") };
        let catalog = self.model.read(cx).catalog.clone();
        let reward = c.next.as_ref().map(|(kind, id)| {
            let i = reward_item(&catalog, kind, id, &|_| None);
            let picture = i.icon.as_ref().and_then(|u| art(std::slice::from_ref(u), 40.0, 40.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
            div()
                .mt(px(16.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(white(0.08))
                .bg(alpha(BLACK, 0.2))
                .p(px(10.0))
                .child(
                    div()
                        .relative()
                        .flex()
                        .size(px(40.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .map(|d| if i.icon.is_some() { d.children(picture) } else { d.rounded(px(10.0)).bg(white(0.05)).child(icon("gift-duotone", 20.0, MUTED)) }),
                )
                .child(div().min_w_0().child(label("Next reward")).child(div().truncate().t_sm().text_color(INK).child(i.name)))
        });
        panel()
            .flex_1()
            .min_w_0()
            .p(px(20.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(div().min_w_0().child(label(title)).child(div().mt(px(4.0)).t_head(20.0).line_height(px(26.0)).text_color(INK).child(c.name.clone())))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_end()
                            .child(div().t_num(40.0).line_height(px(40.0)).text_color(INK).child(c.level.to_string()))
                            .child(div().mb(px(5.0)).t_num(16.0).text_color(FAINT).child(format!("/{}", c.max_level))),
                    ),
            )
            .child(div().mt(px(16.0)).child(bar(c.xp_into_level as f64, c.xp_for_next.max(1) as f64, 6.0, WHITE)))
            .child(div().mt(px(6.0)).flex().justify_between().t_xs().tabular().text_color(MUTED).child(format!("Tier {}", (c.level + 1).min(c.max_level))).child(if c.xp_for_next > 0 {
                format!("{} XP to next", fmt_num((c.xp_for_next - c.xp_into_level).max(0)))
            } else {
                "Complete".into()
            }))
            .children(reward)
    }
}

crate::shell::page!(Missions);

impl Render for Missions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let m = self.model.read(cx);
        let (now, connected) = (m.backend.time.wall_ms(), m.is_connected());
        let content = m.backend.players.content();
        let (width, _) = page_width(&self.scroll, 1180.0, window);
        let me = cx.entity();
        let v = self.view.v.clone();
        let mut head = page_head("Missions & passes", window);
        let mut right = div().flex().items_center().gap(px(16.0));
        if let Some((level, xp)) = v.as_ref().and_then(|v| Some((v.1.account_level?, v.1.account_xp.unwrap_or(0)))) {
            right = right.child(
                div().text_right().child(label("Account level")).child(
                    div()
                        .flex()
                        .items_end()
                        .justify_end()
                        .gap(px(8.0))
                        .child(div().t_num(28.0).line_height(px(32.0)).text_color(INK).child(level.to_string()))
                        .child(div().mb(px(2.0)).t_num(13.0).text_color(MUTED).child(format!("· {} XP into level", fmt_num(xp)))),
                ),
            );
        }
        let again = me.clone();
        head = head.child(right.child(btn("missions-refresh", "Refresh").disabled(self.view.busy || !connected).on_click(move |_, cx| again.update(cx, |s, cx| s.reload(cx)))));
        let mut body = div().child(head);
        if let Some(e) = &self.view.err {
            body = body.child(div().mb(px(16.0)).child(error_note(e.clone())));
        }
        let Some((_, p, saved)) = v else {
            let body = if connected && self.view.busy {
                body.child(div().h(px(256.0)).child(skeleton("missions", 20.0)))
            } else if connected {
                body
            } else {
                body.child(note("Sign in to see your missions. ", "Start the Riot Client, or sign in from Settings. Valorant itself does not need to be open."))
            };
            return page("missions", &self.scroll, |s: &mut Self| &mut s.scroll, 1180.0, body, window, cx);
        };
        if saved {
            body = body.child(div().mb(px(12.0)).t_xs().text_color(WARN).child("From last time. Riot’s answer is on its way or needs a sign-in."));
        }

        let ticket = match &p.daily_ticket {
            Some(t) => line(div()).flex().gap(px(12.0)).px(px(20.0)).py(px(16.0)).children(t.milestones.iter().enumerate().map(|(i, n)| {
                let done = *n >= CHECKPOINT;
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(28.0))
                    .bg(if done { alpha(WIN, 0.1) } else { white(0.04) })
                    .py(px(12.0))
                    .child(div().t_xs().tabular().text_color(if done { WIN } else { MUTED }).child(if done { "Done".into() } else { format!("Checkpoint {}", i + 1) }))
                    .child(div().flex().gap(px(4.0)).children((0..CHECKPOINT).map(|k| div().w(px(14.0)).h(px(6.0)).rounded_full().bg(if k < *n { WIN } else { white(0.12) }))))
                    .child(div().t_2xs().tabular().text_color(FAINT).child(format!("{}/{CHECKPOINT}", (*n).min(CHECKPOINT))))
            })),
            None if !p.dailies.is_empty() => div().children(p.dailies.iter().map(Self::mission)),
            None => quiet("Riot sent no daily checkpoints yet; they show up after your first match of the day."),
        };
        let refill = p.daily_ticket.as_ref().map(|t| match t.refills_at.filter(|r| *r > now) {
            Some(r) => div().t_xs().text_color(MUTED).child(format!("Refills in {}", countdown(r - now))),
            None if t.milestones.iter().all(|n| *n >= CHECKPOINT) => div().t_xs().text_color(WIN).child("Done for today"),
            None => div(),
        });
        let row = |left: &Mission, right: String| {
            line(div())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .px(px(20.0))
                .py(px(10.0))
                .t_sm()
                .text_color(INK)
                .child(div().min_w_0().truncate().child(left.title.clone()))
                .child(div().flex_none().t_xs().tabular().text_color(MUTED).child(right))
        };
        let day = |t: Option<i64>| t.map_or("–".into(), when::day);
        let (look, picked) = (me.clone(), me.clone());
        let future = match &self.future.v {
            None => quiet("Pick a date to see which weeklies are scheduled (from valorant-api.com)."),
            Some(l) if l.is_empty() => quiet("No weeklies scheduled for that date in the public catalog."),
            Some(l) => div().children(l.iter().map(|m| row(m, format!("{} · {} XP", fmt_num(m.target), fmt_num(m.xp))))),
        };
        let cell = ((width - 3.0) / 2.0).floor();
        let mut contracts = Vec::new();
        for c in &p.agent_contracts {
            let agent = c.relation_id.as_ref().and_then(|a| content.agent(&serde_json::json!(a)));
            let face = face(agent.as_ref().and_then(|a| a.1.as_ref()), 40.0, 10.0, window, cx);
            let (id, on) = (c.id.clone(), me.clone());
            let waiting = self.activating.as_ref() == Some(&c.id);
            contracts.push(
                div()
                    .flex()
                    .w(px(cell))
                    .items_center()
                    .gap(px(12.0))
                    .bg(SURFACE)
                    .px(px(20.0))
                    .py(px(12.0))
                    .child(face)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(div().truncate().t_head(16.0).line_height(px(22.0)).text_color(INK).child(agent.map_or(c.name.clone(), |a| a.0)))
                                    .when(c.active, |d| d.child(div().rounded(px(10.0)).bg(white(0.15)).px(px(6.0)).t_head(11.0).text_color(INK).child("Active"))),
                            )
                            .child(
                                div()
                                    .mt(px(6.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(div().flex_1().child(bar(c.level as f64, c.max_level.max(1) as f64, 6.0, if c.active { WHITE } else { DEF })))
                                    .child(div().t_xs().tabular().text_color(MUTED).child(format!("{}/{}", c.level, c.max_level))),
                            ),
                    )
                    .when(!c.active, |d| {
                        d.child(
                            btn(ElementId::Name(format!("activate-{id}").into()), if waiting { "Activating…" } else { "Activate" })
                                .small()
                                .disabled(!connected || self.activating.is_some())
                                .on_click(move |_, cx| on.update(cx, |s, cx| s.activate(id.clone(), cx))),
                        )
                    }),
            );
        }
        let odd = contracts.len() % 2 == 1;
        let title = |t: &'static str| div().flex().items_center().justify_between().px(px(20.0)).py(px(12.0)).child(label(t));
        let battle = self.pass("Battle pass", p.battlepass.as_ref(), window, cx);
        let event = self.pass("Event pass", p.eventpass.as_ref(), window, cx);
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(20.0))
                .child(div().flex().gap(px(20.0)).when(p.battlepass.is_some(), |d| d.child(battle)).child(event))
                .child(panel().child(title("Daily checkpoints").children(refill)).child(ticket))
                .child(
                    panel()
                        .child(title("This week").child(div().t_xs().text_color(MUTED).child(format!("Refills {}", day(p.weekly_refill)))))
                        .map(|d| if p.weeklies.is_empty() { d.child(quiet("No weekly missions active.")) } else { d.children(p.weeklies.iter().map(Self::mission)) }),
                )
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(20.0))
                        .child(panel().flex_1().min_w_0().child(title("Queued weeklies (unlock later)")).map(|d| {
                            if p.queued_weeklies.is_empty() {
                                d.child(quiet("Nothing queued."))
                            } else {
                                d.children(p.queued_weeklies.iter().map(|m| row(m, format!("{} · {} XP", day(m.activation), fmt_num(m.xp)))))
                            }
                        }))
                        .child(
                            panel()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div().flex().items_center().justify_between().px(px(20.0)).py(px(8.0)).child(label("Future weeklies")).child(
                                        div()
                                            .flex()
                                            .gap(px(8.0))
                                            .child(
                                                date_field("future-week", Some(self.date.clone()), move |d, _, cx| {
                                                    picked.update(cx, |s, cx| {
                                                        s.date = d.unwrap_or_default();
                                                        s.future = Load::default();
                                                        cx.notify();
                                                    })
                                                })
                                                .wide(148.0),
                                            )
                                            .child(btn("preview-week", "Preview").on_click(move |_, cx| look.update(cx, |s, cx| s.preview(cx)))),
                                    ),
                                )
                                .child(future),
                        ),
                )
                .when(!contracts.is_empty(), |d| {
                    d.child(
                        panel()
                            .overflow_hidden()
                            .child(title("Agent contracts"))
                            .child(div().flex().flex_wrap().gap(px(1.0)).border_t_1().border_color(white(0.08)).bg(white(0.08)).children(contracts).when(odd, |d| d.child(div().flex_1().bg(SURFACE)))),
                    )
                }),
        );
        page("missions", &self.scroll, |s: &mut Self| &mut s.scroll, 1180.0, body, window, cx)
    }
}
