//! Settings › Diagnostics (`Settings.tsx`, Debug): Riot's last answers, fields nobody reads yet, and the log. Everything
//! secret was taken out before it was kept.

use crate::backend::Model;
use crate::motion::Scroller;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Duration;
use sv_core::diary;

const MONO: &str = "Consolas";

pub struct Diagnostics {
    model: Entity<Model>,
    name: Option<&'static str>,
    /// The shown answer, line by line: only what is on screen is laid out.
    text: Vec<SharedString>,
    at: i64,
    lines: Vec<SharedString>,
    copied: bool,
    answer: UniformListScrollHandle,
    log: Scroller,
    watch: Option<Task<()>>,
}

impl Diagnostics {
    pub fn new(model: Entity<Model>) -> Self {
        Self { model, name: None, text: Vec::new(), at: 0, lines: Vec::new(), copied: false, answer: UniformListScrollHandle::new(), log: Scroller::default(), watch: None }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.read();
        self.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let there = this.update(cx, |s, cx| {
                    s.read();
                    cx.notify();
                });
                if there.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    pub fn hide(&mut self) {
        (self.watch, self.text, self.lines, self.at) = (None, Vec::new(), Vec::new(), 0);
    }

    fn read(&mut self) {
        self.lines = diary::tail(120).into_iter().map(Into::into).collect();
        let all = diary::answers();
        let now = all.iter().find(|a| Some(a.0) == self.name).or_else(|| all.iter().find(|a| a.0 == "pregameMatch")).or(all.first()).copied();
        if let Some((name, at)) = now
            && (self.name != Some(name) || self.at != at)
        {
            (self.name, self.at) = (Some(name), at);
            self.text = diary::text_of(name).unwrap_or_default().lines().map(|l| l.to_owned().into()).collect();
        }
    }

    fn pick(&mut self, name: &'static str, cx: &mut Context<Self>) {
        (self.name, self.at, self.copied) = (Some(name), 0, false);
        self.answer.scroll_to_item(0, ScrollStrategy::Top);
        self.read();
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let all: Vec<&str> = self.text.iter().map(AsRef::as_ref).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(all.join("\n")));
        self.copied = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            _ = this.update(cx, |s, cx| {
                s.copied = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Diagnostics {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.model.read(cx).backend.time.wall_ms();
        let unknown = diary::unknown();
        let fields = panel().px(px(24.0)).py(px(16.0)).child(div().t_head(16.0).text_color(INK).child("Fields nobody reads yet")).child(
            div()
                .mt(px(12.0))
                .flex()
                .flex_wrap()
                .gap(px(6.0))
                .children(unknown.iter().map(|f| div().rounded_full().bg(alpha(WARN, 0.12)).px(px(10.0)).py(px(4.0)).t_2xs().text_color(WARN).child(f.clone())))
                .when(unknown.is_empty(), |d| d.child(div().t_sm().text_color(MUTED).child("None seen yet. A new one shows once you are in agent select or in a match."))),
        );
        let me = cx.entity();
        let names = diary::answers();
        let list = div().id("answers").w(px(210.0)).flex_none().h(px(480.0)).overflow_y_scroll().rounded(px(20.0)).bg(SURFACE).border_1().border_color(white(0.07)).p(px(8.0)).map(|d| {
            if names.is_empty() {
                return d.child(div().px(px(12.0)).py(px(12.0)).t_sm().text_color(MUTED).child("Riot hasn’t answered anything yet."));
            }
            d.children(names.iter().map(|(name, _)| {
                let (name, on, me) = (*name, self.name == Some(*name), me.clone());
                div()
                    .id(name)
                    .w_full()
                    .truncate()
                    .rounded(px(12.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .t_sm()
                    .map(|d| if on { d.bg(white(0.1)).text_color(INK) } else { d.text_color(MUTED).hover(|s| s.text_color(INK)) })
                    .child(name)
                    .on_click(move |_, _, cx| me.update(cx, |s, cx| s.pick(name, cx)))
            }))
        });
        let copy = me.clone();
        let head = match self.name {
            Some(n) => format!("{n} · {} · tokens taken out", ago(self.at, now)),
            None => "—".into(),
        };
        let text = self.text.clone();
        let answer = panel()
            .flex_1()
            .min_w_0()
            .h(px(480.0))
            .flex()
            .flex_col()
            .child(div().flex().items_center().justify_between().px(px(20.0)).py(px(8.0)).child(div().t_xs().text_color(MUTED).child(head)).child(
                btn("copy-answer", if self.copied { "Copied" } else { "Copy" }).small().tone(Tone::Ghost).disabled(self.text.is_empty()).on_click(move |_, cx| copy.update(cx, |s, cx| s.copy(cx))),
            ))
            .child(
                uniform_list("answer", text.len(), move |range, _, _| {
                    range
                        .map(|i| div().px(px(20.0)).font_family(MONO).text_size(px(11.0)).line_height(px(17.0)).whitespace_nowrap().text_color(alpha(INK, 0.85)).child(text[i].clone()))
                        .collect::<Vec<_>>()
                })
                .track_scroll(&self.answer)
                .flex_1()
                .min_h_0()
                .pb(px(16.0)),
            );
        let log = panel().child(div().px(px(20.0)).pt(px(16.0)).pb(px(8.0)).t_head(16.0).text_color(INK).child("Log")).child(
            div()
                .id("log")
                .max_h(px(260.0))
                .overflow_y_scroll()
                .track_scroll(&self.log.handle)
                .px(px(20.0))
                .pb(px(16.0))
                .font_family(MONO)
                .text_size(px(11.0))
                .line_height(px(17.0))
                .text_color(MUTED)
                // The newest first: nobody has to scroll for it.
                .children(self.lines.iter().rev().map(|l| div().child(l.clone()))),
        );
        div().flex().flex_col().gap(px(24.0)).child(fields).child(div().flex().gap(px(24.0)).child(list).child(answer)).child(log)
    }
}
