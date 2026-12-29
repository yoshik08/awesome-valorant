//! A date to pick: the field with its small calendar, where SexyVal has the browser's own.

use crate::past::MONTHS;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Instant;
use sv_shared::archive::{add_months, days_in, iso, parts, weekday};

const CELL: f32 = 32.0;

type Picked = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct DateField {
    id: &'static str,
    /// "2026-12-29"
    value: Option<String>,
    /// Said while there is none; with it, the date can be taken out again.
    none: Option<&'static str>,
    height: f32,
    width: Option<f32>,
    on: Picked,
}

pub fn date_field(id: &'static str, value: Option<String>, on: impl Fn(Option<String>, &mut Window, &mut App) + 'static) -> DateField {
    DateField { id, value, none: None, height: 36.0, width: None, on: Rc::new(on) }
}

impl DateField {
    pub fn or(self, none: &'static str) -> Self {
        Self { none: Some(none), ..self }
    }
    pub fn small(self) -> Self {
        Self { height: 32.0, ..self }
    }
    pub fn wide(self, w: f32) -> Self {
        Self { width: Some(w), ..self }
    }
}

/// This PC's today.
pub fn today() -> String {
    let t = when::local(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64));
    iso(i64::from(t.wYear), i64::from(t.wMonth), i64::from(t.wDay))
}

/// "Dec 29, 2026"
fn said(date: &str) -> String {
    let (y, m, d) = parts(date);
    format!("{} {d}, {y}", when::month(m as u16))
}

/// The weeks of a month, Monday first; days of its neighbours are left out.
fn weeks(month: &str) -> Vec<Option<String>> {
    let (y, m, _) = parts(month);
    let (lead, count) = (weekday(&iso(y, m, 1)), days_in(y, m));
    (0..(lead + count + 6) / 7 * 7).map(|n| n - lead + 1).map(|d| (1..=count).contains(&d).then(|| iso(y, m, d))).collect()
}

impl RenderOnce for DateField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Since when it is open, and the month it shows.
        let state = window.use_keyed_state((ElementId::from(self.id), "calendar"), cx, |_, _| (None::<Instant>, String::new()));
        let (open, month) = state.read(cx).clone();
        let shown = self.value.clone().unwrap_or_else(today);
        let color = if self.value.is_some() { INK } else { MUTED };
        let (flip, start) = (state.clone(), shown);
        let button = div()
            .id(self.id)
            .flex()
            .flex_none()
            .h(px(self.height))
            .map(|d| match self.width {
                Some(w) => d.w(px(w)),
                None => d.w_full(),
            })
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .rounded_full()
            .bg(white(if open.is_some() { 0.14 } else { 0.08 }))
            .hover(|s| s.bg(white(0.12)))
            .px(px(14.0))
            .t_sm()
            .medium()
            .whitespace_nowrap()
            .text_color(color)
            .child(self.value.as_deref().map_or(self.none.unwrap_or("Pick a date").to_owned(), said))
            .child(icon("calendar-blank-regular", 14.0, MUTED))
            .when(open.is_some(), |d| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
            .on_click(move |_, _, cx| {
                flip.update(cx, |s, cx| {
                    *s = if s.0.is_some() { (None, String::new()) } else { (Some(Instant::now()), start.clone()) };
                    cx.notify();
                })
            });
        let list = open.map(|at| {
            let (y, m, _) = parts(&month);
            let turn = |id: &'static str, name: &'static str, tip: &'static str, by: i64| {
                let state = state.clone();
                let to = add_months(&month, by);
                round_button(
                    (ElementId::from(self.id), id),
                    name,
                    12.0,
                    tip,
                    Some(click(move |_, cx| {
                        state.update(cx, |s, cx| {
                            s.1 = to.clone();
                            cx.notify();
                        })
                    })),
                )
                .size(px(28.0))
            };
            let pick = |date: Option<String>| {
                let (state, on) = (state.clone(), self.on.clone());
                move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
                    state.update(cx, |s, cx| {
                        s.0 = None;
                        cx.notify();
                    });
                    on(date.clone(), w, cx);
                }
            };
            let now = today();
            let days = weeks(&month).into_iter().enumerate().map(|(i, d)| {
                let cell = div().id((self.id, i)).flex().size(px(CELL)).items_center().justify_center().rounded_full().t_xs().tabular();
                let Some(date) = d else { return cell };
                let (on, day) = (self.value.as_ref() == Some(&date), parts(&date).2);
                cell.map(|c| if on { c.bg(WHITE).text_color(BLACK) } else { c.text_color(INK).hover(|s| s.bg(white(0.12))) })
                    .when(!on && date == now, |c| c.border_1().border_color(white(0.4)))
                    .child(day.to_string())
                    .on_click(pick(Some(date)))
            });
            let word = |id: &'static str, t: &'static str| {
                div().id((ElementId::from(self.id), id)).px(px(8.0)).py(px(4.0)).rounded_full().t_xs().text_color(MUTED).hover(|s| s.bg(white(0.08)).text_color(INK)).child(t)
            };
            let body = div()
                .p(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(turn("back", "caret-left-bold", "Previous month", -1))
                        .child(div().t_sm().medium().text_color(INK).child(format!("{} {y}", MONTHS[(m - 1).clamp(0, 11) as usize])))
                        .child(turn("next", "caret-right-bold", "Next month", 1)),
                )
                .child(div().mt(px(8.0)).flex().children(["M", "T", "W", "T", "F", "S", "S"].map(|d| div().w(px(CELL)).text_center().t_2xs().text_color(FAINT).child(d))))
                .child(div().mt(px(4.0)).flex().flex_wrap().w(px(CELL * 7.0)).children(days))
                .child(
                    div()
                        .mt(px(6.0))
                        .flex()
                        .justify_between()
                        .child(word("today", "Today").on_click(pick(Some(now.clone()))))
                        .when(self.none.is_some() && self.value.is_some(), |d| d.child(word("none", "Clear").on_click(pick(None)))),
                );
            let shut = state.clone();
            menu(
                CELL * 7.0 + 30.0,
                400.0,
                at,
                window,
                cx,
                move |_, cx| {
                    shut.update(cx, |s, cx| {
                        s.0 = None;
                        cx.notify();
                    })
                },
                body,
            )
        });
        div().flex().flex_col().flex_none().when(self.width.is_none(), |d| d.w_full()).child(button).children(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{said, weeks};

    #[test]
    fn a_month_starts_under_its_own_weekday_and_has_all_its_days() {
        // February 2027 begins on a Monday and fills four weeks exactly.
        let feb = weeks("2027-02-14");
        assert_eq!((feb.len(), feb[0].as_deref(), feb[27].as_deref()), (28, Some("2027-02-01"), Some("2027-02-28")));
        // January 2027 begins on a Friday.
        let jan = weeks("2027-01-31");
        assert_eq!((jan[3].as_deref(), jan[4].as_deref(), jan.iter().flatten().count()), (None, Some("2027-01-01"), 31));
        assert_eq!(said("2026-12-29"), "Dec 29, 2026");
    }
}
