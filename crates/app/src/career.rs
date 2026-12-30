//! Career (`screens/Profiles.tsx`): you, or any player you open. Matches, analysis, rounds, lifetime and people you met.

use crate::backend::{Level, Model};
use crate::charts;
use crate::date_field::date_field;
use crate::load::{self, Load};
use crate::mmrchip::mmr_chip;
use crate::motion::Scroller;
use crate::pictures::Look;
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use sv_core::career::{FormView, verdict};
use sv_core::mmr::MmrView;
use sv_core::spending::ZONE;
use sv_shared::archive::iso;
use sv_shared::career::*;
use sv_shared::live::{queue_name, tracker_url};
use sv_shared::matches::Outcome;
use sv_shared::rounds::{Reason, fmt_swing, round};
use sv_shared::spending::parse_date;

const TABS: [&str; 5] = ["Matches", "Analysis", "Rounds", "Lifetime", "Recent players"];
const ROW: f32 = 57.0;
const SLOW: Duration = Duration::from_secs(6);

pub fn outcome(o: Option<Outcome>) -> Rgba {
    match o {
        Some(Outcome::Won) => WIN,
        Some(Outcome::Lost) => LOSS,
        Some(Outcome::Draw) => MUTED,
        _ => alpha(FAINT, 0.6),
    }
}

/// ≈ Tracker Score bands.
pub fn trs_tone(t: f64) -> Rgba {
    match t {
        750.0.. => WIN,
        550.0.. => INK,
        400.0.. => MUTED,
        _ => LOSS,
    }
}
pub fn swing_tone(x: f64) -> Rgba {
    if x >= 0.02 {
        WIN
    } else if x <= -0.02 {
        LOSS
    } else {
        MUTED
    }
}
pub fn rating_tone(r: f64) -> Rgba {
    if r >= 1.15 {
        WIN
    } else if r >= 0.95 {
        INK
    } else {
        LOSS
    }
}
pub fn percent(x: f64) -> String {
    format!("{}%", round(x * 100.0))
}

pub const WHAT: &str = "Round impact: every kill, death, plant and defuse is priced by how much it changed the round’s win chance (alive players, spike, buys), and shared among the players who caused it. +5% per round means a twentieth of a round won, every round. The round model starts from published data on 145 million rounds and is refitted on your recent matches. ≈ Tracker Score is an estimate from the four inputs tracker.gg says it uses (win, KAST, ACS, damage delta); its real formula is private.";

pub fn reasons<'a>(l: impl IntoIterator<Item = &'a Reason>, good: bool) -> Div {
    div().flex().flex_col().gap(px(4.0)).children(
        l.into_iter().map(|r| div().flex().gap(px(8.0)).t_sm().text_color(alpha(INK, 0.9)).child(dot(6.0, if good { WIN } else { LOSS }).mt(px(6.0))).child(div().min_w_0().child(r.text.clone()))),
    )
}

/// A Riot ID that copies itself.
pub fn riot_id(id: impl Into<ElementId>, name: Option<&(String, String)>, missing: &str, model: &Entity<Model>) -> AnyElement {
    let Some((name, tag)) = name else { return div().text_color(FAINT).child(missing.to_owned()).into_any_element() };
    let full = if tag.is_empty() { name.clone() } else { format!("{name}#{tag}") };
    let model = model.clone();
    div()
        .id(id)
        .min_w_0()
        .flex()
        .cursor_pointer()
        .hover(|s| s.underline())
        // Tab reaches it, and GPUI clicks what has the focus on Enter or Space. The margin keeps the ring from moving anything.
        .tab_index(0)
        .m(px(-1.0))
        .border_1()
        .border_color(transparent_black())
        .rounded(px(4.0))
        .focus_visible(|s| s.border_color(white(0.3)))
        // The key is the name's alone: not the row's, not the video's.
        .on_key_down(|e, _, cx| {
            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
            }
        })
        .child(div().min_w_0().truncate().child(name.clone()))
        .when(!tag.is_empty(), |d| d.child(div().flex_none().text_color(FAINT).child(format!("#{tag}"))))
        .reached()
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            crate::out::copy(full.clone(), cx);
            model.update(cx, |m, cx| m.toast(Level::Ok, format!("Copied {full}").into(), cx));
        })
        .into_any_element()
}

/// One line of a match list. Clicking it opens the match.
pub fn match_line(m: &CareerRow, shell: &WeakEntity<Shell>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let l = m.line.as_ref();
    let c = outcome(m.result());
    let number = |w: f32, t: String, c: Rgba| div().w(px(w)).flex_none().text_right().t_sm().tabular().text_color(c).child(t);
    let rr = m.rr.as_ref();
    let after = rr
        .filter(|r| r.tier_after > 0)
        .map(|r| format!(" · {}{} after", tier_name(r.tier_after as f64, false), if r.tier_after >= 3 { format!(" {} RR", r.rr_after) } else { String::new() }))
        .unwrap_or_default();
    let change = rr.map(|r| {
        let at = |t: i64, rr: i64| if t > 0 { format!("{} {rr} RR", tier_name(t as f64, false)) } else { "Unranked".into() };
        let bonus = r.perf_bonus.filter(|b| *b > 0).map(|b| format!(" · +{b} RR performance bonus")).unwrap_or_default();
        format!("{} → {}{bonus}", at(r.tier_before, r.rr_before), at(r.tier_after, r.rr_after))
    });
    let trs = l.and_then(|l| l.trs);
    let (shell, id) = (shell.clone(), m.id.clone());
    div()
        .id(ElementId::Name(format!("match-{}", m.id).into()))
        .flex()
        .h(px(ROW))
        .w_full()
        .items_center()
        .gap(px(12.0))
        .px(px(20.0))
        .border_b_1()
        .border_color(white(0.06))
        .hover(|s| s.bg(white(0.03)))
        .child(div().w(px(6.0)).h(px(32.0)).flex_none().rounded(px(1.0)).bg(c))
        .child(face(m.agent.as_ref().and_then(|a| a.1.as_ref()), 36.0, 8.0, window, cx))
        .child(div().flex_1().min_w_0().child(div().truncate().t_head(16.0).text_color(INK).child(m.map.clone())).child(div().truncate().t_xs().text_color(MUTED).child(format!(
            "{}{} · {}{after}",
            m.agent.as_ref().map(|a| format!("{} · ", a.0)).unwrap_or_default(),
            m.tag(),
            when::moment(m.start)
        ))))
        .child(number(84.0, l.map_or("–".into(), |l| format!("{}/{}/{}", l.kills, l.deaths, l.assists)), if l.is_some() { INK } else { FAINT }))
        .child(number(72.0, l.filter(|l| l.acs > 0).map_or("–".into(), |l| format!("{} ACS", l.acs)), MUTED))
        .child(number(64.0, l.and_then(|l| l.hs_pct).map_or("–".into(), |h| format!("{h}% HS")), MUTED))
        .child(
            number(64.0, rr.map_or("–".into(), |r| format!("{}{} RR", if r.rr_earned > 0 { "+" } else { "" }, r.rr_earned)), rr.map_or(FAINT, |r| if r.rr_earned >= 0 { WIN } else { LOSS }))
                .id(ElementId::Name(format!("rr-{}", m.id).into()))
                .when_some(change, |d, t| d.tooltip(tooltip(t))),
        )
        .child(
            div()
                .w(px(52.0))
                .flex_none()
                .text_right()
                .t_num(15.0)
                .text_color(if l.is_none() {
                    FAINT
                } else {
                    match m.result() {
                        Some(Outcome::Won) => WIN,
                        Some(Outcome::Lost) => LOSS,
                        _ => MUTED,
                    }
                })
                .child(l.map_or("–".into(), |l| l.score.clone())),
        )
        .child(number(52.0, trs.map_or("–".into(), |t| format!("≈{t}")), trs.map_or(FAINT, trs_tone)).id(ElementId::Name(format!("trs-{}", m.id).into())).tooltip(tooltip(
            match (trs, l.and_then(|l| l.rating)) {
                (Some(t), Some(r)) => format!("≈ Tracker Score {t} (estimate) · round-impact rating {r:.2}"),
                _ => "No round data".into(),
            },
        )))
        .press(move |_, w, cx| _ = shell.update(cx, |s, cx| s.open_match(id.clone(), w, cx)))
}

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Queue,
    Agent,
    Map,
    Result,
}

/// What was picked for a player this run.
#[derive(Clone, Default)]
struct Look2 {
    queue: Option<String>,
    tab: usize,
    filter: Filter,
}

const LOOKUPS: usize = 6;

/// `name` on top, once.
fn added(mut l: Vec<String>, name: String) -> Vec<String> {
    l.retain(|n| n.to_lowercase() != name.to_lowercase());
    l.insert(0, name);
    l.truncate(LOOKUPS);
    l
}

type People = Vec<(Encounter, Option<(String, String)>)>;

pub struct Career {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    /// Whose page: a player, or you.
    target: Option<String>,
    /// Shown for the account that was signed in then.
    owner: Option<String>,
    look: Look2,
    profile: Load<Profile>,
    /// Matches ended so far in this run, and whether the page is behind by one.
    matches: u64,
    behind: bool,
    started: Instant,
    /// Older pages: one on its way, failures in a row, and pages without a match that fits the filters.
    paging: bool,
    failures: u32,
    empty_pages: usize,
    _page: Task<()>,
    form: Load<FormView>,
    life: Load<Lifetime>,
    life_count: usize,
    people: Load<People>,
    /// Filters the players you met.
    met: Entity<InputState>,
    /// The last few players looked up here, and who was added last.
    looked: Vec<String>,
    chip: Load<MmrView>,
    menu: Option<(Pick, Instant)>,
    lookup: Entity<InputState>,
    finding: bool,
    scroll: Scroller,
    list: Rc<Cell<f32>>,
    _subs: Vec<Subscription>,
}

impl Career {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lookup = cx.new(|cx| InputState::new(window, cx).placeholder("Look up Name#TAG"));
        let subs = vec![
            cx.observe(&model, |s: &mut Self, _, cx| s.on_model(cx)),
            cx.subscribe_in(&lookup, window, |s, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.find(window, cx);
                }
            }),
        ];
        Self {
            model,
            shell,
            target: None,
            owner: None,
            look: Look2::default(),
            profile: Load::default(),
            matches: 0,
            behind: false,
            started: Instant::now(),
            paging: false,
            failures: 0,
            empty_pages: 0,
            _page: Task::ready(()),
            form: Load::default(),
            life: Load::default(),
            life_count: 20,
            people: Load::default(),
            met: cx.new(|cx| InputState::new(window, cx).placeholder("Filter")),
            looked: Vec::new(),
            chip: Load::default(),
            menu: None,
            lookup,
            finding: false,
            scroll: Scroller::default(),
            list: Rc::default(),
            _subs: subs,
        }
    }

    fn me(&self, cx: &App) -> Option<String> {
        self.model.read(cx).whose()
    }

    fn who(&self, cx: &App) -> Option<String> {
        self.target.clone().or_else(|| self.me(cx))
    }

    fn queue(&self, cx: &App) -> String {
        self.look.queue.clone().unwrap_or_else(|| career_queue(self.model.read(cx).backend.settings.text("historyQueue").as_deref()))
    }

    /// Another account, or the first one: its own page.
    fn on_model(&mut self, cx: &mut Context<Self>) {
        let me = self.me(cx);
        if me != self.owner {
            self.owner = me;
            if self.profile.v.is_some() || self.profile.busy {
                self.reset(cx);
            }
        }
        let over = self.model.read(cx).matches;
        self.behind |= std::mem::replace(&mut self.matches, over) != over && self.profile.v.is_some();
        cx.notify();
    }

    /// Called when the screen is shown. `who`: a player, or yourself.
    pub fn show(&mut self, who: Option<String>, cx: &mut Context<Self>) {
        let who = who.filter(|w| Some(w) != self.me(cx).as_ref());
        self.owner = self.me(cx);
        if who != self.target {
            self.target = who;
            self.look = Look2::default();
            return self.reset(cx);
        }
        // Again after a while: whatever was played since.
        if self.profile.v.is_none() || (!self.profile.busy && self.started.elapsed() > Duration::from_secs(60)) {
            self.load(cx);
        }
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.profile = Load::default();
        self.form = Load::default();
        self.life = Load::default();
        self.people = Load::default();
        self.chip = Load::default();
        self.life_count = 20;
        self.scroll.jump(0.0);
        self.load(cx);
        self.load_tab(cx);
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who(cx) else { return cx.notify() };
        let queue = self.queue(cx);
        self.behind = false;
        self.started = Instant::now();
        self.paging = false;
        self._page = Task::ready(());
        (self.failures, self.empty_pages) = (0, 0);
        self.profile.busy = true;
        self.profile.err = None;
        let b = self.model.read(cx).backend.clone();
        self.profile.job = load::run(
            b,
            cx,
            move |b, show| async move { b.career.open(&who, &queue, show).await },
            |s, r, cx| {
                match r {
                    Ok(p) => s.profile.v = Some(p),
                    Err(e) => {
                        s.profile.busy = false;
                        s.profile.err = e;
                        if let Some(p) = &mut s.profile.v {
                            p.waiting = 0;
                        }
                        s.maybe_more(cx);
                        s.load_chip(cx);
                    }
                }
                cx.notify();
            },
        );
        // Says that Riot is slow, once it is.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    fn load_tab(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who(cx) else { return };
        match self.look.tab {
            2 if self.form.v.is_none() && !self.form.busy => self.load_form(who, cx),
            3 if self.life.v.is_none() && !self.life.busy => self.load_life(who, cx),
            4 if self.people.v.is_none() && !self.people.busy => {
                let b = self.model.read(cx).backend.clone();
                load::into(
                    b,
                    self,
                    cx,
                    |s| &mut s.people,
                    |b, show| async move {
                        show(b.career.recent_players().await);
                        Ok(())
                    },
                );
            }
            _ => {}
        }
    }

    fn load_form(&mut self, who: String, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        load::into(b, self, cx, |s| &mut s.form, move |b, show| async move { b.career.form(&who, show).await });
    }

    fn load_life(&mut self, who: String, cx: &mut Context<Self>) {
        let (b, count) = (self.model.read(cx).backend.clone(), self.life_count);
        load::into(b, self, cx, |s| &mut s.life, move |b, show| async move { b.career.lifetime(&who, count, show).await });
    }

    /// The small "Estimated MMR" button beside a profile. It waits until the matches on screen are in.
    fn load_chip(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who(cx).filter(|_| self.chip.v.is_none() && !self.chip.busy) else { return };
        let b = self.model.read(cx).backend.clone();
        load::into(b, self, cx, |s| &mut s.chip, move |b, show| async move { b.career.estimate(&who, None, true, show).await });
    }

    fn passing(&self, cx: &App) -> Vec<CareerRow> {
        let q = self.queue(cx);
        self.profile.v.iter().flat_map(|p| &p.rows).filter(|r| self.look.filter.passes(r, &q)).cloned().collect()
    }

    /// Near the end of the list, with more to come.
    fn wants_more(&self) -> bool {
        let near = self.scroll.top() + f32::from(self.scroll.view().size.height) > self.scroll.limit() + f32::from(self.scroll.view().size.height) - 900.0;
        let ready = self.profile.v.as_ref().is_some_and(|p| p.next.is_some() && !p.done);
        near && ready && self.look.tab == 0 && !self.paging && !self.profile.busy && self.profile.err.is_none() && self.failures < 4 && self.empty_pages < 3
    }

    fn maybe_more(&mut self, cx: &mut Context<Self>) {
        if self.wants_more() {
            self.page(cx);
        }
    }

    fn page(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.profile.v.clone() else { return };
        let (queue, b) = (self.queue(cx), self.model.read(cx).backend.clone());
        self.paging = true;
        let wait = if self.failures > 0 { page_retry_ms(self.failures) } else { 0 };
        self._page = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait)).await;
            let c = b.career.clone();
            let (tx, mut rx) = unbounded();
            let job = b.rt.spawn(async move { c.more(&p, &queue, move |rows| _ = tx.unbounded_send(rows)).await });
            while let Some(mut rows) = rx.next().await {
                while let Ok(newer) = rx.try_recv() {
                    rows = newer;
                }
                _ = this.update(cx, |s, cx| {
                    if let Some(p) = &mut s.profile.v {
                        merge_rows(&mut p.rows, &rows);
                    }
                    cx.notify();
                });
            }
            let got = job.await.unwrap_or_else(|_| Err(String::new()));
            _ = this.update(cx, |s, cx| {
                s.paging = false;
                match got {
                    Ok(o) => {
                        s.failures = 0;
                        let q = s.queue(cx);
                        s.empty_pages = if o.rows.iter().any(|r| s.look.filter.passes(r, &q)) { 0 } else { s.empty_pages + 1 };
                        if let Some(p) = &mut s.profile.v {
                            merge_rows(&mut p.rows, &o.rows);
                            (p.next, p.done, p.archived, p.updates_read) = (Some(o.next), o.done, o.archived, o.updates_read);
                        }
                    }
                    Err(_) => s.failures += 1,
                }
                cx.notify();
                cx.spawn(async move |this, cx| {
                    // After the new rows are laid out.
                    cx.background_executor().timer(Duration::from_millis(60)).await;
                    _ = this.update(cx, |s, cx| s.maybe_more(cx));
                })
                .detach();
            });
        });
        cx.notify();
    }

    /// The players looked up last, newest first: `whose` keeps its own six.
    fn lookups(&self, cx: &App) -> Vec<String> {
        let all = self.model.read(cx).backend.settings.value("recentLookups").unwrap_or_default();
        let list = self.owner.as_ref().and_then(|o| all[o].as_array().cloned()).unwrap_or_default();
        list.iter().filter_map(|n| n.as_str().map(str::to_owned)).take(LOOKUPS).collect()
    }

    /// Someone else's page is open and has a name: that name goes to the top of the list.
    fn remember(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.profile.v.as_ref().filter(|p| self.target.is_some() && !p.is_me).and_then(|p| p.name.as_ref()).map(|(n, t)| format!("{n}#{t}")) else { return };
        let Some(owner) = self.owner.clone().filter(|_| self.looked.first() != Some(&name)) else { return };
        self.looked = added(self.lookups(cx), name);
        let settings = &self.model.read(cx).backend.settings;
        let mut all = settings.value("recentLookups").unwrap_or_default();
        if !all.is_object() {
            all = serde_json::json!({});
        }
        all[owner] = serde_json::json!(self.looked);
        settings.set("recentLookups", all);
    }

    /// Hangs under the look-up field while one types in it.
    fn recent(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.lookup.read(cx).focus_handle(cx).is_focused(window) {
            return None;
        }
        let q = self.lookup.read(cx).value().trim().to_lowercase();
        let rows: Vec<_> = self
            .lookups(cx)
            .into_iter()
            .filter(|n| n.to_lowercase().contains(&q))
            .enumerate()
            .map(|(i, name)| {
                div()
                    .id(("looked", i))
                    .w_full()
                    .truncate()
                    .rounded(px(18.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .t_sm()
                    .text_color(INK)
                    .hover(|s| s.bg(white(0.08)))
                    .child(name.clone())
                    // Before the field loses the keyboard, which would take this list away.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, window, cx| {
                            cx.stop_propagation();
                            s.lookup.update(cx, |i, cx| i.set_value(name.clone(), window, cx));
                            s.find(window, cx);
                        }),
                    )
            })
            .collect();
        (!rows.is_empty()).then(|| {
            div().absolute().top(px(42.0)).right_0().w_full().child(
                deferred(
                    div()
                        .occlude()
                        .w_full()
                        .rounded(px(22.0))
                        .bg(MENU)
                        .border_1()
                        .border_color(white(0.12))
                        .p(px(4.0))
                        .child(div().px(px(12.0)).pt(px(6.0)).pb(px(4.0)).t_2xs().text_color(FAINT).child("Recent"))
                        .children(rows),
                )
                .with_priority(2),
            )
        })
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.lookup.read(cx).value().trim().to_owned();
        if q.is_empty() || self.finding {
            return;
        }
        self.finding = true;
        // The list of recent ones goes with the keyboard.
        window.blur(cx);
        let b = self.model.read(cx).backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            let c = b.career.clone();
            let got = b.rt.spawn(async move { c.resolve(&q).await }).await.unwrap_or_else(|_| Err("Something went wrong. Try again.".into()));
            _ = this.update_in(cx, |s, window, cx| {
                s.finding = false;
                match got {
                    Ok(p) => {
                        s.lookup.update(cx, |i, cx| i.set_value("", window, cx));
                        let shell = s.shell.clone();
                        cx.defer(move |cx| _ = shell.update(cx, |sh, cx| sh.open_player(p, cx)));
                    }
                    Err(e) => b.toast(Level::Error, e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn set(&mut self, f: impl FnOnce(&mut Look2), cx: &mut Context<Self>) {
        let q = self.queue(cx);
        f(&mut self.look);
        self.menu = None;
        self.empty_pages = 0;
        if self.queue(cx) != q {
            // The header is the player's, whatever the queue: only the rows go.
            if let Some(p) = &mut self.profile.v {
                p.rows.clear();
                (p.next, p.done) = (None, false);
            }
            self.load(cx);
        }
        self.load_tab(cx);
        cx.notify();
    }

    #[cfg(feature = "shots")]
    pub fn newest(&self) -> Option<String> {
        self.profile.v.as_ref()?.rows.iter().find(|r| r.line.is_some()).map(|r| r.id.clone())
    }

    #[cfg(feature = "shots")]
    pub fn summary(&self) -> String {
        let p = self.profile.v.as_ref();
        format!(
            "{} rows, {} with details, busy {}, done {:?}, rank {:?}, error {:?}, form {}, lifetime {}, people {}",
            p.map_or(0, |p| p.rows.len()),
            p.map_or(0, |p| p.rows.iter().filter(|r| r.line.is_some()).count()),
            self.profile.busy,
            p.map(|p| p.done),
            p.and_then(|p| p.rank.as_ref()).map(|r| &r.name),
            self.profile.err,
            self.form.v.is_some(),
            self.life.v.is_some(),
            self.people.v.as_ref().map_or(0, Vec::len)
        )
    }

    pub fn tab(&mut self, n: usize, cx: &mut Context<Self>) {
        self.set(|l| l.tab = n, cx);
    }

    // ---------- drawing ----------

    fn header(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(p) = &self.profile.v else { return panel().h(px(188.0)).child(skeleton("career-head", 20.0)) };
        let now = self.model.read(cx).backend.time.wall_ms();
        let s = session(&p.updates, &p.rows, p.rank.as_ref().map_or(0, |r| r.tier), p.rr, when::midnight(now), now);
        let queue = self.queue(cx);
        let ranked = queue.is_empty() && p.rows.iter().any(|r| r.queue == "competitive");
        let shown: Vec<&CareerRow> = p.rows.iter().filter(|r| !ranked || r.queue == "competitive").take(10).collect();
        let lines: Vec<_> = shown.iter().filter_map(|r| r.line.as_ref()).collect();
        let f = form_of(&lines, false);
        let kd = lines.iter().map(|l| l.kills).sum::<i64>() as f64 / lines.iter().map(|l| l.deaths).sum::<i64>().max(1) as f64;
        let busy = self.profile.busy;
        let fact = |k: String, v: String, sub: String, c: Rgba| {
            div().flex_1().min_w_0().child(div().t_2xs().text_color(MUTED).child(k)).child(div().t_num(16.0).text_color(c).child(v)).child(div().t_2xs().text_color(MUTED).child(sub))
        };
        let sub: Vec<String> = [p.level.map(|l| format!("Level {l}")), p.title.clone(), p.leaderboard.map(|l| format!("Leaderboard #{l}"))].into_iter().flatten().collect();
        let rank = |id: &'static str, r: Option<&sv_shared::live::Rank>, rr: Option<i64>, window: &mut Window, cx: &mut Context<Self>| match r {
            Some(r) => div()
                .flex()
                .h(px(28.0))
                .items_center()
                .gap(px(8.0))
                .child(rank_icon(r.icon.as_ref(), 22.0, window, cx))
                .child(div().t_sm().medium().text_color(INK).child(r.name.clone()))
                .children(rr.filter(|_| r.tier >= 3).map(|n| div().t_sm().tabular().text_color(MUTED).child(format!("{n} RR"))))
                .into_any_element(),
            None if busy => div().w(px(120.0)).h(px(24.0)).child(skeleton(id, 6.0)).into_any_element(),
            None => div().t_sm().text_color(FAINT).child("–").into_any_element(),
        };
        let current = rank("rank-now", p.rank.as_ref(), Some(p.rr), window, cx);
        let peak = rank("rank-peak", p.peak.as_ref(), None, window, cx);
        let card = p.card.as_ref().and_then(|c| art(std::slice::from_ref(c), 580.0, 188.0, Look::Cover, 0.0, 1.0, 0.0, window, cx));
        let tracker = p.name.as_ref().and_then(|(n, t)| tracker_url(n, t)).map(|u| {
            div()
                .id("tracker")
                .flex()
                .h(px(28.0))
                .items_center()
                .gap(px(6.0))
                .rounded_full()
                .bg(white(0.08))
                .hover(|s| s.bg(white(0.14)))
                .px(px(10.0))
                .t_xs()
                .medium()
                .text_color(INK)
                .child("tracker.gg")
                .child(icon("arrow-square-out-bold", 12.0, INK))
                .tooltip(tooltip("Opens tracker.gg in your browser"))
                .press(move |_, _, cx| crate::out::web(&u, cx))
        });
        let chip = self.chip.v.as_ref().map(|v| {
            let icon = self.model.read(cx).backend.players.content().rank(v.solo.est_tier).and_then(|r| r.icon);
            mmr_chip(Some(v), icon, v.puuid.clone(), self.shell.clone(), window, cx)
        });
        let today = if s.games > 0 { format!("{}{} RR", if s.net > 0 { "+" } else { "" }, s.net) } else { "None".into() };
        let climb = s.win_rate.map(|w| {
            let pace = s.games_needed.map_or(", you’re not climbing right now".to_owned(), |g| format!(", about {g} games at {}", percent(w)));
            format!("At your recent average of +{:.0} per win and −{:.0} per loss{pace}.", s.avg_win, s.avg_loss)
        });
        let next = fact(
            "To next rank".into(),
            s.to_next.map_or(if p.rank.as_ref().is_some_and(|r| r.tier >= 24) { "Immortal+".into() } else { "–".to_owned() }, |n| format!("{n} RR")),
            s.wins_needed.map(|w| format!("≈ {w} win{}", if w == 1 { "" } else { "s" })).unwrap_or_default(),
            INK,
        );
        panel()
            .relative()
            .overflow_hidden()
            .child(div().absolute().top_0().bottom_0().right_0().w(px(580.0)).opacity(0.25).children(card))
            .child(div().absolute().top_0().bottom_0().right_0().w(px(580.0)).bg(linear_gradient(90.0, linear_color_stop(SURFACE, 0.0), linear_color_stop(alpha(SURFACE, 0.0), 1.0))))
            .child(
                div()
                    .relative()
                    .px(px(24.0))
                    .py(px(16.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(32.0))
                            .child(
                                div()
                                    .min_w_0()
                                    .child(div().t_head(20.0).text_color(INK).child(riot_id("career-name", p.name.as_ref(), if p.is_me { "You" } else { "Name unavailable" }, &self.model)))
                                    .child(div().mt(px(2.0)).h(px(16.0)).truncate().t_xs().text_color(MUTED).child(sub.join(" · ")))
                                    .child(div().mt(px(10.0)).h(px(28.0)).flex().gap(px(8.0)).children(tracker).children(chip)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .gap(px(28.0))
                                    .child(div().child(div().mb(px(4.0)).t_2xs().text_color(MUTED).child("Current")).child(current))
                                    .child(div().child(div().mb(px(4.0)).t_2xs().text_color(MUTED).child("Peak")).child(peak)),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(16.0))
                            .pt(px(12.0))
                            .border_t_1()
                            .border_color(white(0.08))
                            .flex()
                            .gap(px(20.0))
                            .child(
                                div().w(px(230.0)).child(div().t_2xs().text_color(MUTED).child(format!("Last {}", if shown.is_empty() { 10 } else { shown.len() }))).child(
                                    div()
                                        .mt(px(6.0))
                                        .flex()
                                        .gap(px(4.0))
                                        .children(shown.iter().map(|r| div().w(px(14.0)).h(px(16.0)).rounded(px(4.0)).bg(if r.line.is_some() { outcome(r.result()) } else { white(0.08) }))),
                                ),
                            )
                            .child(fact(
                                "Record".into(),
                                if f.n > 0 { format!("{}–{}", f.won, f.lost) } else { "–".into() },
                                if f.n > 0 { format!("{}% wins", round(f.won as f64 / f.n as f64 * 100.0)) } else { String::new() },
                                INK,
                            ))
                            .child(fact("K/D".into(), if f.n > 0 { format!("{kd:.2}") } else { "–".into() }, if f.n > 0 { format!("last {}", f.n) } else { String::new() }, INK))
                            .child(fact(
                                "Ranked today".into(),
                                today,
                                if s.won + s.lost > 0 { format!("{}W {}L", s.won, s.lost) } else { String::new() },
                                if s.games > 0 && s.net != 0 { if s.net > 0 { WIN } else { LOSS } } else { INK },
                            ))
                            .child(next.id("climb").when_some(climb, |d, t| d.tooltip(tooltip(t)))),
                    ),
            )
    }

    fn select(&self, pick: Pick, id: &'static str, label: String, wide: f32, options: Vec<(SharedString, Option<SharedString>, bool, Click)>, cx: &Context<Self>) -> Div {
        let (me, away) = (cx.entity(), cx.entity());
        let open = self.menu.filter(|m| m.0 == pick).map(|m| m.1);
        Select { id, label: label.into(), width: 200.0, open, options }.show_as(
            wide,
            32.0,
            move |_, cx| {
                me.update(cx, |s, cx| {
                    s.menu = if open.is_some() { None } else { Some((pick, Instant::now())) };
                    cx.notify();
                })
            },
            move |_, cx| {
                away.update(cx, |s, cx| {
                    s.menu = None;
                    cx.notify();
                })
            },
        )
    }

    fn filters(&self, cx: &Context<Self>) -> Div {
        const RESULTS: [(&str, Option<Outcome>); 4] = [("Any result", None), ("Wins", Some(Outcome::Won)), ("Losses", Some(Outcome::Lost)), ("Draws", Some(Outcome::Draw))];
        let me = cx.entity();
        let set = |f: Box<dyn Fn(&mut Look2)>| {
            let me = me.clone();
            click(move |_, cx| me.update(cx, |s, cx| s.set(|l| f(l), cx)))
        };
        let rows: &[CareerRow] = self.profile.v.as_ref().map_or(&[], |p| &p.rows);
        let q = self.queue(cx);
        let f = &self.look.filter;
        let mut queues: Vec<String> = QUEUES.iter().map(|q| (*q).to_owned()).chain([q.clone()]).chain(rows.iter().map(|r| r.queue.clone())).filter(|q| !q.is_empty()).collect();
        let mut seen = std::collections::HashSet::new();
        queues.retain(|q| seen.insert(q.clone()));
        queues.insert(0, String::new());
        let name = |q: &str| if q.is_empty() { "All queues".to_owned() } else { queue_name(q) };
        let queue = queues.into_iter().map(|v| (name(&v).into(), None, v == q, set(Box::new(move |l| l.queue = Some(v.clone()))))).collect();
        let list = |maps: bool, any: &'static str| {
            let now = if maps { &f.map } else { &f.agent };
            let put = move |l: &mut Look2, v: Option<String>| if maps { l.filter.map = v } else { l.filter.agent = v };
            let all = choices(rows, maps);
            let label = now.as_ref().and_then(|n| all.iter().find(|x| x.0 == *n)).map_or(any.to_owned(), |x| x.1.clone());
            let mut out = vec![(any.into(), None, now.is_none(), set(Box::new(move |l| put(l, None))))];
            out.extend(all.into_iter().map(|(id, n)| (n.into(), None, now.as_ref() == Some(&id), set(Box::new(move |l: &mut Look2| put(l, Some(id.clone()))) as Box<dyn Fn(&mut Look2)>))));
            (label, out)
        };
        let ((agent, agents), (map, maps)) = (list(false, "Any agent"), list(true, "Any map"));
        let results = RESULTS.iter().map(|(n, r)| ((*n).into(), None, f.result == *r, set(Box::new(|l| l.filter.result = *r)))).collect();
        let since = cx.entity();
        let clear = (*f != Filter::default()).then(|| {
            let go = set(Box::new(|l| l.filter = Filter::default()));
            btn("clear-filters", "Clear").small().tone(Tone::Ghost).on_click(move |w, cx| go(w, cx))
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(self.select(Pick::Queue, "pick-queue", name(&q), 132.0, queue, cx))
            .child(self.select(Pick::Agent, "pick-agent", agent, 112.0, agents, cx))
            .child(self.select(Pick::Map, "pick-map", map, 104.0, maps, cx))
            .child(self.select(Pick::Result, "pick-result", RESULTS.iter().find(|r| r.1 == f.result).map_or("", |r| r.0).into(), 118.0, results, cx))
            .child(
                date_field("played-since", f.from.map(|t| (ZONE.date)(t)).map(|(y, m, d)| iso(y, m, d)), move |d, _, cx| {
                    let from = d.and_then(|d| parse_date(&d, false, &ZONE));
                    since.update(cx, |s, cx| s.set(|l| l.filter.from = from, cx))
                })
                .or("Played since")
                .small()
                .wide(144.0),
            )
            .children(clear)
    }

    fn matches(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let rows = self.passing(cx);
        let (p, queue) = (self.profile.v.as_ref(), self.queue(cx));
        let total = p.map_or(0, |p| p.rows.len());
        let filtered = self.look.filter != Filter::default();
        let me = cx.entity();
        let act = |f: fn(&mut Self, &mut Context<Self>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| me.update(cx, f)
        };
        let note = |t: String, button: Option<Btn>| {
            div().flex().items_center().justify_between().gap(px(24.0)).px(px(20.0)).py(px(20.0)).t_sm().text_color(MUTED).child(div().min_w_0().child(t)).children(button)
        };
        // Only the rows in sight are made; the rest is room.
        let top = self.scroll.top() - self.list.get();
        let height = f32::from(window.viewport_size().height);
        let first = ((top / ROW).floor().max(0.0) as usize).min(rows.len()).saturating_sub(4);
        let last = (((top + height) / ROW).ceil().max(0.0) as usize + 4).min(rows.len());
        let shown: Vec<_> = rows[first..last.max(first)].iter().map(|m| match_line(m, &self.shell, window, cx)).collect();
        let (list, scroll) = (self.list.clone(), self.scroll.handle.clone());
        let place = canvas(move |b: Bounds<Pixels>, _, _| list.set(f32::from(b.top() - scroll.bounds().top()) - f32::from(scroll.offset().y)), |_, (), _, _| {}).absolute().size_full();
        let busy = self.profile.busy;
        let waiting = match p {
            _ if !busy => 0,
            None => 8,
            Some(p) if total == 0 && p.next.is_none() => 8,
            Some(p) if !filtered => p.waiting.saturating_sub(rows.iter().filter(|r| r.line.is_none()).count()),
            Some(_) => 0,
        };
        let skeletons = (0..waiting.min(15)).map(|i| {
            div()
                .flex()
                .h(px(ROW))
                .items_center()
                .gap(px(12.0))
                .px(px(20.0))
                .border_b_1()
                .border_color(white(0.06))
                .child(div().size(px(36.0)).child(skeleton(("row-a", i), 8.0)))
                .child(div().w(px(200.0)).h(px(14.0)).child(skeleton(("row-b", i), 6.0)))
                .child(div().flex_1())
                .child(div().w(px(120.0)).h(px(14.0)).child(skeleton(("row-c", i), 6.0)))
        });
        let slow = busy && self.started.elapsed() >= SLOW;
        let err = self.profile.err.clone();
        let end = p.map(|p| {
            if total == 0 && !busy && err.is_none() && p.done {
                let all = (!queue.is_empty()).then(|| btn("all-queues", "Show all queues").small().on_click(act(|s, cx| s.set(|l| l.queue = Some(String::new()), cx))));
                return note(
                    if queue.is_empty() { "No recent matches.".into() } else { format!("No {} matches in {} recent history.", queue_name(&queue), if p.is_me { "your" } else { "this player’s" }) },
                    all,
                );
            }
            if rows.is_empty() && total > 0 && !self.paging && !busy {
                return note(
                    format!("None of the {total} matches loaded so far fits these filters."),
                    Some(btn("clear-2", "Clear filters").small().on_click(act(|s, cx| s.set(|l| l.filter = Filter::default(), cx)))),
                );
            }
            if p.missing > 0 && !busy {
                return note(format!("{} match{} didn’t load.", p.missing, if p.missing == 1 { "" } else { "es" }), Some(btn("rest", "Load the rest").small().on_click(act(Self::load))));
            }
            if p.done && !rows.is_empty() && !busy {
                return div().py(px(16.0)).text_center().t_xs().text_color(MUTED).child(format!(
                    "That’s every match Riot and this PC have for {}{}.",
                    if p.is_me { "you" } else { "this player" },
                    if queue.is_empty() { String::new() } else { format!(" in {}", queue_name(&queue)) }
                ));
            }
            if self.failures >= 4 {
                return note(
                    "Riot is busy.".into(),
                    Some(btn("again", "Retry older matches").small().on_click(act(|s, cx| {
                        s.failures = 0;
                        s.page(cx);
                    }))),
                );
            }
            if self.empty_pages >= 3 && !self.paging {
                return note(
                    "Nothing that fits in the last pages.".into(),
                    Some(btn("further", "Look further back").small().on_click(act(|s, cx| {
                        s.empty_pages = 0;
                        s.page(cx);
                    }))),
                );
            }
            if self.paging {
                return div().flex().h(px(56.0)).items_center().justify_center().t_sm().text_color(MUTED).child(if self.failures > 0 {
                    "Riot is busy. Retrying older matches…"
                } else {
                    "Loading older matches…"
                });
            }
            div()
        });
        panel()
            .overflow_hidden()
            .when(slow, |d| d.child(note("Riot is slow to answer. Matches show as they arrive.".into(), Some(btn("slow", "Try again").small().on_click(act(Self::load))))))
            .when_some(err.filter(|_| total == 0), |d, e| d.child(note(e, Some(btn("retry", "Try again").small().on_click(act(Self::load))))))
            .child(div().relative().child(place).child(div().h(px(first as f32 * ROW))).children(shown).child(div().h(px((rows.len() - last.max(first)) as f32 * ROW))))
            .children(skeletons)
            .children(end)
    }

    fn analysis(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let rows = self.passing(cx);
        let full: Vec<&CareerRow> = rows.iter().rev().filter(|r| r.line.is_some()).collect();
        let mut updates = self.profile.v.as_ref().map(|p| p.updates.clone()).unwrap_or_default();
        updates.sort_by_key(|u| u.start_time);
        let rr = updates
            .iter()
            .map(|u| (u.tier_after as f64 * 100.0 + u.rr_after as f64, format!("{} · {} · {} RR", when::moment(u.start_time), tier_name(u.tier_after as f64, false), u.rr_after)))
            .collect();
        let deltas = updates.iter().map(|u| (u.rr_earned, when::moment(u.start_time))).collect();
        let trend = |f: fn(&sv_shared::matches::Summary) -> Option<f64>| full.iter().filter_map(|r| Some((f(r.line.as_ref()?)?, when::moment(r.start)))).collect::<Vec<_>>();
        let boxed = |t: &'static str, body: AnyElement| panel().w(relative(0.49)).flex_grow(1.0).p(px(20.0)).child(div().mb(px(12.0)).t_xs().text_color(MUTED).child(t)).child(body);
        let bars = |maps: bool, window: &mut Window, cx: &mut Context<Self>| {
            let l: Vec<_> = groups(&rows, maps, false)
                .into_iter()
                .take(8)
                .map(|g| {
                    let sub = format!("{} game{} · {}", g.games, if g.games == 1 { "" } else { "s" }, if maps { format!("{} ACS", g.acs) } else { format!("{} K/D", g.kd) });
                    let icon = (!maps).then(|| face(g.icon.as_ref(), 20.0, 5.0, window, cx).into_any_element());
                    (icon, g.name, g.win_rate.unwrap_or(0), sub)
                })
                .collect();
            if l.is_empty() { div().t_sm().text_color(MUTED).child("No matches loaded.").into_any_element() } else { charts::h_bars(l).into_any_element() }
        };
        let (agents, maps) = (bars(false, window, cx), bars(true, window, cx));
        div()
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .child(boxed("Rank rating", charts::line("rr-line", "Rank rating", rr, |v| tier_name((v / 100.0).floor(), true)).into_any_element()))
            .child(boxed("RR per match", charts::delta_bars("rr-bars", deltas, "RR").into_any_element()))
            .child(boxed("Win rate by agent", agents))
            .child(boxed("Win rate by map", maps))
            .child(boxed(
                "K/D trend",
                charts::line("kd-line", "K/D", trend(|l| Some(if l.deaths > 0 { l.kills as f64 / l.deaths as f64 } else { l.kills as f64 })), |v| format!("{v:.2}")).baseline(1.0).into_any_element(),
            ))
            .child(boxed("ACS trend", charts::line("acs-line", "ACS", trend(|l| Some(l.acs as f64).filter(|a| *a > 0.0)), |v| format!("{v:.0}")).into_any_element()))
    }

    fn rounds(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(v) = &self.form.v else {
            return match &self.form.err {
                Some(e) => div().child(error_note(e.clone())),
                None => div().h(px(288.0)).child(skeleton("form", 20.0)),
            };
        };
        let f = &v.form;
        if f.matches == 0 {
            return div().child(error_note("No recent matches with round data yet."));
        }
        let me = cx.entity();
        let who = self.who(cx).unwrap_or_default();
        let four = |l: Vec<Div>| div().mt(px(16.0)).flex().gap(px(16.0)).children(l.into_iter().map(|d| d.flex_1()));
        let head = |t: SharedString| div().t_head(16.0).text_color(INK).child(t);
        let half = |t: &'static str, l: &[Reason], good: bool, none: &'static str| {
            panel().flex_1().min_w_0().p(px(20.0)).child(head(t.into())).child(div().mt(px(12.0)).child(if l.is_empty() { div().t_sm().text_color(MUTED).child(none) } else { reasons(l, good) }))
        };
        let mates = v.mates.iter().enumerate().map(|(i, m)| {
            div()
                .py(px(12.0))
                .when(i > 0, |d| d.border_t_1().border_color(white(0.06)))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(div().t_sm().medium().text_color(INK).child(riot_id(("mate", i), m.name.as_ref(), "Teammate", &self.model)))
                        .child(div().t_xs().medium().text_color(rating_tone(m.rating)).child(verdict(m.rating))),
                )
                .child(div().mt(px(2.0)).t_xs().text_color(MUTED).child(format!("{} games · {} won · impact {} · rating {:.2} · ≈ Tracker {}", m.games, m.wins, fmt_swing(m.swing), m.rating, m.trs)))
                .child(div().mt(px(8.0)).flex().flex_col().gap(px(4.0)).child(reasons(m.praise.iter().take(2), true)).child(reasons(m.blame.iter().take(2), false)))
        });
        let list: Vec<_> = v
            .matches
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (shell, id) = (self.shell.clone(), m.row.id.clone());
                let why = if m.rating < 1.0 { m.worst.clone().or(m.top.clone()) } else { m.top.clone().or(m.worst.clone()) };
                div()
                    .id(("form-match", i))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .py(px(10.0))
                    .when(i > 0, |d| d.border_t_1().border_color(white(0.06)))
                    .child(face(m.row.agent.as_ref().and_then(|a| a.1.as_ref()), 32.0, 6.0, window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.0))
                                    .t_sm()
                                    .child(div().semibold().text_color(outcome(m.row.result())).child(m.row.line.as_ref().map_or(String::new(), |l| l.score.clone())))
                                    .child(div().text_color(INK).child(m.row.map.clone())),
                            )
                            .child(div().truncate().t_xs().text_color(MUTED).child(why.unwrap_or_default())),
                    )
                    .child(
                        div()
                            .text_right()
                            .child(div().t_num(14.0).text_color(trs_tone(m.trs)).child(format!("≈{}", m.trs)))
                            .child(div().t_2xs().tabular().text_color(swing_tone(m.swing)).child(fmt_swing(m.swing))),
                    )
                    .press(move |_, w, cx| _ = shell.update(cx, |s, cx| s.open_match(id.clone(), w, cx)))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                panel()
                    .p(px(20.0))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(
                                div()
                                    .child(head(format!("Last {} matches, round by round", f.matches).into()))
                                    .child(div().mt(px(4.0)).t_xs().text_color(MUTED).child(format!("{} rounds replayed", f.rounds))),
                            )
                            .child(
                                btn("form-again", if self.form.busy { "Working…" } else { "Refresh" })
                                    .small()
                                    .disabled(self.form.busy)
                                    .on_click(move |_, cx| me.update(cx, |s, cx| s.load_form(who.clone(), cx))),
                            ),
                    )
                    .child(four(vec![
                        stat("Round impact", fmt_swing(f.swing), swing_tone(f.swing)),
                        stat("Rating", format!("{:.2}", f.rating), rating_tone(f.rating)),
                        stat("≈ Tracker Score", f.trs.to_string(), trs_tone(f.trs)),
                        stat("KAST", percent(f.kast), INK),
                    ]))
                    .child(four(vec![
                        stat("Opening duels won", percent(f.opening_rate), INK),
                        stat("Deaths traded", percent(f.trade_rate), INK),
                        stat("Clutches", format!("{}/{}", f.clutches.0, f.clutches.0 + f.clutches.1), INK),
                        stat("Util / round", f.casts_per_round.map_or("–".into(), |c| format!("{c:.1}")), INK),
                    ])),
            )
            .child(div().flex().gap(px(16.0)).child(half("What wins you rounds", &f.strengths, true, "Nothing stands out yet.")).child(half(
                "What loses you rounds",
                &f.weaknesses,
                false,
                "No recurring problem in these matches.",
            )))
            .child(
                panel()
                    .p(px(20.0))
                    .child(head("Your lobbies, learned".into()))
                    .child(div().mt(px(4.0)).t_xs().text_color(MUTED).child(format!("The round model refitted on these {} rounds.", f.rounds)))
                    .child(four(vec![stat("First kill → round", percent(v.model[0]), INK), stat("5v5 after a plant", percent(v.model[1]), INK), stat("Full buy vs eco", percent(v.model[2]), INK)]))
                    .child(div().mt(px(8.0)).t_2xs().text_color(FAINT).child("Published: 68.6% · about 70% · 85.0%")),
            )
            .when(!v.mates.is_empty(), |d| d.child(panel().p(px(20.0)).child(head("Teammates (2+ games with you)".into())).child(div().mt(px(4.0)).children(mates))))
            .child(panel().p(px(20.0)).child(head("Match by match".into())).child(div().mt(px(4.0)).children(list)))
            .child(div().t_2xs().text_color(FAINT).child(WHAT))
    }

    fn lifetime(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(v) = &self.life.v else {
            return match &self.life.err {
                Some(e) => div().child(error_note(e.clone())),
                None => div().flex().flex_col().gap(px(20.0)).child(div().h(px(96.0)).child(skeleton("life-1", 20.0))).child(div().h(px(240.0)).child(skeleton("life-2", 20.0))),
            };
        };
        let t = &v.totals;
        let rate = |r: Option<i64>| r.map_or("–".to_owned(), |r| format!("{r}%"));
        let big = |k: &'static str, n: String, sub: String| {
            div()
                .flex_1()
                .min_w_0()
                .child(div().t_xs().text_color(FAINT).child(k))
                .child(div().mt(px(4.0)).t_num(21.0).text_color(INK).child(n))
                .child(div().mt(px(4.0)).t_2xs().text_color(FAINT).child(sub))
        };
        let chip = |k: &'static str, g: Option<&Group>| {
            g.map(|g| {
                div()
                    .rounded_full()
                    .bg(white(0.06))
                    .px(px(12.0))
                    .py(px(4.0))
                    .flex()
                    .gap(px(4.0))
                    .t_xs()
                    .text_color(MUTED)
                    .child(k)
                    .child(div().text_color(INK).child(g.name.clone()))
                    .child(format!("· {}", rate(g.win_rate)))
            })
        };
        let ((ba, wa), (bm, wm)) = (extremes(&v.agents), extremes(&v.maps));
        let table = |title: &'static str, l: &[Group], icons: bool, window: &mut Window, cx: &mut Context<Self>| {
            let cell = |t: String, c: Rgba| div().w(px(52.0)).flex_none().text_right().tabular().text_color(c).child(t);
            let rows: Vec<_> = l
                .iter()
                .take(8)
                .map(|g| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .py(px(6.0))
                        .border_t_1()
                        .border_color(white(0.06))
                        .t_sm()
                        .children(icons.then(|| face(g.icon.as_ref(), 24.0, 6.0, window, cx)))
                        .child(div().flex_1().min_w_0().truncate().text_color(INK).child(g.name.clone()))
                        .child(cell(g.games.to_string(), MUTED))
                        .child(cell(rate(g.win_rate), INK))
                        .child(cell(format!("{:.2}", g.kd), MUTED))
                        .child(cell(g.acs.to_string(), MUTED))
                })
                .collect();
            panel()
                .w(relative(0.5))
                .p(px(20.0))
                .child(div().mb(px(12.0)).t_xs().text_color(FAINT).child(title))
                .child(div().flex().gap(px(8.0)).pb(px(6.0)).t_2xs().child(div().flex_1()).children(["Games", "Win", "K/D", "ACS"].map(|t| cell(t.into(), FAINT))))
                .children(rows)
        };
        let (agents, maps) = (table("Agents", &v.agents, true, window, cx), table("Maps", &v.maps, false, window, cx));
        let points = v
            .updates
            .iter()
            .map(|u| (u.tier_after as f64 + u.rr_after.min(99) as f64 / 100.0, format!("{} · {}{} RR", when::date(u.start_time), if u.rr_earned > 0 { "+" } else { "" }, u.rr_earned)))
            .collect();
        let rows: Vec<_> = v.rows.iter().map(|m| match_line(m, &self.shell, window, cx)).collect();
        let me = cx.entity();
        let who = self.who(cx).unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .children(self.life.err.clone().map(error_note))
            .child(
                panel()
                    .p(px(20.0))
                    .child(
                        div().flex().items_end().justify_between().child(div().t_head(16.0).text_color(INK).child("Lifetime")).child(
                            div().t_xs().text_color(FAINT).child(format!("Competitive record from every act · K/D, ACS, ADR and HS% from the {} most recent of {} matches", v.loaded, v.matches)),
                        ),
                    )
                    .child(
                        div()
                            .mt(px(16.0))
                            .flex()
                            .gap(px(16.0))
                            .child(big("Matches", v.matches.to_string(), format!("{} competitive", v.ranked.0)))
                            .child(big("Win rate", rate(v.win_rate()), format!("{}W {}L", v.ranked.1, v.ranked.2)))
                            .child(big("K/D", format!("{:.2}", t.form.kd), String::new()))
                            .child(big("ACS", t.form.acs.to_string(), String::new()))
                            .child(big("ADR", t.adr.map_or("–".into(), |a| a.to_string()), String::new()))
                            .child(big("HS%", rate(t.hs), String::new()))
                            .child(big("First bloods", t.first_bloods.to_string(), String::new()))
                            .child(big("This act", rate(v.last10.win_rate), if v.last20.n > 0 { format!("last 10 · {} last 20", rate(v.last20.win_rate)) } else { "no matches yet".into() })),
                    )
                    .child(
                        div()
                            .mt(px(16.0))
                            .flex()
                            .flex_wrap()
                            .gap(px(8.0))
                            .children([chip("Best agent", ba), chip("Worst agent", wa), chip("Best map", bm), chip("Worst map", wm)].into_iter().flatten()),
                    ),
            )
            .child(div().flex().items_start().gap(px(20.0)).child(agents).child(maps))
            .child(
                panel()
                    .p(px(20.0))
                    .child(div().mb(px(8.0)).t_xs().text_color(FAINT).child("Rank across acts · one point per competitive match"))
                    .child(charts::line("acts", "Rank across acts", points, |v| tier_name(v.floor(), true)).height(180.0).marks(v.acts.clone())),
            )
            .child(panel().overflow_hidden().children(rows).when(v.loaded < v.matches, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(12.0))
                        .py(px(12.0))
                        .child(btn("life-more", if self.life.busy { "Loading…" } else { "Load 20 more" }).small().disabled(self.life.busy).on_click(move |_, cx| {
                            me.update(cx, |s, cx| {
                                s.life_count += 20;
                                s.load_life(who.clone(), cx);
                            })
                        }))
                        .child(div().t_xs().tabular().text_color(FAINT).child(format!("{} of {}", v.loaded, v.matches))),
                )
            }))
    }

    fn people(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(l) = &self.people.v else { return div().h(px(256.0)).child(skeleton("people", 20.0)) };
        let names = self.model.read(cx).backend.players.content();
        let q = self.met.read(cx).value().trim().to_lowercase();
        let rows: Vec<_> = l
            .iter()
            .filter(|(_, n)| q.is_empty() || n.as_ref().is_some_and(|(n, t)| format!("{n}#{t}").to_lowercase().contains(&q)))
            .enumerate()
            .map(|(i, (e, name))| {
                let side = |n: usize, w: usize, what: &str| (n > 0).then(|| format!("{n}× {what} ({w}–{})", n - w));
                let look = e.last_agent.as_ref().and_then(|a| names.agent(&serde_json::Value::String(a.clone()))).and_then(|a| a.1);
                let map = e.last_map.as_deref().and_then(|m| names.map(m)).map(|m| format!("{} · ", m.name)).unwrap_or_default();
                let (shell, who) = (self.shell.clone(), e.puuid.clone());
                div()
                    .id(("person", i))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(20.0))
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(white(0.06))
                    .hover(|s| s.bg(white(0.03)))
                    .child(face(look.as_ref(), 32.0, 16.0, window, cx))
                    .child(
                        div().flex_1().min_w_0().child(div().t_sm().text_color(INK).child(riot_id(("person-name", i), name.as_ref(), "Unknown player", &self.model))).child(
                            div()
                                .t_xs()
                                .text_color(MUTED)
                                .child([side(e.with, e.wins_with, "teammates"), side(e.against, e.wins_against, "opponents")].into_iter().flatten().collect::<Vec<_>>().join(" · ")),
                        ),
                    )
                    .child(div().t_xs().text_color(FAINT).child(format!("{map}{}", when::moment(e.last_at))))
                    .child(icon("arrow-right-bold", 14.0, FAINT))
                    .press(move |_, _, cx| _ = shell.update(cx, |s, cx| s.open_player(who.clone(), cx)))
            })
            .collect();
        let none = rows.is_empty();
        panel()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .px(px(20.0))
                    .py(px(12.0))
                    .child(div().t_xs().medium().text_color(MUTED).child(format!("Players you’ve met in 2+ matches · {}", l.len())))
                    .child(
                        div()
                            .flex()
                            .w(px(176.0))
                            .h(px(32.0))
                            .items_center()
                            .rounded_full()
                            .bg(white(0.08))
                            .px(px(14.0))
                            .reached()
                            .child(Input::new(&self.met).text_size(px(13.0)).px_0().appearance(false)),
                    ),
            )
            .children(rows)
            .when(none, |d| d.child(div().px(px(20.0)).py(px(24.0)).t_sm().text_color(MUTED).child(if l.is_empty() { "No repeat players in your cached matches yet." } else { "Nobody matches." })))
    }
}

crate::shell::page!(Career, |s| s.look.tab);

impl Render for Career {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        // Only while it is on screen; opened later, `show` looks at the clock.
        if std::mem::take(&mut self.behind) && !self.profile.busy {
            self.load(cx);
        }
        if self.wants_more() {
            cx.spawn(async move |this, cx| _ = this.update(cx, |s, cx| s.maybe_more(cx))).detach();
        }
        let win = window.viewport_size().width;
        let side = if win >= px(1280.0) { 32.0 } else { 24.0 };
        let mine = self.target.is_none();
        let shell = self.shell.clone();
        let find = cx.entity();
        self.remember(cx);
        let ready = !self.finding && self.model.read(cx).whose().is_some() && !self.lookup.read(cx).value().trim().is_empty();
        let top = div()
            .mb(px(16.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(24.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .when(!mine, |d| d.child(round_button("back", "caret-left-bold", 16.0, "Back (Alt+Left)", Some(click(move |_, cx| _ = shell.update(cx, |s, cx| s.back(cx)))))))
                    .child(div().t_page(win).text_color(INK).child(if mine { "Career" } else { "Player" })),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .h(px(36.0))
                    .w(px(if win >= px(1280.0) { 288.0 } else { 240.0 }))
                    .items_center()
                    .rounded_full()
                    .bg(white(0.08))
                    .pl(px(14.0))
                    .pr(px(4.0))
                    .gap(px(8.0))
                    .child(icon("magnifying-glass-bold", 15.0, FAINT))
                    .child(div().flex_1().t_sm().text_color(INK).reached().child(Input::new(&self.lookup).text_size(px(13.0)).px_0().appearance(false)))
                    .child(
                        div()
                            .id("look-up")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded_full()
                            .t_xs()
                            .medium()
                            .text_color(if ready { INK } else { FAINT })
                            .when(ready, |d| d.hover(|s| s.bg(white(0.1))))
                            .child(if self.finding { "Looking…" } else { "Look up" })
                            .on_click(move |_, w, cx| find.update(cx, |s, cx| s.find(w, cx))),
                    )
                    .children(self.recent(window, cx)),
            );
        let page =
            if self.who(cx).is_none() {
                div().child(top).child(panel().px(px(24.0)).py(px(40.0)).text_center().child(div().t_head(16.0).text_color(INK).child("Your matches show here")).child(
                    div().mt(px(4.0)).t_sm().text_color(MUTED).child("Start the Riot Client, or sign in under Settings › Accounts. After that, your last matches open even when you’re offline."),
                ))
            } else {
                let now = self.model.read(cx).backend.time.wall_ms();
                let saved = self.profile.v.as_ref().map(|p| p.saved_at).filter(|t| *t > 0 && (self.profile.busy || self.profile.err.is_some()));
                let head = self.header(window, cx);
                let tab = self.look.tab;
                let filters = (tab < 2).then(|| self.filters(cx));
                let body = match tab {
                    1 => self.analysis(window, cx),
                    2 => self.rounds(window, cx),
                    3 => self.lifetime(window, cx),
                    4 => self.people(window, cx),
                    _ => self.matches(window, cx),
                };
                let me = cx.entity();
                let err = self.profile.err.clone().filter(|_| self.profile.v.as_ref().is_some_and(|p| !p.rows.is_empty()));
                div().child(top).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .children(err.map(error_note))
                        .child(head)
                        .children(saved.map(|t| saved_note(t, now)))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap_x(px(16.0))
                                .gap_y(px(12.0))
                                .child(segmented("career-tabs", TABS.into_iter().take(if mine { 5 } else { 4 }), tab, move |i, _, cx| me.update(cx, |s, cx| s.set(|l| l.tab = i, cx))))
                                .children(filters),
                        )
                        .child(body),
                )
            };
        let bar = self.scroll.bar();
        div()
            .relative()
            .size_full()
            .child(
                div().id("career").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
                    div()
                        .on_key_up(cx.listener(|s, e, _, cx| {
                            if s.scroll.reveal(e) {
                                cx.notify();
                            }
                        }))
                        .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                            if s.scroll.wheel(e) {
                                cx.stop_propagation();
                                s.maybe_more(cx);
                                cx.notify();
                            }
                        }))
                        .pr(px(GUTTER))
                        .child(div().max_w(px(1180.0)).mx_auto().px(px(side)).pt(px(16.0)).pb(px(28.0)).child(page)),
                ),
            )
            .children(bar)
    }
}
