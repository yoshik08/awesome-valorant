//! Settings › Performance (`PhoenixSettings.tsx`): lightweight mode, and what this app itself uses.

use crate::backend::Model;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::usage::{Meter, memory};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::time::Duration;

const MODES: [(&str, &str); 3] = [("auto", "While Valorant runs"), ("always", "Always"), ("normal", "Off")];

/// What it really does here; Live, the overlay, account switching and your own store never wait.
const EFFECTS: [&str; 4] = [
    "Animations are off, and skin videos play on hover only while Awesome Valorant is the window in front.",
    "Windows gives the game and everything else the processor first (below-normal priority).",
    "The stores of your other accounts wait until Valorant closes.",
    "Friend alerts, the check of the offline cache and the look for game updates wait too.",
];

pub struct Performance {
    model: Entity<Model>,
    now: Option<(f64, f64)>,
    /// Measures only while the tab is on screen.
    watch: Option<Task<()>>,
    _sub: Subscription,
}

impl Performance {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.observe(&model, |_, _, cx| cx.notify());
        Self { model, now: None, watch: None, _sub }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        let mut meter = Meter::new();
        self.watch = Some(cx.spawn(async move |this, cx| {
            let mut wait = 1;
            loop {
                cx.background_executor().timer(Duration::from_secs(wait)).await;
                wait = 5;
                let now = (meter.read(), memory().0);
                let shown = this.update(cx, |s, cx| {
                    s.now = Some(now);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    pub fn hide(&mut self) {
        (self.watch, self.now) = (None, None);
    }
}

impl Render for Performance {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let b = m.backend.clone();
        let mode = b.settings.text("perfMode");
        let on = MODES.iter().position(|x| Some(x.0) == mode.as_deref()).unwrap_or(0);
        let running = m.session.as_ref().is_some_and(|s| s.valorant_running);
        let pick = {
            let (b, me) = (b.clone(), cx.entity());
            segmented("perf-mode", MODES.map(|x| x.1), on, move |i, _, cx| {
                b.settings.set("perfMode", json!(MODES[i].0));
                me.update(cx, |_, cx| cx.notify());
            })
            .small()
        };
        let choice = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(24.0))
            .py(px(14.0))
            .child(
                div()
                    .min_w_0()
                    .child(div().t_base().text_color(INK).child("Lightweight mode"))
                    .child(div().mt(px(2.0)).t_sm().text_color(MUTED).child("Keeps Awesome Valorant out of the game’s way. Live, the overlay, account switching and your store never wait.")),
            )
            .child(pick);
        let facts = [
            ("Now", if m.lite { "Lightweight" } else { "Normal" }.to_owned()),
            ("Valorant", if running { "Running" } else { "Not running" }.into()),
            ("This app’s CPU", self.now.map_or("—".into(), |n| format!("{:.1} %", n.0))),
            ("This app’s memory", self.now.map_or("—".into(), |n| format!("{:.0} MB", n.1))),
        ];
        let facts = div().py(px(16.0)).flex().gap(px(24.0)).children(facts.map(|(k, v)| div().flex_1().child(stat(k, v, INK))));
        let waiting = b.waiting();
        let waits = (!waiting.is_empty()).then(|| div().py(px(12.0)).t_xs().text_color(MUTED).child(format!("Waiting for Valorant to close: {}", waiting.join(", "))).into_any_element());
        let effects = EFFECTS.map(|e| div().flex().gap(px(12.0)).t_sm().text_color(MUTED).child(dot(4.0, white(0.4)).mt(px(7.0))).child(div().min_w_0().child(e)));
        div()
            .max_w(px(820.0))
            .flex()
            .flex_col()
            .gap(px(24.0))
            .child(rows([Some(choice.into_any_element()), Some(facts.into_any_element()), waits].into_iter().flatten()))
            .child(div().child(heading("What lightweight mode changes")).child(panel().px(px(24.0)).py(px(16.0)).flex().flex_col().gap(px(6.0)).children(effects)))
            .when(self.now.is_some(), |d| {
                d.child(
                    div()
                        .px(px(4.0))
                        .t_xs()
                        .text_color(FAINT)
                        .child("Processor use as Task Manager counts it (100 % is every core), and private memory. Measured every 5 seconds while this tab is open."),
                )
            })
    }
}
