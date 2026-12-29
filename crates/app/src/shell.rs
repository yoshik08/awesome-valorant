//! The window (`App.tsx`): sidebar, title bar, the screen on show, the skin sheet and toasts.

use crate::backend::{Level, Model};
use crate::career::Career;
use crate::collection::Collection;
use crate::hub::Hub;
use crate::live::LiveScreen;
use crate::loadout::LoadoutScreen;
use crate::mastery::MasteryScreen;
use crate::match_sheet::MatchSheet;
use crate::missions::Missions;
use crate::mmr::MmrScreen;
use crate::party::PartyScreen;
use crate::motion::{ease_out, entered, glide};
use crate::pictures;
use crate::settings::Settings;
use crate::sheet::Sheet;
use crate::store::Store;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::{Duration, Instant};
use sv_shared::connection::TokenSource;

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
    ],
];
const SETTINGS: Item = Item(View::Settings, "Settings", "gear-six-regular", "gear-six-fill");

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

/// A screen that exists in SexyVal and not here yet. Says so instead of pretending.
pub fn not_built(what: &str) -> Div {
    div()
        .mt(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .rounded(px(28.0))
        .bg(SURFACE)
        .border_1()
        .border_color(white(0.06))
        .px(px(32.0))
        .py(px(80.0))
        .child(icon("hourglass-duotone", 36.0, FAINT))
        .child(div().mt(px(16.0)).t_head(20.0).text_color(INK).child(format!("{what} isn’t built yet")))
        .child(div().mt(px(6.0)).max_w(px(400.0)).text_center().t_sm().text_color(MUTED).child("It still lives in SexyVal. This is the first piece of the Rust version."))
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
    pub match_sheet: Option<Entity<MatchSheet>>,
    /// A box over the screen; the skin sheet opens above it.
    pub over: Option<AnyView>,
    over_back: Option<FocusHandle>,
    /// Where you came from: screens, and whose Career.
    trail: Vec<(View, Option<String>)>,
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
        let missions = cx.new(|cx| Missions::new(model.clone(), window, cx));
        let mastery = cx.new(|cx| MasteryScreen::new(model.clone(), cx));
        let party = cx.new(|cx| PartyScreen::new(model.clone(), window, cx));
        let hub = cx.new(|cx| Hub::new(model.clone(), me, window, cx));
        let settings = cx.new(|cx| Settings::new(model.clone(), cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let subs = vec![cx.observe(&model, |_, _, cx| cx.notify()), cx.observe_window_bounds(window, |_, _, cx| cx.notify()), cx.observe_window_activation(window, |_, window, cx| crate::preview::window_active(window.is_window_active(), cx))];
        Self { model, view: View::Store, since: Instant::now(), live, career, mmr, loadout, missions, mastery, party, hub, match_sheet: None, over: None, over_back: None, trail: Vec::new(), player: None, store, collection, settings, sheet: None, focus, window: window.window_handle(), returned_to: None, _subs: subs }
    }

    /// A screen picked in the sidebar: Career is yours there.
    pub fn go(&mut self, v: View, cx: &mut Context<Self>) {
        self.player = None;
        self.trail.clear();
        self.turn_to(v, cx);
    }

    /// Someone's Career. Back returns to where you were.
    pub fn open_player(&mut self, who: String, cx: &mut Context<Self>) {
        self.trail.push((self.view, self.player.take()));
        self.player = Some(who);
        self.turn_to(View::Career, cx);
    }

    /// Someone's estimated MMR.
    pub fn open_mmr(&mut self, who: String, cx: &mut Context<Self>) {
        self.trail.push((self.view, self.player.take()));
        self.player = Some(who);
        self.turn_to(View::Mmr, cx);
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some((v, who)) = self.trail.pop() {
            self.player = who;
            self.turn_to(v, cx);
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

    pub fn open_over(&mut self, view: AnyView, focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        self.over_back = window.focused(cx);
        focus.focus(window, cx);
        self.over = Some(view);
        cx.notify();
    }

    pub fn close_over(&mut self, cx: &mut Context<Self>) {
        self.over = None;
        self.returned_to = self.over_back.take();
        self.give_focus_back(cx);
    }

    fn give_focus_back(&mut self, cx: &mut Context<Self>) {
        let back = self.returned_to.take().unwrap_or(self.focus.clone());
        let window = self.window;
        cx.defer(move |cx| _ = window.update(cx, |_, window, cx| back.focus(window, cx)));
        cx.notify();
    }

    fn turn_to(&mut self, v: View, cx: &mut Context<Self>) {
        // Where a window opened from the tray starts.
        cx.default_global::<crate::Main>().view = Some(v);
        crate::preview::block(false, cx);
        self.sheet = None;
        self.over = None;
        self.match_sheet = None;
        if v == View::Career {
            let who = self.player.clone();
            self.career.update(cx, |c, cx| c.show(who, cx));
        }
        if v == View::Mmr {
            let who = self.player.clone();
            self.mmr.update(cx, |m, cx| m.show(who, cx));
        }
        // These look again every few seconds, only while they are open.
        self.party.update(cx, |p, _| p.hide());
        self.hub.update(cx, |h, _| h.hide());
        match v {
            View::Loadout => self.loadout.update(cx, |l, cx| l.show(cx)),
            View::Missions => self.missions.update(cx, |l, cx| l.show(cx)),
            View::Mastery => self.mastery.update(cx, |l, cx| l.show(cx)),
            View::Party => self.party.update(cx, |l, cx| l.show(cx)),
            View::Hub => self.hub.update(cx, |l, cx| l.show(cx)),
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
        crate::preview::block(false, cx);
        self.sheet = None;
        self.give_focus_back(cx);
    }

    fn on_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.key == "escape" {
            match self.view {
                View::Collection => self.collection.update(cx, |c, cx| c.close_menu(cx)),
                View::Loadout => self.loadout.update(cx, |l, cx| l.close(cx)),
                View::Mastery => self.mastery.update(cx, |l, cx| l.close(cx)),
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
            self.go(i.0, cx);
        }
    }

    fn sidebar(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let height = f32::from(window.viewport_size().height);
        let row = ((height - 296.0) / 14.8).clamp(26.0, 38.0);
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
                .on_click(cx.listener(move |s, _, _, cx| s.go(view, cx)))
        };
        let [hy] = glide("highlight", [at.unwrap_or(y)], 360, window, cx);
        let groups: Vec<_> = GROUPS.iter().map(|g| div().flex().flex_col().gap(px(1.0)).children(g.iter().map(|i| item(i, cx)).collect::<Vec<_>>())).collect();
        let settings = item(&SETTINGS, cx).when(self.view == View::Settings, |d| d.bg(white(0.1)));

        let m = self.model.read(cx);
        let (color, head, sub) = if m.is_connected() {
            let source = if m.backend.config.mock.is_some() { "Mock" } else if m.source() == TokenSource::SignIn { "Saved sign-in" } else { "Riot Client" };
            (WIN, m.account_name().unwrap_or("Connected".into()), format!("{source} · {}", m.live.phase().label()))
        } else if let Some(t) = &m.trouble {
            (WARN, "Waiting for Riot".into(), t.to_string())
        } else {
            (FAINT, "Connecting".into(), "Start the Riot Client".into())
        };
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
            .child(div().relative().flex().flex_col().flex_1().gap(px(10.0)).when(at.is_some(), |d| d.child(div().absolute().left_0().top(px(hy)).w_full().h(px(row)).rounded(px(22.0)).bg(white(0.1)))).children(groups).child(div().mt_auto().child(settings)))
            .child(
                div()
                    .mt(px(12.0))
                    .rounded(px(28.0))
                    .bg(white(0.05))
                    .px(px(14.0))
                    .py(px(12.0))
                    .child(div().flex().items_center().gap(px(8.0)).t_sm().medium().text_color(INK).child(dot(8.0, color)).child(div().min_w_0().truncate().child(head)))
                    .child(div().mt(px(2.0)).pl(px(16.0)).truncate().t_xs().text_color(MUTED).child(sub)),
            )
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
                .child(div().id("dismiss").child(icon("x-bold", 14.0, FAINT)).on_click(move |_, _, cx| model.update(cx, |m, cx| m.dismiss(id, cx))))
        };
        div().absolute().right(px(20.0)).bottom(px(20.0)).w(px(360.0)).flex().flex_col().gap(px(8.0)).children(m.toasts.iter().map(one))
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
            View::Hub => self.hub.clone().cached(full).into_any_element(),
            View::Mastery => self.mastery.clone().cached(full).into_any_element(),
            View::Loadout => self.loadout.clone().cached(full).into_any_element(),
            View::Mmr => self.mmr.clone().cached(full).into_any_element(),
            View::Store => self.store.clone().cached(full).into_any_element(),
            View::Collection => self.collection.clone().cached(full).into_any_element(),
            View::Settings => self.settings.clone().cached(full).into_any_element(),
            v => {
                let name = GROUPS.iter().copied().flatten().find(|i| i.0 == v).map_or("", |i| i.1);
                div().px(px(40.0)).pt(px(24.0)).child(div().t_page(window.viewport_size().width).text_color(INK).child(name)).child(not_built(name)).into_any_element()
            }
        };
        let bar = self.title_bar(window);
        let toasts = self.toasts(window, cx);
        div()
            .id("shell")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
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
            .child(bar)
            .child(toasts)
    }
}
