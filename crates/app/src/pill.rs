//! What stands at the foot of the sidebar: who is connected, and the two boxes it opens, connection health
//! (`components/HealthPanel.tsx`) and the account switcher (`components/AccountSwitcher.tsx`).

use crate::backend::{Backend, Level, Model};
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::{motion, settings};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_shared::connection::TokenSource;
use sv_shared::health::{Action, Conn, Input, Proxy, Report, State, StoreInput, StoreState, compute};
use sv_shared::net_route::NetMode;
use sv_shared::types::{AccountStatus, ShopStatus};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Open {
    Health,
    Accounts,
}

pub struct Pill {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    pub open: Option<(Open, Instant)>,
    /// Which row is being switched to, or "recheck".
    busy: Option<String>,
    _subs: [Subscription; 1],
}

fn color(s: State) -> Rgba {
    match s {
        State::Healthy => WIN,
        State::Connecting => FAINT,
        State::Degraded | State::Offline => WARN,
        State::AuthRequired | State::Error => LOSS,
    }
}

pub fn pinned(b: &Backend) -> bool {
    b.settings.text("accountMode").as_deref() == Some("pinned")
}

/// The line under the name that says something is wrong. The sidebar makes room for it.
pub fn warns(m: &Model, r: &Report) -> bool {
    m.is_connected() && r.overall != State::Healthy
}

pub fn health(m: &Model) -> Report {
    let s = m.session.as_ref();
    let shop = &m.shop;
    let route = m.backend.route.status();
    let mode = NetMode::read(m.backend.settings.text("netMode").as_deref());
    let proxy = (mode != NetMode::Direct && m.backend.settings.text("proxyUrl").is_some_and(|u| !u.trim().is_empty())).then(|| Proxy {
        fallback: mode == NetMode::Fallback,
        worked: route.proxy_works,
        error: route.proxy_error.clone(),
    });
    let vault = m.backend.vault.quick();
    let vault = sv_shared::health::Vault { last: vault.0, error: vault.1 };
    let conn = match (s, &m.trouble) {
        _ if m.is_connected() => Conn::Connected,
        (None, _) => Conn::Connecting,
        _ => Conn::Waiting,
    };
    compute(&Input {
        now: m.backend.time.wall_ms(),
        client_up: s.is_some_and(|s| s.riot_client_up),
        lockfile: m.backend.session.client_file().exists(),
        source: s.map(|s| s.source),
        conn,
        message: m.trouble.as_ref().map(ToString::to_string),
        events: Some(m.backend.riot_events.state()),
        accounts: m.accounts.iter().map(|a| (format!("{}#{}", a.name.as_deref().unwrap_or("?"), a.tag.as_deref().unwrap_or("?")), a.status)).collect(),
        accounts_read_only: m.backend.accounts.storage_read_only(),
        pinned: pinned(&m.backend) && m.source() == TokenSource::SignIn,
        vault: Some(vault),
        store: StoreInput {
            state: match shop.status {
                ShopStatus::Idle => StoreState::Idle,
                ShopStatus::Loading => StoreState::Loading,
                ShopStatus::Done => StoreState::Done,
                ShopStatus::Error => StoreState::Error,
            },
            cached: shop.cached == Some(true),
            fetched_at: shop.fetched_at,
            error: shop.error.clone(),
            blocked: route.blocked,
        },
        proxy,
    })
}

impl Pill {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        let subs = [cx.observe(&model, |_, _, cx| cx.notify())];
        Self { model, shell, open: None, busy: None, _subs: subs }
    }

    #[cfg(feature = "shots")]
    pub fn first_account(&self, cx: &App) -> Option<String> {
        self.model.read(cx).accounts.first().map(|a| a.id.clone())
    }

    pub fn toggle(&mut self, what: Open, cx: &mut Context<Self>) {
        self.open = if self.open.is_some_and(|o| o.0 == what) { None } else { Some((what, Instant::now())) };
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.open.take().is_some()
    }

    fn settings(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.open = None;
        _ = self.shell.update(cx, |s, cx| s.show_settings(tab, cx));
        cx.notify();
    }

    /// Waits until the connection has been looked at again, then says how it went.
    fn after_check(&mut self, id: String, cx: &mut Context<Self>, said: impl FnOnce(&Arc<Backend>, Option<String>, Option<String>) + 'static) {
        let b = self.model.read(cx).backend.clone();
        let before = b.session.snapshot().puuid;
        self.busy = Some(id);
        cx.notify();
        let job = b.rt.spawn({
            let b = b.clone();
            async move { _ = b.session.recheck().await }
        });
        cx.spawn(async move |this, cx| {
            _ = job.await;
            b.check_now();
            said(&b, before, b.session.snapshot().puuid);
            _ = this.update(cx, |s, cx| {
                s.busy = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the Riot Client who is signed in now, and loads the store and collection again.
    pub fn recheck(&mut self, cx: &mut Context<Self>) {
        self.after_check("recheck".into(), cx, |b, before, after| {
            if after.is_none() {
                b.toast(Level::Warn, "No Riot account found. Start the Riot Client or add an account.");
            } else if before != after {
                b.toast(Level::Info, "Account changed: reloading your store, collection and profile");
            } else {
                b.refresh_shop();
                b.refresh_owned();
                b.toast(Level::Ok, "Same account. Store and collection reloaded.");
            }
        });
    }

    /// `None` follows the Riot Client; a saved account is pinned.
    pub fn switch(&mut self, id: Option<String>, label: String, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        if let Some(id) = &id {
            b.accounts.switch_to(id);
        }
        b.settings.set("accountMode", json!(if id.is_some() { "pinned" } else { "follow" }));
        self.after_check(id.unwrap_or("client".into()), cx, move |b, _, after| match after {
            Some(_) => b.toast(Level::Ok, format!("Showing {label}")),
            None => b.toast(Level::Warn, format!("{label} isn’t available right now")),
        });
    }

    fn reconnect(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        b.toast(Level::Info, "Reconnecting…");
        for a in b.accounts.list().into_iter().filter(|a| matches!(a.status, AccountStatus::Offline | AccountStatus::Error)) {
            let accounts = b.accounts.clone();
            b.rt.spawn(async move { accounts.retry(&a.id).await });
        }
        self.after_check("reconnect".into(), cx, |b, _, _| b.refresh_shop());
    }

    fn health_box(&self, r: &Report, cx: &mut Context<Self>) -> Div {
        let one = |i: &sv_shared::health::Item| {
            div().flex().items_start().gap(px(10.0)).px(px(12.0)).py(px(8.0)).child(div().mt(px(6.0)).child(dot(8.0, color(i.state)))).child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(div().flex().justify_between().gap(px(8.0)).t_sm().text_color(INK).child(i.label).child(div().t_2xs().text_color(FAINT).child(i.state.word())))
                    .child(div().t_xs().text_color(MUTED).child(i.detail.clone())),
            )
        };
        let has = |l: &[Action]| r.items.iter().any(|i| i.action.is_some_and(|a| l.contains(&a)));
        let me = cx.entity();
        let go = |id: &'static str, label: &'static str, tab: usize| {
            let me = me.clone();
            btn(id, label).small().tone(Tone::Ghost).on_click(move |_, cx| me.update(cx, |p, cx| p.settings(tab, cx)))
        };
        let again = me.clone();
        div()
            .child(div().px(px(12.0)).pt(px(6.0)).pb(px(8.0)).child(div().t_sm().semibold().text_color(INK).child("Connection health")).child(div().t_xs().text_color(MUTED).child(r.summary.clone())))
            .children(r.items.iter().map(one))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .pt(px(8.0))
                    .pb(px(4.0))
                    .child(btn("reconnect", "Reconnect").small().disabled(self.busy.is_some()).on_click(move |_, cx| again.update(cx, |p, cx| p.reconnect(cx))))
                    .children(has(&[Action::OpenVault]).then(|| go("to-vault", "Data vault…", settings::DATA)))
                    .children(has(&[Action::SignIn, Action::RetryAccounts]).then(|| go("to-accounts", "Accounts…", settings::ACCOUNTS)))
                    .children(has(&[Action::OpenNetwork]).then(|| go("to-network", "Network…", settings::NETWORK))),
            )
    }

    fn accounts_box(&self, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let m = self.model.read(cx);
        let b = m.backend.clone();
        let pinned = pinned(&b);
        let busy = self.busy.clone();
        let client = m.session.as_ref().and_then(|s| s.client.clone());
        let client_name = client.as_ref().map(|p| b.players.name(p).map_or("Riot Client account".to_owned(), |(n, t)| format!("{n}#{t}")));
        let option = |id: String, selected: bool, title: String, detail: String, dot_color: Rgba, on: Click| {
            let working = busy.as_deref() == Some(id.as_str());
            let free = busy.is_none();
            div()
                .id(SharedString::from(format!("account-{id}")))
                .flex()
                .w_full()
                .items_center()
                .gap(px(10.0))
                .rounded(px(20.0))
                .px(px(12.0))
                .py(px(8.0))
                .when(selected, |d| d.bg(white(0.06)))
                .hover(|s| s.bg(white(0.07)))
                .child(dot(8.0, dot_color))
                .child(div().min_w_0().flex_1().child(div().truncate().t_sm().text_color(INK).child(title)).child(div().truncate().t_xs().text_color(MUTED).child(if working {
                    "Switching…".into()
                } else {
                    detail
                })))
                .when(selected, |d| d.child(icon("check-bold", 16.0, INK)))
                .when(free, |d| d.on_click(move |_, w, cx| on(w, cx)))
        };
        let first = {
            let (me, label) = (me.clone(), client_name.clone().unwrap_or("the Riot Client account".into()));
            let on = click(move |_, cx| {
                if pinned {
                    me.update(cx, |p, cx| p.switch(None, label.clone(), cx));
                }
            });
            let detail = if client.is_some() { "Follows whoever is signed in to the Riot Client" } else { "Riot Client closed or signed out" };
            option("client".into(), !pinned, client_name.clone().unwrap_or("Riot Client".into()), detail.into(), if client.is_some() { WIN } else { FAINT }, on)
        };
        let saved: Vec<_> = m
            .accounts
            .iter()
            .map(|a| {
                let label = a.name.as_ref().map_or("Saved account".to_owned(), |n| a.tag.as_ref().map_or(n.clone(), |t| format!("{n}#{t}")));
                let selected = pinned && a.active;
                let expired = a.status == AccountStatus::Expired;
                let same = a.puuid.is_some() && a.puuid == client;
                let detail = if expired {
                    "Needs a new login · click to sign in".into()
                } else {
                    format!("Saved sign-in{}{}", a.region.as_ref().map_or(String::new(), |r| format!(" · {}", r.to_uppercase())), if same { " · same as Riot Client" } else { "" })
                };
                let color = match a.status {
                    AccountStatus::Ok => WIN,
                    AccountStatus::Expired => LOSS,
                    AccountStatus::Offline | AccountStatus::Error => WARN,
                    _ => FAINT,
                };
                let (me, shell, id, name) = (me.clone(), self.shell.clone(), a.id.clone(), label.clone());
                let on = click(move |_, cx| {
                    if expired {
                        let id = id.clone();
                        _ = shell.update(cx, |s, cx| s.settings.clone().update(cx, |s, cx| s.sign_in(Some(id), true, cx)));
                    } else if !selected {
                        me.update(cx, |p, cx| p.switch(Some(id.clone()), name.clone(), cx));
                    }
                });
                option(a.id.clone(), selected, label, detail, color, on)
            })
            .collect();
        let checking = busy.as_deref() == Some("recheck");
        let (check, add, manage) = (me.clone(), self.shell.clone(), me.clone());
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .pt(px(6.0))
                    .pb(px(8.0))
                    .child(div().min_w_0().flex_1().child(div().t_sm().semibold().text_color(INK).child("Riot accounts")).child(div().t_xs().text_color(MUTED).child("Which account is shown")))
                    .child(
                        btn("account-recheck", if checking { "Checking…" } else { "Check now" })
                            .small()
                            .icon("arrows-clockwise-bold", 14.0)
                            .disabled(busy.is_some())
                            .on_click(move |_, cx| check.update(cx, |p, cx| p.recheck(cx))),
                    ),
            )
            .child(first)
            .children(saved)
            .child(
                div()
                    .mt(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .border_t_1()
                    .border_color(white(0.06))
                    .px(px(4.0))
                    .pt(px(8.0))
                    .child(
                        btn("account-add", "Add a Riot account")
                            .small()
                            .tone(Tone::Ghost)
                            .icon("user-plus-regular", 16.0)
                            .on_click(move |_, cx| _ = add.update(cx, |s, cx| s.settings.clone().update(cx, |s, cx| s.sign_in(None, true, cx)))),
                    )
                    .child(btn("account-manage", "Manage…").small().tone(Tone::Ghost).on_click(move |_, cx| manage.update(cx, |p, cx| p.settings(settings::ACCOUNTS, cx)))),
            )
    }
}

impl Render for Pill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let mock = m.backend.config.mock.is_some();
        let report = health(m);
        let running = m.session.as_ref().is_some_and(|s| s.valorant_running);
        let (tone, head, sub) = if m.is_connected() {
            let source = if mock {
                "Mock"
            } else if m.source() == TokenSource::SignIn {
                "Saved sign-in"
            } else {
                "Riot Client"
            };
            let sub = if running {
                format!("{} · {}", if mock { "Mock" } else { "Valorant" }, m.live.phase().label())
            } else if mock || m.source() == TokenSource::SignIn {
                format!("{source} · Valorant closed")
            } else {
                "Valorant closed".into()
            };
            (WIN, m.account_name().unwrap_or("Connected".into()), sub)
        } else if let Some(t) = &m.trouble {
            (WARN, "Waiting for Riot".into(), t.to_string())
        } else {
            (FAINT, "Connecting".into(), "Start the Riot Client".into())
        };
        let warn = warns(m, &report).then(|| report.summary.clone());
        let me = cx.entity();
        let open = self.open;
        let panel = open.map(|(what, since)| {
            let t = motion::entered(since, 180, motion::ease_out, window, cx);
            let body = match what {
                Open::Health => self.health_box(&report, cx),
                Open::Accounts => self.accounts_box(cx),
            };
            let me = me.clone();
            // Above the pill, over the screen next to the sidebar.
            deferred(
                div().absolute().left_0().bottom(relative(1.0)).pb(px(8.0 - 4.0 * (1.0 - t))).opacity(t.max(0.01)).child(
                    div()
                        .id("pill-box")
                        .occlude()
                        .w(px(340.0))
                        .rounded(px(26.0))
                        .bg(MENU)
                        .border_1()
                        .border_color(white(0.1))
                        .p(px(8.0))
                        .on_mouse_down_out(move |_, _, cx| {
                            // The pill's own buttons decide for themselves, a moment later.
                            let me = me.clone();
                            let was = since;
                            cx.spawn(async move |cx| {
                                cx.background_executor().timer(Duration::from_millis(180)).await;
                                me.update(cx, |p, cx| {
                                    if p.open.is_some_and(|o| o.1 == was) {
                                        p.close(cx);
                                    }
                                });
                            })
                            .detach();
                        })
                        .child(body),
                ),
            )
            .with_priority(2)
        });
        let (h, a) = (me.clone(), me);
        let accounts_open = open.is_some_and(|o| o.0 == Open::Accounts);
        div()
            .relative()
            .w_full()
            .child(
                div()
                    .flex()
                    .rounded(px(26.0))
                    .bg(white(0.05))
                    .child(
                        div()
                            .id("health-pill")
                            .min_w_0()
                            .flex_1()
                            .rounded(px(26.0))
                            .px(px(14.0))
                            .py(px(12.0))
                            .hover(|s| s.bg(white(0.08)))
                            .child(div().flex().items_center().gap(px(8.0)).t_sm().medium().text_color(INK).child(dot(8.0, tone)).child(div().min_w_0().truncate().child(head)))
                            .child(div().mt(px(2.0)).pl(px(16.0)).truncate().t_xs().text_color(MUTED).child(sub))
                            .children(warn.map(|w| div().mt(px(4.0)).pl(px(16.0)).truncate().t_2xs().text_color(WARN).child(w)))
                            .on_click(move |_, _, cx| h.update(cx, |p, cx| p.toggle(Open::Health, cx))),
                    )
                    .child(
                        div()
                            .id("account-pill")
                            .my(px(6.0))
                            .mr(px(6.0))
                            .flex()
                            .flex_none()
                            .w(px(32.0))
                            .items_center()
                            .justify_center()
                            .rounded(px(18.0))
                            .when(accounts_open, |d| d.bg(white(0.1)))
                            .hover(|s| s.bg(white(0.1)))
                            .tooltip(tooltip("Switch Riot account or check for an account change"))
                            .child(icon("users-three-regular", 18.0, if accounts_open { INK } else { MUTED }))
                            .on_click(move |_, _, cx| a.update(cx, |p, cx| p.toggle(Open::Accounts, cx))),
                    ),
            )
            .children(panel)
    }
}
