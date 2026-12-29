//! Lines and bars (`components/charts.tsx`), drawn at their real size with one tooltip under the pointer.

use crate::theme::white;
use crate::theme::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;

pub const SERIES: Rgba = Rgba { r: 0.161, g: 0.659, b: 0.58, a: 1.0 };
pub const DOWN: Rgba = Rgba { r: 1.0, g: 0.275, b: 0.333, a: 1.0 };
const AXIS: Rgba = Rgba { r: 0.373, g: 0.408, b: 0.459, a: 1.0 };
const RIGHT: f32 = 12.0;
const TOP: f32 = 10.0;
const BOTTOM: f32 = 18.0;

#[derive(Clone)]
pub struct Series {
    pub label: SharedString,
    pub color: Rgba,
    /// One per step along x; `None` is a gap.
    pub values: Vec<Option<f64>>,
    pub dashed: bool,
}

#[derive(IntoElement)]
pub struct Chart {
    id: ElementId,
    title: &'static str,
    series: Vec<Series>,
    /// What the tooltip says first, per step.
    labels: Vec<String>,
    format: fn(f64) -> String,
    height: f32,
    ticks: Option<Vec<f64>>,
    baseline: Option<f64>,
    /// Dashed lines with a word beside them, at a step.
    marks: Vec<(usize, String)>,
    /// Coloured points on the first series, with what the colours mean.
    dots: Vec<Option<Rgba>>,
    legend: Vec<(SharedString, Rgba)>,
}

/// One line.
pub fn line(id: impl Into<ElementId>, title: &'static str, points: Vec<(f64, String)>, format: fn(f64) -> String) -> Chart {
    let (values, labels) = points.into_iter().map(|(v, l)| (Some(v), l)).unzip();
    lines(id, title, vec![Series { label: title.into(), color: SERIES, values, dashed: false }], labels, format)
}

pub fn lines(id: impl Into<ElementId>, title: &'static str, series: Vec<Series>, labels: Vec<String>, format: fn(f64) -> String) -> Chart {
    Chart { id: id.into(), title, series, labels, format, height: 160.0, ticks: None, baseline: None, marks: Vec::new(), dots: Vec::new(), legend: Vec::new() }
}

impl Chart {
    pub fn height(self, height: f32) -> Self {
        Self { height, ..self }
    }
    pub fn baseline(self, v: f64) -> Self {
        Self { baseline: Some(v), ..self }
    }
    pub fn marks(self, marks: Vec<(usize, String)>) -> Self {
        Self { marks, ..self }
    }
    pub fn ticks(self, ticks: Vec<f64>) -> Self {
        Self { ticks: Some(ticks), ..self }
    }
    pub fn dots(self, dots: Vec<Option<Rgba>>, legend: Vec<(SharedString, Rgba)>) -> Self {
        Self { dots, legend, ..self }
    }
}

fn nothing(what: String) -> Div {
    div().flex().h(px(120.0)).items_center().justify_center().t_sm().text_color(MUTED).child(what)
}

/// What the pointer says: a small card beside it.
fn tip(part: f32, body: impl IntoElement) -> Div {
    let card = div().absolute().top(px(4.0)).min_w(px(110.0)).rounded(px(10.0)).border_1().border_color(white(0.14)).bg(MENU).px(px(10.0)).py(px(6.0)).t_xs().whitespace_nowrap().child(body);
    div().absolute().top_0().left(relative(part)).size_0().child(if part > 0.5 { card.right(px(8.0)) } else { card.left(px(8.0)) })
}

impl RenderOnce for Chart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let n = self.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
        let all: Vec<f64> = self.series.iter().flat_map(|s| s.values.iter().flatten().copied()).chain(self.baseline).collect();
        if n < 2 || all.len() < 2 {
            return nothing(format!("Not enough data for {}.", self.title.to_lowercase())).into_any_element();
        }
        let many = self.series.len() > 1;
        let (mut min, mut max) = all.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
        if many {
            (min, max) = ((min - 0.3).floor(), (max + 0.3).ceil());
        }
        let span = if max > min { max - min } else { 1.0 };
        let ticks: Vec<f64> = self.ticks.clone().map(|t| t.into_iter().filter(|v| (min..=max).contains(v)).collect()).unwrap_or(vec![min, min + span / 2.0, max]);
        let format = self.format;
        let left = 12.0 + 6.6 * ticks.iter().map(|t| format((t * 100.0).round() / 100.0).chars().count()).max().unwrap_or(0) as f32;
        let left = left.max(44.0);
        let h = self.height;
        let y = move |v: f64| TOP + (1.0 - ((v - min) / span) as f32) * (h - TOP - BOTTOM);
        let hover = window.use_keyed_state((self.id.clone(), "hover"), cx, |_, _| None::<usize>);
        let at = *hover.read(cx);
        let room = window.use_keyed_state((self.id.clone(), "room"), cx, |_, _| Rc::new(Cell::new(Bounds::<Pixels>::default()))).read(cx).clone();
        let width = f32::from(room.get().size.width);
        let x = move |i: usize, w: f32| left + i as f32 / (n - 1) as f32 * (w - left - RIGHT);
        let (series, dots, marks, baseline) = (self.series.clone(), self.dots.clone(), self.marks.clone(), self.baseline);
        let grid = ticks.clone();
        let track = room.clone();
        let draw = canvas(
            move |b: Bounds<Pixels>, _, _| track.set(b),
            move |b, (), window, _| {
                let w = f32::from(b.size.width);
                let p = |px_: f32, py: f32| point(b.left() + px(px_), b.top() + px(py));
                let mut stroke = |pts: &[(f32, f32)], width: f32, c: Rgba, dash: Option<[f32; 2]>| {
                    let mut path = PathBuilder::stroke(px(width));
                    if let Some(d) = dash {
                        path = path.dash_array(&d.map(px));
                    }
                    for (i, (a, b)) in pts.iter().enumerate() {
                        if i == 0 { path.move_to(p(*a, *b)) } else { path.line_to(p(*a, *b)) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, c);
                    }
                };
                for t in &grid {
                    stroke(&[(left, y(*t)), (w - RIGHT, y(*t))], 1.0, white(0.07), None);
                }
                if let Some(v) = baseline {
                    stroke(&[(left, y(v)), (w - RIGHT, y(v))], 1.0, white(0.25), Some([3.0, 3.0]));
                }
                for (i, _) in marks.iter().filter(|m| m.0 > 0) {
                    stroke(&[(x(*i, w), TOP), (x(*i, w), h - BOTTOM)], 1.0, white(0.22), Some([2.0, 3.0]));
                }
                if let Some(i) = at {
                    stroke(&[(x(i, w), TOP), (x(i, w), h - BOTTOM)], 1.0, white(0.25), None);
                }
                for s in &series {
                    let mut run: Vec<(f32, f32)> = Vec::new();
                    for (i, v) in s.values.iter().map(Some).chain([None]).enumerate() {
                        match v.copied().flatten() {
                            Some(v) => run.push((x(i, w), y(v))),
                            None => {
                                if run.len() > 1 {
                                    stroke(&run, 2.0, s.color, s.dashed.then_some([4.0, 4.0]));
                                }
                                run.clear();
                            }
                        }
                    }
                }
                let mut dot = |cx_: f32, cy: f32, r: f32, c: Rgba| {
                    let q = Bounds::centered_at(p(cx_, cy), size(px(r * 2.0 + 4.0), px(r * 2.0 + 4.0)));
                    window.paint_quad(quad(q, px(r + 2.0), c, px(2.0), SURFACE, BorderStyle::Solid));
                };
                if let Some(s) = series.first() {
                    for (i, c) in dots.iter().enumerate() {
                        if let (Some(c), Some(Some(v))) = (c, s.values.get(i)) {
                            dot(x(i, w), y(*v), 4.0, *c);
                        }
                    }
                }
                if let Some(i) = at {
                    for s in &series {
                        if let Some(Some(v)) = s.values.get(i) {
                            dot(x(i, w), y(*v), 4.5, s.color);
                        }
                    }
                }
            },
        )
        .size_full();
        let (moved, left_it) = (hover.clone(), hover.clone());
        let part = at.map(|i| if width > 0.0 { x(i, width) / width } else { 0.0 });
        let card = at.map(|i| {
            let rows = self.series.iter().filter_map(|s| {
                let v = format((*s.values.get(i)?)?);
                Some(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .when(many, |d| d.child(div().flex().items_center().gap(px(6.0)).text_color(MUTED).child(crate::ui::dot(6.0, s.color)).child(s.label.clone())))
                        .child(div().tabular().text_color(INK).child(v)),
                )
            });
            div().children(self.labels.get(i).filter(|l| !l.is_empty()).map(|l| div().text_color(MUTED).child(l.clone()))).children(rows)
        });
        let key = |label: SharedString, c: Rgba, round: bool| {
            div().flex().items_center().gap(px(6.0)).child(if round { crate::ui::dot(8.0, c) } else { div().w(px(16.0)).h(px(2.0)).rounded_full().bg(c) }).child(label)
        };
        div()
            .child(div().when(many, |d| {
                d.mb(px(8.0))
                    .flex()
                    .flex_wrap()
                    .gap_x(px(16.0))
                    .gap_y(px(4.0))
                    .t_xs()
                    .text_color(MUTED)
                    .children(self.series.iter().map(|s| key(s.label.clone(), s.color, false)))
                    .children(self.legend.iter().map(|(l, c)| key(l.clone(), *c, true)))
            }))
            .child(
                div()
                    .id(self.id)
                    .relative()
                    .h(px(h))
                    .child(draw)
                    .children(
                        ticks
                            .iter()
                            .map(|t| div().absolute().left_0().top(px(y(*t) - 8.0)).w(px(left - 6.0)).text_right().body(11.0, 16.0).text_color(AXIS).child(format((t * 100.0).round() / 100.0))),
                    )
                    .children(
                        self.marks
                            .iter()
                            .filter(|m| m.0 > 0 && width > 0.0 && !m.1.is_empty())
                            .map(|(i, l)| div().absolute().top(px(TOP)).left(relative(x(*i, width) / width)).pl(px(4.0)).body(10.0, 12.0).whitespace_nowrap().text_color(AXIS).child(l.clone())),
                    )
                    .children(part.zip(card).map(|(p, c)| tip(p, c)))
                    .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                        let b = room.get();
                        let w = f32::from(b.size.width);
                        let i = ((f32::from(e.position.x - b.left()) - left) / (w - left - RIGHT).max(1.0) * (n - 1) as f32).round().clamp(0.0, (n - 1) as f32) as usize;
                        moved.update(cx, |h, cx| {
                            if *h != Some(i) {
                                *h = Some(i);
                                cx.notify();
                            }
                        });
                    })
                    .on_hover(move |over, _, cx| {
                        if !over {
                            left_it.update(cx, |h, cx| {
                                *h = None;
                                cx.notify();
                            });
                        }
                    }),
            )
            .into_any_element()
    }
}

/// Bars up and down from zero, such as RR per match.
#[derive(IntoElement)]
pub struct DeltaBars {
    id: ElementId,
    values: Vec<(i64, String)>,
    unit: &'static str,
}

pub fn delta_bars(id: impl Into<ElementId>, values: Vec<(i64, String)>, unit: &'static str) -> DeltaBars {
    DeltaBars { id: id.into(), values, unit }
}

impl RenderOnce for DeltaBars {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const H: f32 = 120.0;
        if self.values.is_empty() {
            return nothing("No changes yet.".into()).into_any_element();
        }
        let max = self.values.iter().map(|v| v.0.abs()).max().unwrap_or(1).max(1) as f32;
        let hover = window.use_keyed_state((self.id.clone(), "hover"), cx, |_, _| None::<usize>);
        let at = *hover.read(cx);
        let n = self.values.len();
        let bars = self.values.iter().enumerate().map(|(i, (v, _))| {
            let len = v.abs() as f32 / max * (H / 2.0 - 6.0);
            let up = *v >= 0;
            let hover = hover.clone();
            let bar = div().absolute().left(px(1.0)).right(px(1.0)).mx_auto().max_w(px(18.0)).h(px(len.max(1.0))).bg(if up { SERIES } else { DOWN }).opacity(if at.is_none_or(|a| a == i) {
                1.0
            } else {
                0.5
            });
            div().id(("bar", i)).relative().flex_1().h(px(H)).child(if up { bar.bottom(px(H / 2.0)).rounded_t(px(4.0)) } else { bar.top(px(H / 2.0)).rounded_b(px(4.0)) }).on_hover(
                move |over, _, cx| {
                    let over = *over;
                    hover.update(cx, |h, cx| {
                        if over {
                            *h = Some(i);
                        } else if *h == Some(i) {
                            *h = None;
                        }
                        cx.notify();
                    });
                },
            )
        });
        let card = at.and_then(|i| Some((i, self.values.get(i)?))).map(|(i, (v, l))| {
            tip(
                (i as f32 + 0.5) / n as f32,
                div().child(div().text_color(MUTED).child(l.clone())).child(div().tabular().text_color(INK).child(format!("{}{v} {}", if *v > 0 { "+" } else { "" }, self.unit))),
            )
        });
        div()
            .id(self.id)
            .relative()
            .h(px(H))
            .child(div().absolute().left_0().right_0().top(px(H / 2.0)).h(px(1.0)).bg(white(0.25)))
            .child(div().absolute().size_full().flex().children(bars))
            .children(card)
            .into_any_element()
    }
}

/// Bars to the right with their number, for win rates.
pub fn h_bars(rows: impl IntoIterator<Item = (Option<AnyElement>, String, i64, String)>) -> Div {
    div().flex().flex_col().gap(px(8.0)).children(rows.into_iter().map(|(face, label, v, sub)| {
        div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(div().flex().w(px(150.0)).items_center().gap(px(8.0)).t_sm().text_color(INK).children(face).child(div().min_w_0().truncate().child(label)))
            .child(div().flex_1().h(px(8.0)).rounded_full().bg(white(0.05)).child(div().h_full().w(relative((v as f32 / 100.0).clamp(0.02, 1.0))).rounded_full().bg(SERIES)))
            .child(div().w(px(120.0)).text_right().child(div().t_sm().tabular().text_color(INK).child(format!("{v}%"))).child(div().t_2xs().tabular().text_color(FAINT).child(sub)))
    }))
}
