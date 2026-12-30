//! A box over the whole window: dimmed behind, closed with Esc, a click beside it, or its button.

use crate::motion::{ease_drawer, entered};
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::base::FocusTrapElement;
use gpui_kit::*;
use std::time::Instant;

pub struct Frame {
    pub id: &'static str,
    pub focus: FocusHandle,
    pub since: Instant,
    pub width: f32,
    pub shell: WeakEntity<Shell>,
}

impl Frame {
    /// `keys`: what else the keyboard does in it.
    pub fn show(self, body: impl IntoElement, keys: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static, window: &Window, cx: &App) -> Stateful<Div> {
        let t = entered(self.since, 320, ease_drawer, window, cx);
        let v = window.viewport_size();
        let (away, esc) = (self.shell.clone(), self.shell);
        div()
            .id(ElementId::from((self.id, 0usize)))
            .absolute()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .pt(px(28.0))
            .bg(alpha(BLACK, 0.7 * t))
            .on_click(move |_, _, cx| _ = away.update(cx, |s, cx| s.close_over(cx)))
            .child(
                div()
                    .id(self.id)
                    .occlude()
                    .on_key_down(move |e, window, cx| {
                        if e.keystroke.key == "escape" {
                            cx.stop_propagation();
                            _ = esc.update(cx, |s, cx| s.close_over(cx));
                        } else {
                            keys(e, window, cx);
                        }
                    })
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .relative()
                    .top(px(14.0 * (1.0 - t)))
                    .opacity(t.max(0.01))
                    .w(px(self.width.min(f32::from(v.width) - 64.0)))
                    .overflow_hidden()
                    .rounded(px(28.0))
                    .bg(SHEET)
                    .border_1()
                    .border_color(white(0.1))
                    .child(crate::rail::rolling((ElementId::from(self.id), "list"), body).max_height(v.height - px(102.0)))
                    .focus_trap(self.id, &self.focus),
            )
    }
}

/// Title and close button at the top of one.
pub fn title(text: impl Into<SharedString>, sub: impl IntoElement, shell: WeakEntity<Shell>) -> Div {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(16.0))
        .child(div().min_w_0().child(div().t_title(22.0).text_color(INK).child(text.into())).child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(sub)))
        .child(round_button("modal-close", "x-bold", 16.0, "Close (Esc)", Some(click(move |_, cx| _ = shell.update(cx, |s, cx| s.close_over(cx))))))
}
