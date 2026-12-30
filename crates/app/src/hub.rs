//! Friends, the leaderboard and the game's own lists (`screens/Hub.tsx`).

use crate::backend::{Level, Model};
use crate::load::{self, Load};
use crate::motion::Scroller;
use crate::pictures::Look;
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_core::social::{LeaderPage, SocialService};
use sv_shared::format::{fmt_num, locale_compare};
use sv_shared::social::{Friend, Friends, Platform, plain_text};

const TABS: [&str; 5] = ["Friends", "Leaderboard", "Agents", "Maps", "Weapons"];
const GROUPS: [(Platform, &str, &str, &str); 4] = [
    (Platform::Valorant, "In Valorant", "Playing or in the menus", "game-controller"),
    (Platform::Mobile, "Riot Mobile", "Online on the phone app only: can chat, can’t queue", "device-mobile"),
    (Platform::Client, "Online elsewhere", "Riot Client open, or another Riot game", "desktop"),
    (Platform::Offline, "Offline", "", "desktop"),
];

pub struct Hub {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    pub tab: usize,
    /// (list, when it was read; none: it is from last time)
    friends: Load<(Friends, Option<i64>)>,
    watched: HashSet<String>,
    search: Entity<InputState>,
    ask: Entity<InputState>,
    asking: bool,
    board: Load<LeaderPage>,
    act: Option<String>,
    start: usize,
    find: Entity<InputState>,
    finding: String,
    acts_open: Option<Instant>,
    browse: Option<Arc<Value>>,
    picked: [Option<String>; 3],
    poll: Task<()>,
    scroll: Scroller,
    list: Scroller,
    _subs: Vec<Subscription>,
}

fn label(t: impl Into<SharedString>) -> Div {
    div().t_xs().medium().text_color(MUTED).child(t.into())
}

fn field(i: &Entity<InputState>, w: f32) -> Div {
    div().flex().w(px(w)).h(px(36.0)).items_center().rounded_full().bg(white(0.08)).px(px(14.0)).reached().child(Input::new(i).text_size(px(13.0)).px_0().appearance(false))
}

fn riot_id(id: impl Into<ElementId>, name: &str, tag: &str, model: &Entity<Model>) -> Div {
    div().flex().min_w_0().text_color(INK).child(crate::career::riot_id(id, Some(&(name.to_owned(), tag.to_owned())), "", model))
}

impl Hub {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let (search, ask, find) = (input("Search friends"), input("Name#TAG"), input("Find a player"));
        let subs = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&ask, window, |s, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.send_request(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe(&find, |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.look_for(cx);
                }
            }),
        ];
        let watched = model.read(cx).backend.social.watched();
        Self {
            model,
            shell,
            tab: 0,
            friends: Load::default(),
            watched,
            search,
            ask,
            asking: false,
            board: Load::default(),
            act: None,
            start: 0,
            find,
            finding: String::new(),
            acts_open: None,
            browse: None,
            picked: Default::default(),
            poll: Task::ready(()),
            scroll: Scroller::default(),
            list: Scroller::default(),
            _subs: subs,
        }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        if self.browse.is_none() {
            let b = self.model.read(cx).backend.clone();
            let job = b.rt.spawn({
                let b = b.clone();
                async move { b.social.browse().await }
            });
            cx.spawn(async move |this, cx| {
                let v = job.await.unwrap_or_default();
                _ = this.update(cx, |s, cx| {
                    s.browse = Some(Arc::new(v));
                    if s.tab == 1 {
                        s.read_board(cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        self.poll = cx.spawn(async move |this, cx| {
            loop {
                let Ok(()) = this.update(cx, |s, cx| {
                    if s.tab == 0 {
                        s.read_friends(cx);
                    }
                }) else {
                    return;
                };
                cx.background_executor().timer(Duration::from_secs(15)).await;
            }
        });
        if self.tab == 1 {
            self.read_board(cx);
        }
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.acts_open = None;
        if self.browse.is_none() {
            self.poll = Task::ready(());
            return;
        }
        // The lists of agents, maps and weapons are 5 MB in memory, and back from disk in a blink.
        self.poll = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(20)).await;
            _ = this.update(cx, |s, _| s.browse = None);
        });
    }

    pub fn pick(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.tab = tab;
        self.scroll.jump(0.0);
        self.list.jump(0.0);
        self.show(cx);
        cx.notify();
    }

    fn client_up(&self, cx: &App) -> bool {
        self.model.read(cx).session.as_ref().is_some_and(|s| s.riot_client_up)
    }

    fn read_friends(&mut self, cx: &mut Context<Self>) {
        if self.friends.busy {
            return;
        }
        let up = self.client_up(cx);
        let b = self.model.read(cx).backend.clone();
        let (first, now) = (self.friends.v.is_none(), b.time.wall_ms());
        let who = self.model.read(cx).whose();
        load::into(
            b,
            self,
            cx,
            |s| &mut s.friends,
            move |b, show| async move {
                if first && let Some(f) = b.saved_view::<Friends>("Social", "friends").await {
                    show((f, None));
                }
                if up {
                    let f = b.social.friends().await?;
                    if let Some(who) = who {
                        b.keep_view("Social", "friends", who, f.clone()).await;
                    }
                    show((f, Some(now)));
                }
                Ok(())
            },
        );
    }

    /// A request to the Riot Client, then the list again.
    fn send(&mut self, job: tokio::task::JoinHandle<Result<(), String>>, done: &'static str, cx: &mut Context<Self>) {
        self.asking = true;
        let b = self.model.read(cx).backend.clone();
        cx.spawn(async move |this, cx| {
            let r = job.await.unwrap_or(Err("Something went wrong. Try again.".into()));
            _ = this.update(cx, |s, cx| {
                s.asking = false;
                match r {
                    Ok(()) => b.toast(Level::Ok, done),
                    Err(e) => b.toast(Level::Error, e),
                }
                s.friends.busy = false;
                s.read_friends(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn send_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let who = self.ask.read(cx).value().trim().to_owned();
        if !who.contains('#') || self.asking {
            return;
        }
        self.ask.update(cx, |i, cx| i.set_value("", window, cx));
        let b = self.model.read(cx).backend.clone();
        let job = b.rt.spawn({
            let b = b.clone();
            async move { b.social.send_request(&who).await }
        });
        self.send(job, "Friend request sent", cx);
    }

    fn cancel_request(&mut self, who: String, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let job = b.rt.spawn({
            let b = b.clone();
            async move { b.social.cancel_request(&who).await }
        });
        self.send(job, "Friend request taken back", cx);
    }

    fn watch(&mut self, who: &str, cx: &mut Context<Self>) {
        let b = &self.model.read(cx).backend;
        match b.social.set_watched(who, !self.watched.contains(who)) {
            Ok(w) => self.watched = w,
            Err(e) => b.toast(Level::Error, e),
        }
        cx.notify();
    }

    fn acts(&self, cx: &App) -> Vec<(String, String, i64)> {
        self.browse.as_ref().map(|b| SocialService::acts(b, self.model.read(cx).backend.time.wall_ms())).unwrap_or_default()
    }

    fn read_board(&mut self, cx: &mut Context<Self>) {
        let Some(act) = self.act.clone().or_else(|| self.acts(cx).first().map(|a| a.0.clone())) else { return };
        let (start, find) = (self.start, self.finding.clone());
        let b = self.model.read(cx).backend.clone();
        load::into(
            b,
            self,
            cx,
            |s| &mut s.board,
            move |b, show| async move {
                show(b.social.leaderboard(&act, start, &find).await?);
                Ok(())
            },
        );
    }

    fn look_for(&mut self, cx: &mut Context<Self>) {
        self.finding = self.find.read(cx).value().trim().to_owned();
        self.start = 0;
        self.read_board(cx);
    }

    #[cfg(feature = "shots")]
    pub fn try_out(&mut self, what: &str, cx: &mut Context<Self>) -> String {
        let (verb, arg) = what.split_once(' ').unwrap_or((what, ""));
        match verb {
            "tab" => self.pick(arg.parse().unwrap_or(0), cx),
            "watch" => {
                if let Some(p) = self.friends.v.as_ref().and_then(|f| f.0.friends.first()).map(|f| f.puuid.clone()) {
                    self.watch(&p, cx);
                }
            }
            _ => {}
        }
        format!(
            "{:?} friends, {:?} requests, {:?}, board {:?} {:?}, watched {}",
            self.friends.v.as_ref().map(|f| f.0.friends.len()),
            self.friends.v.as_ref().map(|f| f.0.requests.len()),
            self.friends.err,
            self.board.v.as_ref().map(|b| (b.players.len(), b.total)),
            self.board.err,
            self.watched.len()
        )
    }

    fn open_player(&self, who: String) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let shell = self.shell.clone();
        move |_, _, cx| _ = shell.update(cx, |s, cx| s.open_player(who.clone(), cx))
    }

    fn friend(&self, f: &Friend, now: i64, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let glyph = GROUPS.iter().find(|g| g.0 == f.platform).map_or("desktop", |g| g.3);
        let id = |s: &'static str| ElementId::Name(format!("{s}-{}", f.puuid).into());
        let color = match f.platform {
            Platform::Offline => FAINT,
            Platform::Mobile => rgb(0x5ab0ff),
            _ if f.away => WARN,
            Platform::Valorant => WIN,
            Platform::Client => white(0.6),
        };
        let line = match (&f.status, f.last_online) {
            (Some(s), _) if f.online => format!("{s}{}", f.party_size.filter(|n| *n > 1).map_or(String::new(), |n| format!(" · party of {n}"))),
            (_, Some(t)) => format!("Last online {}", ago(t, now)),
            _ => "Offline".into(),
        };
        let content = self.model.read(cx).backend.players.content();
        let rank = f.tier.and_then(|t| content.rank(t)).filter(|r| r.tier > 2).map(|r| rank_icon(r.icon.as_ref(), 24.0, window, cx));
        let (watched, who) = (self.watched.contains(&f.puuid), f.puuid.clone());
        div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .border_t_1()
            .border_color(white(0.06))
            .px(px(20.0))
            .py(px(10.0))
            .when(!f.online, |d| d.opacity(0.55))
            .child(
                div()
                    .relative()
                    .flex()
                    .size(px(32.0))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(white(0.06))
                    .child(icon(icon_name(glyph, f.platform == Platform::Valorant), 16.0, MUTED))
                    .child(dot(12.0, SURFACE).absolute().right(px(-3.0)).bottom(px(-3.0)).p(px(2.0)).child(dot(8.0, color))),
            )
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
                            .child(riot_id(ElementId::Name(format!("friend-{}", f.puuid).into()), &f.name, &f.tag, &self.model))
                            .children(f.note.as_ref().map(|n| div().t_xs().text_color(FAINT).child(format!("“{n}”")))),
                    )
                    .child(div().truncate().t_xs().tabular().text_color(MUTED).child(line)),
            )
            .children(rank)
            .children(f.level.map(|l| div().w(px(52.0)).text_right().t_xs().tabular().text_color(MUTED).child(format!("Lv {l}"))))
            .child(
                div()
                    .id(id("watch"))
                    .rounded_full()
                    .p(px(6.0))
                    .hover(|s| s.bg(white(0.08)))
                    .child(icon(if watched { "star-fill" } else { "star-regular" }, 14.0, if watched { WARN } else { FAINT }))
                    .tooltip(tooltip(if watched { "Watching: you get a notification when they come online or finish a match" } else { "Watch: tell me when they come online or finish a match" }))
                    .press(cx.listener(move |s, _, _, cx| s.watch(&who, cx))),
            )
            .child(
                div()
                    .id(id("open"))
                    .rounded_full()
                    .p(px(6.0))
                    .hover(|s| s.bg(white(0.08)))
                    .tooltip(tooltip("Open profile"))
                    .child(icon("arrow-right-bold", 14.0, FAINT))
                    .press(self.open_player(f.puuid.clone())),
            )
    }

    fn friends_tab(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let up = self.client_up(cx);
        let now = self.model.read(cx).backend.time.wall_ms();
        let Some((f, at)) = &self.friends.v else {
            return match (&self.friends.err, up) {
                (Some(e), _) => error_note(e.clone()),
                (None, false) => note("", "Friends and presence come from the Riot Client’s local chat API. Start the Riot Client to see them (a web sign-in can’t reach chat)."),
                _ => div().h(px(160.0)).child(skeleton("friends", 20.0)),
            };
        };
        let q = self.search.read(cx).value().trim().to_lowercase();
        let matches = |f: &&Friend| q.is_empty() || format!("{}#{} {}", f.name, f.tag, f.note.as_deref().unwrap_or_default()).to_lowercase().contains(&q);
        // Who is online is only true for a moment: once the Riot Client stops answering, that goes.
        let live = up && at.is_some_and(|t| now - t < 60_000);
        if !live {
            let rows: Vec<_> = f
                .friends
                .iter()
                .filter(matches)
                .map(|f| {
                    div()
                        .id(ElementId::Name(format!("saved-{}", f.puuid).into()))
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .border_t_1()
                        .border_color(white(0.06))
                        .px(px(20.0))
                        .py(px(12.0))
                        .t_sm()
                        .hover(|s| s.bg(white(0.04)))
                        .child(riot_id(ElementId::Name(format!("kept-{}", f.puuid).into()), &f.name, &f.tag, &self.model))
                        .press(self.open_player(f.puuid.clone()))
                })
                .collect();
            return panel()
                .child(
                    div()
                        .px(px(20.0))
                        .py(px(14.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().t_xs().text_color(MUTED).child(format!("Saved {}. Who’s online and requests need the Riot Client running.", at.map_or("earlier".into(), |t| ago(t, now)))))
                        .child(field(&self.search, 200.0)),
                )
                .children(rows);
        }
        let mut groups = Vec::new();
        for (platform, name, hint, _) in GROUPS {
            let mut l: Vec<&Friend> = f.friends.iter().filter(|f| f.platform == platform).filter(matches).collect();
            if l.is_empty() {
                continue;
            }
            // The ones you watch first.
            l.sort_by_key(|f| !self.watched.contains(&f.puuid));
            let rows: Vec<_> = l.iter().map(|f| self.friend(f, now, window, cx)).collect();
            groups.push(
                panel()
                    .child(div().flex().items_center().gap(px(8.0)).px(px(20.0)).py(px(12.0)).child(label(format!("{name} · {}", l.len()))).child(div().t_2xs().text_color(FAINT).child(hint)))
                    .children(rows),
            );
        }
        let chips = GROUPS[..3].iter().map(|g| {
            let n = f.friends.iter().filter(|f| f.platform == g.0).count();
            div()
                .id(g.1)
                .flex()
                .items_center()
                .gap(px(6.0))
                .rounded_full()
                .bg(white(0.06))
                .px(px(10.0))
                .py(px(4.0))
                .t_xs()
                .text_color(MUTED)
                .child(icon(icon_name(g.3, false), 12.0, MUTED))
                .child(g.1)
                .child(div().tabular().text_color(INK).child(n.to_string()))
                .tooltip(tooltip(g.2))
        });
        let requests: Vec<_> = f
            .requests
            .iter()
            .map(|r| {
                let who = r.puuid.clone();
                let d = div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .border_t_1()
                    .border_color(white(0.06))
                    .px(px(20.0))
                    .py(px(10.0))
                    .t_sm()
                    .child(div().t_2xs().semibold().text_color(if r.incoming { WIN } else { MUTED }).child(if r.incoming { "In" } else { "Out" }))
                    .child(div().flex_1().min_w_0().child(riot_id(ElementId::Name(format!("ask-{}", r.puuid).into()), &r.name, &r.tag, &self.model)));
                if r.incoming {
                    d.child(div().t_2xs().text_color(FAINT).child("accept in client"))
                } else {
                    let me = cx.entity();
                    d.child(
                        btn(ElementId::Name(format!("cancel-{who}").into()), "Cancel")
                            .tone(Tone::Danger)
                            .disabled(self.asking)
                            .on_click(move |_, cx| me.update(cx, |s, cx| s.cancel_request(who.clone(), cx))),
                    )
                }
            })
            .collect();
        let (none, empty) = (requests.is_empty(), f.friends.is_empty());
        let (side, gap) = side_column(window);
        let me = cx.entity();
        div()
            .flex()
            .items_start()
            .gap(px(gap))
            .child(
                div()
                    .w(px(width - side - gap))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(field(&self.search, 192.0))
                            .child(div().t_xs().tabular().text_color(INK).child(format!("{} online", f.friends.iter().filter(|f| f.online).count())))
                            .children(chips),
                    )
                    .children(self.friends.err.as_ref().map(|e| error_note(e.clone())))
                    .children(groups)
                    .when(empty, |d| d.child(note("", "No friends yet."))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(side))
                    .flex_none()
                    .gap(px(20.0))
                    .child(
                        panel().p(px(20.0)).child(label("Send friend request")).child(
                            div()
                                .mt(px(8.0))
                                .flex()
                                .gap(px(8.0))
                                .child(field(&self.ask, 200.0))
                                .child(btn("ask", "Send").disabled(self.asking || !self.ask.read(cx).value().contains('#')).on_click(move |w, cx| me.update(cx, |s, cx| s.send_request(w, cx)))),
                        ),
                    )
                    .child(
                        panel()
                            .child(div().px(px(20.0)).py(px(12.0)).child(label(format!("Requests · {}", requests.len()))))
                            .children(requests)
                            .when(none, |d| d.child(div().border_t_1().border_color(white(0.06)).px(px(20.0)).py(px(12.0)).t_sm().text_color(MUTED).child("None."))),
                    )
                    .child(note("", "Removing friends and accepting incoming requests have no documented local endpoint, so they’re left to the Riot Client.")),
            )
    }

    fn board_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let (connected, catalog, content) = (m.is_connected(), m.catalog.clone(), m.backend.players.content());
        let v = self.board.v.clone();
        if !connected && v.is_none() {
            return note("Sign in to see the leaderboard. ", "Start the Riot Client, or sign in from Settings.");
        }
        let acts = self.acts(cx);
        let now = self.act.clone().or_else(|| acts.first().map(|a| a.0.clone())).unwrap_or_default();
        let name = acts.iter().find(|a| a.0 == now).map_or("Act".into(), |a| a.1.clone());
        let me = cx.entity();
        let options = acts
            .iter()
            .map(|(id, name, _)| {
                let (me, id2) = (me.clone(), id.clone());
                (
                    name.clone().into(),
                    None,
                    *id == now,
                    click(move |_, cx| {
                        me.update(cx, |s, cx| {
                            (s.act, s.start, s.acts_open) = (Some(id2.clone()), 0, None);
                            s.read_board(cx);
                        })
                    }),
                )
            })
            .collect();
        let (open, shut, go, clear, back, next) = (me.clone(), me.clone(), me.clone(), me.clone(), me.clone(), me);
        let picker = Select { id: "board-act", label: name.into(), width: 240.0, open: self.acts_open, options }.show(
            move |_, cx| {
                open.update(cx, |s, cx| {
                    s.acts_open = if s.acts_open.is_some() { None } else { Some(Instant::now()) };
                    cx.notify();
                })
            },
            move |_, cx| {
                shut.update(cx, |s, cx| {
                    s.acts_open = None;
                    cx.notify();
                })
            },
        );
        let turn = |by: i64| {
            move |s: &mut Self, cx: &mut Context<Self>| {
                s.start = (s.start as i64 + by).max(0) as usize;
                s.read_board(cx);
            }
        };
        let (prev, more) = (turn(-50), turn(50));
        let total = v.as_ref().and_then(|v| v.total).map_or(String::new(), |t| format!(" · {} ranked players", fmt_num(t)));
        let last = v.as_ref().is_some_and(|v| v.players.len() < 50);
        let mut rows = Vec::new();
        for p in v.iter().flat_map(|v| &v.players) {
            let card = catalog.cards.iter().find(|c| c.id == p.card).and_then(|c| c.icon.clone());
            let picture = face(card.as_ref(), 32.0, 8.0, window, cx);
            let rank = rank_badge(content.rank(p.tier).as_ref(), window, cx);
            let who = format!("{}#{}", p.name, p.tag);
            rows.push(
                div()
                    .id(("place", p.rank as usize))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .border_b_1()
                    .border_color(white(0.06))
                    .px(px(20.0))
                    .py(px(8.0))
                    .t_sm()
                    .child(div().w(px(56.0)).t_num(15.0).text_color(MUTED).child(format!("#{}", p.rank)))
                    .child(picture)
                    .child(div().flex_1().min_w_0().child(if p.anonymized {
                        div().text_color(FAINT).child(p.name.clone())
                    } else {
                        riot_id(("place-name", p.rank as usize), &p.name, &p.tag, &self.model)
                    }))
                    .child(div().w(px(130.0)).child(rank))
                    .child(div().w(px(80.0)).text_right().tabular().text_color(INK).child(format!("{} RR", p.rr)))
                    .child(div().w(px(64.0)).text_right().tabular().text_color(MUTED).child(format!("{} W", p.wins)))
                    .when(!p.anonymized && !p.tag.is_empty(), |d| d.hover(|s| s.bg(white(0.03))).press(self.open_player(who))),
            );
        }
        let empty = rows.is_empty() && v.is_some() && !self.board.busy;
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(picker)
                    .child(div().t_sm().text_color(MUTED).child(format!("Region {}{total}", v.as_ref().map_or("–".into(), |v| v.region.to_uppercase()))))
                    .child(div().flex_1())
                    .child(field(&self.find, 176.0))
                    .child(btn("find", "Search").on_click(move |_, cx| go.update(cx, |s, cx| s.look_for(cx))))
                    .when(!self.finding.is_empty(), |d| {
                        d.child(btn("clear-find", "Clear").tone(Tone::Ghost).on_click(move |w, cx| {
                            clear.update(cx, |s, cx| {
                                s.find.update(cx, |i, cx| i.set_value("", w, cx));
                                s.finding.clear();
                                s.read_board(cx);
                            })
                        }))
                    })
                    .child(btn("prev", "Prev").disabled(self.start == 0 || self.board.busy).on_click(move |_, cx| back.update(cx, |s, cx| prev(s, cx))))
                    .child(btn("next", "Next").disabled(self.board.busy || last || !self.finding.is_empty()).on_click(move |_, cx| next.update(cx, |s, cx| more(s, cx)))),
            )
            .children(self.board.err.as_ref().map(|e| error_note(e.clone())))
            .when(v.is_none() && self.board.err.is_none(), |d| d.child(div().h(px(300.0)).child(skeleton("board", 20.0))))
            .when(empty, |d| d.child(note("", "Nobody found.")))
            .when(!rows.is_empty(), |d| d.child(panel().overflow_hidden().when(self.board.busy, |d| d.opacity(0.6)).children(rows)))
    }

    fn lists_tab(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let kind = self.tab - 2;
        let Some(b) = self.browse.clone() else { return div().h(px(256.0)).child(skeleton("lists", 20.0)) };
        let mut l: Vec<&Value> = b[["agents", "maps", "weapons"][kind]].as_array().into_iter().flatten().collect();
        let name = |v: &Value| v["name"].as_str().unwrap_or_default().to_owned();
        l.sort_by(|a, b| locale_compare(&name(a), &name(b)));
        let Some(item) = l.iter().find(|x| x["id"].as_str() == self.picked[kind].as_deref()).or(l.first()).copied() else { return note("", "This list isn’t loaded yet (valorant-api.com).") };
        let side = (width * 0.22).clamp(200.0, 260.0);
        let mut rows = Vec::new();
        for (i, x) in l.iter().enumerate() {
            let on = x["id"] == item["id"];
            let id = x["id"].as_str().unwrap_or_default().to_owned();
            let (w, h) = if kind == 2 { (48.0, 20.0) } else { (28.0, 28.0) };
            let picture = x["icon"].as_str().and_then(|u| art(&[u.to_owned()], w, h, Look::Contain, 0.0, 1.0, 0.0, window, cx));
            rows.push(
                div()
                    .id(("item", i))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(16.0))
                    .py(px(8.0))
                    .t_sm()
                    .text_color(if on { INK } else { MUTED })
                    .when(on, |d| d.bg(white(0.05)))
                    .hover(|s| s.text_color(INK))
                    .child(div().relative().w(px(w)).h(px(h)).flex_none().children(picture))
                    .child(div().flex_1().min_w_0().truncate().child(name(x)))
                    .children(x["role"].as_str().map(|r| div().t_2xs().text_color(FAINT).child(r.to_owned())))
                    .press(cx.listener(move |s, _, _, cx| {
                        s.picked[kind] = Some(id.clone());
                        cx.notify();
                    })),
            );
        }
        let wheel = cx.listener(|s: &mut Self, e: &ScrollEvent, _, cx| {
            if s.list.wheel(e) {
                cx.stop_propagation();
                cx.notify();
            }
        });
        let height = (f32::from(window.viewport_size().height) - 220.0).max(300.0);
        let list = panel()
            .w(px(side))
            .h(px(height))
            .flex_none()
            .overflow_hidden()
            .child(
                div().id("lists").size_full().overflow_y_scroll().track_scroll(&self.list.handle).child(
                    div()
                        .on_key_up(cx.listener(|s, e, _, cx| {
                            if s.list.reveal(e) {
                                cx.notify()
                            }
                        }))
                        .on_scroll(wheel)
                        .py(px(4.0))
                        .children(rows),
                ),
            )
            .relative()
            .children(self.list.bar());
        let w = width - side - 20.0;
        let word = |k: &str| item[k].as_str().unwrap_or_default().to_owned();
        let title = |over: String| div().child(label(over)).child(div().mt(px(2.0)).t_title(24.0).text_color(INK).child(name(item)));
        let body = match kind {
            0 => {
                let portrait = item["portrait"].as_str().and_then(|u| art(&[u.to_owned()], 420.0, 420.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
                let mut abilities = Vec::new();
                for a in item["abilities"].as_array().into_iter().flatten().filter(|a| a["name"].as_str().is_some_and(|n| !n.is_empty())) {
                    let picture = a["icon"].as_str().and_then(|u| art(&[u.to_owned()], 36.0, 36.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
                    let key = match a["slot"].as_str().unwrap_or_default() {
                        "Ability1" => "Q",
                        "Ability2" => "E",
                        "Grenade" => "C",
                        "Ultimate" => "X",
                        s => s,
                    }
                    .to_owned();
                    abilities.push(
                        div().flex().gap(px(12.0)).child(div().relative().size(px(36.0)).flex_none().children(picture)).child(
                            div()
                                .min_w_0()
                                .child(div().flex().items_center().gap(px(6.0)).t_sm().medium().text_color(INK).child(name(a)).child(div().t_2xs().text_color(FAINT).child(key)))
                                .child(div().t_xs().text_color(MUTED).child(plain_text(a["description"].as_str().unwrap_or_default()))),
                        ),
                    );
                }
                div().relative().p(px(24.0)).child(div().absolute().right(px(-60.0)).top_0().size(px(420.0)).opacity(0.25).children(portrait)).child(
                    div()
                        .relative()
                        .max_w(px(520.0))
                        .child(title(word("role")))
                        .child(div().mt(px(8.0)).t_sm().text_color(MUTED).child(plain_text(&word("description"))))
                        .child(div().mt(px(20.0)).flex().flex_col().gap(px(12.0)).children(abilities)),
                )
            }
            1 => {
                let splash = item["splash"].as_str().and_then(|u| art(&[u.to_owned()], w - 2.0, 320.0, Look::Cover, 0.0, 1.0, 0.0, window, cx));
                let small = item["icon"].as_str().and_then(|u| art(&[u.to_owned()], 256.0, 256.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
                let sites = [word("sites"), word("coordinates")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                div().child(div().relative().w_full().h(px(320.0)).bg(white(0.03)).children(splash)).child(
                    div()
                        .p(px(24.0))
                        .child(div().t_title(24.0).text_color(INK).child(name(item)))
                        .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(sites))
                        .child(div().mt(px(16.0)).relative().size(px(256.0)).children(small)),
                )
            }
            _ => {
                let picture = item["icon"].as_str().and_then(|u| art(&[u.to_owned()], 320.0, 96.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
                let d = div().p(px(24.0)).child(title(word("category"))).child(div().my(px(16.0)).relative().w(px(320.0)).h(px(96.0)).children(picture));
                let s = &item["stats"];
                let n = |v: &Value| v.as_f64().map(|n| ((n * 100.0).round() / 100.0).to_string()).unwrap_or("–".into());
                if s.is_null() {
                    d.child(div().t_sm().text_color(MUTED).child("No stats (melee)."))
                } else {
                    let boxes = [
                        ("Cost", item["cost"].as_f64().map(|_| n(&item["cost"]))),
                        ("Fire rate", Some(n(&s["fireRate"]))),
                        ("Magazine", Some(n(&s["magazine"]))),
                        ("Reload", Some(format!("{}s", n(&s["reload"])))),
                    ];
                    let cell = |t: String| div().flex_1().child(t);
                    let whole = |v: &Value| v.as_f64().map_or("–".into(), |n| n.round().to_string());
                    d.child(div().flex().gap(px(12.0)).children(boxes.into_iter().filter_map(|(k, v)| {
                        Some(div().flex_1().rounded(px(16.0)).bg(white(0.04)).px(px(14.0)).py(px(10.0)).child(label(k)).child(div().mt(px(4.0)).t_num(15.0).text_color(INK).child(v?)))
                    })))
                    .child(div().mt(px(20.0)).flex().t_xs().medium().text_color(MUTED).pb(px(8.0)).children(["Range", "Head", "Body", "Leg"].map(|h| cell(h.into()))))
                    .children(s["damage"].as_array().into_iter().flatten().map(|r| {
                        div()
                            .flex()
                            .border_t_1()
                            .border_color(white(0.06))
                            .py(px(8.0))
                            .t_sm()
                            .tabular()
                            .text_color(INK)
                            .child(cell(r["range"].as_str().unwrap_or_default().into()))
                            .child(cell(whole(&r["head"])))
                            .child(cell(whole(&r["body"])))
                            .child(cell(whole(&r["leg"])))
                    }))
                }
            }
        };
        div().flex().items_start().gap(px(20.0)).child(list).child(panel().flex_1().min_w_0().overflow_hidden().child(body))
    }
}

fn icon_name(glyph: &str, fill: bool) -> &'static str {
    match (glyph, fill) {
        ("game-controller", true) => "game-controller-fill",
        ("game-controller", _) => "game-controller-regular",
        ("device-mobile", _) => "device-mobile-regular",
        _ => "desktop-regular",
    }
}

crate::shell::page!(Hub, |s| s.tab);

impl Render for Hub {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        self.list.follow(window, cx);
        let (width, _) = page_width(&self.scroll, 1180.0, window);
        let me = cx.entity();
        let tab = match self.tab {
            0 => self.friends_tab(width, window, cx),
            1 => self.board_tab(window, cx),
            _ => self.lists_tab(width, window, cx),
        };
        let body = div().child(page_head("Hub", window)).child(div().mb(px(20.0)).flex().child(segmented("hub-tabs", TABS, self.tab, move |i, _, cx| me.update(cx, |s, cx| s.pick(i, cx))))).child(tab);
        page("hub", &self.scroll, |s: &mut Self| &mut s.scroll, 1180.0, body, window, cx)
    }
}
