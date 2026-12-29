//! Settings › Stretch and Boost (`screens/SystemSettings.tsx`). What they do is `sv_core::pc`'s job.

use crate::backend::{Backend, Model};
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;
use sv_shared::boost::{Id, TWEAKS};
use sv_shared::stretch::{PRESETS, Phase, Res};

pub struct PcSettings {
    model: Entity<Model>,
    boost: bool,
    width: Entity<InputState>,
    height: Entity<InputState>,
    /// The two boxes for a size of your own are open.
    custom: bool,
    /// The list of monitors is open since then.
    menu: Option<Instant>,
    error: Option<String>,
    _subs: [Subscription; 3],
}

/// The small yellow mark on things that aren't finished.
pub fn beta() -> Div {
    div().rounded_full().bg(alpha(WARN, 0.16)).px(px(6.0)).py(px(1.0)).body(10.0, 14.0).semibold().text_color(WARN).child("BETA")
}

fn chip(id: impl Into<ElementId>, on: bool, dim: bool, text: impl Into<SharedString>, click: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(id.into())
        .flex()
        .h(px(36.0))
        .items_center()
        .rounded_full()
        .px(px(16.0))
        .t_sm()
        .medium()
        .map(|d| if on { d.bg(WHITE).text_color(BLACK) } else { d.bg(white(0.08)).text_color(INK).hover(|s| s.bg(white(0.14))) })
        .active(|s| s.opacity(0.8))
        .child(div().when(dim, |d| d.opacity(0.5)).child(text.into()))
        .on_click(move |_, w, cx| click(w, cx))
}

/// Nothing below really happens yet, and it is said where it would.
fn dry(b: &Backend) -> Option<&'static str> {
    if b.config.mock.is_some() {
        Some("Mock: changes go to a pretend Windows.")
    } else if !sv_core::pc::REAL {
        Some("Trial run: this version only shows what it would do. Nothing on this PC is changed.")
    } else {
        None
    }
}

impl PcSettings {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let width = cx.new(|cx| InputState::new(window, cx).placeholder("Width"));
        let height = cx.new(|cx| InputState::new(window, cx).placeholder("Height"));
        fn enter(s: &mut PcSettings, _: Entity<InputState>, e: &InputEvent, cx: &mut Context<PcSettings>) {
            if matches!(e, InputEvent::PressEnter { .. }) {
                s.set_custom(cx);
            }
        }
        let _subs = [cx.observe(&model, |_, _, cx| cx.notify()), cx.subscribe(&width, enter), cx.subscribe(&height, enter)];
        Self { model, boost: false, width, height, custom: false, menu: None, error: None, _subs }
    }

    fn backend(&self, cx: &App) -> Arc<Backend> {
        self.model.read(cx).backend.clone()
    }

    pub fn show(&mut self, boost: bool, cx: &mut Context<Self>) {
        (self.boost, self.menu, self.error) = (boost, None, None);
        self.custom = false;
        self.backend(cx).pc.look();
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    fn set(&mut self, key: &str, v: Value, cx: &mut Context<Self>) {
        self.backend(cx).settings.set(key, v);
        cx.notify();
    }

    pub fn set_res(&mut self, r: Res, cx: &mut Context<Self>) {
        self.error = None;
        self.set("stretchRes", json!(r), cx);
    }

    fn set_custom(&mut self, cx: &mut Context<Self>) {
        let n = |i: &Entity<InputState>| i.read(cx).value().trim().parse::<u32>().ok();
        match (n(&self.width), n(&self.height)) {
            (Some(w), Some(h)) if (640..=7680).contains(&w) && (480..=4320).contains(&h) => self.set_res(Res { w, h }, cx),
            _ => {
                self.error = Some("Type a width from 640 to 7680 and a height from 480 to 4320.".into());
                cx.notify();
            }
        }
    }

    fn open_custom(&mut self, now: Res, window: &mut Window, cx: &mut Context<Self>) {
        self.custom = true;
        self.width.update(cx, |i, cx| i.set_value(now.w.to_string(), window, cx));
        self.height.update(cx, |i, cx| i.set_value(now.h.to_string(), window, cx));
        cx.notify();
    }

    fn preset(&mut self, on: bool, cx: &mut Context<Self>) {
        self.error = None;
        let (tx, rx) = futures::channel::oneshot::channel();
        self.backend(cx).pc.preset(on, move |r| _ = tx.send(r));
        cx.spawn(async move |this, cx| {
            let r = rx.await;
            _ = this.update(cx, |s, cx| {
                s.error = r.ok().and_then(Result::err);
                cx.notify();
            });
        })
        .detach();
    }

    fn stretch_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let b = self.backend(cx);
        let st = b.pc.status().stretch;
        let want = b.settings.wanted();
        let me = cx.entity();
        let mut switch = |key: &'static str, on: bool, label: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            let me = me.clone();
            toggle(key, on, label, hint, window, cx, move |v, _, cx| me.update(cx, |s, cx| s.set(key, json!(v), cx)))
        };
        let main = switch(
            "stretchEnabled",
            want.stretch,
            "Stretched resolution",
            "Your desktop changes while Valorant runs and goes back when it ends. Valorant’s own settings file is kept and put back when you switch this off.",
            cx,
        );
        let native = switch("stretchNativeOnAltTab", want.native_on_alt_tab, "Native while alt-tabbed", "In another window your desktop has its normal size.", cx);

        let monitor = st.monitors.iter().find(|m| Some(&m.device) == want.device.as_ref()).or_else(|| st.monitors.iter().find(|m| m.primary));
        let is_available = |r: Res| monitor.is_none_or(|m| m.modes.iter().any(|x| x.res == r));
        let custom = self.custom || !PRESETS.contains(&want.res);
        let chips = PRESETS.iter().enumerate().map(|(i, r)| {
            let (me, r) = (me.clone(), *r);
            chip(("res", i), !custom && want.res == r, !is_available(r), r.to_string(), move |_, cx| {
                me.update(cx, |s, cx| {
                    s.custom = false;
                    s.set_res(r, cx);
                })
            })
            .into_any_element()
        });
        let mine = {
            let (me, now) = (me.clone(), want.res);
            chip("res-custom", custom, false, "Custom", move |w, cx| me.update(cx, |s, cx| s.open_custom(now, w, cx)))
        };
        let boxes = custom.then(|| {
            let field = |i: &Entity<InputState>| {
                div().flex().w(px(84.0)).h(px(36.0)).items_center().rounded_full().bg(white(0.08)).px(px(14.0)).child(Input::new(i).text_size(px(13.0)).px_0().appearance(false))
            };
            let me = me.clone();
            div()
                .ml(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(field(&self.width))
                .child(div().text_color(FAINT).child("×"))
                .child(field(&self.height))
                .child(btn("res-set", "Set").small().on_click(move |_, cx| me.update(cx, |s, cx| s.set_custom(cx))))
        });
        let sizes = div().flex().flex_wrap().items_center().gap(px(8.0)).py(px(16.0)).children(chips).child(mine).children(boxes);

        let pick = (st.monitors.len() > 1).then(|| {
            let options = st.monitors.iter().map(|m| {
                let (me, device) = (me.clone(), m.device.clone());
                let on = click(move |_, cx| {
                    me.update(cx, |s, cx| {
                        s.menu = None;
                        s.set("stretchDevice", json!(device), cx);
                    })
                });
                (format!("{}{}", m.name, if m.primary { " (main)" } else { "" }).into(), Some(m.current.res.to_string().into()), monitor == Some(m), on)
            });
            let select = Select { id: "stretch-monitor", label: monitor.map_or_else(String::new, |m| m.name.clone()).into(), width: 300.0, open: self.menu, options: options.collect() };
            let (toggle, close) = (me.clone(), me.clone());
            let list = select.show(
                move |_, cx| {
                    toggle.update(cx, |s, cx| {
                        s.menu = if s.menu.is_some() { None } else { Some(Instant::now()) };
                        cx.notify();
                    })
                },
                move |_, cx| {
                    close.update(cx, |s, cx| {
                        s.menu = None;
                        cx.notify();
                    })
                },
                window,
                cx,
            );
            div().flex().items_center().justify_between().py(px(14.0)).child(div().t_base().text_color(INK).child("Monitor")).child(list).into_any_element()
        });

        let color = if st.error.is_some() {
            LOSS
        } else if st.phase == Phase::Stretched {
            WIN
        } else {
            FAINT
        };
        let line = if want.stretch && st.phase == Phase::Idle && st.error.is_none() { format!("{} · {} when Valorant starts", st.line, want.res) } else { st.line };
        div()
            .child(
                div().flex().items_start().gap(px(12.0)).rounded(px(20.0)).bg(alpha(WARN, 0.08)).px(px(16.0)).py(px(12.0)).t_sm().text_color(alpha(INK, 0.9)).child(beta().mt(px(1.0))).child(
                    div()
                        .min_w_0()
                        .child("Stretch is in beta and doesn’t work reliably yet. If your display ends up on the wrong resolution, turn it off here or set it back in Windows’ display settings."),
                ),
            )
            .child(rows([Some(main), Some(sizes.into_any_element()), pick, Some(native)].into_iter().flatten()))
            .child(div().flex().items_center().gap(px(10.0)).px(px(4.0)).t_sm().text_color(INK).child(dot(8.0, color)).child(line))
            .children(st.error.or_else(|| self.error.clone()).map(error_note))
    }

    fn boost_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let b = self.backend(cx);
        let status = b.pc.status();
        let (st, want) = (status.boost, b.settings.wanted());
        let me = cx.entity();
        let main = {
            let me = me.clone();
            toggle(
                "boostEnabled",
                want.boost,
                "Game boost",
                "A few real Windows settings, each written down first and put back exactly as it was. Nothing touches Valorant itself.",
                window,
                cx,
                move |v, _, cx| me.update(cx, |s, cx| s.set("boostEnabled", json!(v), cx)),
            )
        };
        let list: Vec<AnyElement> = TWEAKS
            .iter()
            .map(|t| {
                let s = st.tweaks.get(&t.id).cloned().unwrap_or_default();
                let on = want.tweaks.get(&t.id).copied().unwrap_or(t.on);
                let waits = want.boost && on && t.session;
                let (color, state) = match (&s.error, s.applied) {
                    (Some(e), _) => (LOSS, e.clone()),
                    (None, true) => (WIN, "Active".to_owned()),
                    (None, false) if waits => (WARN, "Waiting for Valorant".into()),
                    _ => (white(0.2), "Off".into()),
                };
                let hint = if t.id == Id::Hags {
                    let now = match st.hags {
                        Some(true) => "On",
                        Some(false) => "Off",
                        None => "Unknown",
                    };
                    format!("{now} now · takes effect after a restart")
                } else if t.admin && s.error.is_none() && !s.applied {
                    "Windows asks for an administrator once".into()
                } else {
                    s.error.clone().unwrap_or_default()
                };
                let me = me.clone();
                let switch = toggle(t.key, on, t.label, hint, window, cx, move |v, _, cx| {
                    me.update(cx, |s, cx| {
                        let mut all = s.backend(cx).settings.value("boostTweaks").filter(Value::is_object).unwrap_or_else(|| json!({}));
                        all[t.key] = json!(v);
                        s.set("boostTweaks", all, cx);
                    })
                });
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().id((t.key, 1usize)).p(px(4.0)).child(dot(8.0, color)).tooltip(tooltip(state)))
                    .child(div().flex_1().min_w_0().child(switch))
                    .into_any_element()
            })
            .collect();
        let (go, back) = (me.clone(), me);
        let preset = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .py(px(16.0))
            .child(div().min_w_0().child(div().t_base().text_color(INK).child("Competitive FPS preset")).child(div().mt(px(2.0)).t_sm().text_color(MUTED).child(if status.game {
                "Close Valorant first."
            } else {
                "Valorant’s own graphics settings on Low. Resolution, stretch and Reflex stay as they are."
            })))
            .child(div().flex().flex_none().gap(px(8.0)).child(btn("preset", "Apply").small().disabled(!st.can_preset).on_click(move |_, cx| go.update(cx, |s, cx| s.preset(true, cx)))).child(
                btn("preset-back", "Restore my settings").small().tone(Tone::Ghost).disabled(!st.has_backup || status.game).on_click(move |_, cx| back.update(cx, |s, cx| s.preset(false, cx))),
            ));
        div().child(rows([main])).child(rows(list).when(!want.boost, |d| d.opacity(0.5))).child(rows([preset.into_any_element()])).children(self.error.clone().map(error_note))
    }
}

impl Render for PcSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.boost { self.boost_tab(window, cx) } else { self.stretch_tab(window, cx) };
        let dry = dry(&self.backend(cx));
        body.max_w(px(820.0)).flex().flex_col().gap(px(24.0)).children(dry.map(|t| div().px(px(4.0)).t_xs().text_color(FAINT).child(t)))
    }
}
