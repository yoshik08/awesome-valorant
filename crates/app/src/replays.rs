//! Replays (`screens/Replays.tsx`): your matches and saved replay files, and any match drawn again on its minimap.

use crate::backend::Model;
use crate::load::{self, Load};
use crate::motion::Scroller;
use crate::pictures::Look;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_core::replays::{ReplayItem, ReplayList, ReplayView};
use sv_shared::format::{clock, fmt_bytes};
use sv_shared::live::queue_tag;
use sv_shared::matches::Outcome;
use sv_shared::replay::*;

const ALLY: Rgba = Rgba { r: 0.239, g: 0.863, b: 0.592, a: 1.0 };
const ENEMY: Rgba = Rgba { r: 1.0, g: 0.361, b: 0.361, a: 1.0 };
const ULT: Rgba = Rgba { r: 0.706, g: 0.549, b: 1.0, a: 1.0 };
const SPIKE: Rgba = Rgba { r: 1.0, g: 0.722, b: 0.302, a: 1.0 };
const DEFUSE: Rgba = Rgba { r: 0.353, g: 0.690, b: 1.0, a: 1.0 };
const SPEEDS: [f64; 4] = [0.5, 1.0, 2.0, 4.0];

/// Name, what it holds, and whether it needs a player followed.
const FILTERS: [(&str, &[Kind], bool); 10] = [
    ("All events", &[Kind::Kill, Kind::Death, Kind::Assist, Kind::Trade, Kind::Multikill, Kind::Ace, Kind::Clutch, Kind::Plant, Kind::Defuse, Kind::Ult, Kind::Explode], false),
    ("Kills", &[Kind::Kill], false),
    ("Utility kills", &[Kind::Util], false),
    ("Deaths", &[Kind::Death], true),
    ("Assists", &[Kind::Assist], true),
    ("Trades", &[Kind::Trade], false),
    ("Multi-kills & aces", &[Kind::Multikill, Kind::Ace], false),
    ("Clutches", &[Kind::Clutch], false),
    ("Plants & defuses", &[Kind::Plant, Kind::Defuse, Kind::Explode], false),
    // Only a replay file knows them.
    ("Ults", &[Kind::Ult], false),
];

fn time(ms: i64) -> String {
    clock(ms.max(0) as f64 / 1000.0)
}

fn label(t: impl Into<SharedString>) -> Div {
    div().t_xs().medium().text_color(MUTED).child(t.into())
}

/// A match on the screen: what doesn't change while it plays is worked out once.
struct Open {
    v: Arc<ReplayView>,
    faces: HashMap<String, (String, Option<String>)>,
    mine: String,
    /// Yours first.
    teams: Vec<String>,
    /// Every event of the match, of whom is followed.
    events: Vec<Event>,
    /// Marks on the track: everybody's.
    marks: Vec<Event>,
    utility: Vec<Utility>,
}

impl Open {
    fn player(&self, who: Option<&str>) -> Option<&ReplayPlayer> {
        self.v.replay.players.iter().find(|p| Some(p.puuid.as_str()) == who)
    }
    fn color(&self, who: Option<&str>) -> Rgba {
        if self.player(who).is_some_and(|p| p.team_id == self.mine) { ALLY } else { ENEMY }
    }
    fn name(&self, who: Option<&str>) -> String {
        if who.is_none() {
            return "the world".into();
        }
        self.player(who).map_or("Player".into(), |p| p.name.clone().or_else(|| self.faces.get(&p.puuid).map(|f| f.0.clone())).unwrap_or("Player".into()))
    }
    fn face(&self, who: Option<&str>) -> Option<&String> {
        self.faces.get(who?)?.1.as_ref()
    }
    fn icon(&self, k: &Kill) -> Option<&(String, Option<String>)> {
        let w = k.weapon.as_ref()?;
        self.v.icons.get(w).or_else(|| {
            let agent = self.player(k.killer.as_deref())?.agent_id.as_ref()?;
            let slot = util_slot(k).map_or(w.clone(), |s| SLOTS[s].to_lowercase());
            self.v.icons.get(&format!("{agent}:{slot}"))
        })
    }
    /// Ults and the spike's explosion, out of the replay file.
    fn file_events(&self, who: Option<&str>) -> Vec<Event> {
        let Some(t) = &self.v.timeline else { return Vec::new() };
        let ults = t.ults.iter().filter(|u| who.is_none() || u.player.as_deref() == who).map(|u| Event {
            round: u.round,
            t: u.t,
            kind: Kind::Ult,
            player: u.player.clone(),
            label: format!("{} used their ultimate{}", self.name(u.player.as_deref()), if u.buy { " in the buy phase" } else { "" }),
        });
        let booms = t.explosions.iter().filter(|_| who.is_none()).map(|u| Event { round: u.round, t: u.t, kind: Kind::Explode, player: None, label: "Spike exploded".into() });
        ults.chain(booms).collect()
    }
    fn all_events(&self, focus: Option<&str>) -> Vec<Event> {
        let mut l = events(&self.v.replay, focus, &|p| self.name(p));
        l.extend(self.file_events(focus));
        l.sort_by_key(|e| (e.round, e.t));
        l
    }
}

/// A piece of the page that only changes now and then. While a match plays the map moves 60 times a second; these are
/// drawn again only when what they show is different.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Piece {
    Left,
    Right,
    Utility,
    Round,
}

struct Part {
    owner: WeakEntity<Replays>,
    piece: Piece,
    width: f32,
    /// What it was drawn for: round, events so far, whom you follow, and the match.
    made: Option<(usize, usize, Option<String>, Option<String>)>,
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (piece, w) = (self.piece, self.width);
        let made = self.owner.update(cx, |s, cx| {
            let o = s.open.as_ref()?;
            let r = o.v.replay.rounds.get(s.round)?;
            Some(match piece {
                Piece::Left => s.roster(o, r, &o.teams[0], w, window, cx),
                Piece::Right => s.roster(o, r, o.teams.get(1)?, w, window, cx),
                Piece::Utility => s.utility_table(o, &o.teams, w, window, cx),
                Piece::Round => s.round_events(o, r, window, cx),
            })
        });
        div().size_full().children(made.ok().flatten())
    }
}

pub struct Replays {
    model: Entity<Model>,
    list: Load<ReplayList>,
    owner: Option<String>,
    id: Option<String>,
    view: Load<Arc<ReplayView>>,
    open: Option<Open>,
    round: usize,
    t: f64,
    playing: Option<Instant>,
    /// The next frame.
    beat: Task<()>,
    speed: usize,
    focus: Option<String>,
    filter: usize,
    menu: Option<Instant>,
    heat: bool,
    /// Players stay on the last spot Riot recorded instead of sliding along a guessed line.
    exact: bool,
    track: Rc<Cell<Bounds<Pixels>>>,
    keys: FocusHandle,
    parts: [Entity<Part>; 4],
    scroll: Scroller,
    _sub: Subscription,
}

impl Replays {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.observe(&model, |s: &mut Self, m, cx| {
            // Signed in, or another account: other matches.
            let who = m.read(cx).session.as_ref().and_then(|s| s.puuid.clone());
            if s.list.v.is_some() && who != s.owner && !s.list.busy {
                s.read(cx);
            }
            cx.notify();
        });
        let parts = [Piece::Left, Piece::Right, Piece::Utility, Piece::Round].map(|piece| {
            let owner = cx.weak_entity();
            cx.new(|_| Part { owner, piece, width: 0.0, made: None })
        });
        Self {
            model,
            list: Load::default(),
            owner: None,
            id: None,
            view: Load::default(),
            open: None,
            round: 0,
            t: 0.0,
            playing: None,
            beat: Task::ready(()),
            speed: 2,
            focus: None,
            filter: 0,
            menu: None,
            heat: false,
            exact: true,
            track: Rc::default(),
            keys: cx.focus_handle(),
            parts,
            scroll: Scroller::default(),
            _sub,
        }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.read(cx);
    }

    pub fn hide(&mut self) {
        self.playing = None;
        self.menu = None;
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        self.owner = m.session.as_ref().and_then(|s| s.puuid.clone());
        let b = m.backend.clone();
        load::into(
            b,
            self,
            cx,
            |s| &mut s.list,
            |b, show| async move {
                show(b.replays.list().await);
                Ok(())
            },
        );
    }

    fn open(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.keys.focus(window, cx);
        self.scroll.jump(0.0);
        (self.id, self.view, self.open) = (Some(id.clone()), Load::default(), None);
        (self.round, self.t, self.playing, self.focus, self.filter) = (0, 0.0, None, None, 0);
        let b = self.model.read(cx).backend.clone();
        let job = load::run(
            b,
            cx,
            move |b, show: load::Show<Arc<ReplayView>>| async move {
                show(Arc::new(b.replays.get(&id).await?));
                Ok(())
            },
            |s, r, cx| {
                match r {
                    Ok(v) => s.arrived(v, cx),
                    Err(e) => (s.view.busy, s.view.err) = (false, e),
                }
                cx.notify();
            },
        );
        (self.view.busy, self.view.job) = (true, job);
        cx.notify();
    }

    fn arrived(&mut self, v: Arc<ReplayView>, cx: &App) {
        let content = self.model.read(cx).backend.players.content();
        let d = &v.replay;
        let faces = d.players.iter().filter_map(|p| Some((p.puuid.clone(), content.agent(&json!(p.agent_id.as_ref()?))?))).collect();
        let me = d.players.iter().find(|p| Some(&p.puuid) == v.me.as_ref());
        let mine = me.map(|p| p.team_id.clone()).or_else(|| d.teams.first().map(|t| t.team_id.clone())).unwrap_or_default();
        self.focus = me.map(|p| p.puuid.clone());
        let mut teams = vec![mine.clone()];
        teams.extend(d.teams.iter().map(|t| t.team_id.clone()).find(|t| *t != mine));
        let mut o = Open { utility: utility(d), faces, mine, teams, events: Vec::new(), marks: Vec::new(), v: v.clone() };
        o.marks = o.all_events(None).into_iter().filter(|e| matches!(e.kind, Kind::Kill | Kind::Plant | Kind::Defuse | Kind::Ult | Kind::Explode)).collect();
        o.events = o.all_events(self.focus.as_deref());
        self.open = Some(o);
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_none() {
            (self.id, self.open, self.view, self.playing) = (None, None, Load::default(), None);
            self.scroll.jump(0.0);
        }
        cx.notify();
    }

    fn follow(&mut self, who: String, cx: &mut Context<Self>) {
        self.focus = if self.focus.as_ref() == Some(&who) { None } else { Some(who) };
        if let Some(o) = &mut self.open {
            o.events = o.all_events(self.focus.as_deref());
        }
        cx.notify();
    }

    fn turn_to(&mut self, round: usize, cx: &mut Context<Self>) {
        (self.round, self.t) = (round, 0.0);
        self.playing = self.playing.map(|_| Instant::now());
        cx.notify();
    }

    fn jump_to(&mut self, round: i64, t: i64, lead: i64, cx: &mut Context<Self>) {
        if let Some(i) = self.open.as_ref().and_then(|o| o.v.replay.rounds.iter().position(|r| r.n == round)) {
            self.round = i;
        }
        self.t = (t - lead).max(0) as f64;
        self.playing = Some(Instant::now());
        cx.notify();
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        self.playing = if self.playing.is_some() { None } else { Some(Instant::now()) };
        // At the very end: once more from the round's start.
        if let Some(r) = self.open.as_ref().and_then(|o| o.v.replay.rounds.get(self.round))
            && self.playing.is_some()
            && self.t >= r.length as f64
        {
            self.t = 0.0;
        }
        cx.notify();
    }

    /// Moves the clock on. Called for every frame drawn while it plays.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let (Some(last), Some(o)) = (self.playing, &self.open) else { return };
        let rounds = &o.v.replay.rounds;
        let Some(length) = rounds.get(self.round).map(|r| r.length as f64) else { return };
        let now = Instant::now();
        // A window that was hidden for a while doesn't skip ahead.
        self.t += (now - last).as_secs_f64().min(0.25) * 1000.0 * SPEEDS[self.speed];
        self.playing = Some(now);
        if self.t >= length {
            if self.round + 1 < rounds.len() {
                (self.round, self.t) = (self.round + 1, 0.0);
            } else {
                (self.t, self.playing) = (length, None);
                return;
            }
        }
        // Sixty a second, also on a faster monitor: more shows nothing new and costs the game its processor.
        self.beat = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(15)).await;
            _ = this.update(cx, |_, cx| cx.notify());
        });
    }

    fn shown(&self) -> impl Iterator<Item = &Event> + '_ {
        self.open.iter().flat_map(|o| &o.events).filter(|e| FILTERS[self.filter].1.contains(&e.kind))
    }

    /// The events before and after now, (round, time).
    fn around(&self) -> (Option<(i64, i64)>, Option<(i64, i64)>) {
        let n = self.open.as_ref().and_then(|o| o.v.replay.rounds.get(self.round)).map_or(0, |r| r.n);
        let t = self.t as i64;
        let before = self.shown().filter(|e| e.round < n || (e.round == n && e.t < t - 200)).last();
        let after = self.shown().find(|e| e.round > n || (e.round == n && e.t > t + 1600));
        (before.map(|e| (e.round, e.t)), after.map(|e| (e.round, e.t)))
    }

    fn on_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_none() || e.keystroke.modifiers.modified() {
            return;
        }
        let (before, after) = self.around();
        match e.keystroke.key.as_str() {
            "space" => self.play(cx),
            "right" => after.into_iter().for_each(|(n, t)| self.jump_to(n, t, 1500, cx)),
            "left" => before.into_iter().for_each(|(n, t)| self.jump_to(n, t, 1500, cx)),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn scrub(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let b = self.track.get();
        let Some(r) = self.open.as_ref().and_then(|o| o.v.replay.rounds.get(self.round)) else { return };
        self.t = f64::from(((x - b.left()) / b.size.width.max(px(1.0))).clamp(0.0, 1.0)) * r.length as f64;
        self.playing = None;
        cx.notify();
    }

    #[cfg(feature = "shots")]
    pub fn try_out(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) -> String {
        let (verb, arg) = what.split_once(' ').unwrap_or((what, ""));
        let n = arg.parse::<usize>().unwrap_or(0);
        match verb {
            "open" => {
                if let Some(id) = self.list.v.as_ref().and_then(|l| l.items.get(n)).map(|i| i.match_id.clone()) {
                    self.open(id, window, cx);
                }
            }
            "round" => self.turn_to(n, cx),
            "at" => self.t = n as f64,
            "play" => self.play(cx),
            "heat" => self.heat = !self.heat,
            "exact" => self.exact = !self.exact,
            "scroll" => self.scroll.jump(n as f32),
            _ => {}
        }
        cx.notify();
        let l = self.list.v.as_ref();
        format!(
            "{} matches, {} files, trouble {:?}; round {} at {:.0} ms, {:?}, error {:?}",
            l.map_or(0, |l| l.items.len()),
            l.map_or(0, |l| l.items.iter().filter(|i| i.file.is_some()).count()),
            l.and_then(|l| l.trouble.clone()),
            self.round,
            self.t,
            self.open.as_ref().map(|o| (o.v.map.clone(), o.v.replay.rounds.len(), o.events.len(), o.v.timeline.as_ref().map(|t| (t.aligned.len(), t.ults.len())))),
            self.view.err
        )
    }

    // ---------- the list ----------

    fn row(&self, i: usize, m: &ReplayItem, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let content = self.model.read(cx).backend.players.content();
        let map = m.map_id.as_deref().and_then(|u| content.map(u));
        let splash = map.as_ref().and_then(|m| m.splash.clone()).and_then(|u| art(&[u], 96.0, 48.0, Look::Cover, 12.0, 1.0, 0.0, window, cx));
        let agent = m.agent.as_ref().and_then(|a| content.agent(&json!(a))).and_then(|a| a.1);
        let small = agent.as_ref().map(|a| face(Some(a), 26.0, 8.0, window, cx).bg(rgb(0x141416)).absolute().right(px(3.0)).bottom(px(3.0)));
        let words = [m.queue.as_ref().map(|q| queue_tag(Some(q))), (m.start_time > 0).then(|| when::moment(m.start_time)), m.kda.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let color = match m.result {
            Some(Outcome::Won) => WIN,
            Some(Outcome::Lost) => LOSS,
            _ => MUTED,
        };
        let id = m.match_id.clone();
        div()
            .id(("replay", i))
            .group("replay")
            .flex()
            .items_center()
            .gap(px(16.0))
            .border_t_1()
            .border_color(white(0.06))
            .px(px(20.0))
            .py(px(12.0))
            .hover(|s| s.bg(white(0.03)))
            .child(div().relative().w(px(96.0)).h(px(48.0)).flex_none().rounded(px(12.0)).bg(white(0.05)).child(div().size_full().opacity(0.8).children(splash)).children(small))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().flex().items_center().gap(px(8.0)).t_sm().semibold().text_color(INK).child(map.map_or("Match".into(), |m| m.name)).children(
                        m.file.map(|b| div().rounded_full().bg(white(0.1)).px(px(8.0)).py(px(2.0)).t_2xs().semibold().text_color(alpha(INK, 0.8)).child(format!("Replay file · {}", fmt_bytes(b)))),
                    ))
                    .child(div().mt(px(2.0)).truncate().t_xs().tabular().text_color(MUTED).child(if words.is_empty() { m.match_id[..8].to_owned() } else { words })),
            )
            .children(m.score.clone().map(|s| div().t_num(15.0).text_color(color).child(s)))
            .child(div().flex().size(px(36.0)).items_center().justify_center().rounded_full().bg(white(0.08)).group_hover("replay", |s| s.bg(white(0.2))).child(icon("play-fill", 14.0, INK)))
            .on_click(cx.listener(move |s, _, w, cx| s.open(id.clone(), w, cx)))
    }

    fn list_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let folder = self.model.read(cx).backend.replays.demos.clone();
        let found = self.list.v.as_ref().is_some_and(|l| l.folder_found);
        let mut body = div().flex().flex_col().gap(px(20.0)).child(page_head("Replays", window).mb(px(4.0)).child(icon("film-strip-regular", 22.0, FAINT))).child(
            div()
                .flex()
                .items_start()
                .gap(px(12.0))
                .rounded(px(28.0))
                .bg(white(0.05))
                .px(px(16.0))
                .py(px(12.0))
                .t_sm()
                .text_color(MUTED)
                .child(icon("info-regular", 18.0, MUTED))
                .child(div().flex_1().min_w_0().child("Valorant’s own replay files (.vrf) only play inside the game: Riot scrambles the player data in them. Awesome Valorant redraws any match on the minimap from Riot’s match data (where every player stood at each kill, plant and defuse) and, when the file is on this PC, adds every ult and spike explosion from it to the millisecond."))
                .child(btn("replay-folder", "Replays folder").small().icon("folder-open-regular", 14.0).tone(Tone::Ghost).disabled(!found).on_click(move |_, cx| cx.reveal_path(&folder)))
                .child(btn("replay-refresh", "").icon("arrow-clockwise-bold", 14.0).tip("Refresh").small().tone(Tone::Ghost).disabled(self.list.busy).on_click(move |_, cx| me.update(cx, |s, cx| s.read(cx)))),
        );
        let Some(l) = self.list.v.clone() else { return body.child(div().h(px(256.0)).child(skeleton("replays", 20.0))) };
        if let Some(e) = &l.trouble {
            body = body.child(error_note(format!("Your recent matches couldn’t be read. {e}")));
        }
        let files = l.items.iter().filter(|i| i.file.is_some()).count();
        let rows: Vec<_> = l.items.iter().enumerate().map(|(i, m)| self.row(i, m, window, cx)).collect();
        let mut rows = rows.into_iter();
        let saved: Vec<_> = rows.by_ref().take(files).collect();
        let rest: Vec<_> = rows.collect();
        let head = |t: String| div().px(px(20.0)).py(px(12.0)).child(label(t));
        let empty = saved.is_empty();
        body = body.child(panel().overflow_hidden().child(head(format!("Saved on this PC · {files}"))).children(saved).when(empty, |d| {
            d.child(div().border_t_1().border_color(white(0.06)).px(px(20.0)).py(px(16.0)).t_sm().text_color(MUTED).child(if l.folder_found {
                "No replay files yet. Download one from a match in Valorant’s Career tab."
            } else {
                "Valorant hasn’t saved any replays on this PC."
            }))
        }));
        if rest.is_empty() {
            return body
                .when(self.owner.is_none(), |d| d.child(note("Sign in to see your recent matches. ", "Start the Riot Client, or sign in from Settings. Valorant itself does not need to be open.")));
        }
        body.child(panel().overflow_hidden().child(head(format!("Recent matches · {}", rest.len()))).children(rest))
    }

    // ---------- one match ----------

    fn roster(&self, o: &Open, r: &ReplayRound, team: &str, w: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.t as i64;
        let dead = |p: &str| r.kills.iter().any(|k| k.victim == p && k.t <= t);
        let mut list: Vec<&ReplayPlayer> = o.v.replay.players.iter().filter(|p| p.team_id == team).collect();
        list.sort_by_key(|p| std::cmp::Reverse(p.kills));
        let alive = list.iter().filter(|p| !dead(&p.puuid)).count();
        let title = if team != o.mine {
            "Enemy team"
        } else if o.player(o.v.me.as_deref()).is_some() {
            "Your team"
        } else {
            "Team"
        };
        let color = if team == o.mine { ALLY } else { ENEMY };
        let mut rows = Vec::new();
        for p in list {
            let gone = dead(&p.puuid);
            let now = r.kills.iter().filter(|k| k.killer.as_ref() == Some(&p.puuid) && k.t <= t).count();
            let on = self.focus.as_ref() == Some(&p.puuid);
            let who = p.puuid.clone();
            let picture = face(o.face(Some(&p.puuid)), 32.0, 10.0, window, cx);
            rows.push(
                div()
                    .id(ElementId::Name(format!("who-{who}").into()))
                    .h(px(54.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(16.0))
                    .border_1()
                    .border_color(if on { white(0.25) } else { CLEAR })
                    .px(px(8.0))
                    .py(px(6.0))
                    .map(|d| if on { d.bg(white(0.12)) } else { d.hover(|s| s.bg(white(0.06))) })
                    .when(gone, |d| d.opacity(0.45))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .rounded(px(12.0))
                            .border_2()
                            .border_color(color)
                            .child(picture)
                            .when(gone, |d| d.child(div().absolute().right(px(-5.0)).bottom(px(-5.0)).rounded_full().bg(BLACK).p(px(1.0)).child(icon("skull-fill", 14.0, INK)))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().t_sm().medium().text_color(INK).child(match &p.name {
                                Some(n) => crate::career::riot_id(SharedString::from(format!("name-{who}")), Some(&(n.clone(), p.tag.clone().unwrap_or_default())), "", &self.model),
                                None => div().truncate().child(o.name(Some(&p.puuid))).into_any_element(),
                            }))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .t_2xs()
                                    .tabular()
                                    .text_color(MUTED)
                                    .child(format!("{}/{}/{}", p.kills, p.deaths, p.assists))
                                    .when(now > 0, |d| d.child(div().text_color(INK).child(format!("· {now}K now")))),
                            ),
                    )
                    .tooltip(tooltip(if on { "Stop following" } else { "Follow this player" }))
                    .on_click(cx.listener(move |s, _, _, cx| s.follow(who.clone(), cx))),
            );
        }
        div()
            .w(px(w))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(div().flex().justify_between().px(px(4.0)).t_xs().child(div().semibold().text_color(color).child(title)).child(div().tabular().text_color(MUTED).child(format!("{alive} alive"))))
            .children(rows)
    }

    fn map(&self, o: &Open, r: &ReplayRound, size: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.t as i64;
        let s = size / 1000.0;
        let at = move |p: &Spot| (p.x as f32 * size, p.y as f32 * size);
        // (colour, opacity) of lines, circles and shapes, painted under the faces.
        enum Mark {
            Dot((f32, f32), f32, Rgba),
            Ring((f32, f32), f32, f32, Rgba),
            Line((f32, f32), (f32, f32), Rgba),
            Shape(Vec<(f32, f32)>, Rgba),
            Cross((f32, f32), Rgba),
        }
        let mut marks: Vec<Mark> = Vec::new();
        let focus = self.focus.as_deref();
        if self.heat {
            for k in o.v.replay.rounds.iter().flat_map(|r| &r.kills) {
                if let Some(f) = focus {
                    marks.extend(k.killer_at.as_ref().filter(|_| k.killer.as_deref() == Some(f)).map(|p| Mark::Dot(at(p), 14.0 * s, alpha(ALLY, 0.35))));
                    marks.extend(k.victim_at.as_ref().filter(|_| k.victim == f).map(|p| Mark::Dot(at(p), 14.0 * s, alpha(ENEMY, 0.45))));
                } else {
                    marks.extend(k.victim_at.as_ref().map(|p| Mark::Dot(at(p), 11.0 * s, alpha(o.color(Some(&k.victim)), 0.3))));
                }
            }
        }
        let fresh: Vec<&Kill> = r.kills.iter().filter(|k| k.t <= t && t - k.t < 1400).collect();
        for k in &fresh {
            if let (Some(a), Some(b)) = (&k.killer_at, &k.victim_at) {
                marks.push(Mark::Line(at(a), at(b), alpha(o.color(k.killer.as_deref()), 1.0 - (t - k.t) as f32 / 1400.0)));
            }
        }
        let exploded = o.v.timeline.as_ref().and_then(|l| l.explosions.iter().find(|x| x.round == r.n)).is_some_and(|x| t >= x.t);
        let defused = r.defuse.as_ref().is_some_and(|d| t >= d.t);
        let planted = r.plant.as_ref().filter(|p| t >= p.t);
        if let Some(p) = planted.and_then(|p| p.at.as_ref()) {
            let (c, (x, y)) = (if defused { DEFUSE } else { SPIKE }, at(p));
            if exploded {
                marks.push(Mark::Dot((x, y), 70.0 * s, alpha(SPIKE, 0.18)));
            }
            marks.push(Mark::Dot((x, y), if defused { 10.0 } else { 18.0 } * s, alpha(c, 0.3)));
            let d = 9.0 * s;
            marks.push(Mark::Shape(vec![(x, y - d), (x + d, y), (x, y + d), (x - d, y)], c));
        }
        let snaps = snapshots(r);
        let mut heads = Vec::new();
        let mut unseen = 0;
        for p in &o.v.replay.players {
            let Some(f) = frame_at(r, &snaps, &p.puuid, t, self.exact) else {
                unseen += usize::from(self.exact && !r.kills.iter().any(|k| k.victim == p.puuid && k.t <= t));
                continue;
            };
            let c = o.color(Some(&p.puuid));
            let on = focus == Some(p.puuid.as_str());
            let dim = focus.is_some() && !on;
            let (x, y) = (f.x as f32 * size, f.y as f32 * size);
            if !f.alive {
                marks.push(Mark::Cross((x, y), alpha(c, if dim { 0.3 } else { 0.75 })));
                continue;
            }
            // The older a recorded spot, the fainter its marker.
            let stale = f.age.is_some_and(|a| a > 400);
            let fade = if dim { 0.35 } else { f.age.map_or(if f.estimated { 0.7 } else { 1.0 }, |a| (1.0 - a as f32 / 25_000.0).max(0.45)) };
            if let Some(v) = f.view {
                let turn = -(v as f32) - std::f32::consts::FRAC_PI_2;
                let edge = (-6..=6).map(|i| turn + i as f32 / 6.0 * 0.37).map(|a| (x + a.cos() * 66.0 * s, y + a.sin() * 66.0 * s));
                marks.push(Mark::Shape(std::iter::once((x, y)).chain(edge).collect(), alpha(c, 0.25 * fade)));
            }
            if let Some(u) = o.v.timeline.iter().flat_map(|l| &l.ults).find(|u| u.round == r.n && u.player.as_ref() == Some(&p.puuid) && u.t <= t && t - u.t < 2000) {
                let k = (t - u.t) as f32 / 2000.0;
                marks.push(Mark::Ring((x, y), (34.0 + k * 50.0) * s, 5.0 * s, alpha(ULT, 1.0 - k)));
            }
            let d = (60.0 * s).max(22.0);
            let picture = face(o.face(Some(&p.puuid)), d - 5.0, d / 2.0, window, cx).bg(BLACK);
            heads.push(
                div()
                    .absolute()
                    .left(px(x - d / 2.0))
                    .top(px(y - d / 2.0))
                    .size(px(d))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_2()
                    .when(stale, |d| d.border_dashed())
                    .border_color(c)
                    .bg(BLACK)
                    .opacity(fade)
                    .child(picture),
            );
            if on {
                marks.push(Mark::Ring((x, y), d / 2.0 + 4.0, 2.0, WHITE));
            }
        }
        let paint = canvas(
            |_, _, _| {},
            move |b: Bounds<Pixels>, (), window, _| {
                let p = |(x, y): (f32, f32)| point(b.left() + px(x), b.top() + px(y));
                let disc = |(x, y): (f32, f32), r: f32| Bounds::centered_at(p((x, y)), gpui_kit::size(px(r * 2.0), px(r * 2.0)));
                for m in marks {
                    match m {
                        Mark::Dot(c, r, color) => window.paint_quad(quad(disc(c, r), px(r), color, px(0.0), CLEAR, BorderStyle::Solid)),
                        Mark::Ring(c, r, w, color) => window.paint_quad(quad(disc(c, r), px(r), CLEAR, px(w), color, BorderStyle::Solid)),
                        Mark::Line(a, z, color) => {
                            let mut l = PathBuilder::stroke(px(2.0)).dash_array(&[px(6.0), px(4.0)]);
                            l.move_to(p(a));
                            l.line_to(p(z));
                            if let Ok(l) = l.build() {
                                window.paint_path(l, color);
                            }
                        }
                        Mark::Shape(points, color) => {
                            let mut l = PathBuilder::fill();
                            for (i, q) in points.into_iter().enumerate() {
                                if i == 0 { l.move_to(p(q)) } else { l.line_to(p(q)) }
                            }
                            l.close();
                            if let Ok(l) = l.build() {
                                window.paint_path(l, color);
                            }
                        }
                        Mark::Cross((x, y), color) => {
                            let d = 11.0 * s.max(0.4);
                            for (a, z) in [((x - d, y - d), (x + d, y + d)), ((x + d, y - d), (x - d, y + d))] {
                                let mut l = PathBuilder::stroke(px(3.0));
                                l.move_to(p(a));
                                l.line_to(p(z));
                                if let Ok(l) = l.build() {
                                    window.paint_path(l, color);
                                }
                            }
                        }
                    }
                }
            },
        )
        .absolute()
        .size_full();
        // A kill with an ability shows which, above where the victim fell.
        let mut bursts = Vec::new();
        for k in fresh.iter().filter(|k| util_slot(k).is_some()) {
            if let (Some(p), Some(u)) = (&k.victim_at, o.icon(k).and_then(|i| i.1.clone())) {
                let (x, y) = at(p);
                let picture = art(&[u], 18.0, 18.0, Look::Contain, 0.0, 1.0, 0.0, window, cx);
                bursts.push(
                    div()
                        .absolute()
                        .left(px(x - 14.0))
                        .top(px(y - 46.0))
                        .size(px(28.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(BLACK)
                        .border_2()
                        .border_color(o.color(k.killer.as_deref()))
                        .opacity(1.0 - (t - k.t) as f32 / 1400.0)
                        .child(div().relative().size(px(18.0)).children(picture)),
                );
            }
        }
        let mut feed = Vec::new();
        let recent: Vec<&Kill> = r.kills.iter().filter(|k| k.t <= t && t - k.t < 7000).collect();
        for k in recent.iter().skip(recent.len().saturating_sub(5)) {
            let c = o.color(k.killer.as_deref());
            let who = |p: Option<&str>| div().max_w(px(72.0)).truncate().medium().text_color(o.color(p)).child(o.name(p));
            let gun = o.icon(k).and_then(|i| i.1.clone()).and_then(|u| art(&[u], 44.0, 14.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
            let (a, b) = (face(o.face(k.killer.as_deref()), 20.0, 5.0, window, cx), face(o.face(Some(&k.victim)), 20.0, 5.0, window, cx));
            feed.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(8.0))
                    .bg(alpha(BLACK, 0.78))
                    .border_l_2()
                    .border_color(c)
                    .px(px(8.0))
                    .py(px(4.0))
                    .body(11.0, 14.0)
                    .when(k.killer.is_some(), |d| d.child(a))
                    .child(who(k.killer.as_deref()))
                    .child(div().relative().w(px(44.0)).h(px(14.0)).children(gun))
                    .when(k.trade, |d| d.child(div().rounded(px(4.0)).bg(white(0.15)).px(px(4.0)).body(9.0, 12.0).semibold().text_color(INK).child("TRADE")))
                    .child(who(Some(&k.victim)))
                    .child(b.opacity(0.6)),
            );
        }
        let state = planted.map(|p| {
            if defused {
                "Defused".to_owned()
            } else if exploded {
                "Exploded".into()
            } else {
                format!("Planted{}", p.site.as_ref().map_or(String::new(), |s| format!(" {s}")))
            }
        });
        let picture = o.v.minimap.clone().and_then(|u| art(&[u], size, size, Look::Contain, 0.0, 1.0, 0.0, window, cx));
        div()
            .relative()
            .size(px(size))
            .flex_none()
            .overflow_hidden()
            .rounded(px(24.0))
            .bg(rgb(0x0a0a0b))
            .border_1()
            .border_color(white(0.07))
            .child(div().absolute().size_full().opacity(0.9).children(picture))
            .child(paint)
            .children(heads)
            .children(bursts)
            .child(div().absolute().right(px(12.0)).top(px(12.0)).flex().flex_col().items_end().gap(px(4.0)).children(feed))
            .child(
                div()
                    .absolute()
                    .left(px(12.0))
                    .top(px(12.0))
                    .flex()
                    .gap(px(6.0))
                    .rounded(px(8.0))
                    .bg(alpha(BLACK, 0.7))
                    .px(px(10.0))
                    .py(px(4.0))
                    .t_xs()
                    .tabular()
                    .text_color(INK)
                    .child(format!("Round {} · {}", r.n + 1, time(t)))
                    .children(state.map(|s| div().text_color(SPIKE).child(format!("· {s}"))))
                    .when(unseen > 0 && o.v.replay.has_positions, |d| d.child(div().text_color(FAINT).child(format!("· {unseen} not recorded yet")))),
            )
    }

    fn transport(&self, o: &Open, r: &ReplayRound, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let part = |t: i64| relative((t as f32 / r.length.max(1) as f32).clamp(0.0, 1.0));
        let marks: Vec<_> = o
            .marks
            .iter()
            .filter(|e| e.round == r.n)
            .enumerate()
            .map(|(i, e)| {
                let c = match e.kind {
                    Kind::Plant | Kind::Explode => SPIKE,
                    Kind::Defuse => DEFUSE,
                    Kind::Ult => ULT,
                    _ => o.color(e.player.as_deref()),
                };
                let (n, t) = (e.round, e.t);
                div()
                    .id(("mark", i))
                    .absolute()
                    .left(part(e.t))
                    .ml(px(-4.0))
                    .top(px(if e.kind == Kind::Ult { 22.0 } else { 0.0 }))
                    .w(px(8.0))
                    .h(px(10.0))
                    .flex()
                    .justify_center()
                    .child(div().w(px(3.0)).h_full().rounded_full().bg(c))
                    .tooltip(tooltip(format!("{} · {}", time(e.t), e.label)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, _, _, cx| s.jump_to(n, t, 800, cx)))
            })
            .collect();
        let track = self.track.clone();
        let t = self.t as i64;
        let bar = div()
            .id("scrub")
            .relative()
            .h(px(32.0))
            .child(canvas(move |b, _, _| track.set(b), |_, (), _, _| {}).absolute().size_full())
            .child(div().absolute().left_0().right_0().top(px(14.0)).h(px(4.0)).rounded_full().bg(white(0.12)).child(div().h_full().w(part(t)).rounded_full().bg(WHITE)))
            .child(div().absolute().left(part(t)).ml(px(-6.0)).top(px(10.0)).size(px(12.0)).rounded_full().bg(WHITE))
            .children(marks)
            .on_mouse_down(MouseButton::Left, cx.listener(|s, e: &MouseDownEvent, _, cx| s.scrub(e.position.x, cx)))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    s.scrub(e.position.x, cx);
                }
            }));
        let me = cx.entity();
        let act = |f: fn(&mut Self, &mut Context<Self>)| {
            let me = me.clone();
            click(move |_, cx| me.update(cx, f))
        };
        let (before, after) = self.around();
        let step = |id: &'static str, text: &'static str, to: Option<(i64, i64)>| {
            let me = me.clone();
            btn(id, text).small().disabled(to.is_none()).on_click(move |_, cx| {
                if let Some((n, t)) = to {
                    me.update(cx, |s, cx| s.jump_to(n, t, 1500, cx));
                }
            })
        };
        let switch = |id: &'static str, text: &'static str, tip: &'static str, on: bool, f: Click| {
            div()
                .id(id)
                .flex()
                .h(px(32.0))
                .items_center()
                .rounded_full()
                .px(px(12.0))
                .t_sm()
                .medium()
                .map(|d| if on { d.bg(WHITE).text_color(BLACK) } else { d.bg(white(0.08)).text_color(INK).hover(|s| s.bg(white(0.14))) })
                .child(text)
                .tooltip(tooltip(tip))
                .on_click(move |_, w, cx| f(w, cx))
        };
        let options = FILTERS
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 9 || o.v.timeline.is_some())
            .map(|(i, (name, kinds, needs))| {
                let me = me.clone();
                let hint = if *needs && self.focus.is_none() { "follow a player".into() } else { o.events.iter().filter(|e| kinds.contains(&e.kind)).count().to_string() };
                (
                    (*name).into(),
                    Some(hint.into()),
                    i == self.filter,
                    click(move |_, cx| {
                        me.update(cx, |s, cx| {
                            (s.filter, s.menu) = (i, None);
                            cx.notify();
                        })
                    }),
                )
            })
            .collect();
        let (open, shut, speed) = (me.clone(), me.clone(), me.clone());
        let filter = Select { id: "replay-filter", label: FILTERS[self.filter].0.into(), width: 240.0, open: self.menu, options }.show(
            move |_, cx| {
                open.update(cx, |s, cx| {
                    s.menu = if s.menu.is_some() { None } else { Some(Instant::now()) };
                    cx.notify();
                })
            },
            move |_, cx| {
                shut.update(cx, |s, cx| {
                    s.menu = None;
                    cx.notify();
                })
            },
            window,
            cx,
        );
        let last = self.round + 1 >= o.v.replay.rounds.len();
        let follow = match &self.focus {
            Some(f) => {
                let (me, f2) = (me.clone(), f.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded_full()
                    .bg(white(0.08))
                    .px(px(10.0))
                    .py(px(4.0))
                    .text_color(INK)
                    .child(format!("Following {}", o.name(Some(f))))
                    .child(div().id("unfollow").child(icon("x-bold", 11.0, FAINT)).on_click(move |_, _, cx| me.update(cx, |s, cx| s.follow(f2.clone(), cx))))
            }
            None => div().child("Click a player to follow them: events then skip through their kills, deaths and assists."),
        };
        let how = format!(
            "Space plays, ← → skip through events. Spots are Riot’s own, recorded at every kill, plant and defuse; {}.{}",
            if self.exact { "between them players stay where they were last recorded" } else { "the straight lines between them are a guess" },
            if o.v.timeline.is_some() { " Ults and explosions are from your replay file." } else { "" }
        );
        panel()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .px(px(20.0))
            .py(px(16.0))
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(round_button("round-back", "skip-back-fill", 14.0, "Previous round", (self.round > 0).then(|| act(|s, cx| s.turn_to(s.round - 1, cx)))).size(px(32.0)))
                    .child(
                        div()
                            .id("play")
                            .flex()
                            .size(px(40.0))
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(WHITE)
                            .child(icon(if self.playing.is_some() { "pause-fill" } else { "play-fill" }, 16.0, BLACK))
                            .on_click(cx.listener(|s, _, _, cx| s.play(cx))),
                    )
                    .child(round_button("round-next", "skip-forward-fill", 14.0, "Next round", (!last).then(|| act(|s, cx| s.turn_to(s.round + 1, cx)))).size(px(32.0)))
                    .child(div().w(px(92.0)).t_sm().tabular().text_color(MUTED).child(format!("{} / {}", time(t), time(r.length))))
                    .child(switch(
                        "heat",
                        "Heatmap",
                        if self.focus.is_some() { "Where the player you follow got kills (green) and died (red), all rounds" } else { "Where everyone died in this match" },
                        self.heat,
                        act(|s, cx| {
                            s.heat = !s.heat;
                            cx.notify();
                        }),
                    ))
                    .child(switch(
                        "exact",
                        "Exact positions",
                        if self.exact {
                            "Players stay where Riot last recorded them (dashed: a while ago). Click to slide them in straight lines instead."
                        } else {
                            "Players slide in straight lines between recorded spots, a guess. Click for recorded spots only."
                        },
                        self.exact,
                        act(|s, cx| {
                            s.exact = !s.exact;
                            cx.notify();
                        }),
                    ))
                    .child(
                        segmented("replay-speed", ["0.5×", "1×", "2×", "4×"], self.speed, move |i, _, cx| {
                            speed.update(cx, |s, cx| {
                                s.speed = i;
                                cx.notify();
                            })
                        })
                        .small(),
                    )
                    .child(div().flex_1())
                    .child(filter)
                    .child(step("event-back", "Prev", before))
                    .child(step("event-next", "Next", after)),
            )
            .child(div().flex().items_center().justify_between().gap(px(20.0)).t_xs().text_color(MUTED).child(follow.flex_none()).child(div().min_w_0().text_right().text_color(FAINT).child(how)))
    }

    fn utility_table(&self, o: &Open, teams: &[String], w: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut columns = Vec::new();
        for team in teams {
            let mut list: Vec<&Utility> = o.utility.iter().filter(|u| o.player(Some(&u.puuid)).is_some_and(|p| p.team_id == *team)).collect();
            list.sort_by(|a, b| b.per_round.unwrap_or(0.0).total_cmp(&a.per_round.unwrap_or(0.0)));
            let mut rows = Vec::new();
            for u in list {
                let who = u.puuid.clone();
                let on = self.focus.as_ref() == Some(&who);
                let casts = u.casts.map(|c| [c.grenade, c.a1, c.a2, c.ult]);
                let agent = o.player(Some(&who)).and_then(|p| p.agent_id.clone()).unwrap_or_default();
                let mut cells = Vec::new();
                for (i, slot) in SLOTS.iter().enumerate() {
                    let ability = o.v.icons.get(&format!("{agent}:{}", slot.to_lowercase()));
                    let n = casts.map(|c| c[i]);
                    let picture = ability.and_then(|a| a.1.clone()).and_then(|u| art(&[u], 20.0, 20.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
                    let kills = u.kills[i];
                    let tip = format!(
                        "{}: {} cast{}{}",
                        ability.map_or(*slot, |a| a.0.as_str()),
                        n.map_or("—".into(), |n| n.to_string()),
                        if n == Some(1) { "" } else { "s" },
                        if kills > 0 { format!(", {kills} kill{}", if kills == 1 { "" } else { "s" }) } else { String::new() }
                    );
                    cells.push(
                        div()
                            .id(ElementId::Name(format!("cast-{who}-{i}").into()))
                            .flex()
                            .w(px(58.0))
                            .items_center()
                            .gap(px(4.0))
                            .child(div().relative().size(px(20.0)).when(n.unwrap_or(0) == 0, |d| d.opacity(0.3)).children(picture))
                            .child(div().t_xs().tabular().text_color(if n.unwrap_or(0) > 0 { INK } else { FAINT }).child(n.map_or("—".into(), |n| n.to_string())))
                            .when(kills > 0, |d| d.child(div().rounded(px(4.0)).bg(white(0.1)).px(px(3.0)).body(10.0, 13.0).semibold().text_color(INK).child(format!("{kills}K"))))
                            .tooltip(tooltip(tip)),
                    );
                }
                let picture = face(o.face(Some(&who)), 28.0, 8.0, window, cx);
                let id = ElementId::Name(format!("util-{who}").into());
                rows.push(
                    div()
                        .id(id)
                        .h(px(46.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .rounded(px(16.0))
                        .px(px(8.0))
                        .py(px(6.0))
                        .map(|d| if on { d.bg(white(0.1)) } else { d.hover(|s| s.bg(white(0.04))) })
                        .child(div().flex_none().rounded(px(10.0)).border_2().border_color(o.color(Some(&who))).child(picture))
                        .child(div().flex_1().min_w_0().truncate().t_sm().text_color(INK).child(o.name(Some(&who))))
                        .children(cells)
                        .child(div().w(px(48.0)).text_right().t_xs().tabular().text_color(MUTED).child(u.per_round.map_or("—".into(), |n| format!("{n}/rd"))))
                        .on_click(cx.listener(move |s, _, _, cx| s.follow(who.clone(), cx))),
                );
            }
            columns.push(div().w(px((w - 26.0) / 2.0)).flex().flex_col().children(rows));
        }
        panel()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(20.0))
                    .py(px(12.0))
                    .child(label("Utility"))
                    .child(div().t_xs().text_color(FAINT).child("Casts over the whole match (Riot doesn’t record where utility landed), and kills with each ability")),
            )
            .child(div().flex().border_t_1().border_color(white(0.06)).p(px(12.0)).children(columns))
    }

    fn round_events(&self, o: &Open, r: &ReplayRound, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let now = self.t as i64;
        let won = r.winning_team.as_ref() == Some(&o.mine);
        let mut rows: Vec<(i64, Div)> = Vec::new();
        let who = |p: Option<&str>| div().medium().text_color(o.color(p)).child(o.name(p));
        for k in &r.kills {
            let gun = o.icon(k).and_then(|i| i.1.clone()).and_then(|u| art(&[u], 52.0, 16.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
            let near = k
                .victim_at
                .as_ref()
                .and_then(|p| o.v.callouts.iter().min_by(|a, b| ((a.x - p.x).powi(2) + (a.y - p.y).powi(2)).total_cmp(&((b.x - p.x).powi(2) + (b.y - p.y).powi(2)))))
                .map(|c| c.name.clone());
            let chip = |t: String, bg: Rgba, fg: Rgba| div().rounded_full().bg(bg).px(px(6.0)).t_2xs().semibold().text_color(fg).child(t);
            rows.push((
                k.t,
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(12.0))
                    .child(who(k.killer.as_deref()))
                    .child(div().relative().w(px(52.0)).h(px(16.0)).children(gun))
                    .child(who(Some(&k.victim)))
                    .when(k.trade, |d| d.child(chip("Trade".into(), white(0.1), INK)))
                    .when(k.streak >= 3, |d| d.child(chip(if k.streak >= 5 { "ACE".into() } else { format!("{}K", k.streak) }, alpha(WARN, 0.16), WARN)))
                    .when(!k.assistants.is_empty(), |d| {
                        d.child(div().min_w_0().truncate().t_xs().text_color(FAINT).child(format!("+ {}", k.assistants.iter().map(|a| o.name(Some(a))).collect::<Vec<_>>().join(", "))))
                    })
                    .children(near.map(|n| div().ml_auto().t_xs().text_color(FAINT).child(n))),
            ));
        }
        let by = |p: Option<&str>| div().text_color(MUTED).child(format!("by {}", o.name(p)));
        let words = |c: Rgba, t: String| div().text_color(c).child(t);
        if let Some(p) = &r.plant {
            rows.push((p.t, div().flex().gap(px(6.0)).child(words(SPIKE, format!("Spike planted{}", p.site.as_ref().map_or(String::new(), |s| format!(" on {s}"))))).child(by(p.player.as_deref()))));
        }
        if let Some(p) = &r.defuse {
            rows.push((p.t, div().flex().gap(px(6.0)).child(words(DEFUSE, "Spike defused".into())).child(by(p.player.as_deref()))));
        }
        if let Some(l) = &o.v.timeline {
            rows.extend(
                l.ults
                    .iter()
                    .filter(|u| u.round == r.n)
                    .map(|u| (u.t, div().flex().gap(px(6.0)).child(who(u.player.as_deref())).child(words(ULT, format!("used their ultimate{}", if u.buy { " in the buy phase" } else { "" }))))),
            );
            rows.extend(l.explosions.iter().filter(|u| u.round == r.n).map(|u| (u.t, words(SPIKE, "Spike exploded".into()))));
        }
        rows.sort_by_key(|r| r.0);
        let none = rows.is_empty();
        let n = r.n;
        let rows: Vec<_> = rows
            .into_iter()
            .enumerate()
            .map(|(i, (t, d))| {
                div()
                    .id(("event", i))
                    .h(px(37.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .border_t_1()
                    .border_color(white(0.05))
                    .px(px(20.0))
                    .py(px(8.0))
                    .t_sm()
                    .hover(|s| s.bg(white(0.03)))
                    .when(t > now, |d| d.opacity(0.5))
                    .child(div().w(px(40.0)).flex_none().t_xs().tabular().text_color(FAINT).child(time(t)))
                    .child(d)
                    .on_click(cx.listener(move |s, _, _, cx| s.jump_to(n, t, 1200, cx)))
            })
            .collect();
        let how = match r.result.as_deref() {
            Some("Eliminated") => "Elimination",
            Some("Round timer expired") => "Time ran out",
            Some(s) => s,
            None => "—",
        };
        panel()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .px(px(20.0))
                    .py(px(12.0))
                    .child(label(format!("Round {} · {how}", r.n + 1)))
                    .child(div().t_xs().text_color(if won { ALLY } else { ENEMY }).child(if won { "Won" } else { "Lost" })),
            )
            .children(rows)
            .when(none, |d| d.child(div().px(px(20.0)).py(px(12.0)).t_sm().text_color(MUTED).child("Nothing recorded this round.")))
    }

    /// A piece at this size, drawn again only when it has to be.
    fn part(&self, o: &Open, r: &ReplayRound, piece: Piece, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.t as i64;
        let so_far = o.marks.iter().filter(|e| e.round == r.n && e.t <= t).count();
        let now = Some((self.round, so_far, self.focus.clone(), self.id.clone()));
        let part = self.parts[piece as usize].clone();
        let p = part.read(cx);
        if p.width != w || p.made != now {
            part.update(cx, |p, cx| {
                (p.width, p.made) = (w, now);
                cx.notify();
            });
        }
        div().w(px(w)).h(px(h)).flex_none().child(part.cached(StyleRefinement::default().size_full())).into_any_element()
    }

    fn viewer(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let back = btn("all-replays", "Replays").small().icon("caret-left-bold", 14.0).tone(Tone::Ghost).on_click({
            let me = cx.entity();
            move |_, cx| {
                me.update(cx, |s, cx| {
                    s.menu = None;
                    s.close(cx);
                })
            }
        });
        let d = div().flex().flex_col().gap(px(16.0));
        let Some(o) = &self.open else {
            return d.child(div().flex().child(back)).child(match &self.view.err {
                Some(e) => error_note(e.clone()),
                None => div().h(px(560.0)).child(skeleton("replay", 20.0)),
            });
        };
        let rounds = &o.v.replay.rounds;
        let Some(r) = rounds.get(self.round) else { return d.child(div().flex().child(back)).child(note("", "Riot has no rounds for this match, so there is nothing to draw.")) };
        let teams = &o.teams;
        let score = |t: &str| rounds[..self.round].iter().filter(|r| r.winning_team.as_deref() == Some(t)).count().to_string();
        let words = [Some(queue_tag(o.v.replay.queue_id.as_deref())), (o.v.replay.start_time > 0).then(|| when::moment(o.v.replay.start_time))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let file = o.v.has_file.then(|| {
            let path = self.model.read(cx).backend.replays.demos.join(format!("{}.vrf", self.id.as_deref().unwrap_or_default()));
            btn("show-file", "Show file").small().icon("folder-open-regular", 14.0).tone(Tone::Ghost).on_click(move |_, cx| cx.reveal_path(&path))
        });
        let strip: Vec<_> = rounds
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let (on, won) = (i == self.round, x.winning_team.as_ref() == Some(&o.mine));
                div()
                    .id(("round", i))
                    .flex()
                    .flex_col()
                    .w(px(34.0))
                    .h(px(44.0))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .gap(px(3.0))
                    .rounded(px(12.0))
                    .t_2xs()
                    .semibold()
                    .tabular()
                    .map(|d| if on { d.bg(WHITE).text_color(BLACK) } else { d.bg(white(0.05)).text_color(MUTED).hover(|s| s.bg(white(0.1))) })
                    .child((x.n + 1).to_string())
                    .child(div().w(px(16.0)).h(px(4.0)).rounded_full().bg(if x.winning_team.is_none() {
                        CLEAR
                    } else if won {
                        ALLY
                    } else {
                        ENEMY
                    }))
                    .tooltip(tooltip(format!("Round {} · {}{}", x.n + 1, if won { "won" } else { "lost" }, x.result.as_ref().map_or(String::new(), |r| format!(" · {r}")))))
                    .on_click(cx.listener(move |s, _, _, cx| s.turn_to(i, cx)))
            })
            .collect();
        let side = (width * 0.19).clamp(180.0, 240.0);
        let size = (width - side * 2.0 - 32.0).min(f32::from(window.viewport_size().height) - 270.0).clamp(360.0, 680.0).floor();
        let missing = match &o.v.timeline {
            None if o.v.has_file => {
                Some("Your replay file for this match couldn’t be read, so ults and spike explosions are missing. Everything else comes from Riot’s match data as usual.".to_owned())
            }
            Some(t) if t.aligned.len() < rounds.len() => {
                Some(format!("Your replay file lined up with {} of {} rounds; ults and explosions show for those rounds only.", t.aligned.len(), rounds.len()))
            }
            _ => None,
        };
        let of = |t: &String| o.v.replay.players.iter().filter(|p| p.team_id == *t).count() as f32;
        let most = teams.iter().map(of).fold(0.0, f32::max);
        let left = self.part(o, r, Piece::Left, side, 22.0 + of(&teams[0]) * 60.0, cx);
        let right = teams.get(1).map(|t| self.part(o, r, Piece::Right, side, 22.0 + of(t) * 60.0, cx));
        let casts = o.utility.iter().any(|u| u.casts.is_some() || u.kills.iter().any(|k| *k > 0)).then(|| self.part(o, r, Piece::Utility, width, 68.0 + most * 46.0, cx));
        let spikes = usize::from(r.plant.is_some()) + usize::from(r.defuse.is_some()) + o.v.timeline.as_ref().map_or(0, |l| l.ults.iter().chain(&l.explosions).filter(|u| u.round == r.n).count());
        let rows = (r.kills.len() + spikes).max(1) as f32;
        let round = self.part(o, r, Piece::Round, width, 44.0 + rows * 37.0, cx);
        d.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(back)
                .child(div().flex_1().min_w_0().child(div().truncate().t_head(20.0).text_color(INK).child(o.v.map.clone())).child(div().t_xs().text_color(MUTED).child(words)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .t_num(24.0)
                        .child(div().text_color(ALLY).child(score(&teams[0])))
                        .child(div().text_color(FAINT).child(":"))
                        .child(div().text_color(ENEMY).child(teams.get(1).map_or("0".into(), |t| score(t)))),
                )
                .children(file),
        )
        .child(div().flex().flex_wrap().gap(px(4.0)).children(strip))
        .children(missing.map(|m| note("", &m)))
        .when(!o.v.replay.has_positions, |d| {
            d.child(note("", "Riot sent no positions for this match (deathmatch and some modes don’t record them), so the map stays empty. The kills and events still work."))
        })
        .child(div().flex().items_start().justify_between().gap(px(16.0)).child(left).child(self.map(o, r, size, window, cx)).children(right))
        .child(self.transport(o, r, window, cx))
        .children(casts)
        .child(round)
    }
}

crate::shell::page!(Replays);

impl Render for Replays {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        self.tick(cx);
        let (width, _) = page_width(&self.scroll, 1400.0, window);
        let body = if self.id.is_some() { self.viewer(width, window, cx) } else { self.list_page(window, cx) };
        page("replays", &self.scroll, |s: &mut Self| &mut s.scroll, 1400.0, body, window, cx).id("replays-keys").track_focus(&self.keys).on_key_down(cx.listener(Self::on_key))
    }
}
