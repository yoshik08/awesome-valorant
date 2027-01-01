//! Ctrl+K (`components/CommandPalette.tsx`): screens and their tabs, a Name#Tag to open, and any skin.

use crate::backend::{Level, Model};
use crate::motion::{ease_drawer, entered};
use crate::shell::{OpenSkin, Shell, SkinContext, View};
use crate::store::Tab;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::{preview, settings, thumb};
use gpui_kit::base::FocusTrapElement;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Instant;

/// Where a row goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To {
    View(View),
    Store(Tab),
    Hub(usize),
    MyLineups,
    Settings(usize),
}

const NAVS: &[(&str, &str, To)] = &[
    ("Live", "Go to", To::View(View::Live)),
    ("Store", "Go to", To::View(View::Store)),
    ("Collection", "Go to", To::View(View::Collection)),
    ("Loadout", "Go to", To::View(View::Loadout)),
    ("Missions", "Go to", To::View(View::Missions)),
    ("Mastery", "Go to", To::View(View::Mastery)),
    ("Career", "Go to", To::View(View::Career)),
    ("MMR", "Go to", To::View(View::Mmr)),
    ("Party", "Go to", To::View(View::Party)),
    ("Hub", "Go to", To::View(View::Hub)),
    ("Lineups", "Go to", To::View(View::Lineups)),
    ("Replays", "Go to", To::View(View::Replays)),
    ("Clips", "Go to", To::View(View::Clips)),
    ("Settings", "Go to", To::Settings(settings::GENERAL)),
    ("Profiles & match history", "Career", To::View(View::Career)),
    ("Night Market", "Store", To::Store(Tab::Night)),
    ("Bundles", "Store", To::Store(Tab::Bundles)),
    ("Past bundles", "Store", To::Store(Tab::Past)),
    ("Store history", "Store", To::Store(Tab::History)),
    ("Spending & account value", "Store", To::Store(Tab::Spending)),
    ("Friends", "Hub", To::Hub(0)),
    ("Leaderboard", "Hub", To::Hub(1)),
    ("Agents", "Hub", To::Hub(2)),
    ("Maps", "Hub", To::Hub(3)),
    ("Weapons", "Hub", To::Hub(4)),
    ("My lineups", "Lineups", To::MyLineups),
    ("Overlays (map, side, ranks)", "Settings", To::Settings(settings::OVERLAYS)),
    ("Clips (what is saved, key, quality)", "Settings", To::Settings(settings::CLIPS)),
    ("Offline cache", "Settings", To::Settings(settings::GENERAL)),
    ("Accounts", "Settings", To::Settings(settings::ACCOUNTS)),
    ("Data & Recovery (vault, backup)", "Settings", To::Settings(settings::DATA)),
    ("Network (store proxy)", "Settings", To::Settings(settings::NETWORK)),
    ("Performance (lightweight mode)", "Settings", To::Settings(settings::PERFORMANCE)),
    ("Stretch", "Settings", To::Settings(settings::STRETCH)),
    ("Boost", "Settings", To::Settings(settings::BOOST)),
    ("Diagnostics", "Settings", To::Settings(settings::DIAGNOSTICS)),
];

#[derive(Clone, PartialEq)]
enum Row {
    Profile(String),
    Mmr(String),
    Nav(usize),
    /// Index in the catalog.
    Skin(usize),
}

const MOST_SKINS: usize = 30;

pub struct Palette {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    input: Entity<InputState>,
    rows: Vec<Row>,
    at: usize,
    since: Instant,
    scroll: ScrollHandle,
    _subs: [Subscription; 1],
}

fn is_riot_id(q: &str) -> bool {
    q.split_once('#').is_some_and(|(n, t)| !n.is_empty() && !t.is_empty())
}

fn hits(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    words.iter().all(|w| text.contains(w))
}

impl Palette {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Go to a screen, type Name#Tag, or search a skin"));
        let subs = [cx.subscribe_in(&input, window, |s, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => s.find(cx),
            InputEvent::PressEnter { .. } => s.open(s.at, window, cx),
            _ => {}
        })];
        let mut p = Self { model, shell, input, rows: Vec::new(), at: 0, since: Instant::now(), scroll: ScrollHandle::default(), _subs: subs };
        p.find(cx);
        p
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |i, cx| i.focus(window, cx));
    }

    #[cfg(feature = "shots")]
    pub fn set(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_value(text.to_owned(), window, cx));
        self.find(cx);
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let q = self.input.read(cx).value().trim().to_owned();
        let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_owned).collect();
        self.rows.clear();
        if is_riot_id(&q) {
            self.rows.extend([Row::Profile(q.clone()), Row::Mmr(q.clone())]);
        }
        self.rows.extend(NAVS.iter().enumerate().filter(|(_, n)| hits(&format!("{} {}", n.0, n.1), &words)).map(|(i, _)| Row::Nav(i)));
        if q.chars().count() >= 2 {
            let c = &self.model.read(cx).catalog;
            self.rows.extend(c.skins.iter().enumerate().filter(|(_, s)| hits(&s.name, &words)).take(MOST_SKINS).map(|(i, _)| Row::Skin(i)));
        }
        self.at = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        self.at = self.at.saturating_add_signed(by).min(self.rows.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.at);
        cx.notify();
    }

    pub fn open(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(i).cloned() else { return };
        let (model, shell) = (self.model.clone(), self.shell.clone());
        let skin = |i: usize, cx: &App| model.read(cx).catalog.skins.get(i).map(|s| s.id.clone());
        let skin = if let Row::Skin(i) = row { skin(i, cx) } else { None };
        // The palette is gone before what it opens looks at the window's focus.
        window.defer(cx, move |window, cx| {
            _ = shell.update(cx, |s, cx| {
                s.close_palette(window, cx);
                match row {
                    Row::Nav(i) => s.jump(NAVS[i].2, cx),
                    Row::Skin(_) => {
                        if let Some(skin) = skin {
                            s.open_skin(OpenSkin { skin, ctx: SkinContext::default() }, window, cx);
                        }
                    }
                    Row::Profile(q) => find_player(&model, q, false, cx),
                    Row::Mmr(q) => find_player(&model, q, true, cx),
                }
            });
        });
    }
}

/// Asks Riot who this is, then opens their Career or MMR.
fn find_player(model: &Entity<Model>, q: String, mmr: bool, cx: &mut Context<Shell>) {
    let b = model.read(cx).backend.clone();
    let job = b.rt.spawn({
        let b = b.clone();
        async move { b.career.resolve(&q).await }
    });
    cx.spawn(async move |this, cx| match job.await.unwrap_or(Err("Something went wrong. Try again.".into())) {
        Ok(who) => _ = this.update(cx, |s, cx| if mmr { s.open_mmr(who, cx) } else { s.open_player(who, cx) }),
        Err(e) => b.toast(Level::Warn, e),
    })
    .detach();
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = entered(self.since, 220, ease_drawer, window, cx);
        let v = window.viewport_size();
        let me = cx.entity();
        let catalog = self.model.read(cx).catalog.clone();
        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(k, row)| {
                let on = k == self.at;
                let (label, hint, skin): (SharedString, &str, _) = match row {
                    Row::Profile(q) => (format!("Open profile of {q}").into(), "Player", None),
                    Row::Mmr(q) => (format!("Estimated MMR of {q}").into(), "Player", None),
                    Row::Nav(i) => (NAVS[*i].0.into(), NAVS[*i].1, None),
                    Row::Skin(i) => catalog.skins.get(*i).map_or(("".into(), "", None), |s| (s.name.clone().into(), "Skin", Some(s))),
                };
                let id = ElementId::from(("palette", k));
                let picture = skin.map(|s| thumb::thumb(Some(&id), Some(s), None, white(0.04), (96.0, 54.0), 10.0, window, cx));
                let row = div()
                    .id(id.clone())
                    .flex()
                    .w_full()
                    .flex_none()
                    .items_center()
                    .gap(px(12.0))
                    .rounded(px(18.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .t_sm()
                    .text_color(if on { INK } else { alpha(INK, 0.85) })
                    .when(on, |d| d.bg(white(0.1)))
                    .children(picture)
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(div().flex_none().t_xs().text_color(FAINT).child(hint));
                let (over, open) = (me.clone(), me.clone());
                let row = row.on_mouse_move(move |_, _, cx| {
                    over.update(cx, |p, cx| {
                        if p.at != k {
                            p.at = k;
                            cx.notify();
                        }
                    });
                });
                thumb::previewed(row, id, skin, (96.0, 54.0), window).on_click(move |_, w, cx| open.update(cx, |p, cx| p.open(k, w, cx))).into_any_element()
            })
            .collect();
        let none = rows.is_empty();
        let inside = window.use_keyed_state("palette-inside", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let (away, keys) = (self.shell.clone(), me.clone());
        let esc = self.shell.clone();
        div()
            .id("palette-back")
            .absolute()
            .size_full()
            .occlude()
            .flex()
            .justify_center()
            .items_start()
            .pt(v.height * 0.12)
            .bg(alpha(BLACK, 0.55 * t))
            .on_click(move |_, w, cx| _ = away.update(cx, |s, cx| s.close_palette(w, cx)))
            .child(
                div()
                    .id("palette-box")
                    .occlude()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    // Before the text field sees them.
                    .capture_key_down(move |e, w, cx| match e.keystroke.key.as_str() {
                        "down" | "up" => {
                            cx.stop_propagation();
                            keys.update(cx, |p, cx| p.step(if e.keystroke.key == "down" { 1 } else { -1 }, cx));
                        }
                        "escape" => {
                            cx.stop_propagation();
                            _ = esc.update(cx, |s, cx| s.close_palette(w, cx));
                        }
                        _ => {}
                    })
                    .relative()
                    .top(px(10.0 * (1.0 - t)))
                    .opacity(t.max(0.01))
                    .w(px(620.0_f32.min(f32::from(v.width) * 0.92)))
                    .overflow_hidden()
                    .rounded(px(28.0))
                    .bg(MENU)
                    .border_1()
                    .border_color(white(0.1))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .px(px(18.0))
                            .h(px(56.0))
                            .border_b_1()
                            .border_color(white(0.08))
                            .child(icon("magnifying-glass-bold", 17.0, FAINT))
                            .child(div().flex_1().text_color(INK).child(Input::new(&self.input).text_size(px(15.0)).px_0().appearance(false)))
                            .child(div().rounded(px(8.0)).bg(white(0.08)).px(px(6.0)).py(px(2.0)).t_2xs().text_color(MUTED).child("Esc")),
                    )
                    .child(
                        div()
                            .id("palette-list")
                            .flex()
                            .flex_col()
                            .max_h(px(360.0))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .on_scroll(cx.listener(|_, _, _, cx| preview::scrolled(cx.entity_id(), cx)))
                            .p(px(6.0))
                            .children(rows)
                            .when(none, |d| d.child(div().py(px(24.0)).flex().justify_center().t_sm().text_color(MUTED).child("Nothing found."))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(16.0))
                            .border_t_1()
                            .border_color(white(0.08))
                            .px(px(18.0))
                            .py(px(8.0))
                            .t_2xs()
                            .text_color(FAINT)
                            .child("↑↓ choose · Enter open")
                            .child("Ctrl+1…0 jumps to sidebar items"),
                    )
                    .focus_trap("palette-box", &inside),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{hits, is_riot_id};

    #[test]
    fn every_word_has_to_be_there_and_a_riot_id_needs_both_halves() {
        let w = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert!(hits("Night Market Store", &w("store nig")) && !hits("Night Market", &w("night x")) && hits("anything", &[]));
        assert_eq!(["a#1", "a#", "#1", "a"].map(is_riot_id), [true, false, false, false]);
    }
}
