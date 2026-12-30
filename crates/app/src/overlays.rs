//! Puts the panels over the game: `sv-shared` decides what shows, `sv-overlay` draws it, this feeds them from the live
//! state. Works without a window too, from the tray.

use crate::backend::{Level, Model, SettingsFile};
use crate::pictures::Pictures;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use sv_media::Bitmap;
use sv_media::{Fit, art};
use sv_overlay::{Overlay, Place, Position, Side, Size};
use sv_shared::live::StartSide;
use sv_shared::matches::Outcome;
use sv_shared::overlay::{Director, DisplayMode, Group, Line, MapPanel, Phase, RanksPanel, Showing, Wanted, average, short_tier, tier_name};

/// Closed by force. The tray's thread reads it for its menu.
pub static STOPPED: AtomicBool = AtomicBool::new(false);
const TAB_EVERY: Duration = Duration::from_millis(25);

/// Where Settings want the map panel, and on which display.
pub fn place(s: &SettingsFile) -> Place {
    let position = match s.text("overlayPosition").as_deref() {
        // Checks never draw on a real screen, but for the one that looks at just this.
        _ if crate::is_off_screen() && std::env::var_os("AV_OVERLAY").is_none() => Position::At(-20_000, -20_000),
        Some("top-left") => Position::TopLeft,
        Some("top-right") => Position::TopRight,
        _ => Position::TopCenter,
    };
    Place { size: if s.text("overlayScale").as_deref() == Some("small") { Size::Small } else { Size::Medium }, position, monitor: s.text("overlayDisplay") }
}

/// A picture and the pixels it is drawn at.
type Key = (String, u32, u32);

pub struct Overlays {
    model: Entity<Model>,
    director: Director,
    map: Option<Overlay>,
    ranks: Option<Overlay>,
    /// `None`: on its way, or there is none.
    icons: HashMap<Key, Option<Arc<Bitmap>>>,
    tab: bool,
    keys: UnboundedSender<bool>,
    /// Dropped (and with it the reading of Tab) as soon as the match is over.
    watch: Option<TabWatch>,
    again: Option<Task<()>>,
    rest: Option<Task<()>>,
    pub mode: Option<DisplayMode>,
    warned: bool,
    /// Closed by force in Settings: nothing shows until it is started again, or the app is.
    pub stopped: bool,
    /// The made-up match from Settings, and until when.
    sampling: Option<(RanksPanel, std::time::Instant)>,
    /// Whether the last look had an account and Valorant.
    playing: bool,
    _subs: [Subscription; 1],
    _keys: Task<()>,
}

pub struct TheOverlays(pub Entity<Overlays>);
impl Global for TheOverlays {}

pub fn start(model: Entity<Model>, cx: &mut App) {
    let me = cx.new(|cx: &mut Context<Overlays>| {
        let (keys, mut held) = unbounded();
        let _keys = cx.spawn(async move |this, cx| {
            while let Some(on) = held.next().await {
                _ = this.update(cx, |o: &mut Overlays, cx| o.set_tab(on, cx));
            }
        });
        let subs = [cx.observe(&model, |o: &mut Overlays, _, cx| o.look(cx))];
        Overlays {
            model,
            director: Director::default(),
            map: None,
            ranks: None,
            icons: HashMap::new(),
            tab: false,
            keys,
            watch: None,
            again: None,
            rest: None,
            mode: None,
            warned: false,
            stopped: false,
            sampling: None,
            playing: false,
            _subs: subs,
            _keys,
        }
    });
    cx.set_global(TheOverlays(me));
}

pub fn the(cx: &App) -> Entity<Overlays> {
    cx.global::<TheOverlays>().0.clone()
}

/// Settings changed.
pub fn refresh(cx: &mut App) {
    let me = cx.global::<TheOverlays>().0.clone();
    me.update(cx, |o, cx| o.look(cx));
}

impl Overlays {
    pub fn set_tab(&mut self, held: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.tab, held) != held {
            self.look(cx);
        }
    }

    /// Every panel off the screen now, its window ended, and Tab no longer read. False: one of them didn't answer.
    pub fn stop(&mut self, cx: &mut Context<Self>) -> bool {
        self.stopped = true;
        STOPPED.store(true, Relaxed);
        (self.watch, self.again, self.rest, self.tab) = (None, None, None, false);
        self.icons = HashMap::new();
        // Both, even if the first doesn’t answer.
        let ended: Vec<bool> = [self.map.take(), self.ranks.take()].into_iter().flatten().map(Overlay::kill).collect();
        let ended = !ended.contains(&false);
        log::info!("overlays closed by force{}", if ended { "" } else { "; one didn’t answer" });
        cx.notify();
        ended
    }

    pub fn start_again(&mut self, cx: &mut Context<Self>) {
        self.stopped = false;
        STOPPED.store(false, Relaxed);
        self.look(cx);
        cx.notify();
    }

    /// The enemy team of a made-up match, for as long as nothing real wants the place.
    pub fn sample(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let names = b.players.content();
        const TEAM: [(&str, &str, i64, i64, i64, i64, f64, Option<char>, &str); 5] = [
            ("nightowl", "Jett", 24, 61, 25, 212, 1.31, Some('A'), "WWLWW"),
            ("mango", "Sova", 23, 18, 24, 147, 1.08, Some('A'), "WWLWL"),
            ("Ludo", "Omen", 22, 77, 22, 96, 0.94, None, "LWLLW"),
            ("quiet storm", "Killjoy", 21, 40, 23, 305, 1.12, None, "WLWWL"),
            ("pixel", "Reyna", 20, 5, 21, 58, 0.87, None, "LLWLL"),
        ];
        let line = |(name, who, tier, rr, peak, level, kd, party, form): (&str, &str, i64, i64, i64, i64, f64, Option<char>, &str)| Line {
            name: name.into(),
            agent: names.agent_called(who),
            rank: names.rank(tier),
            rr: Some(rr),
            peak: names.rank(peak),
            party,
            level: Some(level),
            kd: Some(kd),
            form: form.chars().map(|c| if c == 'W' { Outcome::Won } else { Outcome::Lost }).collect(),
            ..Default::default()
        };
        let group = Group { title: "Enemy team", top: None, lines: TEAM.map(line).into() };
        self.sampling = Some((RanksPanel { panel: sv_shared::overlay::Panel::Loading, groups: vec![group] }, std::time::Instant::now() + Duration::from_secs(8)));
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if self.stopped {
            return;
        }
        let model = self.model.clone();
        let m = model.read(cx);
        let s = &m.backend.settings;
        let want = Wanted { map: s.bool("overlayEnabled", true), found: s.bool("overlayMatchFound", true), ranks: s.bool("overlayRanks", true), tab: s.bool("overlayTab", true) };
        let (place, live, connected, mock) = (place(s), m.live.clone(), m.is_connected(), m.backend.config.mock.is_some());
        let running = m.session.as_ref().is_some_and(|s| s.valorant_running) && connected;
        if running && !std::mem::replace(&mut self.playing, running) {
            self.check_mode(cx);
        }
        self.playing = running;
        let now = self.model.read(cx).backend.time.wall_ms();
        let mut show = self.director.look(&live, connected, want, self.tab, now);
        if !show.watch_tab {
            self.watch = None;
            if std::mem::take(&mut self.tab) {
                show = self.director.look(&live, connected, want, false, now);
            }
        } else if self.watch.is_none() && !mock && !crate::is_off_screen() {
            self.watch = Some(TabWatch::start(self.keys.clone()));
        }
        if let Some((panel, until)) = &self.sampling {
            match until.checked_duration_since(std::time::Instant::now()) {
                Some(left) if show.ranks.is_none() => {
                    show.ranks = Some(panel.clone());
                    show.again = Some(show.again.unwrap_or(i64::MAX).min(left.as_millis() as i64 + 1));
                }
                _ => self.sampling = None,
            }
        }
        self.again = show.again.map(|ms| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(ms.max(1) as u64)).await;
                _ = this.update(cx, |o: &mut Self, cx| o.look(cx));
            })
        });
        let busy = self.sampling.is_some() || matches!(live.phase(), Phase::AgentSelect | Phase::InGame);
        self.put(show, place, busy, cx);
    }

    fn put(&mut self, show: Showing, place: Place, in_match: bool, cx: &mut Context<Self>) {
        let monitors = if show.map.is_some() || show.ranks.is_some() { sv_overlay::monitors() } else { Vec::new() };
        let on = monitors.iter().find(|m| Some(&m.device) == place.monitor.as_ref()).or_else(|| monitors.iter().find(|m| m.primary)).or(monitors.first());
        let (dpi, fit) = on.map_or((1.0, 1.0), |m| (m.scale, sv_shared::overlay::fit_canvas((m.bounds.2 - m.bounds.0) as f32, (m.bounds.3 - m.bounds.1) as f32).2));
        match show.map {
            Some(p) => {
                let panel = self.panel(p, place.size, dpi, cx);
                if let Some(o) = Self::open(&mut self.map) {
                    o.show(panel, place.clone());
                }
            }
            None => self.map.iter().for_each(Overlay::hide),
        }
        match show.ranks {
            Some(r) => {
                let ranks = self.lines(r, fit, cx);
                if let Some(o) = Self::open(&mut self.ranks) {
                    o.show_ranks(ranks, place);
                }
            }
            None => self.ranks.iter().for_each(Overlay::hide),
        }
        // Outside a match nothing of this stays in memory, once it has faded out.
        if in_match {
            self.rest = None;
        } else if self.rest.is_none() && (self.map.is_some() || self.ranks.is_some() || !self.icons.is_empty()) {
            self.rest = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                _ = this.update(cx, |o: &mut Self, _| (o.map, o.ranks, o.icons, o.rest) = (None, None, HashMap::new(), None));
            }));
        }
    }

    fn open(slot: &mut Option<Overlay>) -> Option<&Overlay> {
        if slot.is_none() {
            *slot = Overlay::new().inspect_err(|e| log::warn!("the overlay couldn’t open: {}", e.message())).ok();
        }
        slot.as_ref()
    }

    fn panel(&mut self, p: MapPanel, size: Size, dpi: f32, cx: &mut Context<Self>) -> sv_overlay::Panel {
        let h = if size == Size::Small { 36.0 } else { 46.0 } * dpi;
        let side = p.side.map(|s| if s == StartSide::Attack { Side::Attack } else { Side::Defense });
        sv_overlay::Panel { icon: self.icon(p.icon.as_ref(), 2.0 * h, h, cx), map: p.map, side, found: p.found }
    }

    fn lines(&mut self, r: RanksPanel, fit: f32, cx: &mut Context<Self>) -> sv_overlay::Ranks {
        use sv_overlay::Rank;
        let mut one = |l: Line| {
            let rank = match &l.rank {
                Some(r) => Rank::Is(tier_name(&r.name), self.icon(r.icon.as_ref(), 26.0 * fit, 26.0 * fit, cx)),
                None => Rank::Words(
                    if l.loading {
                        "Loading"
                    } else if l.unrated {
                        "Unrated"
                    } else {
                        "No rank"
                    }
                    .into(),
                ),
            };
            let peak = match &l.peak {
                Some(p) => Rank::Is(short_tier(&p.name), self.icon(p.icon.as_ref(), 17.0 * fit, 17.0 * fit, cx)),
                None if l.loading => Rank::Blank,
                None => Rank::Words("None".into()),
            };
            let facts = sv_shared::overlay::facts(&l, crate::met::short(&l.who, cx).filter(|_| !l.me).as_deref());
            let form = l.form.iter().map(|o| match o {
                Outcome::Won => Some(true),
                Outcome::Lost => Some(false),
                _ => None,
            });
            sv_overlay::Line {
                agent: self.icon(l.agent.as_ref(), 28.0 * fit, 28.0 * fit, cx),
                form: form.collect(),
                facts,
                tier: l.rank.as_ref().map_or(0, |r| r.tier),
                name: l.name,
                me: l.me,
                party: l.party,
                rr: l.rr.map(|r| format!("{r} RR")),
                rank,
                peak,
            }
        };
        let groups = r
            .groups
            .into_iter()
            .map(|g| sv_overlay::Group {
                note: average(&g.lines).map(|a| format!("Average {a}")).unwrap_or_default(),
                enemy: g.title.starts_with("Enemy"),
                title: g.title.into(),
                top: g.top,
                lines: g.lines.into_iter().map(&mut one).collect(),
            })
            .collect();
        sv_overlay::Ranks { place: r.panel.place(), row_height: r.panel.row_height(), groups }
    }

    /// A picture at its size on screen; the panel is drawn again when it arrives.
    fn icon(&mut self, url: Option<&String>, w: f32, h: f32, cx: &mut Context<Self>) -> Option<Arc<Bitmap>> {
        let key: Key = (url?.clone(), w.round().max(1.0) as u32, h.round().max(1.0) as u32);
        if let Some(known) = self.icons.get(&key) {
            return known.clone();
        }
        self.icons.insert(key.clone(), None);
        let load = cx.global::<Pictures>().bytes(&key.0);
        cx.spawn(async move |this, cx| {
            let Some(bytes) = load.await else { return };
            let (w, h) = (key.1, key.2);
            let made = cx.background_executor().spawn(async move { art(&bytes, w, h, Fit::Cover, None).ok() }).await;
            if let Some(p) = made {
                _ = this.update(cx, |o: &mut Self, cx| {
                    // Not after the match: the list was emptied.
                    if let Some(slot) = o.icons.get_mut(&key) {
                        *slot = Some(Arc::new(p.bitmap));
                        o.look(cx);
                    }
                });
            }
        })
        .detach();
        None
    }

    /// Exclusive Fullscreen hides every other window: said once per run.
    pub fn check_mode(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let (dir, who) = (b.config.valorant.clone(), b.session.snapshot().puuid);
        cx.spawn(async move |this, cx| {
            let mode = cx.background_executor().spawn(async move { sv_core::display_mode::detect(&dir, who.as_deref()) }).await;
            _ = this.update(cx, |o: &mut Self, cx| {
                o.mode = mode;
                if mode == Some(DisplayMode::Fullscreen) && b.settings.bool("overlayEnabled", true) && !std::mem::replace(&mut o.warned, true) {
                    b.toast(Level::Warn, "Valorant is in Fullscreen. Switch Display Mode to Windowed Fullscreen to see the overlay.");
                }
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(feature = "shots")]
    pub fn states(&self) -> [Option<sv_overlay::State>; 2] {
        [self.map.as_ref().map(Overlay::state), self.ranks.as_ref().map(Overlay::state)]
    }
}

/// "Is Tab held while Valorant is in front?" Reads the key's state; no hook, and the game still gets the key.
struct TabWatch(Arc<AtomicBool>);

impl TabWatch {
    fn start(say: UnboundedSender<bool>) -> Self {
        let on = Arc::new(AtomicBool::new(true));
        let go = on.clone();
        let run = move || {
            let (mut front, mut is_game, mut last) = (0, false, false);
            while go.load(Relaxed) {
                let pid = sv_core::pc::foreground();
                if pid != front {
                    (front, is_game) = (pid, sv_core::pc::name_of(pid).is_some_and(|n| n.eq_ignore_ascii_case(sv_core::pc::GAME)));
                }
                let held = is_game && tab_down();
                if held != last {
                    last = held;
                    _ = say.unbounded_send(held);
                }
                std::thread::sleep(TAB_EVERY);
            }
        };
        if let Err(e) = std::thread::Builder::new().name("tab".into()).stack_size(128 * 1024).spawn(run) {
            log::warn!("hold Tab doesn’t work: {e}");
        }
        Self(on)
    }
}

impl Drop for TabWatch {
    fn drop(&mut self) {
        self.0.store(false, Relaxed);
    }
}

fn tab_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_TAB};
    unsafe { GetAsyncKeyState(i32::from(VK_TAB.0)) < 0 }
}
