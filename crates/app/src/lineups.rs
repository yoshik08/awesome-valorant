//! Lineups (`screens/Lineups.tsx`): Blitz.gg's library by agent and map, and your own with notes, links and pictures.

use crate::backend::{Level, Model};
use crate::load::{self, Load};
use crate::modal::Frame;
use crate::motion::Scroller;
use crate::pictures::Look;
use crate::player::{PlayerEvent, VideoPlayer};
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use sv_core::lineups::{Library, Lineup, Tip, elsewhere, is_link, key as blitz_key};
use sv_shared::format::locale_compare;

const ATTACK: Rgba = Rgba { r: 1.0, g: 0.42, b: 0.42, a: 1.0 };
const DEFENSE: Rgba = Rgba { r: 0.353, g: 0.690, b: 1.0, a: 1.0 };
const SITES: [&str; 4] = ["A", "B", "C", "Mid"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Map,
    Ability,
    ShowAgent,
    ShowMap,
    Agent,
    OnMap,
    Site,
}

#[derive(Clone, PartialEq)]
struct Filter {
    /// Which library: where it lies in memory, and how long it is.
    of: (usize, usize),
    side: usize,
    ability: Option<String>,
    stars: HashSet<String>,
    only: bool,
    typed: String,
}

/// (id, name, icon)
type Named = (String, String, Option<String>);

pub struct Lineups {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    tab: usize,
    agents: Vec<Named>,
    maps: Vec<Named>,
    /// `None`: all of them.
    agent: Option<usize>,
    map: Option<usize>,
    side: usize,
    ability: Option<String>,
    library: Load<Arc<Library>>,
    /// What of it is shown, and what that was worked out from.
    shown: Option<(Filter, Rc<Vec<usize>>)>,
    stars: HashSet<String>,
    only_stars: bool,
    search: Entity<InputState>,
    over: Option<String>,
    menu: Option<(Menu, Instant)>,
    /// Where the map and its cards are on the page, and how high: the map stays in sight beside them.
    row: Rc<Cell<(f32, f32)>>,
    /// The part of the page that was on screen last, from its top.
    seen: (f32, f32),
    mine: Vec<Lineup>,
    show_agent: Option<String>,
    show_map: Option<String>,
    draft: Lineup,
    title: Entity<InputState>,
    link: Entity<InputState>,
    notes: Entity<TextareaState>,
    scroll: Scroller,
    _subs: Vec<Subscription>,
}

/// Blitz's keys whose words can't be guessed, as the game writes them.
const ABILITIES: [(&str, &str); 47] = [
    ("arcrose", "Arc Rose"),
    ("barriermesh", "Barrier Mesh"),
    ("barrierorb", "Barrier Orb"),
    ("bladestorm", "Blade Storm"),
    ("blastpack", "Blast Pack"),
    ("boombot", "Boom Bot"),
    ("convergentpaths", "Convergent Paths"),
    ("cosmicdivide", "Cosmic Divide"),
    ("cybercage", "Cyber Cage"),
    ("darkcover", "Dark Cover"),
    ("dimensionaldrift", "Dimensional Drift"),
    ("fastlane", "Fast Lane"),
    ("faultline", "Fault Line"),
    ("flashdrive", "FLASH/drive"),
    ("fragment", "FRAG/ment"),
    ("fromtheshadows", "From the Shadows"),
    ("gravitywell", "Gravity Well"),
    ("guidedsalvo", "Guided Salvo"),
    ("guidinglight", "Guiding Light"),
    ("highgear", "High Gear"),
    ("hightide", "High Tide"),
    ("hothands", "Hot Hands"),
    ("killcontract", "Kill Contract"),
    ("moshpit", "Mosh Pit"),
    ("novapulse", "Nova Pulse"),
    ("orbitalstrike", "Orbital Strike"),
    ("owldrone", "Owl Drone"),
    ("paintshells", "Paint Shells"),
    ("poisoncloud", "Poison Cloud"),
    ("reconbolt", "Recon Bolt"),
    ("relaybolt", "Relay Bolt"),
    ("rollingthunder", "Rolling Thunder"),
    ("runitback", "Run It Back"),
    ("shockbolt", "Shock Bolt"),
    ("shroudedstep", "Shrouded Step"),
    ("skysmoke", "Sky Smoke"),
    ("sloworb", "Slow Orb"),
    ("snakebite", "Snake Bite"),
    ("sonicsensor", "Sonic Sensor"),
    ("specialdelivery", "Special Delivery"),
    ("stealthdrone", "Stealth Drone"),
    ("steelgarden", "Steel Garden"),
    ("stimbeacon", "Stim Beacon"),
    ("stormsurge", "Storm Surge"),
    ("toxicscreen", "Toxic Screen"),
    ("viperspit", "Viper’s Pit"),
    ("zeropoint", "ZERO/point"),
];

/// "reconbolt" -> "Recon Bolt".
fn ability_name(k: Option<&str>) -> String {
    let Some(k) = k else { return "Ability".into() };
    if let Ok(i) = ABILITIES.binary_search_by_key(&k, |a| a.0) {
        return ABILITIES[i].1.into();
    }
    k.chars().next().map(|c| c.to_uppercase().collect::<String>() + &k[c.len_utf8()..]).unwrap_or_default()
}

fn about(t: &Tip) -> Div {
    let side = t.side.as_deref().map_or("", |s| if s == "attack" { " · Attack" } else { " · Defense" });
    let hard = t.difficulty.as_ref().map(|d| {
        let c = match d.as_str() {
            "easy" => WIN,
            "medium" => WARN,
            "hard" => LOSS,
            _ => MUTED,
        };
        div().text_color(c).child(format!("· {}", title_case(d)))
    });
    div().flex().gap(px(4.0)).t_xs().text_color(MUTED).child(format!("{}{side}", ability_name(t.ability.as_deref()))).children(hard)
}

/// "agent/map/tip"
fn star_of(t: &Tip) -> String {
    format!("{}/{}/{}", t.agent, t.map, t.id)
}

fn icon_all(on: bool) -> Svg {
    icon(if on { "squares-four-fill" } else { "squares-four-regular" }, 18.0, if on { INK } else { MUTED })
}

fn label(t: impl Into<SharedString>) -> Div {
    div().t_xs().medium().text_color(MUTED).child(t.into())
}

impl Lineups {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title (e.g. A main molly from spawn)"));
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        let notes = cx.new(|cx| TextareaState::new(window, cx).placeholder("Notes"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search lineups"));
        let subs = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |s: &mut Self, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.scroll.jump(0.0);
                }
                cx.notify();
            }),
            cx.subscribe_in(&link, window, |s, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.add_link(window, cx);
                }
                cx.notify();
            }),
        ];
        let b = &model.read(cx).backend;
        let stars = b.settings.text("lineupFavorites").map(|t| t.split('\n').filter(|s| !s.is_empty()).map(str::to_owned).collect()).unwrap_or_default();
        let mine = b.lineups.mine().unwrap_or_default();
        Self {
            model,
            shell,
            tab: 0,
            agents: Vec::new(),
            maps: Vec::new(),
            agent: None,
            map: None,
            side: 0,
            ability: None,
            library: Load::default(),
            shown: None,
            stars,
            only_stars: false,
            search,
            over: None,
            menu: None,
            row: Rc::default(),
            seen: (0.0, 2000.0),
            mine,
            show_agent: None,
            show_map: None,
            draft: Lineup::default(),
            title,
            link,
            notes,
            scroll: Scroller::default(),
            _subs: subs,
        }
    }

    /// 0 the library, 1 your own.
    pub fn pick(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.tab = tab;
        self.scroll.jump(0.0);
        cx.notify();
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        if !self.agents.is_empty() {
            return;
        }
        let b = self.model.read(cx).backend.clone();
        let job = b.rt.spawn({
            let b = b.clone();
            async move { b.social.browse().await }
        });
        cx.spawn(async move |this, cx| {
            let v = job.await.unwrap_or_default();
            _ = this.update(cx, |s, cx| {
                let list = |k: &str| {
                    let word = |v: &Value| v.as_str().map(str::to_owned);
                    let mut l: Vec<Named> = v[k].as_array().into_iter().flatten().filter_map(|x| Some((word(&x["id"])?, word(&x["name"])?, word(&x["icon"])))).collect();
                    l.sort_by(|a, b| locale_compare(&a.1, &b.1));
                    l
                };
                (s.agents, s.maps) = (list("agents"), list("maps"));
                (s.agent, s.map) = (None, s.maps.iter().position(|x| x.1 == "Ascent"));
                s.read(false, cx);
            });
        })
        .detach();
    }

    pub fn hide(&mut self) {
        self.menu = None;
    }

    fn read(&mut self, again: bool, cx: &mut Context<Self>) {
        if self.agents.is_empty() {
            return cx.notify();
        }
        let names = |l: &[Named], at: Option<usize>| at.map_or_else(|| l.iter().map(|x| x.1.clone()).collect(), |i| l.get(i).map(|x| x.1.clone()).into_iter().collect::<Vec<_>>());
        let (agents, maps) = (names(&self.agents, self.agent), names(&self.maps, self.map));
        if !again {
            self.library.v = None;
            self.ability = None;
        }
        let b = self.model.read(cx).backend.clone();
        let job = load::run(
            b,
            cx,
            move |b, show: load::Show<Arc<Library>>| async move {
                match (&agents[..], &maps[..]) {
                    ([a], [m]) => show(Arc::new(b.lineups.library(a, m, again).await?)),
                    _ => b.lineups.many(&agents, &maps, again, |l| show(Arc::new(l))).await?,
                }
                Ok(())
            },
            |s, r, cx| {
                match r {
                    Ok(v) => {
                        s.library.v = Some(v);
                    }
                    Err(e) => (s.library.busy, s.library.err) = (false, e),
                }
                cx.notify();
            },
        );
        (self.library.busy, self.library.err, self.library.job) = (true, None, job);
        cx.notify();
    }

    /// "kayo" -> "KAY/O"
    fn called(&self, l: &[Named], blitz: &str) -> String {
        l.iter().find(|x| blitz_key(&x.1) == blitz).map_or_else(|| title_case(blitz), |x| x.1.clone())
    }

    /// Which agent and map a card is about, where the page shows several.
    fn whose(&self, t: &Tip) -> Option<String> {
        let agent = self.agent.is_none().then(|| self.called(&self.agents, &t.agent));
        let map = self.map.is_none().then(|| self.called(&self.maps, &t.map));
        match (agent, map) {
            (Some(a), Some(m)) => Some(format!("{a} · {m}")),
            (a, m) => a.or(m),
        }
    }

    fn star(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.stars.remove(&key) {
            self.stars.insert(key);
        }
        let mut l: Vec<&str> = self.stars.iter().map(String::as_str).collect();
        l.sort_unstable();
        self.model.read(cx).backend.settings.set("lineupFavorites", json!(l.join("\n")));
        cx.notify();
    }

    fn open(&self, t: &Tip, window: &mut Window, cx: &mut Context<Self>) {
        let (model, shell, focus, tip) = (self.model.clone(), self.shell.clone(), cx.focus_handle(), t.clone());
        let agent = self.called(&self.agents, &tip.agent);
        let keys = focus.clone();
        let sound = model.read(cx).backend.settings.bool("soundOn", true);
        let player = tip.video.clone().map(|v| cx.new(|cx| VideoPlayer::new(v, sound, (1280, 720), cx)));
        let view = cx.new(|cx: &mut Context<TipSheet>| {
            let sub = player.as_ref().map(|p| {
                cx.subscribe(p, |s: &mut TipSheet, _, e, cx| {
                    if let PlayerEvent::Sound(on) = e {
                        s.model.read(cx).backend.settings.set("soundOn", json!(on));
                    }
                })
            });
            TipSheet { model, shell, focus, since: Instant::now(), tip, agent, player, _sub: sub }
        });
        _ = self.shell.update(cx, |s, cx| s.open_over(view.into(), &keys, window, cx));
    }

    // ---------- your own ----------

    fn add_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.link.read(cx).value().trim().to_owned();
        if is_link(&l) {
            self.draft.links.push(l);
            self.link.update(cx, |i, cx| i.set_value("", window, cx));
            cx.notify();
        }
    }

    fn add_picture(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let picked = crate::out::choose(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Add".into()) }, cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            for p in paths {
                match b.lineups.add_picture(&p) {
                    Ok(u) => {
                        _ = this.update(cx, |s, cx| {
                            s.draft.images.push(u);
                            cx.notify();
                        })
                    }
                    Err(e) => b.toast(Level::Error, e),
                }
            }
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut l = std::mem::take(&mut self.draft);
        l.title = self.title.read(cx).value().to_string();
        l.notes = Some(self.notes.read(cx).value().to_string());
        let b = self.model.read(cx).backend.clone();
        match b.lineups.save(l.clone()) {
            Ok(all) => {
                self.mine = all;
                self.title.update(cx, |i, cx| i.set_value("", window, cx));
                self.notes.update(cx, |i, cx| i.set_value("", window, cx));
                b.toast(Level::Ok, "Lineup saved");
            }
            Err(e) => {
                self.draft = l;
                b.toast(Level::Error, e);
            }
        }
        cx.notify();
    }

    fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let b = &self.model.read(cx).backend;
        match b.lineups.delete(id) {
            Ok(all) => self.mine = all,
            Err(e) => b.toast(Level::Error, e),
        }
        cx.notify();
    }

    #[cfg(feature = "shots")]
    pub fn try_out(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) -> String {
        let (verb, arg) = what.split_once(' ').unwrap_or((what, ""));
        match verb {
            "tab" => self.tab = arg.parse().unwrap_or(0),
            "side" => self.side = arg.parse().unwrap_or(0),
            "map" => {
                self.map = self.maps.iter().position(|m| m.1 == arg);
                self.read(false, cx);
            }
            "agent" => {
                self.agent = self.agents.iter().position(|m| m.1 == arg);
                self.read(false, cx);
            }
            "search" => self.search.update(cx, |i, cx| i.set_value(arg.to_owned(), window, cx)),
            "star" => {
                if let Some(k) = self.library.v.as_ref().and_then(|v| v.tips.get(1).map(star_of)) {
                    self.star(k, cx);
                }
            }
            "open" => {
                if let Some(t) = self.library.v.as_ref().and_then(|v| v.tips.first().cloned()) {
                    self.open(&t, window, cx);
                }
            }
            "picture" => {
                if let Ok(u) = self.model.read(cx).backend.lineups.add_picture(std::path::Path::new(arg)) {
                    self.draft.images.push(u);
                }
            }
            "save" => {
                self.title.update(cx, |i, cx| i.set_value(arg.to_owned(), window, cx));
                self.draft.agent_id = self.agents.get(self.agent.unwrap_or(0)).map(|a| a.0.clone());
                self.draft.links.push("https://example.com/clip".into());
                self.save(window, cx);
            }
            "delete" => {
                if let Some(id) = self.mine.first().map(|l| l.id.clone()) {
                    self.delete(&id, cx);
                }
            }
            _ => {}
        }
        cx.notify();
        format!(
            "{} agents, {:?} tips, stale {:?}, layout {:?}, error {:?}, {} own, {} starred",
            self.agents.len(),
            self.library.v.as_ref().map(|v| v.tips.len()),
            self.library.v.as_ref().map(|v| v.stale),
            self.library.v.as_ref().map(|v| v.layouts.len()),
            self.library.err,
            self.mine.len(),
            self.stars.len()
        )
    }

    fn select(
        &self,
        id: &'static str,
        which: Menu,
        wide: f32,
        shown: String,
        options: Vec<(Option<String>, String)>,
        now: Option<&String>,
        pick: fn(&mut Self, Option<String>, &mut Context<Self>),

        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.menu.filter(|m| m.0 == which).map(|m| m.1);
        let me = cx.entity();
        let options = options
            .into_iter()
            .map(|(key, name)| {
                let (me, on) = (me.clone(), key.as_ref() == now);
                (
                    name.into(),
                    None,
                    on,
                    click(move |_, cx| {
                        me.update(cx, |s, cx| {
                            s.menu = None;
                            pick(s, key.clone(), cx);
                            cx.notify();
                        })
                    }),
                )
            })
            .collect();
        let shut = me.clone();
        Select { id, label: shown.into(), width: 220.0, open, options }.show_as(
            wide,
            36.0,
            move |_, cx| {
                me.update(cx, |s, cx| {
                    s.menu = if s.menu.is_some_and(|m| m.0 == which) { None } else { Some((which, Instant::now())) };
                    cx.notify();
                })
            },
            move |_, cx| {
                shut.update(cx, |s, cx| {
                    s.menu = None;
                    cx.notify();
                })
            },
        )
    }

    /// A list with "any" on top.
    fn any(first: &str, l: &[Named]) -> Vec<(Option<String>, String)> {
        std::iter::once((None, first.to_owned())).chain(l.iter().map(|x| (Some(x.0.clone()), x.1.clone()))).collect()
    }

    fn name_of(l: &[Named], id: Option<&String>, none: &str) -> String {
        l.iter().find(|x| Some(&x.0) == id).map_or(none.into(), |x| x.1.clone())
    }

    /// The chosen side, ability and words, favourites first. Worked out once, not for every frame.
    fn list(&mut self, cx: &App) -> Rc<Vec<usize>> {
        let Some(v) = self.library.v.clone() else { return Rc::default() };
        let typed = self.search.read(cx).value().to_lowercase();
        let now = Filter { of: (Arc::as_ptr(&v) as usize, v.tips.len()), side: self.side, ability: self.ability.clone(), stars: self.stars.clone(), only: self.only_stars, typed };
        if let Some((_, l)) = self.shown.as_ref().filter(|s| s.0 == now) {
            return l.clone();
        }
        let words: Vec<&str> = now.typed.split_whitespace().collect();
        let side = [None, Some("attack"), Some("defense")][self.side];
        let has = |t: &Tip| {
            let text = [&t.title, t.description.as_deref().unwrap_or_default(), &ability_name(t.ability.as_deref()), &self.called(&self.agents, &t.agent), &self.called(&self.maps, &t.map)]
                .join(" ")
                .to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let mut l: Vec<(bool, usize)> = Vec::new();
        for (i, t) in v.tips.iter().enumerate() {
            let star = !self.stars.is_empty() && self.stars.contains(&star_of(t));
            if (side.is_none() || t.side.as_deref() == side) && (self.ability.is_none() || t.ability == self.ability) && (!self.only_stars || star) && (words.is_empty() || has(t)) {
                l.push((!star, i));
            }
        }
        l.sort_by_key(|x| x.0);
        let l = Rc::new(l.into_iter().map(|x| x.1).collect::<Vec<_>>());
        self.shown = Some((now, l.clone()));
        l
    }

    fn library_tab(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.agents.is_empty() {
            return div().h(px(256.0)).child(skeleton("lineups", 20.0));
        }
        let me = cx.entity();
        let mut faces = Vec::new();
        let all = ("All agents".to_owned(), None);
        let each = std::iter::once((None, &all.0, &all.1)).chain(self.agents.iter().enumerate().map(|(i, a)| (Some(i), &a.1, &a.2)));
        for (i, name, icon) in each {
            let on = i == self.agent;
            let picture = match i {
                Some(_) => face(icon.as_ref(), 40.0, 22.0, window, cx).bg(CLEAR),
                None => div().flex().size(px(40.0)).items_center().justify_center().rounded_full().bg(white(0.08)).child(icon_all(on)),
            };
            faces.push(
                div()
                    .id(("agent", i.map_or(0, |i| i + 1)))
                    .flex()
                    .flex_col()
                    .w(px(60.0))
                    .flex_none()
                    .items_center()
                    .gap(px(4.0))
                    .rounded(px(28.0))
                    .px(px(4.0))
                    .py(px(6.0))
                    .body(11.0, 14.0)
                    .medium()
                    .text_color(if on { INK } else { MUTED })
                    .map(|d| if on { d.bg(white(0.14)) } else { d.hover(|s| s.bg(white(0.06)).text_color(INK)) })
                    .child(picture.when(!on, |d| d.opacity(0.7)))
                    .child(div().w_full().truncate().text_center().child(name.clone()))
                    .press(cx.listener(move |s, _, _, cx| {
                        s.agent = i;
                        s.read(false, cx);
                    })),
            );
        }
        let v = self.library.v.clone();
        let list = self.list(cx);
        let mut abilities: Vec<String> = Vec::new();
        for a in v.iter().flat_map(|v| &v.tips).filter_map(|t| t.ability.clone()) {
            if !abilities.contains(&a) {
                abilities.push(a);
            }
        }
        let map_name = self.map.and_then(|i| self.maps.get(i)).map_or_else(|| "All maps".to_owned(), |m| m.1.clone());
        let maps = Self::any("All maps", &self.maps);
        let now = self.map.and_then(|i| self.maps.get(i)).map(|m| m.0.clone());
        let map = self.select(
            "lineup-map",
            Menu::Map,
            0.0,
            map_name.clone(),
            maps,
            now.as_ref(),
            |s, id, cx| {
                s.map = s.maps.iter().position(|m| Some(&m.0) == id.as_ref());
                s.read(false, cx);
            },
            cx,
        );
        let ability = (abilities.len() > 1).then(|| {
            let options = std::iter::once((None, "All abilities".to_owned())).chain(abilities.iter().map(|a| (Some(a.clone()), ability_name(Some(a))))).collect();
            let shown = self.ability.as_deref().map_or("All abilities".into(), |a| ability_name(Some(a)));
            self.select("lineup-ability", Menu::Ability, 0.0, shown, options, self.ability.as_ref(), |s, a, _| s.ability = a, cx)
        });
        let (pick, again) = (me.clone(), me);
        let wall = self.model.read(cx).backend.time.wall_ms();
        let only = self.only_stars;
        let search = div().flex().w(px(170.0)).h(px(32.0)).items_center().gap(px(8.0)).rounded_full().bg(white(0.08)).px(px(12.0)).child(icon("magnifying-glass-bold", 13.0, FAINT));
        let search = search.reached().child(Input::new(&self.search).text_size(px(13.0)).px_0().appearance(false));
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.0))
            .child(search)
            .child(map)
            .child(
                segmented("lineup-side", ["Both sides", "Attack", "Defense"], self.side, move |i, _, cx| {
                    pick.update(cx, |s, cx| {
                        s.side = i;
                        cx.notify();
                    })
                })
                .small(),
            )
            .children(ability)
            .child(
                div()
                    .id("only-stars")
                    .flex()
                    .h(px(32.0))
                    .items_center()
                    .gap(px(6.0))
                    .rounded_full()
                    .px(px(12.0))
                    .t_sm()
                    .medium()
                    .map(|d| if only { d.bg(WHITE).text_color(BLACK) } else { d.bg(white(0.08)).text_color(MUTED).hover(|s| s.text_color(INK)) })
                    .child(icon(if only { "star-fill" } else { "star-bold" }, 13.0, if only { BLACK } else { MUTED }))
                    .child("Favourites")
                    .press(cx.listener(|s, _, _, cx| {
                        s.only_stars = !s.only_stars;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .children(
                v.as_ref()
                    .filter(|_| width > 860.0)
                    .and_then(|v| v.fetched_at.map(|t| div().t_xs().text_color(MUTED).child(format!("{}updated {}", if v.stale { "Offline copy · " } else { "" }, ago(t, wall))))),
            )
            .child(
                round_button("lineup-refresh", "arrow-clockwise-bold", 14.0, "Refresh", (!self.library.busy).then(|| click(move |_, cx| again.update(cx, |s, cx| s.read(true, cx))))).size(px(32.0)),
            );
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(div().mx(px(-4.0)).child(crate::rail::rolling("lineup-agents", div().flex().gap(px(6.0)).px(px(4.0)).pb(px(16.0)).children(faces)).across()))
            .child(bar);
        if let Some(e) = &self.library.err {
            out = out.child(error_note(e.clone()));
        }
        let Some(v) = v else { return out.when(self.library.err.is_none(), |d| d.child(div().h(px(288.0)).child(skeleton("tips", 20.0)))) };
        let nothing_typed = self.search.read(cx).value().is_empty();
        let shown: Vec<&Tip> = list.iter().filter_map(|i| v.tips.get(*i)).collect();
        let source = v.source.clone();
        let credit = div()
            .flex()
            .gap(px(4.0))
            .t_xs()
            .text_color(FAINT)
            .child("Lineups and clips by")
            .child(
                div()
                    .id("blitz")
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .text_color(MUTED)
                    .hover(|s| s.text_color(INK).underline())
                    .child("Blitz.gg")
                    .child(icon("arrow-square-out-bold", 11.0, MUTED))
                    .press(move |_, _, cx| crate::out::web(&source, cx)),
            )
            .child(", fetched when you open an agent and map and kept here.");
        let (agent, map) = (self.agent.and_then(|i| self.agents.get(i)).map(|a| a.1.as_str()), self.map.and_then(|i| self.maps.get(i)).map(|m| m.1.as_str()));
        let more = elsewhere(agent, map).map(|(name, to)| btn(name, name).icon_after("arrow-square-out-bold", 13.0).small().on_click(move |_, cx| crate::out::web(&to, cx)));
        let about_what = [agent, map].into_iter().flatten().collect::<Vec<_>>().join(" on ");
        let more_for = if about_what.is_empty() { "Thousands more, in your browser:".to_owned() } else { format!("More for {about_what}, in your browser:") };
        let more = div().flex().flex_wrap().items_center().gap(px(10.0)).child(div().t_sm().text_color(MUTED).child(more_for)).children(more);
        let credit = div().flex().flex_col().gap(px(12.0)).child(more).child(credit);
        if shown.is_empty() {
            let why = if only && !v.tips.is_empty() {
                "No favourites here yet. The star on a lineup adds it.".to_owned()
            } else if !v.tips.is_empty() {
                if nothing_typed { "No lineups for this side or ability.".into() } else { "Nothing found.".into() }
            } else if self.library.busy {
                "Lineups are on their way…".into()
            } else {
                format!(
                    "Blitz has no lineups for {} yet. They exist mostly for agents with throwable or bouncing utility (Sova, Viper, Brimstone, Killjoy, KAY/O, Fade, Gekko…).",
                    if about_what.is_empty() { "this" } else { &about_what }
                )
            };
            return out.child(note("", &why)).child(credit);
        }
        let layout = self.map.and_then(|i| self.maps.get(i)).and_then(|m| v.layouts.get(&blitz_key(&m.1)));
        let map_size = if layout.is_some() { (f32::from(window.viewport_size().width) * 0.3).clamp(260.0, 400.0).floor() } else { 0.0 };
        let left = layout.map(|u| {
            let picture = art(std::slice::from_ref(u), map_size, map_size, Look::Contain, 0.0, 1.0, 0.0, window, cx);
            // Hundreds of numbers would hide the map.
            let many = shown.len() > 60;
            let dots: Vec<_> = shown
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    let (x, y) = (t.x? as f32 / 100.0 * map_size, t.y? as f32 / 100.0 * map_size);
                    let on = self.over.as_ref() == Some(&t.id);
                    let d = if on {
                        32.0
                    } else if many {
                        9.0
                    } else {
                        24.0
                    };
                    let tip = (*t).clone();
                    Some(
                        div()
                            .id(("spot", i))
                            .absolute()
                            .left(px(x - d / 2.0))
                            .top(px(y - d / 2.0))
                            .size(px(d))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(if t.side.as_deref() == Some("defense") { DEFENSE } else { ATTACK })
                            .when(on, |d| d.border_2().border_color(WHITE))
                            .when(on || !many, |d| {
                                d.shadow(vec![BoxShadow { color: crate::theme::hsla(alpha(BLACK, 0.6)), offset: point(px(0.0), px(2.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }])
                            })
                            .body(11.0, 14.0)
                            .semibold()
                            .tabular()
                            .text_color(BLACK)
                            .when(on || !many, |d| d.child((i + 1).to_string()))
                            .tooltip(tooltip(t.title.clone()))
                            .press(cx.listener(move |s, _, w, cx| s.open(&tip, w, cx))),
                    )
                })
                .collect();
            let legend = |c: Rgba, t: &'static str| div().flex().items_center().gap(px(4.0)).child(dot(8.0, c)).child(t);
            let (top, tall) = self.row.get();
            let down = (self.scroll.top() + 16.0 - top).clamp(0.0, (tall - map_size - 24.0).max(0.0));
            div()
                .relative()
                .top(px(down))
                .w(px(map_size))
                .flex_none()
                .child(div().relative().size(px(map_size)).rounded(px(28.0)).bg(white(0.03)).child(div().absolute().size_full().opacity(0.8).children(picture)).children(dots))
                .child(
                    div()
                        .mt(px(8.0))
                        .flex()
                        .gap(px(12.0))
                        .t_2xs()
                        .text_color(FAINT)
                        .child(legend(ATTACK, "Attack"))
                        .child(legend(DEFENSE, "Defense"))
                        .child(div().ml_auto().flex().items_center().gap(px(4.0)).child(icon("map-pin-regular", 11.0, FAINT)).child("where it lands")),
                )
        });
        let room = width - if left.is_some() { map_size + 20.0 } else { 0.0 };
        let columns = ((room + 16.0) / 236.0).floor().max(1.0);
        let w = ((room - 16.0 * (columns - 1.0)) / columns).floor();
        let h = (w * 9.0 / 16.0).floor();
        // Two lines of title, and one more where the page shows several agents or maps.
        let tall = h + 2.0 + 100.0 + if self.agent.is_none() || self.map.is_none() { 20.0 } else { 0.0 };
        // Only the rows near the screen are made: there can be thousands.
        let rows = shown.len().div_ceil(columns as usize);
        let top = self.row.get().0;
        let from = (((self.seen.0 - top - 600.0) / (tall + 16.0)).floor().max(0.0) as usize).min(rows);
        let to = (((self.seen.1 - top + 600.0) / (tall + 16.0)).ceil().max(0.0) as usize).min(rows);
        let mut cards = Vec::new();
        for (i, t) in shown.iter().enumerate().take(to * columns as usize).skip(from * columns as usize) {
            let picture = match &t.thumbnail {
                Some(u) => art(std::slice::from_ref(u), w - 2.0, h, Look::Cover, 0.0, 1.0, 0.0, window, cx),
                None => Some(self.drawn(t, &v, w - 2.0, h, window, cx).into_any_element()),
            };
            let (id, tip, k) = (t.id.clone(), (*t).clone(), star_of(t));
            let starred = self.stars.contains(&k);
            let show = cx.listener(move |s, _, w, cx| s.open(&tip, w, cx));
            cards.push(
                div()
                    .id(ElementId::Name(format!("tip-{}", t.id).into()))
                    .group("tip")
                    .flex()
                    .flex_col()
                    .w(px(w))
                    .h(px(tall))
                    .overflow_hidden()
                    .rounded(px(18.0))
                    .bg(SURFACE)
                    .border_1()
                    .border_color(white(0.07))
                    .hover(|s| s.border_color(white(0.18)))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(h))
                            .overflow_hidden()
                            .bg(BLACK)
                            .children(picture)
                            .when(t.video.is_some(), |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(0.0)
                                        .group_hover("tip", |s| s.opacity(1.0))
                                        .child(div().flex().size(px(44.0)).items_center().justify_center().rounded_full().bg(white(0.9)).child(icon("play-fill", 18.0, BLACK))),
                                )
                            })
                            .child(
                                div()
                                    .absolute()
                                    .left(px(8.0))
                                    .top(px(8.0))
                                    .flex()
                                    .size(px(24.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(alpha(BLACK, 0.7))
                                    .body(11.0, 14.0)
                                    .semibold()
                                    .tabular()
                                    .text_color(INK)
                                    .child((i + 1).to_string()),
                            )
                            .child(
                                div()
                                    .id(("star", i))
                                    .absolute()
                                    .right(px(8.0))
                                    .top(px(8.0))
                                    .flex()
                                    .size(px(28.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(alpha(BLACK, 0.7))
                                    .child(icon(if starred { "star-fill" } else { "star-bold" }, 14.0, if starred { WARN } else { alpha(INK, 0.7) }))
                                    .tooltip(tooltip(if starred { "Remove from favourites" } else { "Add to favourites" }))
                                    .press(cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.star(k.clone(), cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(4.0))
                            .p(px(14.0))
                            .children(self.whose(t).map(|w| div().truncate().t_2xs().semibold().text_color(FAINT).child(w)))
                            .child(div().t_sm().medium().line_clamp(2).text_color(INK).child(t.title.clone()))
                            .child(about(t).mt_auto()),
                    )
                    .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                        if *on {
                            s.over = Some(id.clone());
                        } else if s.over.as_ref() == Some(&id) {
                            s.over = None;
                        }
                        cx.notify();
                    }))
                    .press_card(("tip-ring", i), (18.0, 0.0), window, cx, show),
            );
        }
        let (row, scroll) = (self.row.clone(), self.scroll.handle.clone());
        let place = canvas(move |b: Bounds<Pixels>, _, _| row.set((f32::from(b.top() - scroll.bounds().top()) - f32::from(scroll.offset().y), f32::from(b.size.height))), |_, (), _, _| {})
            .absolute()
            .size_full();
        out.child(div().relative().flex().items_start().gap(px(20.0)).when(self.library.busy, |d| d.opacity(0.6)).child(place).children(left).child(
            div().w(px(room)).h(px((rows as f32 * (tall + 16.0) - 16.0).max(0.0))).child(div().relative().top(px(from as f32 * (tall + 16.0))).flex().flex_wrap().gap(px(16.0)).children(cards)),
        ))
        .child(credit)
    }

    /// Blitz has no picture of about every fourth: the map with the spot on it, and whose lineup it is.
    fn drawn(&self, t: &Tip, v: &Library, w: f32, h: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let size = (h * 1.5).floor();
        let (x, y) = (t.x.unwrap_or(50.0) as f32 / 100.0 * size, t.y.unwrap_or(50.0) as f32 / 100.0 * size);
        // The spot is in the middle as far as the map reaches.
        let (left, top) = ((w / 2.0 - x).min(24.0).max(w - size - 24.0).min((w - size) / 2.0 + size / 3.0), (h / 2.0 - y).clamp(h - size, 0.0));
        let map = v.layouts.get(&t.map).and_then(|u| art(std::slice::from_ref(u), size, size, Look::Contain, 0.0, 1.0, 0.0, window, cx));
        let icon = self.agents.iter().find(|a| blitz_key(&a.1) == t.agent).and_then(|a| a.2.as_ref());
        let who = face(icon, 36.0, 18.0, window, cx);
        let color = if t.side.as_deref() == Some("defense") { DEFENSE } else { ATTACK };
        div()
            .size_full()
            .bg(rgb(0x050506))
            .overflow_hidden()
            .child(div().absolute().left(px(left.floor())).top(px(top.floor())).size(px(size)).children(map))
            .child(div().absolute().left(px(left + x - 7.0)).top(px(top + y - 7.0)).child(dot(14.0, color).border_2().border_color(BLACK)))
            .child(div().absolute().left(px(8.0)).bottom(px(8.0)).child(who))
    }

    fn pictures(&self, l: &[String], h: f32, window: &mut Window, cx: &mut Context<Self>) -> Vec<Div> {
        let w = (h * 16.0 / 9.0).floor();
        l.iter()
            .map(|u| div().relative().w(px(w)).h(px(h)).flex_none().rounded(px(12.0)).bg(white(0.04)).children(art(std::slice::from_ref(u), w, h, Look::Cover, 12.0, 1.0, 0.0, window, cx)))
            .collect()
    }

    fn mine_tab(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let agent = self.select(
            "show-agent",
            Menu::ShowAgent,
            111.0,
            Self::name_of(&self.agents, self.show_agent.as_ref(), "All agents"),
            Self::any("All agents", &self.agents),
            self.show_agent.as_ref(),
            |s, id, _| s.show_agent = id,
            cx,
        );
        let map = self.select(
            "show-map",
            Menu::ShowMap,
            101.0,
            Self::name_of(&self.maps, self.show_map.as_ref(), "All maps"),
            Self::any("All maps", &self.maps),
            self.show_map.as_ref(),
            |s, id, _| s.show_map = id,
            cx,
        );
        let mut list = Vec::new();
        for l in self.mine.iter().filter(|l| (self.show_agent.is_none() || l.agent_id == self.show_agent) && (self.show_map.is_none() || l.map_id == self.show_map)) {
            let id = l.id.clone();
            let images = self.pictures(&l.images, 112.0, window, cx);
            let links = l.links.iter().enumerate().map(|(i, u)| {
                let to = u.clone();
                div()
                    .id(ElementId::Name(format!("link-{}-{i}", l.id).into()))
                    .truncate()
                    .t_xs()
                    .text_color(MUTED)
                    .hover(|s| s.text_color(INK))
                    .child(u.clone())
                    .press(move |_, _, cx| crate::out::web(&to, cx))
            });
            let me = cx.entity();
            list.push(
                panel()
                    .p(px(16.0))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap(px(12.0))
                            .child(div().min_w_0().child(div().t_head(15.0).text_color(INK).child(l.title.clone())).child(div().mt(px(2.0)).t_xs().text_color(MUTED).child(format!(
                                "{} · {}{}",
                                Self::name_of(&self.agents, l.agent_id.as_ref(), "Any agent"),
                                Self::name_of(&self.maps, l.map_id.as_ref(), "Any map"),
                                l.site.as_ref().map_or(String::new(), |s| if s == "Mid" { " · Mid".into() } else { format!(" · {s} site") })
                            ))))
                            .child(btn(ElementId::Name(format!("delete-{id}").into()), "Delete").small().tone(Tone::Danger).on_click(move |_, cx| me.update(cx, |s, cx| s.delete(&id, cx)))),
                    )
                    .children(l.notes.as_ref().map(|n| div().mt(px(8.0)).t_sm().text_color(alpha(INK, 0.85)).child(n.clone())))
                    .when(!images.is_empty(), |d| d.child(div().mt(px(12.0)).flex().flex_wrap().gap(px(8.0)).children(images)))
                    .child(div().mt(px(8.0)).flex().flex_col().gap(px(2.0)).children(links)),
            );
        }
        let none = list.is_empty();
        let field = |i: &Entity<InputState>| {
            div().flex().flex_1().min_w_0().h(px(36.0)).items_center().rounded_full().bg(white(0.08)).px(px(14.0)).reached().child(Input::new(i).text_size(px(13.0)).px_0().appearance(false))
        };
        let win = f32::from(window.viewport_size().width);
        let (side, gap) = ((win * 0.28).clamp(290.0, 360.0).floor(), if win >= 1280.0 { 20.0 } else { 16.0 });
        let room = side - 42.0;
        let columns = ((room + 8.0) / 120.0).floor();
        let cell = ((room - 8.0 * (columns - 1.0)) / columns).floor();
        let d = &self.draft;
        let for_agent = self.select(
            "draft-agent",
            Menu::Agent,
            cell,
            Self::name_of(&self.agents, d.agent_id.as_ref(), "Agent"),
            Self::any("Any agent", &self.agents),
            d.agent_id.as_ref(),
            |s, id, _| s.draft.agent_id = id,
            cx,
        );
        let for_map =
            self.select("draft-map", Menu::OnMap, cell, Self::name_of(&self.maps, d.map_id.as_ref(), "Map"), Self::any("Any map", &self.maps), d.map_id.as_ref(), |s, id, _| s.draft.map_id = id, cx);
        let sites = std::iter::once((None, "Any site".to_owned())).chain(SITES.map(|s| (Some(s.to_owned()), s.to_owned()))).collect();
        let site = self.select("draft-site", Menu::Site, cell, d.site.clone().unwrap_or("Site".into()), sites, d.site.as_ref(), |s, id, _| s.draft.site = id, cx);
        let images = self.pictures(&d.images, 60.0, window, cx);
        let (link, picture, save) = (cx.entity(), cx.entity(), cx.entity());
        let ready = is_link(self.link.read(cx).value().trim());
        let form = panel()
            .w(px(side))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .child(label("New lineup"))
            .child(div().flex().child(field(&self.title)))
            .child(div().flex().flex_wrap().gap(px(8.0)).child(for_agent).child(for_map).child(site))
            .child(div().rounded(px(18.0)).bg(white(0.08)).px(px(4.0)).py(px(2.0)).child(Textarea::new(&self.notes).h(px(88.0)).text_size(px(13.0)).appearance(false)))
            .child(div().flex().gap(px(8.0)).child(field(&self.link)).child(btn("add-link", "Add link").disabled(!ready).on_click(move |w, cx| link.update(cx, |s, cx| s.add_link(w, cx)))))
            .child(btn("add-picture", "Add image…").on_click(move |_, cx| picture.update(cx, |s, cx| s.add_picture(cx))))
            .when(!images.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(8.0)).children(images)))
            .children(d.links.iter().map(|l| div().truncate().t_2xs().text_color(MUTED).child(l.clone())))
            .child(btn("save-lineup", "Save lineup").tone(Tone::Primary).on_click(move |w, cx| save.update(cx, |s, cx| s.save(w, cx))));
        div()
            .flex()
            .items_start()
            .gap(px(gap))
            .child(
                div()
                    .w(px(width - side - gap))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(div().flex().gap(px(8.0)).child(agent).child(map))
                    .children(list)
                    .when(none, |d| d.child(note("", "No saved lineups yet. Add your own with screenshots and links."))),
            )
            .child(form)
    }
}

crate::shell::page!(Lineups, |s| s.tab);

impl Render for Lineups {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        self.seen = (self.scroll.top(), self.scroll.top() + f32::from(window.viewport_size().height));
        let (width, _) = page_width(&self.scroll, 1280.0, window);
        let me = cx.entity();
        let tab = if self.tab == 0 { self.library_tab(width, window, cx) } else { self.mine_tab(width, window, cx) };
        let head = page_head("Lineups", window).child(segmented("lineup-tabs", ["Library", "My lineups"], self.tab, move |i, _, cx| {
            me.update(cx, |s, cx| {
                (s.tab, s.menu) = (i, None);
                s.scroll.jump(0.0);
                cx.notify();
            })
        }));
        page("lineups", &self.scroll, |s: &mut Self| &mut s.scroll, 1280.0, div().child(head).child(tab), window, cx)
    }
}

/// One lineup with its clip.
struct TipSheet {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    since: Instant,
    tip: Tip,
    agent: String,
    player: Option<Entity<VideoPlayer>>,
    _sub: Option<Subscription>,
}

impl Render for TipSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let v = window.viewport_size();
        let w = (f32::from(v.width) - 64.0).min(980.0).min((f32::from(v.height) - 260.0) * 16.0 / 9.0).floor();
        let h = (w * 9.0 / 16.0).floor();
        let still = self.tip.thumbnail.as_ref().and_then(|u| art(std::slice::from_ref(u), w, h, Look::Cover, 0.0, 1.0, 0.0, window, cx));
        let shell = self.shell.clone();
        let t = &self.tip;
        let body = div().child(div().relative().w(px(w)).h(px(h)).overflow_hidden().bg(BLACK).children(still).children(self.player.clone())).child(
            div()
                .flex()
                .items_start()
                .gap(px(24.0))
                .p(px(24.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().flex().gap(px(4.0)).t_xs().text_color(MUTED).child(format!("{} ·", self.agent)).child(about(t)))
                        .child(div().mt(px(4.0)).t_head(20.0).text_color(INK).child(t.title.clone()))
                        .children(t.description.as_ref().map(|d| div().mt(px(8.0)).t_sm().text_color(alpha(INK, 0.8)).child(d.clone()))),
                )
                .child(btn("close-tip", "Close").icon("x-bold", 14.0).on_click(move |_, cx| _ = shell.update(cx, |s, cx| s.close_over(cx)))),
        );
        let player = self.player.clone();
        let keys = move |e: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if let Some(p) = &player {
                p.update(cx, |p, cx| p.on_key(e, window, cx));
            }
        };
        Frame { id: "tip-sheet", focus: self.focus.clone(), since: self.since, width: w, shell: self.shell.clone() }.show(body, keys, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{ABILITIES, ability_name};

    #[test]
    fn abilities_have_the_games_names() {
        assert!(ABILITIES.is_sorted_by_key(|a| a.0));
        assert_eq!([Some("reconbolt"), Some("zeropoint"), Some("nebula"), None].map(ability_name), ["Recon Bolt", "ZERO/point", "Nebula", "Ability"]);
    }
}
