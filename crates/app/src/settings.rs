//! Settings: the tabs, Accounts, the offline cache, Overlays and the web store part of Network (`Settings.tsx`,
//! `PhoenixSettings.tsx`). The rest of General is in `general.rs`; the other tabs have files of their own.

use crate::backend::{Level, Model};
use crate::motion::Scroller;
use crate::sign_in;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::time::{Duration, Instant};
use sv_core::accounts::CompleteError;
use sv_core::disk_cache::CacheStats;
use sv_core::val_web_sync::{ServerRefresh, ValDevice, ValError, ValWebStatus};
use sv_overlay::{Overlay, Panel, Side};
use sv_shared::cache::CACHE_LIMITS;
use sv_shared::connection::TokenSource;
use sv_shared::format::fmt_bytes;
use sv_shared::types::{AccountInfo, AccountStatus};

const TABS: [&str; 10] = ["General", "Overlays", "Clips", "Accounts", "Data & Recovery", "Network", "Performance", "Stretch", "Boost", "Diagnostics"];
pub const GENERAL: usize = 0;
pub const OVERLAYS: usize = 1;
pub const CLIPS: usize = 2;
pub const ACCOUNTS: usize = 3;
pub const DATA: usize = 4;
pub const NETWORK: usize = 5;
pub const PERFORMANCE: usize = 6;
pub const STRETCH: usize = 7;
pub const BOOST: usize = 8;
pub const DIAGNOSTICS: usize = 9;

const CONSENT: [&str; 5] = [
    "Awesome Valorant sends your Riot sign-in cookies (the ones that keep you signed in, never your password) to a server I run on Cloudflare.",
    "The server keeps them encrypted and uses them only to fetch your own store at the daily reset, on days this app is closed.",
    "Your store (skins, prices, wallet) is kept for up to 48 hours so the page can show it. Nothing about other players, no matches, no purchases.",
    "It keeps working while you open Awesome Valorant about once a month. Turning this off deletes the cookies and your store from the server right away.",
    "It uses Riot’s unofficial game-client store endpoint, not an official Riot API.",
];

/// A question that has to be answered before something is deleted.
#[derive(Clone, PartialEq)]
enum Ask {
    Remove {
        id: String,
        name: String,
    },
    TurnOff,
    SignOutPhones,
    /// A cache category, or "all".
    Clear(&'static str),
}

pub struct Settings {
    pub(crate) model: Entity<Model>,
    pub tab: usize,
    scroll: Scroller,
    busy: bool,
    signing_in: bool,
    consenting: bool,
    agree: bool,
    adding: bool,
    pin: String,
    pin_focus: FocusHandle,
    ask: Option<Ask>,
    cache: Option<CacheStats>,
    cache_busy: bool,
    pub(crate) cache_message: Option<(String, Rgba)>,
    pub(crate) refreshing: bool,
    /// The list of choices that is open, and since when.
    pub(crate) menu: Option<(&'static str, Instant)>,
    diagnostics: Entity<crate::diagnostics::Diagnostics>,
    pub(crate) clips: crate::clips_settings::Found,
    limits: Option<Instant>,
    pub recovery: Entity<crate::recovery::Recovery>,
    pub pc: Entity<crate::pc_settings::PcSettings>,
    pub net: Entity<crate::network::Network>,
    pub prices: Entity<crate::price_source::PriceSource>,
    perf: Entity<crate::performance::Performance>,
    /// Only there while a sample is on screen.
    overlay: Option<(Overlay, Task<()>)>,
    _subs: [Subscription; 1],
    _tick: Option<Task<()>>,
}

fn ago(ms: i64, now: i64) -> String {
    match (now - ms).max(0) / 1000 {
        s @ 0..60 => format!("{s}s ago"),
        s @ 60..3600 => format!("{}m ago", s / 60),
        s @ 3600..86_400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}

/// The server's own daily refresh, in words: is the web store updating while this PC is off?
fn server_line(r: &ServerRefresh, now: i64) -> String {
    let when = ago(r.at, now);
    match r.outcome.as_str() {
        "ok" | "not-rotated" => format!("Server refresh worked {when}"),
        "session" => format!("Server refresh {when}: Riot didn’t take its copy of the sign-in. Opening Awesome Valorant sends a fresh one."),
        _ => format!("Server refresh {when} couldn’t reach Riot’s store; it tries again at the next reset."),
    }
}

pub(crate) fn split(left: impl IntoElement, right: impl IntoElement) -> Div {
    div().flex().items_center().justify_between().gap(px(24.0)).py(px(14.0)).child(div().min_w_0().flex_1().child(left)).child(div().flex().flex_none().gap(px(8.0)).child(right))
}

pub(crate) fn words(title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Div {
    let hint: SharedString = hint.into();
    div().child(div().t_base().text_color(INK).child(title.into())).when(!hint.is_empty(), |d| d.child(div().mt(px(2.0)).t_sm().text_color(MUTED).child(hint)))
}

impl Settings {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = [cx.observe(&model, |_, _, cx| cx.notify())];
        let recovery = cx.new(|_| crate::recovery::Recovery::new(model.clone()));
        let pc = cx.new(|cx| crate::pc_settings::PcSettings::new(model.clone(), window, cx));
        let net = cx.new(|cx| crate::network::Network::new(model.clone(), window, cx));
        let prices = cx.new(|cx| crate::price_source::PriceSource::new(model.clone(), window, cx));
        let diagnostics = cx.new(|_| crate::diagnostics::Diagnostics::new(model.clone()));
        let perf = cx.new(|cx| crate::performance::Performance::new(model.clone(), cx));
        Self {
            model,
            recovery,
            pc,
            net,
            prices,
            perf,
            tab: GENERAL,
            scroll: Scroller::default(),
            busy: false,
            signing_in: false,
            consenting: false,
            agree: false,
            adding: false,
            pin: String::new(),
            pin_focus: cx.focus_handle(),
            ask: None,
            cache: None,
            cache_busy: false,
            cache_message: None,
            refreshing: false,
            menu: None,
            diagnostics,
            clips: Default::default(),
            limits: None,
            overlay: None,
            _subs: subs,
            _tick: None,
        }
    }

    pub fn show(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.tab = tab;
        self.ask = None;
        self.scroll.jump(0.0);
        self.limits = None;
        if tab == GENERAL {
            self.read_cache(None, cx);
        }
        if tab == DATA {
            self.recovery.update(cx, |r, cx| r.read(cx));
        }
        self.menu = None;
        self.perf.update(cx, |p, cx| if tab == PERFORMANCE { p.show(cx) } else { p.hide() });
        self.diagnostics.update(cx, |p, cx| if tab == DIAGNOSTICS { p.show(cx) } else { p.hide() });
        if tab == CLIPS {
            self.show_clips(cx);
        } else {
            self.hide_clips();
        }
        if tab == NETWORK {
            self.net.update(cx, |n, cx| n.show(cx));
        }
        if matches!(tab, STRETCH | BOOST) {
            self.pc.update(cx, |p, cx| p.show(tab == BOOST, cx));
        }
        if tab == OVERLAYS {
            cx.global::<crate::overlays::TheOverlays>().0.clone().update(cx, |o, cx| o.check_mode(cx));
        }
        cx.notify();
    }

    /// Another screen came up.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.perf.update(cx, |p, _| p.hide());
        self.diagnostics.update(cx, |p, _| p.hide());
        self.hide_clips();
    }

    /// Escape: whatever is open over the page.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.ask = None;
        self.limits = None;
        self.menu = None;
        self.recovery.update(cx, |r, cx| r.close(cx));
        self.pc.update(cx, |p, cx| p.close(cx));
        cx.notify();
    }

    /// Runs a /val action and shows how it went.
    fn val<F>(&mut self, job: impl FnOnce(std::sync::Arc<sv_core::val_web_sync::ValWebSync>) -> F, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &ValWebStatus, &mut Context<Self>) + 'static)
    where
        F: Future<Output = Result<ValWebStatus, ValError>> + Send + 'static,
    {
        let b = self.model.read(cx).backend.clone();
        let run = b.rt.spawn(job(b.val.clone()));
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = run.await;
            _ = this.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(Ok(st)) => then(s, &st, cx),
                    Ok(Err(e)) => s.model.read(cx).backend.toast(Level::Error, e.0),
                    Err(_) => s.model.read(cx).backend.toast(Level::Error, "Something went wrong. Try again."),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn turn_on(&mut self, cx: &mut Context<Self>) {
        self.val(
            async |v| v.connect(true).await,
            cx,
            |s, _, _| {
                s.consenting = false;
                s.agree = false;
                // Straight to picking the phone's PIN.
                s.adding = true;
            },
        );
    }

    pub fn start_device(&mut self, pin: String, cx: &mut Context<Self>) {
        self.val(async move |v| v.add_device(&pin).await, cx, |s, _, _| s.pin.clear());
    }

    #[cfg(feature = "shots")]
    pub fn agree(&mut self, cx: &mut Context<Self>) {
        self.consenting = true;
        self.agree = true;
        cx.notify();
    }

    /// Opens Riot's page. `again`: an account that is already saved.
    pub fn sign_in(&mut self, again: Option<String>, visible: bool, cx: &mut Context<Self>) {
        if self.signing_in {
            return;
        }
        let b = self.model.read(cx).backend.clone();
        let page = sign_in::open(b.config.auth_urls().authorize, &b.config.data, visible);
        self.signing_in = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let signed = page.await.unwrap_or(Ok(None)).unwrap_or_else(|e| {
                b.toast(Level::Error, e);
                None
            });
            let backend = b.clone();
            let result = match signed {
                None => None,
                Some((redirect, cookies)) => {
                    b.rt.spawn(async move {
                        match again {
                            Some(id) => backend.accounts.sign_in_again(&id, &redirect, &cookies).await,
                            None => backend.accounts.add(&redirect, &cookies).await.map(|_| ()),
                        }
                    })
                    .await
                    .ok()
                }
            };
            _ = this.update(cx, |s, cx| {
                s.signing_in = false;
                match result {
                    Some(Err(e @ (CompleteError::Riot(..) | CompleteError::NoAnswer(_) | CompleteError::Gone))) => b.toast(Level::Error, format!("Sign-in failed: {e}")),
                    Some(Ok(())) => b.check_now(),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn accounts(&self, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let b = m.backend.clone();
        let shown = m.session.as_ref().and_then(|s| s.puuid.clone());
        let (title, hint) = match m.source() {
            TokenSource::RiotClient => ("Riot Client", "Preferred while the Riot Client runs (unless you pin an account below).".to_owned()),
            TokenSource::SignIn => ("Signed-in session", m.account_name().unwrap_or_default()),
            TokenSource::None => ("None", "Start the Riot Client or sign in.".to_owned()),
        };
        let me = cx.entity();
        let add = {
            let me = me.clone();
            btn("add", if self.signing_in { "Waiting for login…" } else { "Add a Riot account" })
                .tone(Tone::Primary)
                .disabled(self.signing_in)
                .on_click(move |_, cx| me.update(cx, |s, cx| s.sign_in(None, true, cx)))
        };
        let check = {
            let b = b.clone();
            btn("check", "Check now").on_click(move |_, _| b.check_now())
        };
        let list = m.accounts.clone();
        let pinned = b.settings.text("accountMode").as_deref() == Some("pinned");
        let saved: Vec<AnyElement> = list.iter().map(|a| self.account(a, shown.as_deref(), cx).into_any_element()).collect();
        let modes = b.clone();
        let mode = segmented("mode", ["Follow client", "Pinned"], usize::from(pinned), move |i, _, cx| {
            modes.settings.set("accountMode", json!(["follow", "pinned"][i]));
            modes.check_now();
            me.update(cx, |_, cx| cx.notify());
        })
        .small();
        div()
            .max_w(px(820.0))
            .flex()
            .flex_col()
            .gap(px(32.0))
            .child(note("This is an unofficial login flow.", " “Sign in with Riot” opens Riot’s own login page and Awesome Valorant never sees your password; it reads the token from the redirect. Riot can change the flow or show captchas at any time. Cookies stay in a file only your Windows user can decrypt, and tokens are kept in memory only."))
            .child(div().child(heading("Token source")).child(rows([
                split(words(title, hint), add).into_any_element(),
                split(words("Check for an account change", "Switched accounts in the Riot Client? This asks the client who is signed in now and reloads your store and collection. Awesome Valorant also checks on its own every few seconds."), check).into_any_element(),
            ])))
            .child(self.prices.clone())
            .child(
                div()
                    .child(heading("Signed-in accounts"))
                    .child(if saved.is_empty() { rows([div().py(px(20.0)).t_sm().text_color(MUTED).child("No signed-in accounts. The Riot Client is used while it is running.").into_any_element()]) } else { rows(saved) })
                    .child(panel().mt(px(16.0)).px(px(24.0)).child(split(
                        div().child(div().t_sm().medium().text_color(INK).child("Which account Awesome Valorant shows")).child(div().t_xs().text_color(MUTED).child(if pinned {
                            "Pinned: the Active saved account above, even while the Riot Client runs another one. Live and friends still follow the Riot Client. “Show this account” pins it."
                        } else {
                            "Follow: whoever is signed in to the Riot Client (switches are picked up within seconds). The Active saved account is used when the client is closed."
                        })),
                        mode,
                    )))
                    .child(div().mt(px(10.0)).px(px(4.0)).t_xs().text_color(FAINT).child("Sessions refresh silently about every 50 minutes. If Riot can’t be reached, errors or shows a check page, the account is kept and retried. Only Riot’s own login page, three times in a row and hours apart, asks you to sign in again, and nothing you saved is lost.")),
            )
    }

    fn account(&self, a: &AccountInfo, shown: Option<&str>, cx: &mut Context<Self>) -> Div {
        let b = self.model.read(cx).backend.clone();
        let color = match a.status {
            AccountStatus::Ok => WIN,
            AccountStatus::Expired => LOSS,
            AccountStatus::Error | AccountStatus::Offline => WARN,
            _ => FAINT,
        };
        let state = match a.status {
            AccountStatus::Ok => "Signed in",
            AccountStatus::Pending => "Ready",
            AccountStatus::Recovering => "Reconnecting…",
            AccountStatus::Offline => "Riot unreachable, kept",
            AccountStatus::Expired => "Needs a new login",
            AccountStatus::Error => "Riot returned an error",
        };
        let is_shown = a.puuid.is_some() && a.puuid.as_deref() == shown;
        let mut line = format!("{} · {state}", a.region.as_ref().map_or("Region not known yet".into(), |r| r.to_uppercase()));
        if let Some(e) = a.error.as_ref().filter(|_| a.status != AccountStatus::Ok) {
            line = format!("{line} · {e}");
        }
        let name = a.name.clone().unwrap_or("Account".into());
        let (id, me) = (a.id.clone(), cx.entity());
        let mut buttons: Vec<AnyElement> = Vec::new();
        if !(a.active && is_shown) && a.status != AccountStatus::Expired {
            let (b, id, me) = (b.clone(), id.clone(), me.clone());
            buttons.push(
                btn("show", "Show this account")
                    .small()
                    .on_click(move |_, cx| {
                        b.accounts.switch_to(&id);
                        b.settings.set("accountMode", json!("pinned"));
                        b.check_now();
                        me.update(cx, |_, cx| cx.notify());
                    })
                    .into_any_element(),
            );
        }
        if matches!(a.status, AccountStatus::Offline | AccountStatus::Error) {
            let (b, id) = (b.clone(), id.clone());
            buttons.push(
                btn("retry", "Retry now")
                    .small()
                    .on_click(move |_, _| {
                        let (accounts, id) = (b.accounts.clone(), id.clone());
                        b.rt.spawn(async move { accounts.retry(&id).await });
                    })
                    .into_any_element(),
            );
        }
        if a.status == AccountStatus::Expired || a.suggest_sign_in {
            let (id, me) = (id.clone(), me.clone());
            buttons.push(
                btn("again", "Sign in again")
                    .small()
                    .tone(if a.status == AccountStatus::Expired { Tone::Primary } else { Tone::Default })
                    .on_click(move |_, cx| me.update(cx, |s, cx| s.sign_in(Some(id.clone()), true, cx)))
                    .into_any_element(),
            );
        }
        let ask = Ask::Remove { id, name: name.clone() };
        buttons.push(btn("remove", "Remove").small().tone(Tone::Danger).on_click(move |_, cx| me.update(cx, |s, cx| s.confirm(ask.clone(), cx))).into_any_element());
        let badge = |t: &'static str, strong: bool| {
            div().rounded_full().bg(white(if strong { 0.12 } else { 0.06 })).px(px(8.0)).py(px(2.0)).t_2xs().semibold().text_color(if strong { INK } else { MUTED }).child(t)
        };
        div()
            .id(SharedString::from(a.id.clone()))
            .flex()
            .items_center()
            .gap(px(16.0))
            .py(px(16.0))
            .child(dot(10.0, color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .t_base()
                            .text_color(INK)
                            .child(crate::career::riot_id(
                                SharedString::from(format!("account-name-{}", a.id)),
                                a.name.clone().map(|n| (n, a.tag.clone().unwrap_or_default())).as_ref(),
                                "Account",
                                &self.model,
                            ))
                            .when(is_shown, |d| d.child(badge("Showing", true)))
                            .when(!is_shown && a.active, |d| d.child(badge("Active", false))),
                    )
                    .child(div().t_sm().text_color(MUTED).child(line)),
            )
            .children(buttons)
            .into_plain()
    }

    #[cfg(feature = "shots")]
    pub fn turn_off(&mut self, cx: &mut Context<Self>) {
        self.confirm(Ask::TurnOff, cx);
    }

    fn confirm(&mut self, ask: Ask, cx: &mut Context<Self>) {
        self.ask = Some(ask);
        cx.notify();
    }

    pub fn confirmed(&mut self, cx: &mut Context<Self>) {
        match self.ask.take() {
            Some(Ask::Remove { id, .. }) => {
                let b = self.model.read(cx).backend.clone();
                let linked = b.accounts.list().into_iter().find(|a| a.id == id).and_then(|a| a.puuid).is_some_and(|p| b.val.status().puuid == Some(p));
                if let Some(p) = b.accounts.list().into_iter().find(|a| a.id == id).and_then(|a| a.puuid) {
                    b.forget(&p);
                }
                b.accounts.remove(&id);
                // The account the web store is linked to takes its key off the server too. If that fails the link stays,
                // with the reason shown, so it can be turned off there.
                if linked {
                    self.val(async |v| v.disconnect().await, cx, |_, _, _| {});
                }
                b.check_now();
            }
            Some(Ask::Clear(what)) => self.read_cache(Some(what), cx),
            Some(Ask::TurnOff) => {
                self.adding = false;
                self.val(async |v| v.disconnect().await, cx, |_, _, _| {});
            }
            Some(Ask::SignOutPhones) => self.val(async |v| v.clear_devices().await, cx, |s, _, cx| s.model.read(cx).backend.toast(Level::Ok, "All phones and widgets are signed out.")),
            None => {}
        }
        cx.notify();
    }

    /// Shows a made-up match for five seconds, so the place and size can be judged without queueing.
    pub fn sample_overlay(&mut self, cx: &mut Context<Self>) {
        let overlay = match Overlay::new() {
            Ok(o) => o,
            Err(e) => return self.model.read(cx).backend.toast(Level::Error, format!("The overlay couldn’t open: {}", e.message())),
        };
        overlay.show(Panel { map: Some("Split".into()), icon: None, side: Some(Side::Attack), found: false }, crate::overlays::place(&self.model.read(cx).backend.settings));
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            _ = this.update(cx, |s, _| s.overlay = None);
        });
        self.overlay = Some((overlay, gone));
    }

    #[cfg(feature = "shots")]
    pub fn overlay_state(&self) -> Option<sv_overlay::State> {
        self.overlay.as_ref().map(|o| o.0.state())
    }

    /// Reads what the cache holds; `clear` first empties a category, or "all".
    pub fn read_cache(&mut self, clear: Option<&'static str>, cx: &mut Context<Self>) {
        let job = self.model.read(cx).backend.cache(clear.map(str::to_owned));
        self.cache_busy = true;
        self.cache_message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = job.await;
            _ = this.update(cx, |s, cx| {
                s.cache_busy = false;
                match r {
                    Ok(stats) => {
                        // A plain look leaves what "Refresh now" just said.
                        if let Some(c) = clear {
                            s.cache_message = Some(match stats.kept {
                                Some((files, bytes)) if bytes > 0 => {
                                    let what = if c == "all" { "Cache" } else { c };
                                    let files = if files == 1 { "1 file is".to_owned() } else { format!("{files} files are") };
                                    (format!("{what} partly cleared. {files} in use ({}). Close the skin or video that’s open and clear again.", fmt_bytes(bytes)), WARN)
                                }
                                _ => ("Cache cleared. Open screens may still show loaded data.".into(), WIN),
                            });
                        }
                        s.cache = Some(stats);
                    }
                    Err(_) => s.cache_message = Some(("Could not read cache storage.".into(), WARN)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_limit(&mut self, mb: u64, cx: &mut Context<Self>) {
        self.limits = None;
        self.model.read(cx).backend.settings.set("cacheLimitMb", json!(mb));
        self.read_cache(None, cx);
    }

    fn general(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let info = self.cache.clone();
        let total: u64 = info.iter().flat_map(|i| i.groups.values()).sum();
        let limit = info.as_ref().map(|i| i.limit_mb);
        let open = self.limits.is_some();
        let pick = limit.map(|now| {
            let toggle = me.clone();
            let button = menu_button("cache-limit", fmt_bytes(now * 1_048_576), open, move |_, cx| {
                toggle.update(cx, |s, cx| {
                    s.limits = if open { None } else { Some(Instant::now()) };
                    cx.notify();
                })
            })
            .when(open, |d| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
            let list = self.limits.map(|at| {
                // A limit from an earlier version stays, and stays selectable.
                let mut sizes = CACHE_LIMITS.to_vec();
                sizes.push(now);
                sizes.sort_unstable();
                sizes.dedup();
                let rows = sizes.into_iter().map(|m| {
                    let me = me.clone();
                    Row { label: fmt_bytes(m * 1_048_576).into(), hint: None, on: m == now, pick: click(move |_, cx| me.update(cx, |s, cx| s.set_limit(m, cx))) }
                });
                let away = me.clone();
                menu_of(
                    130.0,
                    330.0,
                    at,
                    move |_, cx| {
                        away.update(cx, |s, cx| {
                            s.limits = None;
                            cx.notify();
                        })
                    },
                    rows.collect(),
                )
            });
            div().flex().flex_col().flex_none().child(button).children(list)
        });
        let part = limit.map_or(0.0, |l| (total as f64 / (l * 1_048_576) as f64).min(1.0) as f32);
        let [part] = crate::motion::glide("cache-used", [part], 420, window, cx);
        let ask = |c: &'static str| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| me.update(cx, |s, cx| s.confirm(Ask::Clear(c), cx))
        };
        let mut groups: Vec<(&'static str, u64)> = info.iter().flat_map(|i| i.groups.iter().map(|(n, b)| (*n, *b))).collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.1));
        let busy = self.cache_busy;
        let used = div()
            .py(px(16.0))
            .child(
                div()
                    .mb(px(8.0))
                    .flex()
                    .h(px(36.0))
                    .items_center()
                    .justify_between()
                    .t_sm()
                    .text_color(INK)
                    .child(if info.is_some() { format!("{} used", fmt_bytes(total)) } else { "Checking…".into() })
                    .children(pick),
            )
            .child(div().h(px(6.0)).rounded_full().bg(white(0.1)).child(div().h_full().w(relative(part)).rounded_full().bg(WHITE)))
            .child(div().mt(px(8.0)).t_xs().text_color(MUTED).child(match info.as_ref().map(|i| i.synced) {
                None => "Last sync · …".into(),
                Some(0) => "Last sync · No saved reads yet".into(),
                Some(t) => format!("Last sync · {}", ago(t, self.model.read(cx).backend.time.wall_ms())),
            }));
        let list = div().py(px(8.0)).flex().flex_wrap().justify_between().children(groups.into_iter().map(|(g, bytes)| {
            div()
                .w(relative(0.48))
                .flex()
                .h(px(40.0))
                .items_center()
                .gap(px(8.0))
                .t_sm()
                .text_color(INK)
                .child(div().flex_1().child(g))
                .child(div().tabular().text_color(MUTED).child(fmt_bytes(bytes)))
                .child(btn(SharedString::from(format!("clear-{g}")), "Clear").small().tone(Tone::Ghost).disabled(busy || bytes == 0).on_click(ask(g)))
        }));
        let (text, color) = if self.refreshing {
            ("Asking Riot for your profile, missions, loadout, store and collection…".into(), MUTED)
        } else if busy {
            ("Checking…".into(), MUTED)
        } else {
            self.cache_message.clone().unwrap_or(("Refresh your profile, missions, loadout, store and collection.".into(), MUTED))
        };
        let again = me.clone();
        let all = div()
            .py(px(16.0))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        btn("refresh-all", if self.refreshing { "Refreshing…" } else { "Refresh now" })
                            .small()
                            .disabled(busy || self.refreshing)
                            .on_click(move |_, cx| again.update(cx, |s, cx| s.refresh_all(cx))),
                    )
                    .child(btn("clear-all", "Clear all cache").small().tone(Tone::Danger).disabled(busy || self.refreshing || total == 0).on_click(ask("all"))),
            )
            .child(div().mt(px(8.0)).t_xs().text_color(color).child(text));
        let cache = div()
            .child(heading("Offline cache"))
            .child(rows([Some(used), (total > 0).then_some(list), Some(all)].into_iter().flatten().map(IntoElement::into_any_element)))
            .child(foot("All accounts share the limit. Half is reserved for videos, a quarter for images and a quarter for data. Your settings and saved accounts are kept separately."));

        let s = self.model.read(cx).backend.settings.clone();
        let mut switch = |key: &'static str, default: bool, label: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            let (set, me) = (s.clone(), me.clone());
            toggle(key, s.bool(key, default), label, hint, window, cx, move |v, _, cx| {
                set.set(key, json!(v));
                me.update(cx, |_, cx| cx.notify());
            })
            .into_any_element()
        };
        let videos = [
            switch("soundOn", true, "Play with sound", "Skin videos in the detail view start with their weapon audio.", cx),
            switch("hoverPreviews", true, "Hover previews", "Point at a skin to play its highest level, muted. While Valorant runs this works only with Awesome Valorant in front.", cx),
            switch("cacheVideos", false, "Keep watched videos on this PC", "A clip you open, or keep pointing at, is saved in full once and plays without a connection afterwards.", cx),
            switch("dataSaver", false, "Data saver", "No hover previews, videos wait for you to press play, and nothing is saved in the background.", cx),
        ];
        let videos = div()
            .child(heading("Skin videos"))
            .child(rows(videos))
            .child(foot("Videos are 1080p and range from about 3 to 150 MB. They stream while you watch; caching keeps the ones you play so they start instantly next time."));
        let live = self.live_group(cx);
        let (app, updates) = (self.app_group(window, cx), self.updates_group(window, cx));
        let (look, connection, mock) = (self.look_group(cx), self.connection_group(cx), self.mock_group(cx));
        let column = || div().flex_1().min_w_0().flex().flex_col().gap(px(36.0));
        div()
            .child(
                div().flex().items_start().gap(px(32.0)).child(column().child(app).child(updates).child(cache).child(videos)).child(column().child(live).child(look).child(connection).children(mock)),
            )
            .child(Self::small_print())
    }

    /// The panel on screen and the sample follow every change at once.
    pub(crate) fn overlay_changed(&self, cx: &mut Context<Self>) {
        crate::overlays::refresh(cx);
        if let Some((o, _)) = &self.overlay {
            o.show(Panel { map: Some("Split".into()), icon: None, side: Some(Side::Attack), found: false }, crate::overlays::place(&self.model.read(cx).backend.settings));
        }
    }

    fn overlays(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const PLACES: [(&str, &str); 3] = [("top-center", "Top center"), ("top-left", "Top left"), ("top-right", "Top right")];
        const SIZES: [(&str, &str); 2] = [("small", "Small"), ("medium", "Medium")];
        let s = self.model.read(cx).backend.settings.clone();
        let at = |list: &[(&str, &str)], key: &str, default: usize| s.text(key).and_then(|v| list.iter().position(|x| x.0 == v)).unwrap_or(default);
        let me = cx.entity();
        let set = |key: &'static str| {
            let me = me.clone();
            move |v: serde_json::Value, cx: &mut App| me.update(cx, |s, cx| s.set(key, v, cx))
        };
        let menu = |list: &[(&str, &str)]| list.iter().map(|(v, n)| (json!(v), (*n).to_owned())).collect::<Vec<_>>();
        let place = self.choice("overlayPosition", &json!(PLACES[at(&PLACES, "overlayPosition", 0)].0), menu(&PLACES), cx);
        let size = self.choice("overlayScale", &json!(SIZES[at(&SIZES, "overlayScale", 1)].0), menu(&SIZES), cx);
        let mut switch = |key: &'static str, label: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            let set = set(key);
            toggle(key, s.bool(key, true), label, hint, window, cx, move |v, _, cx| set(json!(v), cx))
        };
        let full = cx.global::<crate::overlays::TheOverlays>().0.read(cx).mode == Some(sv_shared::overlay::DisplayMode::Fullscreen);
        let warning = (full && s.bool("overlayEnabled", true)).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .py(px(14.0))
                .t_sm()
                .text_color(INK)
                .child(icon("warning-circle-fill", 18.0, WARN))
                .child("Valorant is in Fullscreen. Switch Display Mode to Windowed Fullscreen to see the overlay.")
                .into_any_element()
        });
        let map = switch("overlayEnabled", "Show map and side over the game", "Works with Valorant in Windowed or Windowed Fullscreen. Windows can’t draw anything over exclusive Fullscreen.", cx);
        let found = switch("overlayMatchFound", "Match found", "Pop up the moment your queue finds a match, before the map is known.", cx);
        let ranks = switch(
            "overlayRanks",
            "Ranks in agent select and on the loading screen",
            "Your team’s ranks next to their cards in agent select, then the enemy team’s ranks and peaks under VS while the match loads.",
            cx,
        );
        let tab = switch(
            "overlayTab",
            "Hold Tab for ranks",
            "While you hold Tab in a match, both teams’ ranks and peaks show next to the scoreboard. Awesome Valorant only checks whether Tab is held while Valorant is in front, and only during a match; the game still gets the key.",
            cx,
        );
        let stopped = cx.global::<crate::overlays::TheOverlays>().0.read(cx).stopped;
        let (model, sampled) = (self.model.clone(), me.clone());
        let end = if stopped {
            let hint = "Closed. Nothing shows over the game and Tab isn’t read, until you start them again or the app starts anew.";
            split(words("Overlays are off", hint), btn("overlays-start", "Start again").tone(Tone::Primary).on_click(|_, cx| crate::overlays::the(cx).update(cx, |o, cx| o.start_again(cx))))
        } else {
            let close = btn("overlays-stop", "Force close").tone(Tone::Danger).on_click(move |_, cx| {
                sampled.update(cx, |s, _| s.overlay = None);
                let ended = crate::overlays::the(cx).update(cx, |o, cx| o.stop(cx));
                if !ended {
                    let words = "The overlays are hidden, but one didn’t answer. Quit the app from its tray icon and start it again.";
                    model.update(cx, |m, cx| m.toast(Level::Warn, words.into(), cx));
                }
            });
            split(words("Close every overlay now", "Stuck, or in the way? Takes all panels off the screen at once and stops reading Tab. Your switches stay as they are."), close)
        };
        let end = end.into_any_element();
        let monitors = sv_overlay::monitors();
        let display = (monitors.len() > 1).then(|| {
            let known = s.text("overlayDisplay").filter(|d| monitors.iter().any(|m| m.device == *d));
            let mut all = vec![(json!(null), "Primary display".to_owned())];
            all.extend(monitors.iter().enumerate().map(|(i, m)| (json!(m.device), format!("Display {} · {}×{}", i + 1, m.bounds.2 - m.bounds.0, m.bounds.3 - m.bounds.1))));
            let pick = self.choice("overlayDisplay", &json!(known), all, cx);
            split(words("Display", ""), pick).into_any_element()
        });
        let sample = me.clone();
        let show_ranks = split(
            words("Sample", "Shows a made-up enemy team for eight seconds, where the loading screen has it."),
            btn("sample-ranks", "Show").disabled(stopped).on_click(|_, cx| crate::overlays::the(cx).update(cx, |o, cx| o.sample(cx))),
        )
        .into_any_element();
        let foot = |t: &'static str| div().mt(px(10.0)).px(px(4.0)).t_xs().text_color(FAINT).child(t);
        let first = [
            warning,
            Some(map),
            Some(found),
            Some(split(words("Position", ""), place).into_any_element()),
            Some(split(words("Size", ""), size).into_any_element()),
            display,
            Some(
                split(
                    words("Sample", "Shows a made-up match for five seconds. Clicks go through it."),
                    btn("sample", "Show").disabled(stopped).on_click(move |_, cx| sample.update(cx, |s, cx| s.sample_overlay(cx))),
                )
                .into_any_element(),
            ),
        ];
        let map = div()
            .child(heading("Agent select overlay"))
            .child(rows(first.into_iter().flatten()))
            .child(foot("A small always-on-top window, nothing more: no injection, no memory reading, no screen capture. It never takes focus and clicks pass through it. It shows only the map and your starting side, only during agent select."));
        let ranks = div()
            .child(heading("Ranks overlay"))
            .child(rows([ranks, tab, show_ranks]))
            .child(foot("Ranks and peaks over the game, in the same kind of window as the map overlay. It uses the ranks already loaded for Live, and shows names because Valorant’s own rows can’t be matched to players."));
        let end = div().child(heading("Force close")).child(rows([end])).child(foot("Also in the menu of the icon beside the clock."));
        div().flex().items_start().gap(px(32.0)).child(div().flex_1().min_w_0().child(map)).child(div().flex().flex_col().gap(px(32.0)).flex_1().min_w_0().child(end).child(ranks))
    }

    fn web_store(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let st = self.model.read(cx).val.clone();
        let now = self.model.read(cx).backend.time.wall_ms();
        let on = st.linked || self.consenting;
        let hint = if !on {
            "Off. Nothing is sent anywhere.".to_owned()
        } else if !st.linked {
            "Read this first, then add your phone.".into()
        } else if st.last_error.is_some() {
            "On, but not updating: see below.".into()
        } else if let Some(t) = st.last_key_at {
            format!("On · updated {}{}", ago(t, now), st.key_valid_until.as_ref().map(|d| format!(" · works until {d}")).unwrap_or_default())
        } else {
            "On · sending your sign-in…".into()
        };
        let me = cx.entity();
        let linked = st.linked;
        let switch = toggle("web-store", on, "Show my store at yoshik.xyz/val", hint, window, cx, {
            let me = me.clone();
            move |v, _, cx| {
                me.update(cx, |s, cx| {
                    s.consenting = v && !linked;
                    s.agree = false;
                    if !v && linked {
                        s.ask = Some(Ask::TurnOff);
                    }
                    cx.notify();
                })
            }
        });
        let mut list = vec![switch.into_any_element()];
        if self.consenting && !linked {
            let agree = self.agree;
            let go = me.clone();
            list.push(
                div()
                    .py(px(20.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .children(CONSENT.map(|l| div().flex().gap(px(12.0)).t_sm().text_color(MUTED).child(dot(4.0, FAINT).mt(px(7.0))).child(div().min_w_0().child(l)))),
                    )
                    .child(
                        div()
                            .id("agree")
                            .mt(px(20.0))
                            .flex()
                            .gap(px(12.0))
                            .t_sm()
                            .text_color(INK)
                            .child(
                                div()
                                    .mt(px(1.0))
                                    .flex()
                                    .flex_none()
                                    .size(px(16.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(if agree { WHITE } else { white(0.4) })
                                    .when(agree, |d| d.bg(WHITE).child(icon("check-bold", 11.0, BLACK))),
                            )
                            .child(div().min_w_0().child("I understand my Riot sign-in cookies are stored on the server, encrypted, for up to about 30 days."))
                            .press(cx.listener(move |s, _, _, cx| {
                                s.agree = !agree;
                                cx.notify();
                            })),
                    )
                    .child(div().mt(px(20.0)).flex().child(
                        btn("turn-on", if self.busy { "Turning on…" } else { "Turn on" }).tone(Tone::Primary).disabled(!agree || self.busy).on_click(move |_, cx| me.update(cx, |s, cx| s.turn_on(cx))),
                    ))
                    .into_any_element(),
            );
            _ = go;
        }
        if linked {
            let me = cx.entity();
            if self.adding || st.device.is_some() {
                list.push(self.add_device(&st, now, cx).into_any_element());
            }
            let adding = self.adding || st.device.is_some();
            let add = {
                let me = me.clone();
                btn("add-device", "Add device").small().tone(Tone::Ghost).disabled(self.busy).on_click(move |w, cx| {
                    me.update(cx, |s, cx| {
                        s.adding = true;
                        s.pin_focus.focus(w, cx);
                        cx.notify();
                    })
                })
            };
            let sync = {
                let me = me.clone();
                btn("sync", "Sync now").small().disabled(self.busy).on_click(move |_, cx| me.update(cx, |s, cx| s.val(async |v| Ok(v.push_now().await), cx, |_, _, _| {})))
            };
            let sent = st.last_snapshot_at.map_or("Store not sent yet".into(), |t| format!("Store sent {}", ago(t, now)));
            list.push(
                split(
                    words(st.label.clone().unwrap_or("Linked account".into()), sent)
                        .children(st.server_refresh.as_ref().map(|r| div().mt(px(2.0)).t_sm().text_color(FAINT).child(server_line(r, now)))),
                    div().flex().gap(px(8.0)).when(!adding, |d| d.child(add)).child(sync),
                )
                .into_any_element(),
            );
            if !adding {
                let text = st.phones_cleared_at.map_or("Lost a phone, or lent one? Sign every phone, Android widget and iPhone widget out at once.".into(), |t| {
                    format!("All signed out {}. Add device signs one in again.", ago(t, now))
                });
                list.push(
                    split(
                        words("Phones and widgets", text),
                        btn("phones", "Sign out all phones").small().tone(Tone::Danger).disabled(self.busy).on_click(move |_, cx| me.update(cx, |s, cx| s.confirm(Ask::SignOutPhones, cx))),
                    )
                    .into_any_element(),
                );
            }
            if let Some(e) = &st.last_error {
                list.push(div().py(px(16.0)).child(error_note(e.clone())).into_any_element());
            }
        }
        div().child(heading("Web store")).child(rows(list))
    }

    /// Pick a PIN here, type it on the phone with the Riot ID. Ten minutes, one phone, five wrong PINs at most.
    fn add_device(&mut self, st: &ValWebStatus, now: i64, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let page = st.url.trim_start_matches("https://").to_owned();
        let close = {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| {
                me.update(cx, |s, cx| {
                    s.adding = false;
                    s.pin.clear();
                    s.val(async |v| Ok(v.cancel_device().await), cx, |_, _, _| {});
                })
            }
        };
        match &st.device {
            Some(ValDevice { claimed_at: Some(_), .. }) => div()
                .flex()
                .items_center()
                .gap(px(16.0))
                .py(px(20.0))
                .child(icon("check-circle-fill", 28.0, WIN))
                .child(div().flex_1().min_w_0().child(words("Phone added", format!("It shows your store at {page} from now on."))))
                .child(btn("done", "Done").small().on_click(close)),
            Some(d @ ValDevice { ended: None, .. }) if d.expires_at > now => {
                let left = ((d.expires_at - now) as f64 / 1000.0).ceil() as i64;
                // The countdown needs a look every second, and only while a window is open.
                self._tick = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    _ = this.update(cx, |_: &mut Self, cx| cx.notify());
                }));
                let pin = d.pin.chars().map(|c| div().t_num(26.0).text_color(INK).child(c.to_string()));
                let line = |k: &'static str, v: AnyElement| div().flex().items_end().child(div().mb(px(2.0)).w(px(72.0)).t_sm().text_color(MUTED).child(k)).child(v);
                div()
                    .flex()
                    .items_start()
                    .gap(px(16.0))
                    .py(px(20.0))
                    .child(icon("device-mobile-regular", 28.0, MUTED))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().t_base().text_color(INK).child(format!("On your phone, open {page} and enter:")))
                            .child(
                                div()
                                    .mt(px(16.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.0))
                                    .child(line("Riot ID", div().body(17.0, 24.0).medium().text_color(INK).child(d.riot_id.clone()).into_any_element()))
                                    .child(line("PIN", div().flex().gap(px(5.0)).children(pin).into_any_element())),
                            )
                            .child(div().mt(px(16.0)).flex().items_center().gap(px(8.0)).t_sm().tabular().text_color(MUTED).child(dot(8.0, white(0.7))).child(format!(
                                "Waiting for your phone · {}:{:02} left",
                                left / 60,
                                left % 60
                            ))),
                    )
                    .child(btn("cancel", "Cancel").small().tone(Tone::Ghost).on_click(close))
            }
            other => {
                let ended = other.as_ref().and_then(|d| d.ended.clone());
                let (clear, me) = (ended.is_some(), me.clone());
                let id = st.label.as_ref().map(|l| format!(" ({l})")).unwrap_or_default();
                let boxes = (0..4).map(|i| {
                    let c = self.pin.chars().nth(i).map(|c| c.to_string()).unwrap_or_default();
                    let next = self.pin.len() == i;
                    div().flex().w(px(48.0)).h(px(56.0)).items_center().justify_center().rounded(px(28.0)).bg(white(if next { 0.12 } else { 0.06 })).t_num(26.0).text_color(INK).child(c)
                });
                let ready = self.pin.len() == 4 && !self.busy;
                let start = {
                    let (me, pin) = (me.clone(), self.pin.clone());
                    btn("start", if self.busy { "Starting…" } else { "Start" }).tone(Tone::Primary).disabled(!ready).on_click(move |_, cx| me.update(cx, |s, cx| s.start_device(pin.clone(), cx)))
                };
                div()
                    .py(px(20.0))
                    .child(div().t_base().text_color(INK).child("Add a device"))
                    .child(
                        div().mt(px(4.0)).t_sm().text_color(MUTED).child(format!("Pick any 4-digit PIN. On your phone, open {page} and type it with your Riot ID{id}. It works for 10 minutes, once.")),
                    )
                    .children(ended.map(|e| div().mt(px(8.0)).t_sm().text_color(WARN).child(format!("{e} Pick a PIN to try again."))))
                    .child(
                        div()
                            .mt(px(16.0))
                            .flex()
                            .items_center()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .id("pin")
                                    .track_focus(&self.pin_focus)
                                    .flex()
                                    .gap(px(8.0))
                                    .p(px(4.0))
                                    .rounded(px(32.0))
                                    .border_2()
                                    .border_color(CLEAR)
                                    .focus(|s| s.border_color(white(0.3)))
                                    .on_click(cx.listener(|s, _, w, cx| s.pin_focus.focus(w, cx)))
                                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                                        match e.keystroke.key.as_str() {
                                            "backspace" => _ = s.pin.pop(),
                                            k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() && s.pin.len() < 4 => {
                                                s.pin.push_str(k);
                                                if s.pin.len() == 4 && !s.busy {
                                                    let pin = s.pin.clone();
                                                    s.start_device(pin, cx);
                                                }
                                            }
                                            _ => return,
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                    }))
                                    .children(boxes),
                            )
                            .child(start)
                            // After an ended try the same button only takes its message away.
                            .child(match clear {
                                true => btn("clear", "Clear").tone(Tone::Ghost).on_click(move |_, cx| me.update(cx, |s, cx| s.val(async |v| Ok(v.cancel_device().await), cx, |_, _, _| {}))),
                                false => btn("cancel", "Cancel").tone(Tone::Ghost).on_click(close),
                            }),
                    )
            }
        }
    }

    fn question(&self, ask: &Ask, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, text, go) = match ask {
            Ask::Remove { name, .. } => (format!("Remove {name}?"), "Its saved login is deleted. You can sign in again later.", "Remove"),
            Ask::TurnOff => ("Turn off the web store?".into(), "Your Riot cookies and saved store are deleted from the server right away.", "Turn off"),
            Ask::SignOutPhones => (
                "Sign out all phones?".into(),
                "Every phone signed in at yoshik.xyz/val, the Android widget and every iPhone widget key stop working right away. This PC stays linked; add phones again with Add device.",
                "Sign out",
            ),
            Ask::Clear(_) => Default::default(),
        };
        let (title, text, go) = match ask {
            Ask::Clear(c) => (
                if *c == "all" { "Clear all cached data?".into() } else { format!("Clear {} cache?", c.to_lowercase()) },
                "This is for all accounts. Saved accounts, settings and personal data stay on this PC.",
                "Clear",
            ),
            _ => (title, text, go),
        };
        let me = cx.entity();
        let no = me.clone();
        deferred(
            // Over the whole window, the sidebar and title bar included.
            anchored().position_mode(AnchoredPositionMode::Window).position(point(px(0.0), px(0.0))).child(
                div().w(window.viewport_size().width).h(window.viewport_size().height).occlude().flex().items_center().justify_center().bg(alpha(BLACK, 0.7)).child(
                    div()
                        .w(px(440.0))
                        .rounded(px(28.0))
                        .bg(rgb(0x101012))
                        .border_1()
                        .border_color(white(0.1))
                        .p(px(28.0))
                        .child(div().t_head(20.0).text_color(INK).child(title))
                        .child(div().mt(px(8.0)).t_sm().text_color(MUTED).child(text))
                        .child(
                            div()
                                .mt(px(24.0))
                                .flex()
                                .justify_end()
                                .gap(px(8.0))
                                .child(btn("no", "Cancel").tone(Tone::Ghost).on_click(move |_, cx| {
                                    no.update(cx, |s, cx| {
                                        s.ask = None;
                                        cx.notify();
                                    })
                                }))
                                .child(btn("yes", go).tone(Tone::Danger).on_click(move |_, cx| me.update(cx, |s, cx| s.confirmed(cx)))),
                        ),
                ),
            ),
        )
        .with_priority(3)
    }
}

/// The small print under a group.
fn foot(text: &'static str) -> Div {
    div().mt(px(10.0)).px(px(4.0)).t_xs().text_color(FAINT).child(text)
}

trait Plain {
    fn into_plain(self) -> Div;
}
impl Plain for Stateful<Div> {
    fn into_plain(self) -> Div {
        div().child(self)
    }
}

crate::shell::page!(Settings, |s| s.tab);

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        let win = window.viewport_size().width;
        let side = if win >= px(1280.0) { 40.0 } else { 24.0 };
        let me = cx.entity();
        let body = match self.tab {
            GENERAL => self.general(window, cx).into_any_element(),
            OVERLAYS => self.overlays(window, cx).into_any_element(),
            CLIPS => self.clips_tab(window, cx).into_any_element(),
            DATA => self.recovery.clone().into_any_element(),
            STRETCH | BOOST => self.pc.clone().into_any_element(),
            ACCOUNTS => self.accounts(cx).into_any_element(),
            NETWORK => div().flex().flex_col().gap(px(24.0)).child(self.net.clone()).child(self.web_store(window, cx)).into_any_element(),
            PERFORMANCE => self.perf.clone().into_any_element(),
            _ => self.diagnostics.clone().into_any_element(),
        };
        let page = div()
            .w_full()
            .max_w(px(1100.0))
            .mx_auto()
            .px(px(side))
            .pt(px(24.0))
            .pb(px(80.0))
            .child(div().mb(px(24.0)).t_page(win).text_color(INK).child("Settings"))
            .child(div().mb(px(32.0)).flex().child(segmented("settings-tabs", TABS, self.tab, move |i, _, cx| me.update(cx, |s, cx| s.show(i, cx))).beta(STRETCH)))
            .child(body);
        let bar = self.scroll.bar();
        let question = self.ask.clone().map(|a| self.question(&a, window, cx).into_any_element());
        div()
            .relative()
            .size_full()
            .child(
                div().id("settings").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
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
                        .child(page),
                ),
            )
            .children(bar)
            .children(question)
    }
}
