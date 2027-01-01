//! The window (`App.tsx`): sidebar, title bar, the screen on show, the skin sheet and toasts.

use crate::backend::{Level, Model};
use crate::career::Career;
use crate::clips::ClipsView;
use crate::collection::Collection;
use crate::hub::Hub;
use crate::lineups::Lineups;
use crate::live::LiveScreen;
use crate::loadout::LoadoutScreen;
use crate::mastery::MasteryScreen;
use crate::match_sheet::MatchSheet;
use crate::missions::Missions;
use crate::mmr::MmrScreen;
use crate::motion::{Scroller, ease_out, entered, glide};
use crate::palette::{Palette, To};
use crate::party::PartyScreen;
use crate::pictures;
use crate::pill::Pill;
use crate::replays::Replays;
use crate::settings::Settings;
use crate::sheet::Sheet;
use crate::store::Store;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Live,
    Store,
    Collection,
    Loadout,
    Missions,
    Mastery,
    Career,
    Mmr,
    Party,
    Hub,
    Lineups,
    Replays,
    Clips,
    Settings,
}

struct Item(View, &'static str, &'static str, &'static str);
const GROUPS: [&[Item]; 3] = [
    &[Item(View::Live, "Live", "broadcast-regular", "broadcast-fill")],
    &[
        Item(View::Store, "Store", "storefront-regular", "storefront-fill"),
        Item(View::Collection, "Collection", "squares-four-regular", "squares-four-fill"),
        Item(View::Loadout, "Loadout", "crosshair-regular", "crosshair-fill"),
    ],
    &[
        Item(View::Missions, "Missions", "target-regular", "target-fill"),
        Item(View::Mastery, "Mastery", "medal-regular", "medal-fill"),
        Item(View::Career, "Career", "user-circle-regular", "user-circle-fill"),
        Item(View::Mmr, "MMR", "gauge-regular", "gauge-fill"),
        Item(View::Party, "Party", "users-three-regular", "users-three-fill"),
        Item(View::Hub, "Hub", "compass-regular", "compass-fill"),
        Item(View::Lineups, "Lineups", "map-pin-regular", "map-pin-fill"),
        Item(View::Replays, "Replays", "film-strip-regular", "film-strip-fill"),
        Item(View::Clips, "Clips", "video-camera-regular", "video-camera-fill"),
    ],
];
const SETTINGS: Item = Item(View::Settings, "Settings", "gear-six-regular", "gear-six-fill");

/// What Back, the tray and an update bring back of a screen: its tab, and how far down it was.
pub trait Page {
    fn scroll(&self) -> &Scroller;
    fn scroll_mut(&mut self) -> &mut Scroller;
    fn on_tab(&self) -> usize;
}

macro_rules! page {
    ($t:ty) => {
        crate::shell::page!($t, |_s| 0);
    };
    ($t:ty, |$s:ident| $tab:expr) => {
        impl crate::shell::Page for $t {
            fn scroll(&self) -> &crate::motion::Scroller {
                &self.scroll
            }
            fn scroll_mut(&mut self) -> &mut crate::motion::Scroller {
                &mut self.scroll
            }
            fn on_tab(&self) -> usize {
                let $s = self;
                $tab
            }
        }
    };
}
pub(crate) use page;

/// Somewhere in the app.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub view: View,
    pub tab: usize,
    /// Whose Career or MMR; none: yours.
    pub who: Option<String>,
    pub top: f32,
}

impl Place {
    /// The names SexyVal uses in `resume.json`.
    const NAMES: [(View, &'static str, &'static [&'static str]); 14] = [
        (View::Live, "live", &[]),
        (View::Store, "shop", &["daily", "bundles", "night", "past", "history", "spending"]),
        (View::Collection, "collection", &["skins", "buddies", "sprays", "cards", "titles"]),
        (View::Loadout, "loadout", &[]),
        (View::Missions, "progress", &[]),
        (View::Mastery, "mastery", &[]),
        (View::Career, "profiles", &["matches", "analysis", "rounds", "lifetime", "recent"]),
        (View::Mmr, "mmr", &[]),
        (View::Party, "party", &[]),
        (View::Hub, "hub", &["friends", "leaderboard", "agents", "maps", "weapons"]),
        (View::Lineups, "lineups", &["library", "mine"]),
        (View::Replays, "replays", &[]),
        (View::Clips, "clips", &[]),
        (View::Settings, "settings", &["general", "overlays", "clips", "accounts", "data", "network", "performance", "stretch", "boost", "debug"]),
    ];

    pub fn write(&self) -> serde_json::Value {
        let n = Self::NAMES.iter().find(|n| n.0 == self.view).expect("every screen has a name");
        serde_json::json!({ "view": n.1, "sub": n.2.get(self.tab), "scrollTop": self.top.round() + 0.0, "profileQuery": self.who })
    }

    pub fn read(v: &serde_json::Value) -> Option<Self> {
        let n = Self::NAMES.iter().find(|n| v["view"] == n.1)?;
        let tab = n.2.iter().position(|t| v["sub"] == *t).unwrap_or(0);
        Some(Self { view: n.0, tab, who: v["profileQuery"].as_str().map(str::to_owned), top: v["scrollTop"].as_f64().unwrap_or(0.0).max(0.0) as f32 })
    }
}

/// So many steps Back can go.
const TRAIL: usize = 30;

/// What the store says about a skin when its sheet is opened from there.
#[derive(Clone, Default)]
pub struct SkinContext {
    pub price: Option<i64>,
    pub base_price: Option<i64>,
    pub discount: Option<i64>,
    pub source: Option<SharedString>,
    /// From the archive: not in the store now.
    pub past: bool,
    /// The level and variant to show first.
    pub start: Option<(usize, String)>,
}

#[derive(Clone)]
pub struct OpenSkin {
    pub skin: String,
    pub ctx: SkinContext,
}

pub struct Shell {
    model: Entity<Model>,
    pub view: View,
    since: Instant,
    pub live: Entity<LiveScreen>,
    pub career: Entity<Career>,
    pub mmr: Entity<MmrScreen>,
    pub loadout: Entity<LoadoutScreen>,
    pub missions: Entity<Missions>,
    pub mastery: Entity<MasteryScreen>,
    pub party: Entity<PartyScreen>,
    pub hub: Entity<Hub>,
    pub lineups: Entity<Lineups>,
    pub replays: Entity<Replays>,
    pub clips: Entity<ClipsView>,
    pub match_sheet: Option<Entity<MatchSheet>>,
    /// A box over the screen; the skin sheet opens above it.
    pub over: Option<AnyView>,
    over_back: Option<FocusHandle>,
    /// Ctrl+K, above everything.
    pub palette: Option<Entity<Palette>>,
    palette_back: Option<FocusHandle>,
    pub pill: Entity<Pill>,
    warp: Entity<crate::warp_row::WarpRow>,
    /// Where you came from.
    trail: Vec<Place>,
    /// Whose trail it is.
    account: Option<String>,
    player: Option<String>,
    pub store: Entity<Store>,
    pub collection: Entity<Collection>,
    pub settings: Entity<Settings>,
    pub sheet: Option<Entity<Sheet>>,
    focus: FocusHandle,
    window: AnyWindowHandle,
    returned_to: Option<FocusHandle>,
    _subs: Vec<Subscription>,
}

/// The video device is let go a minute after the last clip, not after each one: making it again costs time and memory.
pub fn video_closed(cx: &mut App) {
    struct Idle(#[allow(dead_code, reason = "dropping it cancels the wait")] Task<()>);
    impl Global for Idle {}
    let wait = cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(60)).await;
        if sv_media::live_players() == 0 {
            sv_media::release_device();
        }
    });
    cx.set_global(Idle(wait));
}

impl Shell {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = cx.weak_entity();
        let store = cx.new(|cx| Store::new(model.clone(), me.clone(), window, cx));
        let collection = cx.new(|cx| Collection::new(model.clone(), me.clone(), window, cx));
        let live = cx.new(|cx| LiveScreen::new(model.clone(), me.clone(), cx));
        let career = cx.new(|cx| Career::new(model.clone(), me.clone(), window, cx));
        let mmr = cx.new(|cx| MmrScreen::new(model.clone(), me.clone(), window, cx));
        let loadout = cx.new(|cx| LoadoutScreen::new(model.clone(), me.clone(), window, cx));
        let missions = cx.new(|cx| Missions::new(model.clone(), cx));
        let mastery = cx.new(|cx| MasteryScreen::new(model.clone(), cx));
        let party = cx.new(|cx| PartyScreen::new(model.clone(), window, cx));
        let hub = cx.new(|cx| Hub::new(model.clone(), me.clone(), window, cx));
        let lineups = cx.new(|cx| Lineups::new(model.clone(), me.clone(), window, cx));
        let clips = cx.new(|cx| ClipsView::new(model.clone(), me.clone(), cx));
        let pill = cx.new(|cx| Pill::new(model.clone(), me, cx));
        let warp = cx.new(|cx| crate::warp_row::WarpRow::new(model.clone(), window, cx));
        let replays = cx.new(|cx| Replays::new(model.clone(), cx));
        let settings = cx.new(|cx| Settings::new(model.clone(), window, cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let subs = vec![
            // Tab is an action to GPUI: key listeners never hear it.
            cx.intercept_keystrokes(|e, window, cx| {
                pictures::touched(cx);
                crate::ui::heard(&e.keystroke, window);
            }),
            cx.observe(&model, |s: &mut Self, m, cx| {
                // Another account: what was open belongs to the one before.
                let now = m.read(cx).session.as_ref().and_then(|s| s.puuid.clone());
                if now.is_some() && s.account != now && s.account.replace(now.unwrap_or_default()).is_some() {
                    s.trail.clear();
                }
                cx.notify();
            }),
            cx.observe_window_bounds(window, |_, window, cx| {
                crate::moved(window, cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |_, window, cx| {
                let front = window.is_window_active();
                cx.default_global::<crate::Main>().left = (!front).then(Instant::now);
                crate::preview::window_active(front, cx);
                if front {
                    crate::usage::come_back();
                }
                if !front {
                    crate::minimized(window, cx);
                }
            }),
            // A menu that had the keyboard is gone: whoever had it before goes on, or the window itself.
            cx.on_focus_lost(window, |s, window, cx| {
                let before = cx.default_global::<BeforeMenu>().0.take();
                before.unwrap_or_else(|| s.focus.clone()).focus(window, cx);
            }),
        ];
        Self {
            model,
            // Where SexyVal opens too.
            view: View::Live,
            since: Instant::now(),
            live,
            career,
            mmr,
            loadout,
            missions,
            mastery,
            party,
            hub,
            lineups,
            replays,
            clips,
            match_sheet: None,
            over: None,
            over_back: None,
            palette: None,
            palette_back: None,
            pill,
            warp,
            trail: Vec::new(),
            account: None,
            player: None,
            store,
            collection,
            settings,
            sheet: None,
            focus,
            window: window.window_handle(),
            returned_to: None,
            _subs: subs,
        }
    }

    /// A screen picked in the sidebar: Career is yours there.
    pub fn go(&mut self, v: View, cx: &mut Context<Self>) {
        self.leave(v, None, cx);
        self.turn_to(v, cx);
    }

    /// Someone's Career. Back returns to where you were.
    pub fn open_player(&mut self, who: String, cx: &mut Context<Self>) {
        self.leave(View::Career, Some(who), cx);
        self.turn_to(View::Career, cx);
    }

    /// Someone's estimated MMR.
    pub fn open_mmr(&mut self, who: String, cx: &mut Context<Self>) {
        self.leave(View::Mmr, Some(who), cx);
        self.turn_to(View::Mmr, cx);
    }

    /// Notes where you are before going somewhere else.
    fn leave(&mut self, to: View, who: Option<String>, cx: &mut Context<Self>) {
        let here = self.place(cx);
        if (here.view, &here.who) != (to, &who) {
            self.trail.push(here);
            if self.trail.len() > TRAIL {
                self.trail.remove(0);
            }
        }
        self.player = who;
    }

    fn page<R>(&self, v: View, cx: &mut Context<Self>, f: impl FnOnce(&mut dyn Page) -> R) -> R {
        match v {
            View::Live => self.live.update(cx, |s, _| f(s)),
            View::Store => self.store.update(cx, |s, _| f(s)),
            View::Collection => self.collection.update(cx, |s, _| f(s)),
            View::Loadout => self.loadout.update(cx, |s, _| f(s)),
            View::Missions => self.missions.update(cx, |s, _| f(s)),
            View::Mastery => self.mastery.update(cx, |s, _| f(s)),
            View::Career => self.career.update(cx, |s, _| f(s)),
            View::Mmr => self.mmr.update(cx, |s, _| f(s)),
            View::Party => self.party.update(cx, |s, _| f(s)),
            View::Hub => self.hub.update(cx, |s, _| f(s)),
            View::Lineups => self.lineups.update(cx, |s, _| f(s)),
            View::Replays => self.replays.update(cx, |s, _| f(s)),
            View::Clips => self.clips.update(cx, |s, _| f(s)),
            View::Settings => self.settings.update(cx, |s, _| f(s)),
        }
    }

    /// How much of the page is seen at once, and how far it scrolls.
    #[cfg(feature = "shots")]
    pub fn reach(&self, cx: &mut Context<Self>) -> (f32, f32) {
        self.page(self.view, cx, |p| (f32::from(p.scroll().view().size.height), p.scroll().limit()))
    }

    pub fn place(&self, cx: &mut Context<Self>) -> Place {
        let (tab, top) = self.page(self.view, cx, |p| (p.on_tab(), p.scroll().top()));
        Place { view: self.view, tab, who: self.player.clone().filter(|_| matches!(self.view, View::Career | View::Mmr)), top }
    }

    /// Puts a place back, its tab and position included.
    pub fn put(&mut self, p: Place, cx: &mut Context<Self>) {
        self.player = p.who;
        self.turn_to(p.view, cx);
        match p.view {
            View::Store => {
                let tab = crate::store::Tab::ALL[p.tab.min(crate::store::Tab::ALL.len() - 1)];
                self.store.update(cx, |s, cx| s.show(tab, cx));
            }
            View::Collection => self.collection.update(cx, |c, cx| c.show(p.tab, cx)),
            View::Career => self.career.update(cx, |c, cx| c.tab(p.tab, cx)),
            View::Hub => self.hub.update(cx, |h, cx| h.pick(p.tab, cx)),
            View::Lineups => self.lineups.update(cx, |l, cx| l.pick(p.tab, cx)),
            View::Settings => self.settings.update(cx, |s, cx| s.show(p.tab, cx)),
            _ => {}
        }
        self.page(p.view, cx, |s| s.scroll_mut().restore(p.top));
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        match self.trail.pop() {
            Some(p) => self.put(p, cx),
            // Brought back by an update onto someone's page: then your own.
            None if self.player.take().is_some() => self.turn_to(self.view, cx),
            None => {}
        }
    }

    pub fn open_match(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.returned_to = window.focused(cx);
        let (model, me) = (self.model.clone(), cx.weak_entity());
        self.match_sheet = Some(cx.new(|cx| MatchSheet::new(model, me, id, window, cx)));
        cx.notify();
    }

    pub fn close_match(&mut self, cx: &mut Context<Self>) {
        self.match_sheet = None;
        self.give_focus_back(cx);
    }

    pub fn open_settings(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.go(View::Settings, cx);
        self.settings.update(cx, |s, cx| s.show(tab, cx));
    }

    pub fn open_over(&mut self, view: AnyView, focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        self.over_back = window.focused(cx);
        focus.focus(window, cx);
        self.over = Some(view);
        cx.notify();
    }

    pub fn close_over(&mut self, cx: &mut Context<Self>) {
        crate::player::leave_full(cx);
        self.over = None;
        self.returned_to = self.over_back.take();
        self.give_focus_back(cx);
    }

    /// Ctrl+K, and again to close it.
    pub fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            return self.close_palette(window, cx);
        }
        self.palette_back = window.focused(cx);
        crate::preview::block(false, cx);
        let (model, me) = (self.model.clone(), cx.weak_entity());
        let p = cx.new(|cx| Palette::new(model, me, window, cx));
        // In the same key press: what is typed right after it isn't lost.
        p.update(cx, |p, cx| p.focus(window, cx));
        self.palette = Some(p);
        cx.notify();
    }

    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.take().is_none() {
            return;
        }
        crate::preview::block(self.sheet.is_some(), cx);
        let back = self.palette_back.take().unwrap_or(self.focus.clone());
        back.focus(window, cx);
        cx.notify();
    }

    /// Where a row of Ctrl+K leads.
    pub fn jump(&mut self, to: To, cx: &mut Context<Self>) {
        match to {
            To::View(v) => self.go(v, cx),
            To::Store(tab) => {
                self.go(View::Store, cx);
                self.store.update(cx, |s, cx| s.show(tab, cx));
            }
            To::Hub(tab) => {
                self.go(View::Hub, cx);
                self.hub.update(cx, |h, cx| h.pick(tab, cx));
            }
            To::MyLineups => {
                self.go(View::Lineups, cx);
                self.lineups.update(cx, |l, cx| l.pick(1, cx));
            }
            To::Settings(tab) => self.show_settings(tab, cx),
        }
    }

    pub fn show_settings(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, _| s.tab = tab);
        self.go(View::Settings, cx);
    }

    fn give_focus_back(&mut self, cx: &mut Context<Self>) {
        let back = self.returned_to.take().unwrap_or(self.focus.clone());
        let window = self.window;
        cx.defer(move |cx| _ = window.update(cx, |_, window, cx| back.focus(window, cx)));
        cx.notify();
    }

    fn turn_to(&mut self, v: View, cx: &mut Context<Self>) {
        crate::player::leave_full(cx);
        crate::preview::block(false, cx);
        self.sheet = None;
        self.over = None;
        self.match_sheet = None;
        if v == View::Career {
            let who = self.player.clone();
            self.career.update(cx, |c, cx| c.show(who, cx));
        }
        if matches!(v, View::Store | View::Collection) {
            let m = self.model.read(cx);
            if let Some(clip) = m.catalog.skins.iter().find_map(|s| s.levels.iter().find_map(|l| l.video.as_ref())) {
                m.backend.clips.say_hello(clip);
            }
        }
        if v == View::Mmr {
            let who = self.player.clone();
            self.mmr.update(cx, |m, cx| m.show(who, cx));
        }
        // These look again every few seconds, only while they are open.
        self.party.update(cx, |p, _| p.hide());
        self.hub.update(cx, |h, cx| h.hide(cx));
        self.lineups.update(cx, |h, _| h.hide());
        self.replays.update(cx, |h, _| h.hide());
        self.clips.update(cx, |h, _| h.hide());
        if v != View::Settings {
            self.settings.update(cx, |s, cx| s.hide(cx));
        }
        match v {
            View::Loadout => self.loadout.update(cx, |l, cx| l.show(cx)),
            View::Missions => self.missions.update(cx, |l, cx| l.show(cx)),
            View::Mastery => self.mastery.update(cx, |l, cx| l.show(cx)),
            View::Party => self.party.update(cx, |l, cx| l.show(cx)),
            View::Hub => self.hub.update(cx, |l, cx| l.show(cx)),
            View::Lineups => self.lineups.update(cx, |l, cx| l.show(cx)),
            View::Replays => self.replays.update(cx, |l, cx| l.show(cx)),
            View::Clips => self.clips.update(cx, |l, cx| l.show(cx)),
            View::Settings => self.settings.update(cx, |s, cx| s.show(s.tab, cx)),
            _ => {}
        }
        if self.view != v {
            self.view = v;
            self.since = Instant::now();
        }
        cx.notify();
    }

    pub fn open_skin(&mut self, open: OpenSkin, window: &mut Window, cx: &mut Context<Self>) {
        crate::preview::block(true, cx);
        self.returned_to = window.focused(cx);
        let (model, me) = (self.model.clone(), cx.weak_entity());
        let past = self.store.read(cx).past.clone();
        let seen = past.update(cx, |p, cx| p.sighting(&open.skin, cx));
        self.sheet = Some(cx.new(|cx| Sheet::new(model, me, open, seen, window, cx)));
        cx.notify();
    }

    /// Closes at once: the player and its connection go with it.
    pub fn close_skin(&mut self, cx: &mut Context<Self>) {
        // Not left to the release: the frame on screen still holds the player, so it would go on being drawn full.
        crate::player::leave_full(cx);
        crate::preview::block(false, cx);
        self.sheet = None;
        self.give_focus_back(cx);
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.key == "escape" {
            // The same as "Later".
            if self.model.update(cx, |m, cx| m.expired.take().map(|_| cx.notify())).is_some() {
                return;
            }
            if crate::player::full(cx).is_some() {
                return crate::player::leave_full(cx);
            }
            if self.pill.update(cx, |p, cx| p.close(cx)) {
                return;
            }
            match self.view {
                View::Collection => self.collection.update(cx, |c, cx| c.close_menu(cx)),
                View::Loadout => self.loadout.update(cx, |l, cx| l.close(cx)),
                View::Mastery => self.mastery.update(cx, |l, cx| l.close(cx)),
                View::Replays => self.replays.update(cx, |l, cx| l.close(cx)),
                View::Settings => self.settings.update(cx, |s, cx| s.close(cx)),
                _ => {}
            }
            return;
        }
        if k.modifiers.alt && k.key == "left" {
            cx.stop_propagation();
            return self.back(cx);
        }
        if !k.modifiers.control || k.modifiers.alt {
            return;
        }
        if k.key == "k" {
            cx.stop_propagation();
            return self.toggle_palette(window, cx);
        }
        // Ctrl+1…0: the sidebar in order.
        let n = match k.key.as_str() {
            "0" => 9,
            d => match d.parse::<usize>() {
                Ok(d) if d > 0 => d - 1,
                _ => return,
            },
        };
        if let Some(i) = GROUPS.iter().copied().flatten().nth(n) {
            cx.stop_propagation();
            self.close_palette(window, cx);
            self.go(i.0, cx);
        }
    }

    fn sidebar(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let height = f32::from(window.viewport_size().height);
        let m = self.model.read(cx);
        let warns = crate::pill::warns(m, &crate::pill::health(m));
        let row = ((height - if warns { 318.0 } else { 296.0 }) / 14.8).clamp(26.0, 38.0);
        // Where the highlight goes: rows are 1 px apart, groups 10.
        let (mut y, mut at) = (0.0, None);
        for g in GROUPS {
            for i in g {
                if i.0 == self.view {
                    at = Some(y);
                }
                y += row + 1.0;
            }
            y += 9.0;
        }
        let item = |i: &Item, cx: &mut Context<Self>| {
            let (view, on) = (i.0, self.view == i.0);
            let fg = if on { INK } else { MUTED };
            div()
                .id(i.1)
                .relative()
                .flex()
                .w_full()
                .h(px(row))
                .flex_none()
                .items_center()
                .gap(px(12.0))
                .rounded(px(22.0))
                .px(px(12.0))
                .t_base()
                .medium()
                .text_color(fg)
                .when(!on, |d| d.hover(|s| s.text_color(INK)))
                .child(icon(if on { i.3 } else { i.2 }, 20.0, fg))
                .child(i.1)
                .press(cx.listener(move |s, _, _, cx| s.go(view, cx)))
        };
        let [hy] = glide("highlight", [at.unwrap_or(y)], 360, window, cx);
        let groups: Vec<_> = GROUPS.iter().map(|g| div().flex().flex_col().gap(px(1.0)).children(g.iter().map(|i| item(i, cx)).collect::<Vec<_>>())).collect();
        let settings = item(&SETTINGS, cx).when(self.view == View::Settings, |d| d.bg(white(0.1)));

        let glyph = svg().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 18 12 6l7 12M8.6 14h6.8"/></svg>"##).size(px(14.0)).text_color(BLACK);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .h_full()
            .bg(SIDEBAR)
            .px(px(12.0))
            .pb(px(12.0))
            .pt(px(52.0))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(40.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(20.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(div().flex().size(px(22.0)).flex_none().items_center().justify_center().rounded(px(7.0)).bg(WHITE).child(glyph))
                    .child(div().t_title(16.0).whitespace_nowrap().text_color(INK).child("Awesome Valorant")),
            )
            .child(
                div()
                    .id("search")
                    .mb(px(12.0))
                    .flex()
                    .flex_none()
                    .h(px(36.0))
                    .w_full()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(18.0))
                    .bg(white(0.05))
                    .px(px(12.0))
                    .t_sm()
                    .text_color(MUTED)
                    .hover(|s| s.bg(white(0.09)).text_color(INK))
                    .tooltip(tooltip("Jump to anything (Ctrl+K)"))
                    .child(icon("magnifying-glass-bold", 15.0, MUTED))
                    .child(div().flex_1().child("Search"))
                    .child(div().rounded(px(8.0)).bg(white(0.08)).px(px(6.0)).py(px(1.0)).t_2xs().text_color(FAINT).child("Ctrl K"))
                    .press(cx.listener(|s, _, window, cx| s.toggle_palette(window, cx))),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(10.0))
                    .when(at.is_some(), |d| d.child(div().absolute().left_0().top(px(hy)).w_full().h(px(row)).rounded(px(22.0)).bg(white(0.1))))
                    .children(groups)
                    .child(div().mt_auto().child(self.warp.clone()).child(settings)),
            )
            .child(div().mt(px(12.0)).child(self.pill.clone()))
    }

    fn title_bar(&self, window: &Window) -> impl IntoElement {
        let button = |id: &'static str, area, glyph: &'static str, over: Rgba| {
            div()
                .id(id)
                .flex()
                .w(px(46.0))
                .h(px(40.0))
                .items_center()
                .justify_center()
                .font_family("Segoe Fluent Icons")
                .text_size(px(10.0))
                .text_color(MUTED)
                .hover(move |s| s.bg(over).text_color(INK))
                .window_control_area(area)
                .child(glyph)
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(40.0))
            .flex()
            .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
            .child(button("min", WindowControlArea::Min, "\u{e921}", white(0.1)))
            .child(button("max", WindowControlArea::Max, if window.is_maximized() { "\u{e923}" } else { "\u{e922}" }, white(0.1)))
            .child(button("quit", WindowControlArea::Close, "\u{e8bb}", rgb(0xc42b1c)))
    }

    fn toasts(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let one = |t: &crate::backend::Toast| {
            let (glyph, color) = match t.level {
                Level::Ok => ("check-circle-fill", WIN),
                Level::Info => ("info-fill", MUTED),
                Level::Warn => ("warning-circle-fill", WARN),
                Level::Error => ("warning-circle-fill", LOSS),
            };
            let e = entered(t.at, 280, ease_out, window, cx);
            let (model, id) = (self.model.clone(), t.id);
            div()
                .id(("toast", id as usize))
                .occlude()
                .mt(px(10.0 * (1.0 - e)))
                .opacity(e)
                .flex()
                .items_start()
                .gap(px(12.0))
                .rounded(px(28.0))
                .bg(MENU)
                .border_1()
                .border_color(white(0.1))
                .px(px(16.0))
                .py(px(12.0))
                .child(icon(glyph, 18.0, color))
                .child(div().flex_1().min_w_0().t_sm().text_color(alpha(INK, 0.9)).child(t.text.clone()))
                .child(div().id("dismiss").child(icon("x-bold", 14.0, FAINT)).press(move |_, _, cx| model.update(cx, |m, cx| m.dismiss(id, cx))))
        };
        div().absolute().right(px(20.0)).bottom(px(20.0)).w(px(360.0)).flex().flex_col().gap(px(8.0)).children(m.toasts.iter().map(one))
    }
}

impl Shell {
    /// Riot asked a saved account for a new login.
    fn sign_in_needed(&self, label: String, cx: &mut Context<Self>) -> Div {
        let (later, again) = (self.model.clone(), cx.entity());
        let drop_it = |m: &Entity<Model>, cx: &mut App| {
            m.update(cx, |m, cx| {
                m.expired = None;
                cx.notify();
            })
        };
        div().absolute().size_full().occlude().flex().items_center().justify_center().bg(alpha(BLACK, 0.7)).child(
            div()
                .w(px(440.0))
                .rounded(px(28.0))
                .bg(SHEET)
                .border_1()
                .border_color(white(0.1))
                .p(px(28.0))
                .child(div().t_head(18.0).text_color(INK).child("Sign-in needed"))
                .child(div().mt(px(8.0)).t_sm().text_color(MUTED).child(format!("Riot asked {label} to log in again. The account, its history and your settings are kept; only the login is needed.")))
                .child(div().mt(px(24.0)).flex().justify_end().gap(px(8.0)).child(btn("expired-later", "Later").tone(Tone::Ghost).on_click(move |_, cx| drop_it(&later, cx))).child(
                    btn("expired-again", "Sign in again").tone(Tone::Primary).on_click(move |_, cx| {
                        again.update(cx, |s, cx| {
                            drop_it(&s.model.clone(), cx);
                            s.show_settings(crate::settings::ACCOUNTS, cx);
                        })
                    }),
                )),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        pictures::tick(cx);
        let width = if window.viewport_size().width >= px(1280.0) { 236.0 } else { 204.0 };
        let sidebar = self.sidebar(width, window, cx);
        let t = entered(self.since, 170, ease_out, window, cx);
        // Reused as it is until it has something new to show: a playing video redraws the window 60 times a second.
        let full = StyleRefinement::default().size_full();
        let screen = match self.view {
            View::Live => self.live.clone().cached(full).into_any_element(),
            View::Career => self.career.clone().cached(full).into_any_element(),
            View::Missions => self.missions.clone().cached(full).into_any_element(),
            View::Party => self.party.clone().cached(full).into_any_element(),
            View::Lineups => self.lineups.clone().cached(full).into_any_element(),
            View::Replays => self.replays.clone().cached(full).into_any_element(),
            View::Clips => self.clips.clone().cached(full).into_any_element(),
            View::Hub => self.hub.clone().cached(full).into_any_element(),
            View::Mastery => self.mastery.clone().cached(full).into_any_element(),
            View::Loadout => self.loadout.clone().cached(full).into_any_element(),
            View::Mmr => self.mmr.clone().cached(full).into_any_element(),
            View::Store => self.store.clone().cached(full).into_any_element(),
            View::Collection => self.collection.clone().cached(full).into_any_element(),
            View::Settings => self.settings.clone().cached(full).into_any_element(),
        };
        // What asks for an answer is not left hidden under the video.
        if self.palette.is_some() || self.model.read(cx).expired.is_some() {
            crate::player::leave_full(cx);
        }
        let video = crate::player::full(cx).map(|p| div().absolute().top_0().left_0().size_full().occlude().bg(BLACK).child(p.update(cx, |p, cx| p.draw(window, cx))));
        let bar = video.is_none().then(|| self.title_bar(window));
        let toasts = self.toasts(window, cx);
        let tip = self.model.read(cx).vault_tip.then(|| crate::recovery::tip(&self.model, width + 20.0));
        let expired = self.model.read(cx).expired.clone().map(|l| self.sign_in_needed(l, cx));
        div()
            .id("shell")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .capture_key_down(|_, _, cx| pictures::touched(cx))
            .on_mouse_move(|_, _, cx| pictures::touched(cx))
            .capture_any_mouse_down(|_, _, cx| pictures::touched(cx))
            // The mouse's own Back button.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|s, _, _, cx| {
                    if s.sheet.is_none() && s.over.is_none() && s.match_sheet.is_none() && s.palette.is_none() {
                        s.back(cx);
                    }
                }),
            )
            .relative()
            .flex()
            .size_full()
            .bg(BG)
            .font_features(KERNED.clone())
            .t_base()
            .text_color(INK)
            .child(sidebar)
            .child(div().relative().flex_1().min_w_0().h_full().pt(px(40.0)).child(div().size_full().relative().top(px(4.0 * (1.0 - t))).opacity(t.max(0.001)).child(screen)))
            .children(self.match_sheet.clone())
            .children(self.over.clone())
            .children(self.sheet.clone())
            .children(tip)
            .children(expired)
            .children(self.palette.clone())
            .children(bar)
            .child(toasts)
            .children(video)
    }
}
