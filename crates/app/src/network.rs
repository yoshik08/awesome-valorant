//! Settings › Network, the desktop part (`PhoenixSettings.tsx`): the store's way out, a proxy on this PC, and how every
//! account's store went last.

use crate::backend::{Level, Model};
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use sv_shared::format::cache_label;
use sv_shared::net_route::{NetMode, Route, parse_proxy};
use sv_shared::types::ShopStatus;

pub struct Network {
    model: Entity<Model>,
    proxy: Entity<InputState>,
    busy: bool,
    /// WARP's mode and proxy port; none when it isn't installed.
    warp: Option<(Option<String>, Option<u16>)>,
    window: AnyWindowHandle,
    _subs: [Subscription; 2],
}

fn line(title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Div {
    div().child(div().t_sm().text_color(INK).child(title.into())).child(div().mt(px(2.0)).t_xs().text_color(MUTED).child(hint.into()))
}

impl Network {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let proxy = cx.new(|cx| InputState::new(window, cx).placeholder("socks5://127.0.0.1:40000"));
        fn typed(s: &mut Network, _: Entity<InputState>, e: &InputEvent, cx: &mut Context<Network>) {
            match e {
                InputEvent::Blur | InputEvent::PressEnter { .. } => s.save(cx),
                _ => cx.notify(),
            }
        }
        let _subs = [cx.observe(&model, |_, _, cx| cx.notify()), cx.subscribe(&proxy, typed)];
        Self { model, proxy, busy: false, warp: None, window: window.window_handle(), _subs }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let saved = b.settings.text("proxyUrl").unwrap_or_default();
        let (window, proxy) = (self.window, self.proxy.clone());
        cx.defer(move |cx| _ = window.update(cx, |_, w, cx| proxy.update(cx, |i, cx| i.set_value(saved, w, cx))));
        let warp = b.warp.clone();
        let look = b.rt.spawn_blocking(move || warp.mode());
        cx.spawn(async move |this, cx| {
            let mode = look.await.ok().flatten();
            _ = this.update(cx, |s, cx| {
                s.warp = mode;
                cx.notify();
            });
        })
        .detach();
    }

    fn typed(&self, cx: &App) -> String {
        self.proxy.read(cx).value().trim().to_owned()
    }

    /// Only an address that can work is kept.
    fn save(&mut self, cx: &mut Context<Self>) {
        let (text, b) = (self.typed(cx), self.model.read(cx).backend.clone());
        if b.settings.text("proxyUrl").unwrap_or_default() == text {
            return;
        }
        match parse_proxy(&text) {
            Err(e) if !text.is_empty() => b.toast(Level::Error, e),
            _ => b.settings.set("proxyUrl", json!(text)),
        }
        cx.notify();
    }

    pub fn test(&mut self, cx: &mut Context<Self>) {
        let (text, b) = (self.typed(cx), self.model.read(cx).backend.clone());
        self.busy = true;
        cx.notify();
        let route = b.route.clone();
        let job = b.rt.spawn(async move { route.test(&text).await });
        cx.spawn(async move |this, cx| {
            match job.await {
                Ok(Ok(ms)) => b.toast(Level::Ok, format!("Proxy works ({ms} ms)")),
                Ok(Err(e)) => b.toast(Level::Error, format!("The proxy doesn’t work: {e}")),
                Err(_) => {}
            }
            _ = this.update(cx, |s, cx| {
                s.busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn sync(&mut self, cx: &mut Context<Self>) {
        let job = self.model.read(cx).backend.sync_now();
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            _ = job.await;
            _ = this.update(cx, |s, cx| {
                s.busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn connection(&self, cx: &mut Context<Self>) -> Div {
        let b = self.model.read(cx).backend.clone();
        let mode = NetMode::read(b.settings.text("netMode").as_deref());
        let on = NetMode::ALL.iter().position(|m| m.0 == mode).unwrap_or(0);
        let text = self.typed(cx);
        let read = parse_proxy(&text);
        let me = cx.entity();
        let pick = {
            let (me, b) = (me.clone(), b.clone());
            segmented("net-mode", ["Direct", "Direct, then proxy", "Proxy only"], on, move |i, _, cx| {
                b.settings.set("netMode", json!(NetMode::ALL[i].1));
                me.update(cx, |_, cx| cx.notify());
            })
            .small()
        };
        let hint = if mode != NetMode::Direct && b.settings.text("proxyUrl").unwrap_or_default().is_empty() {
            "No proxy entered below, so store requests go direct."
        } else {
            "Applies to store and wallet requests only. Sign-in and live game data always go direct."
        };
        let way = div().flex().items_center().justify_between().gap(px(24.0)).py(px(16.0)).child(div().min_w_0().flex_1().child(line("Store connection", hint))).child(pick);
        let test = me.clone();
        let use_warp = self.warp.as_ref().map(|w| {
            let (me, address) = (me.clone(), format!("socks5://127.0.0.1:{}", w.1.unwrap_or(40000)));
            btn("use-warp", "Use WARP’s proxy").small().tone(Tone::Ghost).on_click(move |w, cx| {
                me.update(cx, |s, cx| {
                    s.proxy.update(cx, |i, cx| i.set_value(address.clone(), w, cx));
                    s.save(cx);
                })
            })
        });
        let field = div()
            .flex()
            .w(px(320.0))
            .h(px(36.0))
            .items_center()
            .rounded_full()
            .bg(white(0.08))
            .px(px(14.0))
            .font_family(MONO)
            .reached()
            .child(Input::new(&self.proxy).text_size(px(12.0)).px_0().appearance(false));
        let warp = self.warp.as_ref().map(|(mode, _)| {
            let is_proxy = mode.as_deref().is_some_and(|m| m.to_lowercase().contains("proxy"));
            let more = if is_proxy {
                "Its SOCKS5 proxy is available to Awesome Valorant."
            } else {
                "WARP only offers a proxy in proxy mode (run “warp-cli mode proxy” yourself; that replaces the PC-wide tunnel until you switch back with “warp-cli mode warp”). Awesome Valorant never changes WARP’s mode."
            };
            div().mt(px(12.0)).t_xs().text_color(MUTED).child(format!("Cloudflare WARP is in {} mode. {more}", mode.as_deref().unwrap_or("an unknown")))
        });
        let address = div()
            .py(px(16.0))
            .child(line("Proxy on this PC", "socks5:// or http:// on 127.0.0.1 only. A proxy elsewhere would sit between you and Riot, so it is refused."))
            .child(
                div()
                    .mt(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(field)
                    .child(btn("proxy-test", if self.busy { "Testing…" } else { "Test" }).small().disabled(self.busy || read.is_err()).on_click(move |_, cx| test.update(cx, |s, cx| s.test(cx))))
                    .children(use_warp),
            )
            .when_some(read.err().filter(|_| !text.is_empty()), |d, e| d.child(div().mt(px(8.0)).t_xs().text_color(WARN).child(e)))
            .children(warp);
        rows([way.into_any_element(), address.into_any_element()])
    }

    fn sync_status(&self, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let (b, shop) = (m.backend.clone(), &m.shop);
        let now = b.time.wall_ms();
        let one = |color: Rgba, name: Div, said: String| {
            div()
                .flex()
                .items_center()
                .gap(px(16.0))
                .py(px(12.0))
                .child(dot(8.0, color))
                .child(div().flex_1().min_w_0().truncate().t_sm().text_color(INK).child(name))
                .child(div().min_w_0().truncate().t_xs().text_color(MUTED).child(said))
                .into_any_element()
        };
        let mut list: Vec<AnyElement> = Vec::new();
        if m.is_connected() {
            let label = m.account_name().unwrap_or("Active account".into());
            let failed = shop.status == ShopStatus::Error;
            let kept = cache_label(shop.fetched_at, now);
            let said = match (failed, shop.cached == Some(true) && !kept.is_empty()) {
                (true, true) => format!("Failed, showing the store {}", kept.to_lowercase()),
                (true, false) => "Failed".into(),
                _ if shop.status == ShopStatus::Loading => "Asking Riot…".into(),
                _ => kept,
            };
            list.push(one(if failed { WARN } else { WIN }, div().flex().child(label).child(div().text_color(FAINT).child(" · active")), said));
        }
        let mine = m.session.as_ref().and_then(|s| s.puuid.clone());
        for (puuid, s) in b.syncs.lock().unwrap().iter().filter(|s| Some(s.0) != mine.as_ref()) {
            let said = match (&s.error, s.ok_at) {
                (None, Some(t)) => format!("Synced {}{}", ago(t, now), if s.by_proxy { " via proxy" } else { "" }),
                (e, t) => format!("{}{}", e.as_deref().unwrap_or("Failed"), t.map(|t| format!(" · last good {}", ago(t, now))).unwrap_or_default()),
            };
            _ = puuid;
            list.push(one(if s.error.is_none() { WIN } else { WARN }, div().child(s.label.clone()), said));
        }
        if list.is_empty() {
            list.push(div().py(px(16.0)).t_sm().text_color(MUTED).child("No account signed in yet.").into_any_element());
        }
        let r = b.route.status();
        let last = match (r.last, r.ok_at) {
            (Some(way), at) => {
                format!("Last store request went {}{}.", if way == Route::Proxy { "through the proxy" } else { "direct" }, at.map(|t| format!(" {}", ago(t, now))).unwrap_or_default())
            }
            _ => "No store request yet this run.".into(),
        };
        let error = r.proxy_error.or(r.error).map(|e| format!(" Last error: {e}.")).unwrap_or_default();
        list.push(div().py(px(12.0)).t_xs().text_color(FAINT).child(format!("{last}{error}")).into_any_element());
        let me = cx.entity();
        div()
            .child(
                div()
                    .mb(px(12.0))
                    .px(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().t_head(16.0).text_color(INK).child("Sync status"))
                    .child(btn("sync-all", if self.busy { "Syncing…" } else { "Sync now" }).small().disabled(self.busy).on_click(move |_, cx| me.update(cx, |s, cx| s.sync(cx)))),
            )
            .child(rows(list))
    }
}

impl Render for Network {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap(px(24.0)).child(self.connection(cx)).child(self.sync_status(cx)).child(note(
            "",
            "A failed sync never signs an account out or clears its store: the last good store stays on screen with the time it was fetched, and the next rotation tries again. Use a proxy only where your network’s rules allow it.",
        ))
    }
}
