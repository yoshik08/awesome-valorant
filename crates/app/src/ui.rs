//! SexyVal's controls (`components/ui.tsx`, `components/kit.tsx`), drawn to the same measures.

use crate::motion::{Scroller, ease_out, entered, glide};
use crate::pictures::{Look, Picture, light, picture};
use crate::theme::white;
use crate::theme::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;
use sv_shared::pricing::{PriceQuote, describe_quote};

pub type Click = Rc<dyn Fn(&mut Window, &mut App)>;

pub fn click(f: impl Fn(&mut Window, &mut App) + 'static) -> Click {
    Rc::new(f)
}

#[cfg(feature = "shots")]
thread_local!(static REACHED: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) });
thread_local! {
    /// Tab was used once. Until then no control has to know where it is.
    static TABBED: Cell<bool> = const { Cell::new(false) };
    /// The control Tab just went to, on its way up to the scrolling area it is in.
    static REVEAL: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

/// Any key, before anything else hears of it.
pub fn heard(k: &Keystroke, window: &mut Window) {
    if k.key == "tab" {
        // Left by a control that nothing scrolls, like the sidebar's.
        REVEAL.set(None);
        if !TABBED.replace(true) {
            window.refresh();
        }
    }
}
/// For checks: the control Tab went to last, if it is one of ours.
#[cfg(feature = "shots")]
pub fn reached() -> Option<Bounds<Pixels>> {
    REACHED.take()
}
/// Where the control is that Tab went to. Whoever scrolls it into sight takes it.
pub fn reveal(e: &KeyUpEvent) -> Option<Bounds<Pixels>> {
    (e.keystroke.key == "tab").then(|| REVEAL.take()).flatten()
}

/// Something to press that is not a `Btn`: with the mouse, or with Tab and then Enter or Space.
pub trait Press: Sized {
    fn press(self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self;
    /// For a card whose picture would cover the ring: it is drawn on top. `shape`: its corners, and how far it
    /// reaches below the card.
    fn press_card(self, id: impl Into<ElementId>, shape: (f32, f32), window: &mut Window, cx: &mut App, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self;
}
impl Press for Stateful<Div> {
    fn press(self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.tab_index(0)
            // Drawn inside, so nothing moves.
            .focus_visible(|s| s.shadow(vec![BoxShadow { color: crate::theme::hsla(white(0.9)), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: true }]))
            // The key is this control's alone: not the clip's, not the page's.
            .on_key_down(|e, _, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                }
            })
            .reached()
            .on_click(f)
    }
    fn press_card(self, id: impl Into<ElementId>, shape: (f32, f32), window: &mut Window, cx: &mut App, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        let focus = window.use_keyed_state((id.into(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        let ring = focus.is_focused(window) && window.last_input_was_keyboard();
        self.track_focus(&focus)
            .when(ring, |d| d.child(div().absolute().top_0().left_0().right_0().bottom(px(-shape.1)).rounded(px(shape.0)).border_2().border_color(white(0.9))))
            .press(f)
            .focus_visible(|s| s)
    }
}

/// Comes into sight when Tab goes to it or to the text field in it.
pub trait Reached: InteractiveElement + ParentElement + Sized {
    fn reached(self) -> Self {
        let at = Rc::new(Cell::new(None));
        let seen = at.clone();
        let d = self.on_key_up(move |e, _, _| {
            if e.keystroke.key == "tab" && REVEAL.get().is_none() {
                REVEAL.set(at.get());
                #[cfg(feature = "shots")]
                REACHED.set(at.get());
            }
        });
        if TABBED.get() { d.child(canvas(move |b, _, _| seen.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full()) } else { d }
    }
}
impl<T: InteractiveElement + ParentElement> Reached for T {}

/// A Phosphor icon: `icon("storefront-fill", 20.0, INK)`.
pub fn icon(name: &'static str, size: f32, color: Rgba) -> Svg {
    svg().path(format!("icons/{name}.svg")).size(px(size)).flex_none().text_color(color)
}

pub fn dot(size: f32, color: Rgba) -> Div {
    div().size(px(size)).flex_none().rounded_full().bg(color)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Default,
    Primary,
    Danger,
    Ghost,
}

/// The pill button.
#[derive(IntoElement)]
pub struct Btn {
    id: ElementId,
    label: SharedString,
    icon: Option<(&'static str, f32)>,
    /// The icon behind the words instead of before them.
    after: bool,
    tone: Tone,
    small: bool,
    disabled: bool,
    tip: Option<SharedString>,
    on_click: Option<Click>,
}

pub fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Btn {
    Btn { id: id.into(), label: label.into(), icon: None, after: false, tone: Tone::Default, small: false, disabled: false, tip: None, on_click: None }
}

impl Btn {
    pub fn tone(self, tone: Tone) -> Self {
        Self { tone, ..self }
    }
    pub fn icon(self, name: &'static str, size: f32) -> Self {
        Self { icon: Some((name, size)), ..self }
    }
    pub fn icon_after(self, name: &'static str, size: f32) -> Self {
        Self { icon: Some((name, size)), after: true, ..self }
    }
    pub fn small(self) -> Self {
        Self { small: true, ..self }
    }
    /// Shown when the pointer rests on it, also while it can't be pressed.
    pub fn tip(self, tip: impl Into<SharedString>) -> Self {
        Self { tip: Some(tip.into()), ..self }
    }
    pub fn disabled(self, disabled: bool) -> Self {
        Self { disabled, ..self }
    }
    pub fn on_click(self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { on_click: Some(Rc::new(f)), ..self }
    }
}

impl RenderOnce for Btn {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (bg, over, fg) = match self.tone {
            Tone::Default => (white(0.1), white(0.16), INK),
            Tone::Primary => (WHITE, white(0.9), BLACK),
            Tone::Danger => (alpha(LOSS, 0.14), alpha(LOSS, 0.22), LOSS),
            Tone::Ghost => (CLEAR, white(0.06), MUTED),
        };
        let ghost = self.tone == Tone::Ghost;
        let glyph = self.icon.map(|(name, size)| move || icon(name, size, fg));
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .h(px(if self.small { 32.0 } else { 36.0 }))
            .px(px(if self.small { 14.0 } else { 16.0 }))
            .rounded_full()
            .t_sm()
            .medium()
            .whitespace_nowrap()
            .bg(bg)
            .text_color(fg)
            .border_2()
            .border_color(CLEAR)
            .children(glyph.filter(|_| !self.after).map(|g| g()))
            .when(!self.label.is_empty(), |d| d.child(self.label))
            .children(glyph.filter(|_| self.after).map(|g| g()))
            .when_some(self.tip, |d, t| d.tooltip(tooltip(t)))
            .map(|d| match self.on_click.filter(|_| !self.disabled) {
                Some(f) => d.hover(move |s| if ghost { s.bg(over).text_color(INK) } else { s.bg(over) }).active(|s| s.opacity(0.8)).press(move |_, w, cx| f(w, cx)),
                None => d.opacity(0.4),
            })
    }
}

/// A round icon button.
pub fn round_button(id: impl Into<ElementId>, name: &'static str, size: f32, tip: &'static str, on: Option<Click>) -> Stateful<Div> {
    div().id(id.into()).flex().flex_none().size(px(36.0)).items_center().justify_center().rounded_full().bg(white(0.08)).child(icon(name, size, INK)).tooltip(tooltip(tip)).map(|d| match on {
        Some(f) => d.hover(|s| s.bg(white(0.14))).active(|s| s.opacity(0.8)).press(move |_, w, cx| f(w, cx)),
        None => d.opacity(0.4),
    })
}

pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

struct Tip(SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().pt(px(14.0)).child(div().max_w(px(320.0)).px(px(10.0)).py(px(6.0)).rounded(px(10.0)).bg(MENU).border_1().border_color(white(0.1)).t_xs().text_color(INK).child(self.0.clone()))
    }
}

fn text_width(text: &str, size: f32, window: &Window) -> f32 {
    let font = Font { weight: FontWeight::MEDIUM, ..font("SV Sans") };
    let run = TextRun { len: text.len(), font, color: crate::theme::hsla(INK), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(text.to_owned().into(), px(size), &[run], None).width)
}

/// The sliding-thumb control: the thumb travels between options instead of recolouring them.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    options: Vec<SharedString>,
    selected: usize,
    small: bool,
    tiny: bool,
    /// The option that isn't finished.
    beta: Option<usize>,
    on_change: Rc<dyn Fn(usize, &mut Window, &mut App)>,
}

pub fn segmented(id: impl Into<ElementId>, options: impl IntoIterator<Item = impl Into<SharedString>>, selected: usize, on_change: impl Fn(usize, &mut Window, &mut App) + 'static) -> Segmented {
    Segmented { id: id.into(), options: options.into_iter().map(Into::into).collect(), selected, small: false, tiny: false, beta: None, on_change: Rc::new(on_change) }
}

impl Segmented {
    pub fn small(self) -> Self {
        Self { small: true, ..self }
    }
    /// Puts the "Beta" mark on one option.
    pub fn beta(self, option: usize) -> Self {
        Self { beta: Some(option), ..self }
    }
    /// For the sidebar.
    pub fn tiny(self) -> Self {
        Self { tiny: true, ..self }
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (pad, letters, h) = match (self.tiny, self.small) {
            (true, _) => (10.0, 12.0, 28.0),
            (_, true) => (14.0, 13.0, 32.0),
            _ => (14.0, 13.0, 36.0),
        };
        let mark = text_width("BETA", 10.0, window).ceil() + 12.0 + 6.0;
        let widths: Vec<f32> = self.options.iter().enumerate().map(|(i, o)| (text_width(o, letters, window) + pad * 2.0 + if self.beta == Some(i) { mark } else { 0.0 }).ceil()).collect();
        let x: f32 = widths.iter().take(self.selected).sum();
        let [x, w] = glide((self.id.clone(), "thumb"), [x, widths.get(self.selected).copied().unwrap_or_default()], 320, window, cx);
        let group = self.id.clone();
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .relative()
            .h(px(h))
            .p(px(3.0))
            .rounded_full()
            .bg(white(0.08))
            .child(div().absolute().top(px(3.0)).left(px(3.0 + x)).w(px(w)).h(px(h - 6.0)).rounded_full().bg(white(0.16)))
            .children(self.options.into_iter().enumerate().map(|(i, label)| {
                let (on, f) = (i == self.selected, self.on_change.clone());
                div()
                    .id((group.clone(), i.to_string()))
                    .relative()
                    .flex()
                    .w(px(widths[i]))
                    .items_center()
                    .justify_center()
                    .body(letters, 18.0)
                    .medium()
                    .whitespace_nowrap()
                    .text_color(if on { INK } else { MUTED })
                    .when(!on, |d| d.hover(|s| s.text_color(INK)))
                    .child(label)
                    .when(self.beta == Some(i), |d| d.child(beta_mark().ml(px(6.0))))
                    .rounded_full()
                    .press(move |_, w, cx| f(i, w, cx))
            }))
    }
}

/// The small yellow mark on things that aren't finished.
pub fn beta_mark() -> Div {
    div().flex_none().rounded_full().bg(alpha(WARN, 0.16)).px(px(6.0)).py(px(1.0)).body(10.0, 14.0).semibold().text_color(WARN).child("Beta")
}

/// Built from the unofficial docs and never run against the live game.
pub fn unverified(why: &'static str) -> Stateful<Div> {
    div().id("unverified").flex_none().rounded_full().bg(alpha(WARN, 0.12)).px(px(10.0)).py(px(4.0)).t_2xs().semibold().text_color(WARN).child("Unverified").tooltip(tooltip(why))
}

/// The iOS-style switch with its label.
pub fn toggle(
    id: &'static str,
    on: bool,
    label: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let hint: SharedString = hint.into();
    let [t] = glide((ElementId::from(id), "knob"), [f32::from(u8::from(on))], 320, window, cx);
    let track = Rgba { r: 1.0 + (WIN.r - 1.0) * t, g: 1.0 + (WIN.g - 1.0) * t, b: 1.0 + (WIN.b - 1.0) * t, a: 0.16 + 0.84 * t };
    div()
        .id(id)
        .flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(24.0))
        .py(px(14.0))
        .child(div().min_w_0().child(div().t_base().text_color(INK).child(label.into())).when(!hint.is_empty(), |d| d.child(div().mt(px(2.0)).t_sm().text_color(MUTED).child(hint))))
        .child(div().relative().flex_none().w(px(44.0)).h(px(26.0)).rounded_full().bg(track).child(div().absolute().top(px(2.0)).left(px(2.0 + 18.0 * t)).size(px(22.0)).rounded_full().bg(WHITE)))
        .rounded(px(8.0))
        .press(move |_, w, cx| change(!on, w, cx))
        .into_any_element()
}

pub fn panel() -> Div {
    div().rounded(px(20.0)).bg(SURFACE).border_1().border_color(white(0.07))
}

/// Rows of a panel with a hairline between them.
pub fn rows(children: impl IntoIterator<Item = AnyElement>) -> Div {
    panel().px(px(24.0)).children(children.into_iter().enumerate().map(|(i, c)| div().when(i > 0, |d| d.border_t_1().border_color(white(0.06))).child(c)))
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div().mb(px(12.0)).px(px(4.0)).t_head(16.0).text_color(INK).child(text.into())
}

/// A boxed explanation; its first words stand out.
pub fn note(lead: &str, rest: &str) -> Div {
    let text = StyledText::new(format!("{lead}{rest}")).with_highlights([(0..lead.len(), HighlightStyle { color: Some(crate::theme::hsla(INK)), ..Default::default() })]);
    div().rounded(px(28.0)).bg(white(0.05)).px(px(16.0)).py(px(12.0)).t_sm().text_color(MUTED).child(text)
}

pub fn error_note(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(12.0))
        .rounded(px(28.0))
        .bg(alpha(LOSS, 0.1))
        .px(px(16.0))
        .py(px(12.0))
        .t_sm()
        .text_color(alpha(INK, 0.9))
        .child(icon("warning-circle-fill", 18.0, LOSS))
        .child(div().min_w_0().child(text.into()))
}

/// A placeholder that breathes while something loads.
pub fn skeleton(id: impl Into<ElementId>, radius: f32) -> impl IntoElement {
    div()
        .rounded(px(radius))
        .bg(white(0.05))
        .size_full()
        .with_animation(id, Animation::new(std::time::Duration::from_millis(1600)).repeat_synced().with_max_fps(30.0), |d, t| d.opacity(0.6 + 0.4 * (t * std::f32::consts::TAU).cos().abs()))
}

/// The first of `sources` that is a real picture, filling the parent box of `width` x `height`.
pub fn art(sources: &[String], width: f32, height: f32, look: Look, radius: f32, grow: f32, lift: f32, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    for s in sources {
        match picture(s, px(width), px(height), look, window, cx) {
            Picture::Missing => {}
            Picture::Loading => return None,
            Picture::Ready(d) => {
                let o = d.opacity(window, cx);
                return Some(div().absolute().size_full().opacity(o).child(d.element(px(radius), grow, lift)).into_any_element());
            }
        }
    }
    None
}

/// A picture that fills the top of a card or dialog with round corners.
pub fn art_on_top(source: &str, width: f32, height: f32, radius: f32, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let Picture::Ready(d) = picture(source, px(width), px(height), Look::Cover, window, cx) else { return None };
    let o = d.opacity(window, cx);
    let corners = Corners { top_left: px(radius), top_right: px(radius), ..Default::default() };
    Some(div().absolute().size_full().opacity(o).child(d.element_in(corners, 1.0, 0.0)).into_any_element())
}

/// The same without its colours.
pub fn art_gray(source: &str, width: f32, height: f32, look: Look, radius: f32, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let Picture::Ready(d) = picture(source, px(width), px(height), look, window, cx) else { return None };
    let o = d.opacity(window, cx);
    Some(div().absolute().size_full().opacity(o).child(d.gray().element(px(radius), 1.0, 0.0)).into_any_element())
}

pub fn glow(width: f32, height: f32, fill: Rgba, color: Rgba, stage: bool, radius: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    light(px(width), px(height), bytes(fill), bytes(color), stage, window, cx).element(px(radius), 1.0, 0.0).into_any_element()
}

pub fn owned_mark(size: f32) -> Div {
    div().flex().flex_none().size(px(size)).items_center().justify_center().rounded_full().bg(WIN).child(icon("check-bold", size * 0.6, BLACK))
}

/// Known price, approximation (≈, muted), where it comes from, or why there is none.
pub fn price_tag(q: Option<&PriceQuote>, size: f32) -> Div {
    let d = describe_quote(q);
    match q {
        Some(PriceQuote::Exact { .. } | PriceQuote::Approx { .. }) => {
            let color = if matches!(q, Some(PriceQuote::Approx { .. })) { MUTED } else { INK };
            div()
                .flex()
                .items_end()
                .gap(px(4.0))
                .whitespace_nowrap()
                .child(div().t_num(size).text_color(color).child(d.primary))
                .children(d.secondary.map(|s| div().mb(beside(size, 11.0, 14.0)).t_2xs().semibold().text_color(FAINT).child(s)))
        }
        // Tiles are narrow: say the kind ("Battle Pass"); the sheet spells it out.
        _ => div().whitespace_nowrap().t_sm().medium().text_color(MUTED).child(d.short.filter(|_| size < 20.0).map_or(d.primary, Into::into)),
    }
}

/// One choice in a menu.
pub struct Row {
    pub label: SharedString,
    pub hint: Option<SharedString>,
    /// Chosen now.
    pub on: bool,
    pub pick: Click,
}

enum Inside {
    Any(AnyElement),
    Rows(Vec<Row>),
}

/// What opens under a button. It has the keyboard while it is there: Escape closes it, and in a list of choices the
/// arrows, Home, End and Enter pick one.
#[derive(IntoElement)]
pub struct Menu {
    width: f32,
    max_height: f32,
    opened: Instant,
    dismiss: Click,
    inside: Inside,
}

pub fn menu(width: f32, max_height: f32, opened: Instant, dismiss: impl Fn(&mut Window, &mut App) + 'static, body: impl IntoElement) -> Menu {
    Menu { width, max_height, opened, dismiss: click(dismiss), inside: Inside::Any(body.into_any_element()) }
}

pub fn menu_of(width: f32, max_height: f32, opened: Instant, dismiss: impl Fn(&mut Window, &mut App) + 'static, rows: Vec<Row>) -> Menu {
    Menu { width, max_height, opened, dismiss: click(dismiss), inside: Inside::Rows(rows) }
}

/// Who had the keyboard before a menu took it. It goes back there once the menu is gone (`Shell`).
#[derive(Default)]
pub struct BeforeMenu(pub Option<FocusHandle>);
impl Global for BeforeMenu {}

const ROW: f32 = 34.0;

struct Keys {
    focus: FocusHandle,
    opened: Option<Instant>,
    /// The row the arrows are on.
    at: usize,
    scroll: (ScrollHandle, crate::rail::Pull),
}

/// Where a key leads in a list of `n`.
fn moves(key: &str, at: usize, n: usize) -> Option<usize> {
    Some(match key {
        "down" => (at + 1).min(n - 1),
        "up" => at.saturating_sub(1),
        "home" => 0,
        "end" => n - 1,
        _ => return None,
    })
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state("menu-keys", cx, |_, cx| Keys { focus: cx.focus_handle(), opened: None, at: 0, scroll: Default::default() });
        let room = self.max_height - 2.0;
        // Keeps this row in sight.
        let reach = move |s: &ScrollHandle, i: usize| {
            let (top, y) = (-f32::from(s.offset().y), 6.0 + i as f32 * ROW);
            let to = top.min(y - 6.0).max(y + ROW + 6.0 - room);
            s.set_offset(point(px(0.0), px(-to.max(0.0))));
        };
        if state.read(cx).opened != Some(self.opened) {
            let before = window.focused(cx);
            cx.default_global::<BeforeMenu>().0 = before;
            let start = if let Inside::Rows(r) = &self.inside { r.iter().position(|r| r.on).unwrap_or(0) } else { 0 };
            let focus = state.update(cx, |s, _| {
                (s.opened, s.at, s.scroll) = (Some(self.opened), start, Default::default());
                reach(&s.scroll.0, start);
                s.focus.clone()
            });
            focus.focus(window, cx);
        }
        let (focus, at, scroll) = {
            let s = state.read(cx);
            (s.focus.clone(), s.at, s.scroll.clone())
        };
        let picks: Vec<Click> = if let Inside::Rows(r) = &self.inside { r.iter().map(|r| r.pick.clone()).collect() } else { Vec::new() };
        let away = self.dismiss.clone();
        let keys = move |e: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let key = e.keystroke.key.as_str();
            if key == "escape" {
                cx.stop_propagation();
                return away(window, cx);
            }
            if picks.is_empty() || e.keystroke.modifiers.modified() {
                return;
            }
            let at = state.read(cx).at.min(picks.len() - 1);
            if let Some(to) = moves(key, at, picks.len()) {
                cx.stop_propagation();
                state.update(cx, |s, cx| {
                    s.at = to;
                    reach(&s.scroll.0, to);
                    cx.notify();
                });
            } else if matches!(key, "enter" | "space") {
                cx.stop_propagation();
                picks[at](window, cx);
            }
        };
        let body = match self.inside {
            Inside::Any(b) => b,
            Inside::Rows(rows) => div().children(rows.into_iter().enumerate().map(|(i, r)| menu_row(i, r, i == at))).into_any_element(),
        };
        let t = entered(self.opened, 180, ease_out, window, cx);
        let dismiss = self.dismiss;
        // The empty box is what sits below the button: a floating menu by itself starts where its row does.
        div().size_0().child(
            deferred(
                anchored().snap_to_window_with_margin(px(8.0)).child(
                    div().pt(px(8.0 - 4.0 * (1.0 - t))).opacity(t).child(
                        div()
                            .id("menu")
                            .track_focus(&focus)
                            .on_key_down(keys)
                            .occlude()
                            .w(px(self.width))
                            .overflow_hidden()
                            .rounded(px(28.0))
                            .bg(MENU)
                            .border_1()
                            .border_color(white(0.1))
                            .shadow(vec![BoxShadow { color: crate::theme::hsla(alpha(BLACK, 0.9)), offset: point(px(0.0), px(24.0)), blur_radius: px(60.0), spread_radius: px(-12.0), inset: false }])
                            .on_mouse_down_out(move |_, w, cx| dismiss(w, cx))
                            .child(crate::rail::rolling("menu-list", div().p(px(6.0)).child(body)).max_height(px(room)).kept(scroll)),
                    ),
                ),
            )
            .with_priority(2),
        )
    }
}

fn menu_row(i: usize, r: Row, under: bool) -> impl IntoElement {
    div()
        .id(("choice", i))
        .flex()
        .w_full()
        .h(px(ROW))
        .items_center()
        .gap(px(8.0))
        .rounded(px(22.0))
        .px(px(12.0))
        .t_sm()
        .text_color(INK)
        .when(under, |d| d.bg(white(0.1)))
        .hover(|s| s.bg(white(0.1)))
        .child(div().flex_1().min_w_0().truncate().child(r.label))
        .children(r.hint.map(|h| div().t_xs().tabular().text_color(FAINT).child(h)))
        .when(r.on, |d| d.child(icon("check-bold", 14.0, INK)))
        .on_click(move |_, w, cx| (r.pick)(w, cx))
}

/// The button a menu hangs from.
pub fn menu_button(id: &'static str, label: impl Into<SharedString>, open: bool, on: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .h(px(36.0))
        .items_center()
        .gap(px(8.0))
        .rounded_full()
        .bg(white(if open { 0.14 } else { 0.08 }))
        .pl(px(14.0))
        .pr(px(10.0))
        .t_sm()
        .medium()
        .text_color(INK)
        .hover(|s| s.bg(white(0.12)))
        .child(div().flex_1().whitespace_nowrap().child(label.into()))
        .child(icon("caret-down-bold", 13.0, MUTED).with_transformation(Transformation::rotate(radians(if open { std::f32::consts::PI } else { 0.0 }))))
        .press(move |_, w, cx| on(w, cx))
}

/// A button with the choices hanging under it. `open`: since when they show.
pub struct Select {
    pub id: &'static str,
    pub label: SharedString,
    pub width: f32,
    pub open: Option<Instant>,
    /// Name, small print, chosen, and what picking it does.
    pub options: Vec<(SharedString, Option<SharedString>, bool, Click)>,
}

impl Select {
    pub fn show(self, toggle: impl Fn(&mut Window, &mut App) + 'static, close: impl Fn(&mut Window, &mut App) + 'static) -> Div {
        self.show_as(0.0, 36.0, toggle, close)
    }
    /// With a button at least `wide` and this high.
    pub fn show_as(self, wide: f32, height: f32, toggle: impl Fn(&mut Window, &mut App) + 'static, close: impl Fn(&mut Window, &mut App) + 'static) -> Div {
        let open = self.open.is_some();
        // The click that closes it must not reach the list's own "clicked elsewhere".
        let button = menu_button(self.id, self.label, open, toggle).min_w(px(wide)).h(px(height)).when(open, |d| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
        let list = self.open.map(|at| {
            let rows = self.options.into_iter().map(|(label, hint, on, pick)| Row { label, hint, on, pick }).collect();
            menu_of(self.width, 330.0, at, close, rows)
        });
        div().flex().flex_col().flex_none().child(button).children(list)
    }
}

/// A picture in a rounded box: agents, cards. Empty while it loads.
pub fn face(icon: Option<&String>, size: f32, radius: f32, window: &mut Window, cx: &mut App) -> Div {
    let picture = icon.and_then(|i| art(std::slice::from_ref(i), size, size, Look::Cover, radius, 1.0, 0.0, window, cx));
    div().relative().size(px(size)).flex_none().rounded(px(radius)).bg(white(0.05)).children(picture)
}

/// A rank's icon; an empty ring without one.
pub fn rank_icon(icon: Option<&String>, size: f32, window: &mut Window, cx: &mut App) -> Div {
    let picture = icon.and_then(|i| art(std::slice::from_ref(i), size, size, Look::Contain, 0.0, 1.0, 0.0, window, cx));
    div().relative().size(px(size)).flex_none().when(icon.is_none(), |d| d.rounded_full().border_1().border_color(white(0.15))).children(picture)
}

/// A rank's icon and name.
pub fn rank_badge(rank: Option<&sv_shared::live::Rank>, window: &mut Window, cx: &mut App) -> Div {
    match rank.filter(|r| r.tier > 2) {
        None => div().t_xs().text_color(FAINT).child("Unranked"),
        Some(r) => div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.0))
            .child(rank_icon(r.icon.as_ref(), 24.0, window, cx))
            .child(div().truncate().t_sm().medium().text_color(alpha(INK, 0.9)).child(r.name.clone())),
    }
}

/// "DIAMOND 1" -> "Diamond 1".
pub fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect()).unwrap_or_default()
}

/// The same with a larger number, for the facts at the top of a settings tab.
pub fn big_stat(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    div().min_w_0().flex_1().child(div().t_2xs().text_color(FAINT).child(label.into())).child(div().t_num(20.0).line_height(px(26.0)).text_color(INK).child(value.into()))
}

/// Small label over a number.
pub fn stat(label: impl Into<SharedString>, value: impl Into<SharedString>, color: Rgba) -> Div {
    div().min_w_0().child(div().t_2xs().text_color(FAINT).child(label.into())).child(div().mt(px(2.0)).t_num(15.0).text_color(color).child(value.into()))
}

/// The column on the right of a page, and the room beside it.
pub fn side_column(window: &Window) -> (f32, f32) {
    let win = f32::from(window.viewport_size().width);
    ((win * 0.26).clamp(280.0, 340.0).floor(), if win >= 1280.0 { 20.0 } else { 16.0 })
}

/// How wide a page's content is: at most `max`, with room on both sides.
pub fn page_width(scroll: &Scroller, max: f32, window: &Window) -> (f32, f32) {
    let (view, win) = (f32::from(scroll.view().size.width), window.viewport_size().width);
    let full = if view > 0.0 { view } else { f32::from(win) - if win >= px(1280.0) { 236.0 } else { 204.0 } };
    let pad = if win >= px(1280.0) { 32.0 } else { 24.0 };
    ((full - GUTTER).min(max) - pad * 2.0, pad)
}

/// A screen's scrolling page. `of` is where the screen keeps its scroller.
pub fn page<V: Render>(id: &'static str, scroll: &Scroller, of: fn(&mut V) -> &mut Scroller, max: f32, body: impl IntoElement, window: &Window, cx: &mut Context<V>) -> Div {
    let (width, pad) = page_width(scroll, max, window);
    let bar = scroll.bar();
    let wheel = cx.listener(move |s: &mut V, e: &ScrollEvent, _, cx| {
        if of(s).wheel(e) {
            crate::preview::scrolled(cx.entity_id(), cx);
            cx.stop_propagation();
            cx.notify();
        }
    });
    let tabbed = cx.listener(move |s: &mut V, e: &KeyUpEvent, _, cx| {
        if of(s).reveal(e) {
            cx.notify();
        }
    });
    let inner = div().w(px(width + pad * 2.0)).mx_auto().px(px(pad)).py(px(28.0)).child(body);
    div()
        .relative()
        .size_full()
        .child(div().id(id).size_full().overflow_y_scroll().track_scroll(&scroll.handle).child(div().on_scroll(wheel).on_key_up(tabbed).pr(px(GUTTER)).child(inner)))
        .children(bar)
}

/// A page's title with something on its right.
pub fn page_head(title: impl Into<SharedString>, window: &Window) -> Div {
    div().mb(px(24.0)).flex().items_end().justify_between().gap(px(24.0)).child(div().t_page(window.viewport_size().width).text_color(INK).child(title.into()))
}

/// A thin progress bar.
pub fn bar(value: f64, max: f64, height: f32, color: Rgba) -> Div {
    let part = if max > 0.0 { (value / max).clamp(0.0, 1.0) } else { 0.0 };
    div().w_full().h(px(height)).rounded_full().bg(white(0.1)).child(div().h_full().w(relative(part as f32)).rounded_full().bg(color))
}

/// "5m ago"
pub fn ago(t: i64, now: i64) -> String {
    match (now - t).max(0) / 1000 {
        s @ 0..60 => format!("{s}s ago"),
        s @ 60..3600 => format!("{}m ago", s / 60),
        s @ 3600..86_400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}

/// Shown from the last time, until Riot answers.
pub fn saved_note(at: i64, now: i64) -> Div {
    div().t_xs().text_color(WARN).child(format!("Saved copy, {}", sv_shared::format::cache_label(Some(at), now).to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::moves;

    #[test]
    fn the_arrows_stop_at_both_ends_of_a_list() {
        assert_eq!([("down", 0), ("down", 2), ("up", 0), ("end", 0), ("home", 2)].map(|(k, at)| moves(k, at, 3)), [Some(1), Some(2), Some(0), Some(2), Some(0)]);
        assert_eq!(moves("a", 1, 3), None);
    }
}
