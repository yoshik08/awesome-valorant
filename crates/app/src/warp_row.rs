//! Cloudflare WARP in the sidebar (`components/warp.tsx`): every state shown is the one `warp-cli` reports.

use crate::backend::Model;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Duration;
use sv_shared::format::fmt_bytes;
use sv_shared::warp::{Install, Phase, Status};

pub struct WarpRow {
    model: Entity<Model>,
    /// Looks again now and then, only while the window is in front.
    _tick: Task<()>,
    _subs: [Subscription; 2],
}

fn line(s: &Status) -> String {
    match (&s.install, s.busy) {
        (Install::Downloading { received, total, .. }, _) if *total > 0 && received >= total => "Checking signature…".into(),
        (Install::Downloading { attempt, received, total }, _) => {
            let retry = if *attempt > 1 { "Retrying · " } else { "" };
            let of = if *total > 0 { format!(" of {}", fmt_bytes(*total)) } else { String::new() };
            format!("{retry}{}{of}", fmt_bytes(*received))
        }
        (Install::Installing, _) => "Finish in Cloudflare’s installer".into(),
        (_, Some(true)) => "Connecting…".into(),
        (_, Some(false)) => "Disconnecting…".into(),
        _ => s.phase.text().into(),
    }
}

impl WarpRow {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let look = |s: &mut Self, cx: &mut Context<Self>| {
            let b = s.model.read(cx).backend.clone();
            let warp = b.warp.clone();
            b.rt.spawn_blocking(move || warp.look());
        };
        let _subs = [
            cx.observe(&model, |_, _, cx| cx.notify()),
            // Back from Cloudflare's own window, for one.
            cx.observe_window_activation(window, move |s, window, cx| {
                if window.is_window_active() {
                    look(s, cx);
                }
            }),
        ];
        let handle = window.window_handle();
        let _tick = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            _ = this.update(cx, look);
            loop {
                cx.background_executor().timer(Duration::from_secs(15)).await;
                if handle.update(cx, |_, w, _| w.is_window_active()).unwrap_or(false) && this.update(cx, look).is_err() {
                    return;
                }
            }
        });
        Self { model, _tick, _subs }
    }

    fn act(&self, job: impl FnOnce(&sv_core::warp::Warp, &tokio::runtime::Handle) + Send + 'static, cx: &App) {
        let b = self.model.read(cx).backend.clone();
        let (warp, rt) = (b.warp.clone(), b.rt.handle().clone());
        b.rt.spawn_blocking(move || job(&warp, &rt));
    }
}

impl Render for WarpRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let warp = &self.model.read(cx).backend.warp;
        let (s, may) = (warp.status(), warp.may_change());
        let me = cx.entity();
        let act = |job: fn(&sv_core::warp::Warp, &tokio::runtime::Handle)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| me.update(cx, |s, cx| s.act(job, cx))
        };
        let working = matches!(s.install, Install::Downloading { .. } | Install::Installing);
        let right = match s.phase {
            Phase::Unknown => None,
            _ if working || s.phase == Phase::NotInstalled => {
                let label = match s.install {
                    Install::Downloading { received, total, .. } if total > 0 => format!("{}%", (received * 100 / total).min(100)),
                    Install::Downloading { .. } => "…".into(),
                    Install::Installing => "Installing".into(),
                    _ => "Install".into(),
                };
                Some(btn("warp-install", label).small().tone(Tone::Primary).disabled(working || !may).on_click(act(|w, rt| w.install(rt))).into_any_element())
            }
            Phase::ServiceDown => Some(btn("warp-retry", "Retry").small().on_click(act(|w, _| _ = w.look())).into_any_element()),
            phase => {
                let on = match phase {
                    Phase::Connected => 0,
                    Phase::Disconnected | Phase::RegistrationMissing => 1,
                    _ => usize::MAX,
                };
                let me = me.clone();
                let pick = segmented("warp", ["On", "Off"], on, move |i, _, cx| {
                    if i != on {
                        me.update(cx, |s, cx| s.act(move |w, _| w.set(i == 0), cx))
                    }
                });
                // Not a switch that looks alive and does nothing: dimmed, and the tooltip says why.
                Some(div().relative().child(pick.tiny()).when(s.busy.is_some() || !may, |d| d.opacity(0.5).child(div().absolute().inset_0().occlude())).into_any_element())
            }
        };
        let color = match s.phase {
            _ if s.busy.is_some() => WARN,
            Phase::Connected => WIN,
            Phase::Connecting => WARN,
            Phase::ServiceDown | Phase::Error => LOSS,
            _ => FAINT,
        };
        let part = match s.install {
            Install::Downloading { received, total, .. } if total > 0 => Some((received as f32 / total as f32).min(1.0)),
            _ => None,
        };
        let error = if let Install::Failed(e) = &s.install { Some(e.clone()) } else { s.error.clone() };
        let tip = if may {
            "Whole PC, not just Valorant. Set it before you launch: switching mid-match can drop you."
        } else {
            "Cloudflare WARP on this PC. This trial version only shows its state; switch it in Cloudflare’s own app."
        };
        div()
            .id("warp-row")
            .px(px(12.0))
            .pb(px(8.0))
            .tooltip(tooltip(tip))
            .child(
                div()
                    .flex()
                    .h(px(36.0))
                    .items_center()
                    .gap(px(12.0))
                    .child(icon("cloud-regular", 20.0, MUTED))
                    .child(div().flex_1().min_w_0().t_base().medium().whitespace_nowrap().text_color(MUTED).child("WARP"))
                    .children(right),
            )
            .child(div().flex().items_center().gap(px(6.0)).pl(px(32.0)).t_xs().text_color(MUTED).child(dot(6.0, color)).child(div().min_w_0().truncate().child(line(&s))))
            .children(part.map(|p| div().ml(px(32.0)).mt(px(6.0)).h(px(4.0)).rounded_full().bg(white(0.08)).child(div().h_full().w(relative(p)).rounded_full().bg(WHITE))))
            .children(error.map(|e| div().ml(px(32.0)).mt(px(4.0)).t_2xs().text_color(LOSS).line_clamp(4).child(e)))
    }
}
