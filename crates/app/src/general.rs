//! The rest of Settings › General (`Settings.tsx`): starting with Windows, notifications, how often the game is looked
//! at, the icon, and what is known about the connection.

use crate::settings::{Settings, split, words};
use crate::theme::white;
use crate::theme::*;
use crate::tray::Look;
use crate::ui::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::time::Instant;
use sv_shared::connection::TokenSource;
use sv_shared::health::Events;

/// The setting's value, the icon's name, its square and its mark.
pub const ICONS: [(&str, &str, u32, u32); 4] =
    [("mono", "White", 0xf5f5f7, 0x000000), ("red", "Ember", 0xff453a, 0xffffff), ("teal", "Mint", 0x5ad8c6, 0x000000), ("gold", "Amber", 0xffd60a, 0x000000)];

const PHASES: [(&str, &str); 7] = [("auto", "auto"), ("offline", "Client closed"), ("noval", "Valorant closed"), ("idle", "idle"), ("queue", "queue"), ("pregame", "pregame"), ("ingame", "ingame")];

const QUEUES: [(&str, &str); 6] = [("competitive", "Competitive"), ("all", "All queues"), ("unrated", "Unrated"), ("swiftplay", "Swiftplay"), ("deathmatch", "Deathmatch"), ("premier", "Premier")];

fn instant(state: Events) -> &'static str {
    match state {
        Events::Connected => "Connected",
        Events::Connecting => "Connecting…",
        Events::Off => "Off (polling)",
    }
}

fn fact(k: &'static str, v: Option<String>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.0))
        .py(px(12.0))
        .t_sm()
        .child(div().text_color(MUTED).child(k))
        .child(div().min_w_0().truncate().tabular().text_color(INK).child(v.unwrap_or("–".into())))
        .into_any_element()
}

/// Where new versions are put, for a copy that doesn't update itself.
const RELEASES: &str = "https://github.com/yoshik08/awesome-valorant/releases";

impl Settings {
    pub(crate) fn set(&mut self, key: &str, v: Value, cx: &mut Context<Self>) {
        self.menu = None;
        self.model.read(cx).backend.settings.set(key, v);
        if key.starts_with("overlay") {
            self.overlay_changed(cx);
        }
        cx.notify();
    }

    fn switch(&self, key: &'static str, on: bool, label: &'static str, hint: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity();
        toggle(key, on, label, hint, window, cx, move |v, _, cx| me.update(cx, |s, cx| s.set(key, json!(v), cx)))
    }

    /// One of a few values, from a list under its button.
    pub(crate) fn choice(&self, key: &'static str, now: &Value, all: Vec<(Value, String)>, cx: &mut Context<Self>) -> Div {
        let label = all.iter().find(|a| a.0 == *now).map_or_else(|| now.to_string(), |a| a.1.clone());
        let options = all
            .into_iter()
            .map(|(v, name)| {
                let (me, on) = (cx.entity(), v == *now);
                (name.into(), None, on, click(move |_, cx| me.update(cx, |s, cx| s.set(key, v.clone(), cx))))
            })
            .collect();
        let open = self.menu.filter(|m| m.0 == key).map(|m| m.1);
        let (toggle, close) = (cx.entity(), cx.entity());
        Select { id: key, label: label.into(), width: 210.0, open, options }.show(
            move |_, cx| {
                toggle.update(cx, |s, cx| {
                    s.menu = if s.menu.is_some_and(|m| m.0 == key) { None } else { Some((key, Instant::now())) };
                    cx.notify();
                })
            },
            move |_, cx| {
                close.update(cx, |s, cx| {
                    s.menu = None;
                    cx.notify();
                })
            },
        )
    }

    pub(crate) fn app_group(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let s = self.model.read(cx).backend.settings.clone();
        let startup = if sv_core::pc::REAL {
            self.switch("launchAtStartup", s.bool("launchAtStartup", true), "Launch at startup", "Starts in the tray when you sign in to Windows.", window, cx)
        } else {
            split(words("Launch at startup", "Comes later: this trial version isn’t registered with Windows."), div().t_sm().text_color(FAINT).child("Not yet")).into_any_element()
        };
        let tray = self.switch("closeToTray", s.bool("closeToTray", true), "Close to tray", "Closing the window keeps Awesome Valorant running in the tray.", window, cx);
        let tell = self.switch(
            "notifications",
            s.bool("notifications", true),
            "Windows notifications",
            if crate::tray::is_hushed() {
                "Windows has notifications switched off for every app, so they only show in here. Its own settings, under System › Notifications, bring them back."
            } else {
                "A skin on your watchlist is in your store, a new bundle is out, a friend you watch comes online, or an update is ready."
            },
            window,
            cx,
        );
        div().child(heading("App")).child(rows([startup, tray, tell]))
    }

    /// The version, and how a new one gets here.
    pub(crate) fn updates_group(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use sv_core::update::State;
        let b = self.model.read(cx).backend.clone();
        let mine = crate::news::VERSION;
        if !b.updater.is_on() {
            let page = btn("open-releases", "New version on GitHub").small().tone(Tone::Ghost).on_click(|_, cx| crate::out::web(RELEASES, cx));
            return div()
                .child(heading("Updates"))
                .child(rows([split(words("Portable build", "This build can’t update itself."), page).into_any_element(), split(words("Version", mine), div()).into_any_element()]));
        }
        let auto = self.switch(
            "autoUpdate",
            b.settings.bool("autoUpdate", true),
            "Install updates automatically",
            "Downloads in the background and installs itself the next time you’re away, with no prompts.",
            window,
            cx,
        );
        let s = b.updater.status();
        let new = s.new.unwrap_or_default();
        let state = match &s.state {
            State::Idle => "Not checked yet".into(),
            State::Checking => "Checking…".into(),
            State::UpToDate => "You’re on the latest version".into(),
            State::Downloading(n) => format!("Downloading {new}… ({n}%)"),
            State::Ready => format!("{new} is ready and installs at the next quiet moment"),
            State::Failed(e) => format!("Update check failed: {e}"),
        };
        let when = s.checked_at.map(|t| format!(" · checked {}", ago(t, b.time.wall_ms()))).unwrap_or_default();
        let busy = matches!(s.state, State::Checking | State::Downloading(_));
        let look = b.clone();
        let buttons = div()
            .flex()
            .gap(px(8.0))
            .children((s.state == State::Ready).then(|| btn("update-now", "Update now").small().tone(Tone::Primary).on_click(|_, cx| cx.defer(crate::updates::install))))
            .child(btn("update-check", "Check now").small().tone(Tone::Ghost).disabled(busy).on_click(move |_, _| crate::updates::check(&look)));
        div().child(heading("Updates")).child(rows([auto, split(words("Version", format!("{mine} · {state}{when}")), buttons).into_any_element()]))
    }

    pub(crate) fn live_group(&self, cx: &mut Context<Self>) -> Div {
        let s = self.model.read(cx).backend.settings.clone();
        let every = json!(s.number("pollMs").map_or(5000, |n| (n as i64).clamp(2000, 30_000)));
        let mut each = vec![3000, 5000, 8000, 12_000];
        // One typed into the file by hand stays selectable.
        each.extend(every.as_i64().filter(|v| !each.contains(v)));
        each.sort_unstable();
        let poll = self.choice("pollMs", &every, each.into_iter().map(|v| (json!(v), format!("Every {} seconds", v as f64 / 1000.0))).collect(), cx);
        let queue = json!(s.text("historyQueue").filter(|q| !q.is_empty()).unwrap_or("competitive".into()));
        let queue = self.choice("historyQueue", &queue, QUEUES.map(|(v, n)| (json!(v), n.to_owned())).into(), cx);
        let platform = json!(s.text("platformType").unwrap_or("PC".into()));
        let platforms = [("PC", "PC"), ("xbox", "Xbox (untested)"), ("playstation", "PlayStation (untested)")].map(|(v, n)| (json!(v), n.to_owned()));
        let platform = self.choice("platformType", &platform, platforms.into(), cx);
        div().child(heading("Live and history")).child(rows([
            split(words("Live poll rate", "How often the menus and running matches are checked. Queue and agent select are checked every second."), poll).into_any_element(),
            split(words("History queue", "What Career and other players’ match history open on."), queue).into_any_element(),
            split(words("Platform", "Only changes a request header. PC is the verified value."), platform).into_any_element(),
        ]))
    }

    pub(crate) fn look_group(&self, cx: &mut Context<Self>) -> Div {
        let now = self.model.read(cx).backend.settings.text("appIcon");
        let on = ICONS.iter().position(|i| Some(i.0) == now.as_deref()).unwrap_or(0);
        let icons = ICONS.iter().enumerate().map(|(i, (id, name, tile, mark))| {
            let me = cx.entity();
            let glyph = svg().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 18 12 6l7 12M8.6 14h6.8"/></svg>"##).size(px(22.0)).text_color(rgb(*mark));
            div()
                .id(*id)
                .p(px(2.0))
                .rounded(px(16.0))
                .border_2()
                .border_color(if i == on { WHITE } else { CLEAR })
                .child(div().flex().size(px(38.0)).items_center().justify_center().rounded(px(12.0)).bg(rgb(*tile)).child(glyph))
                .tooltip(tooltip(*name))
                .on_click(move |_, _, cx| {
                    me.update(cx, |s, cx| s.set("appIcon", json!(ICONS[i].0), cx));
                    crate::tray::refresh(cx);
                })
        });
        div().child(heading("Appearance")).child(rows([split(words("App icon", "Shown in the taskbar and tray."), div().flex().gap(px(6.0)).children(icons)).into_any_element()]))
    }

    pub(crate) fn connection_group(&self, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let s = m.session.clone().unwrap_or_else(|| m.backend.session.snapshot());
        let source = match s.source {
            TokenSource::RiotClient => "Riot Client".into(),
            TokenSource::SignIn => format!("Signed in ({})", m.account_name().unwrap_or("?".into())),
            TokenSource::None => "None".into(),
        };
        let yes = |on: bool, a: &str, b: &str| Some(if on { a } else { b }.to_owned());
        div().child(heading("Riot connection")).child(rows([
            fact("Riot Client", yes(s.riot_client_up, "Running", "Not running")),
            fact("Valorant", yes(s.valorant_running, "Running", "Closed")),
            fact("Instant updates", Some(instant(m.backend.riot_events.state()).into())),
            fact("Token source", Some(source)),
            fact("Region", s.region.zip(s.shard).map(|(r, s)| format!("{r} / {s}"))),
            fact("Game version", s.version),
            fact("Account ID", s.puuid.map(|p| format!("{}…", p.chars().take(8).collect::<String>()))),
        ]))
    }

    /// Only on mock runs: drives the made-up Riot server.
    pub(crate) fn mock_group(&self, cx: &mut Context<Self>) -> Option<Div> {
        let base = self.model.read(cx).backend.config.mock.clone()?;
        let phases = PHASES.map(|(id, name)| {
            let (model, url) = (self.model.clone(), format!("{base}/__mock/phase?set={id}"));
            btn(id, name).small().on_click(move |_, cx| {
                let b = model.read(cx).backend.clone();
                b.ask(url.clone());
                b.check_now();
            })
        });
        Some(
            div()
                .child(heading("Mock mode"))
                .child(rows([div().flex().flex_wrap().gap(px(8.0)).py(px(16.0)).children(phases).into_any_element()]))
                .child(div().mt(px(10.0)).px(px(4.0)).t_xs().text_color(FAINT).child("You are running against a made-up Riot server on this PC. Pick a scenario to drive it.")),
        )
    }

    pub(crate) fn small_print() -> Div {
        div().mt(px(32.0)).max_w(px(768.0)).px(px(4.0)).t_xs().text_color(white(0.45)).child(
            "Personal, unofficial tool. Not affiliated with Riot Games. The only things over the game are the optional panels with the map, your side and ranks: plain windows on top. No agent locking, no gameplay automation: party, queue and loadout changes only happen when you press a button. Riot tokens stay in memory.",
        )
    }

    pub(crate) fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let job = self.model.read(cx).backend.refresh_all();
        self.refreshing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = job.await.unwrap_or_else(|_| Err("Could not refresh. Check your connection.".into()));
            _ = this.update(cx, |s, cx| {
                s.refreshing = false;
                s.read_cache(None, cx);
                s.cache_message = Some(match r {
                    Ok(5) => ("Everything is up to date.".into(), WIN),
                    Ok(n) => (format!("Refreshed {n} of 5 sources. The rest keep their saved copy; try again in a minute."), WARN),
                    Err(e) => (e, WARN),
                });
                cx.notify();
            });
        })
        .detach();
    }
}

/// What the icon and its tip show now.
pub fn look(m: &crate::backend::Model) -> Look {
    let s = &m.backend.settings;
    let icon = ICONS.iter().find(|i| Some(i.0) == s.text("appIcon").as_deref()).unwrap_or(&ICONS[0]);
    let tip = if m.is_connected() { format!("Awesome Valorant · {}", m.live.phase().label()) } else { "Awesome Valorant".into() };
    Look { tile: icon.2, mark: icon.3, overlay: s.bool("overlayEnabled", true), tip }
}
