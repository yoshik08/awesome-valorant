//! Clips: your kills, saved while you played, and what the key saved. Watching, naming, cutting, sharing and deleting them.

use crate::backend::{Level, Model};
use crate::modal::Frame;
use crate::motion::Scroller;
use crate::player::{PlayerEvent, VideoPlayer};
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use std::cell::Cell;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use sv_core::highlights::Clip;
use sv_shared::format::{clock, fmt_bytes};
use sv_shared::highlights::Event;

const FILTERS: [&str; 7] = ["All", "Ace", "4K", "3K", "Clutch", "Favourites", "Saved by you"];

fn passes(c: &Clip, filter: usize) -> bool {
    let has = |e: Event| c.info.events.contains(&e);
    match filter {
        1 => has(Event::Ace),
        2 => has(Event::K4),
        3 => has(Event::K3),
        4 => has(Event::Clutch),
        5 => c.info.favorite,
        6 => c.info.manual,
        _ => true,
    }
}

/// What the eye looks for first.
fn colour(c: &Clip) -> Rgba {
    match c.info.events.iter().max() {
        Some(Event::Ace) => WARN,
        Some(Event::K4 | Event::Clutch) => DEF,
        _ => INK,
    }
}

/// "Jett · Ascent · Competitive"
fn about(c: &Clip) -> String {
    let words = [c.info.agent.clone(), c.info.map.clone(), c.info.queue_name()];
    words.into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn picture_of(c: &Clip) -> String {
    format!("clip:{}", c.file.display())
}

fn chip(text: impl Into<SharedString>, color: Rgba) -> Div {
    div().flex_none().rounded_full().bg(alpha(BLACK, 0.72)).px(px(9.0)).py(px(3.0)).t_2xs().semibold().text_color(color).child(text.into())
}

pub struct ClipsView {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    all: Option<Arc<Vec<Clip>>>,
    filter: usize,
    /// The clip list's number that was read last.
    read: u64,
    on_screen: bool,
    /// The grid's place on the page: its top, and what of the page is on screen.
    top: Rc<Cell<f32>>,
    seen: (f32, f32),
    scroll: Scroller,
    job: Task<()>,
    _sub: Subscription,
}

crate::shell::page!(ClipsView);

impl ClipsView {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&model, |s: &mut Self, m, cx| {
            if s.on_screen && m.read(cx).clips != s.read {
                s.load(cx);
            }
            cx.notify();
        });
        Self { model, shell, all: None, filter: 0, read: 0, on_screen: false, top: Rc::default(), seen: (0.0, 2000.0), scroll: Scroller::default(), job: Task::ready(()), _sub: sub }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.on_screen = true;
        self.load(cx);
    }

    pub fn hide(&mut self) {
        self.on_screen = false;
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        self.read = m.clips;
        let b = m.backend.clone();
        let job = b.rt.spawn_blocking({
            let b = b.clone();
            move || b.highlights.list()
        });
        self.job = cx.spawn(async move |this, cx| {
            let Ok(all) = job.await else { return };
            _ = this.update(cx, |s, cx| {
                s.all = Some(Arc::new(all));
                cx.notify();
            });
        });
    }

    fn open(&self, c: &Clip, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet(c, Doing::Watching, window, cx);
    }

    fn sheet(&self, c: &Clip, doing: Doing, window: &mut Window, cx: &mut Context<Self>) {
        let (model, shell, clip) = (self.model.clone(), self.shell.clone(), c.clone());
        let view = cx.new(|cx| ClipSheet { doing, ..ClipSheet::new(model, shell, clip, window, cx) });
        let focus = view.read(cx).focus.clone();
        _ = self.shell.update(cx, |s, cx| s.open_over(view.into(), &focus, window, cx));
    }

    #[cfg(feature = "shots")]
    pub fn try_out(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) -> String {
        let (verb, arg) = what.split_once(' ').unwrap_or((what, ""));
        let n = arg.parse().unwrap_or(0);
        match verb {
            "filter" => self.filter = n,
            "cut" => {
                if let Some(c) = self.all.as_ref().and_then(|a| a.get(n).cloned()) {
                    let long = c.info.length as f64 / 1000.0;
                    self.sheet(&c, Doing::Cutting(long * 0.2, long * 0.8), window, cx);
                }
            }
            "open" => {
                if let Some(c) = self.all.as_ref().and_then(|a| a.get(n).cloned()) {
                    self.open(&c, window, cx);
                }
            }
            _ => {}
        }
        cx.notify();
        format!("{} clips", self.all.as_ref().map_or(0, |a| a.len()))
    }

    /// Before clips are switched on: what they do, and what they don't.
    fn welcome(&self, cx: &mut Context<Self>) -> Div {
        let line = |glyph: &'static str, lead: &'static str, rest: &'static str| {
            div()
                .flex()
                .items_start()
                .gap(px(14.0))
                .child(div().mt(px(1.0)).child(icon(glyph, 20.0, INK)))
                .child(div().min_w_0().child(div().t_base().text_color(INK).child(lead)).child(div().mt(px(2.0)).t_sm().text_color(MUTED).child(rest)))
        };
        panel().flex().flex_col().gap(px(22.0)).p(px(28.0)).max_w(px(680.0)).children([
            div().t_head(20.0).text_color(INK).child("Your best plays, saved by themselves"),
            line("crosshair-fill", "3Ks, 4Ks, aces and clutches", "Found while you play. After the match each clip is checked against Riot’s match details."),
            line("lightning-fill", "F8 saves the last 30 seconds", "For everything else. You can pick another key and another length."),
            line("gauge-fill", "Made not to be felt", "Your graphics card’s video chip does the work. Only the last seconds are kept in memory, and the disk is used only around your kills."),
            line(
                "hard-drive-fill",
                "Nothing leaves this PC",
                "Only Valorant’s window and sound are recorded, and only during a match. To find your kills the app looks at the kill list in its own recording. It never touches the game.",
            ),
            div()
                .flex()
                .gap(px(10.0))
                .child(btn("clips-on", "Turn on clips").tone(Tone::Primary).on_click({
                    let model = self.model.clone();
                    move |_, cx| {
                        let b = model.read(cx).backend.clone();
                        b.settings.set("clipsOn", json!(true));
                        b.toast(Level::Ok, "Clips are on. They start with your next match.");
                    }
                }))
                .child(btn("clips-settings", "Settings").tone(Tone::Ghost).on_click(self.to_settings(cx))),
        ])
    }

    fn to_settings(&self, _: &Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static + use<> {
        let shell = self.shell.clone();
        move |_, cx| _ = shell.update(cx, |s, cx| s.open_settings(crate::settings::CLIPS, cx))
    }

    fn card(&self, i: usize, c: &Clip, (w, h): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let picture = art_on_top(&picture_of(c), w - 2.0, h, 17.0, window, cx);
        let (show, star) = (c.clone(), c.clone());
        let fav = c.info.favorite;
        let open = cx.listener(move |s, _, w, cx| s.open(&show, w, cx));
        div()
            .id(ElementId::Name(format!("clip-{}", c.file.display()).into()))
            .group("clip")
            .flex()
            .flex_col()
            .w(px(w))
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
                    .rounded_t(px(17.0))
                    .bg(STAGE)
                    .when(picture.is_none(), |d| d.child(div().absolute().size_full().flex().items_center().justify_center().child(icon("video-camera-fill", 24.0, FAINT))))
                    .children(picture)
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.0)
                            .group_hover("clip", |s| s.opacity(1.0))
                            .child(div().flex().size(px(44.0)).items_center().justify_center().rounded_full().bg(white(0.9)).child(icon("play-fill", 18.0, BLACK))),
                    )
                    .child(div().absolute().left(px(8.0)).bottom(px(8.0)).child(chip(clock(c.info.length as f64 / 1000.0), INK).tabular()))
                    .child(
                        div()
                            .id(("clip-star", i))
                            .absolute()
                            .left(px(8.0))
                            .top(px(8.0))
                            .flex()
                            .size(px(28.0))
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(alpha(BLACK, 0.7))
                            .child(icon(if fav { "star-fill" } else { "star-bold" }, 14.0, if fav { WARN } else { alpha(INK, 0.7) }))
                            .tooltip(tooltip(if fav { "Remove from favourites" } else { "Favourite: never deleted by the folder’s limit" }))
                            .press(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                change(&s.model, star.clone(), cx, |i| i.favorite = !i.favorite);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .p(px(14.0))
                    .child(div().truncate().t_base().semibold().text_color(colour(c)).child(c.info.name()))
                    .child(div().truncate().t_xs().text_color(MUTED).child(about(c)))
                    .child(div().mt(px(4.0)).flex().justify_between().gap(px(8.0)).t_2xs().text_color(FAINT).child(c.when()).child(fmt_bytes(c.bytes))),
            )
            .press_card(("clip-ring", i), (18.0, 0.0), window, cx, open)
            .into_any_element()
    }
}

/// Changes a clip beside the screen, which reads the list again afterwards.
fn change(model: &Entity<Model>, c: Clip, cx: &App, f: impl FnOnce(&mut sv_shared::highlights::Info) + Send + 'static) {
    let b = model.read(cx).backend.clone();
    b.clone().rt.spawn_blocking(move || {
        if let Err(e) = b.highlights.change(&c, f) {
            log::warn!("clips: not changed ({e})");
            b.toast(Level::Error, "The clip couldn’t be changed. Another program may be using it.");
        }
    });
}

impl Render for ClipsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        self.seen = (self.scroll.top(), self.scroll.top() + f32::from(self.scroll.view().size.height).max(900.0));
        let (width, _) = page_width(&self.scroll, 1440.0, window);
        let b = self.model.read(cx).backend.clone();
        let on = b.settings.bool("clipsOn", false);
        let recording = b.highlights.status().is_some_and(|s| s.recording);
        let all = self.all.clone();
        let bytes: u64 = all.iter().flat_map(|a| a.iter()).map(|c| c.bytes).sum();
        let count = all.as_ref().map_or(0, |a| a.len());

        let state = match (on, recording) {
            (false, _) => None,
            (true, true) => Some((LOSS, "Recording")),
            (true, false) => Some((FAINT, "Starts with your next match")),
        };
        let folder = b.settings.clip_wishes(&b.config.clips).folder;
        let head = page_head("Clips", window).child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .children(state.map(|(c, t)| div().flex().items_center().gap(px(8.0)).t_sm().text_color(MUTED).child(dot(8.0, c)).child(t)))
                .when(count > 0, |d| d.child(div().t_sm().text_color(FAINT).child(format!("{count} · {}", fmt_bytes(bytes)))))
                .when(on || count > 0, |d| {
                    d.child(round_button(
                        "clips-folder",
                        "folder-open-bold",
                        15.0,
                        "Open the folder",
                        Some(click(move |_, cx| {
                            _ = std::fs::create_dir_all(&folder);
                            crate::out::folder(&folder, cx);
                        })),
                    ))
                    .child(round_button("clips-gear", "gear-six-bold", 15.0, "Clip settings", Some(click(self.to_settings(cx)))))
                }),
        );
        let mut out = div().flex().flex_col().gap(px(20.0)).child(head.mb(px(4.0)));
        if !on && count == 0 {
            out = out.when(all.is_some(), |d| d.child(self.welcome(cx)));
            return page("clips", &self.scroll, |s: &mut Self| &mut s.scroll, 1440.0, out, window, cx).into_any_element();
        }
        let Some(all) = all else { return page("clips", &self.scroll, |s: &mut Self| &mut s.scroll, 1440.0, out, window, cx).into_any_element() };
        if all.is_empty() {
            let key = b.settings.clip_wishes(&b.config.clips).key;
            let text = match key {
                Some((code, s)) => format!("Play a match. What you ticked in Settings is saved by itself, and F{} saves the last {s} seconds.", code - 0x6f),
                None => "Play a match. What you ticked in Settings is saved by itself.".into(),
            };
            out = out.child(panel().p(px(28.0)).child(div().t_base().text_color(INK).child("No clips yet")).child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(text)));
            return page("clips", &self.scroll, |s: &mut Self| &mut s.scroll, 1440.0, out, window, cx).into_any_element();
        }
        let me = cx.entity();
        out = out.child(
            div().flex().child(
                segmented("clip-filter", FILTERS, self.filter, move |i, _, cx| {
                    me.update(cx, |s, cx| {
                        s.filter = i;
                        s.scroll.jump(0.0);
                        cx.notify();
                    })
                })
                .small(),
            ),
        );
        let shown: Vec<&Clip> = all.iter().filter(|c| passes(c, self.filter)).collect();
        if shown.is_empty() {
            out = out.child(div().py(px(40.0)).text_center().t_sm().text_color(MUTED).child("Nothing here yet."));
        }
        let gap = 16.0;
        let columns = ((width + gap) / 276.0).floor().max(1.0);
        let w = ((width - gap * (columns - 1.0)) / columns).floor();
        let (h, per) = ((w * 9.0 / 16.0).floor(), columns as usize);
        // Picture, three lines and the room around them.
        let tall = h + 100.0;
        let rows = shown.len().div_ceil(per);
        // Only the rows near the screen are made: a year's clips can be thousands.
        let row = |v: f32| ((v - self.top.get()) / (tall + gap)).max(0.0);
        let (from, to) = ((row(self.seen.0 - 500.0).floor() as usize).min(rows), (row(self.seen.1 + 500.0).ceil() as usize).min(rows));
        let cards: Vec<AnyElement> = shown.iter().enumerate().skip(from * per).take((to - from) * per).map(|(i, c)| self.card(i, c, (w, h), window, cx)).collect();
        let (top, scroll) = (self.top.clone(), self.scroll.handle.clone());
        let place = canvas(move |b: Bounds<Pixels>, _, _| top.set(f32::from(b.top() - scroll.bounds().top()) - f32::from(scroll.offset().y)), |_, (), _, _| {}).absolute().size_full();
        out = out.child(
            div()
                .relative()
                .h(px(rows as f32 * (tall + gap)))
                .child(place)
                .child(div().absolute().top(px(from as f32 * (tall + gap))).left_0().w_full().flex().flex_wrap().gap(px(gap)).children(cards)),
        );
        page("clips", &self.scroll, |s: &mut Self| &mut s.scroll, 1440.0, out, window, cx).into_any_element()
    }
}

// ---------- one clip ----------

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Watching,
    Naming,
    /// From and to, in seconds.
    Cutting(f64, f64),
    Deleting,
}

pub struct ClipSheet {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    clip: Clip,
    player: Entity<VideoPlayer>,
    doing: Doing,
    /// What was drawn last.
    shown: Doing,
    busy: bool,
    name: Entity<InputState>,
    /// The end of the cut that is being dragged.
    drag: Option<bool>,
    track: Rc<Cell<Bounds<Pixels>>>,
    pub focus: FocusHandle,
    since: Instant,
    _subs: [Subscription; 2],
}

/// The shortest clip that can be cut.
const SHORTEST: f64 = 1.0;
/// The dialog's round corners, inside its line.
const CORNER: f32 = 27.0;

impl ClipSheet {
    fn new(model: Entity<Model>, shell: WeakEntity<Shell>, clip: Clip, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sound = model.read(cx).backend.settings.bool("soundOn", true);
        let kills = clip.info.kills.iter().map(|k| *k as f64 / 1000.0).collect();
        let file = clip.file.to_string_lossy().into_owned();
        let player = cx.new(|cx| VideoPlayer::of_file(file, kills, sound, (1280, 720), CORNER, cx));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let subs = [
            cx.subscribe(&player, |s: &mut Self, _, e, cx| {
                if let PlayerEvent::Sound(on) = e {
                    s.model.read(cx).backend.settings.set("soundOn", json!(on));
                }
            }),
            cx.subscribe(&name, |s: &mut Self, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.rename(cx);
                }
            }),
        ];
        Self {
            model,
            shell,
            clip,
            player,
            doing: Doing::Watching,
            shown: Doing::Watching,
            busy: false,
            name,
            drag: None,
            track: Rc::default(),
            focus: cx.focus_handle(),
            since: Instant::now(),
            _subs: subs,
        }
    }

    fn close(&self, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        cx.defer(move |cx| _ = shell.update(cx, |s, cx| s.close_over(cx)));
    }

    /// The player holds the file, so it goes before the file changes its name or leaves.
    fn with_file<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce(&crate::backend::Backend, &Clip) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.player.update(cx, |p, cx| p.let_go(cx));
        let (b, c) = (self.model.read(cx).backend.clone(), self.clip.clone());
        let job = b.clone().rt.spawn_blocking(move || {
            // Windows' player needs a moment to close the file.
            for _ in 0..40 {
                if sv_media::live_players() == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            job(&b, &c)
        });
        cx.spawn(async move |this, cx| {
            let Ok(r) = job.await else { return };
            _ = this.update(cx, |s, cx| {
                s.busy = false;
                then(s, r, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn play_again(&mut self, cx: &mut Context<Self>) {
        let (file, kills) = (self.clip.file.to_string_lossy().into_owned(), self.clip.info.kills.iter().map(|k| *k as f64 / 1000.0).collect());
        self.player.update(cx, |p, cx| p.change_file(file, kills, cx));
    }

    fn rename(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        self.doing = Doing::Watching;
        self.with_file(
            cx,
            move |b, c| {
                let mut info = None;
                let file = b.highlights.change(c, |i| {
                    i.title = Some(name).filter(|n| !n.is_empty());
                    info = Some(i.clone());
                });
                file.map(|f| (f, info))
            },
            |s, r, cx| {
                match r {
                    Ok((file, info)) => {
                        s.clip.file = file;
                        s.clip.info = info.unwrap_or_else(|| s.clip.info.clone());
                    }
                    Err(e) => {
                        log::warn!("clips: not renamed ({e})");
                        s.model.read(cx).backend.toast(Level::Error, "The clip couldn’t be renamed.");
                    }
                }
                s.play_again(cx);
            },
        );
    }

    fn cut(&mut self, from: f64, to: f64, cx: &mut Context<Self>) {
        let (b, c) = (self.model.read(cx).backend.clone(), self.clip.clone());
        self.busy = true;
        cx.notify();
        let job = b.clone().rt.spawn_blocking(move || b.highlights.trim(&c, (from * 1000.0) as i64, (to * 1000.0) as i64));
        cx.spawn(async move |this, cx| {
            let Ok(r) = job.await else { return };
            _ = this.update(cx, |s, cx| {
                (s.busy, s.doing) = (false, Doing::Watching);
                let b = s.model.read(cx).backend.clone();
                match r {
                    Ok(_) => b.toast(Level::Ok, "Saved as a new clip"),
                    Err(e) => b.toast(Level::Error, e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        self.with_file(
            cx,
            |b, c| b.highlights.delete(std::slice::from_ref(&c.file)),
            |s, gone, cx| {
                let b = s.model.read(cx).backend.clone();
                if gone {
                    b.toast(Level::Ok, "Moved to the recycle bin");
                    s.close(cx);
                } else {
                    b.toast(Level::Error, "The clip couldn’t be deleted. Another program may be using it.");
                    s.doing = Doing::Watching;
                    s.play_again(cx);
                }
            },
        );
    }

    fn length(&self) -> f64 {
        self.clip.info.length as f64 / 1000.0
    }

    /// Where on the cut's bar a pointer is, in seconds.
    fn at(&self, x: Pixels) -> f64 {
        let t = self.track.get();
        f64::from((f32::from(x - t.left()) / f32::from(t.size.width).max(1.0)).clamp(0.0, 1.0)) * self.length()
    }

    fn pull(&mut self, end: bool, to: f64, cx: &mut Context<Self>) {
        let Doing::Cutting(a, b) = self.doing else { return };
        let (a, b) = if end { (a, to.max(a + SHORTEST)) } else { (to.min(b - SHORTEST), b) };
        self.doing = Doing::Cutting(a.max(0.0), b.min(self.length()));
        let Doing::Cutting(a, b) = self.doing else { return };
        self.player.update(cx, |p, cx| p.look_at(if end { b } else { a }, cx));
        cx.notify();
    }

    fn cutter(&self, a: f64, b: f64, cx: &mut Context<Self>) -> Div {
        let long = self.length().max(0.1);
        let (l, r) = ((a / long) as f32, (b / long) as f32);
        let track = self.track.clone();
        let handle = |at: f32| div().absolute().top(px(-4.0)).left(relative(at)).ml(px(-5.0)).w(px(10.0)).h(px(44.0)).rounded(px(5.0)).bg(WHITE);
        let kills =
            self.clip.info.kills.iter().map(|k| (*k as f64 / 1000.0 / long) as f32).map(|at| div().absolute().top(px(14.0)).left(relative(at)).ml(px(-4.0)).size(px(8.0)).rounded_full().bg(LOSS));
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div().px(px(6.0)).child(
                    div()
                        .id("cut")
                        .relative()
                        .h(px(36.0))
                        .rounded(px(10.0))
                        .bg(white(0.08))
                        .child(canvas(move |b, _, _| track.set(b), |_, (), _, _| {}).absolute().size_full())
                        .child(div().absolute().top_0().h_full().left(relative(l)).w(relative((r - l).max(0.0))).bg(white(0.2)))
                        .children(kills)
                        .child(handle(l))
                        .child(handle(r))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, e: &MouseDownEvent, _, cx| {
                                let Doing::Cutting(a, b) = s.doing else { return };
                                let to = s.at(e.position.x);
                                // The nearer end comes along.
                                let end = (to - b).abs() < (to - a).abs();
                                s.drag = Some(end);
                                s.pull(end, to, cx);
                            }),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .child(div().flex_1().min_w_0().t_sm().text_color(MUTED).child(format!(
                        "{} to {} · {:.0} s. Saved as a new clip in the same quality. It can start up to a second earlier.",
                        clock(a),
                        clock(b),
                        b - a
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(8.0))
                            .child(btn("cut-cancel", "Cancel").tone(Tone::Ghost).on_click({
                                let me = cx.entity();
                                move |_, cx| {
                                    me.update(cx, |s, cx| {
                                        s.doing = Doing::Watching;
                                        cx.notify();
                                    })
                                }
                            }))
                            .child(btn("cut-save", if self.busy { "Saving…" } else { "Save as new clip" }).tone(Tone::Primary).disabled(self.busy).on_click({
                                let me = cx.entity();
                                move |_, cx| me.update(cx, |s, cx| s.cut(a, b, cx))
                            })),
                    ),
            )
    }
}

impl Render for ClipSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The name's field and the buttons of before are gone, and with them whoever had the keyboard: Escape and the
        // player's keys would reach nobody.
        let before = std::mem::replace(&mut self.shown, self.doing);
        if std::mem::discriminant(&before) != std::mem::discriminant(&self.doing) && self.doing != Doing::Naming {
            self.focus.focus(window, cx);
        }
        let v = window.viewport_size();
        let w = (f32::from(v.width) - 64.0).min(1040.0).min((f32::from(v.height) - 300.0) * 16.0 / 9.0).max(480.0).floor();
        let h = (w * 9.0 / 16.0).floor();
        let still = art_on_top(&picture_of(&self.clip), w, h, CORNER, window, cx);
        let c = &self.clip;
        let act = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let me = cx.entity();
            move |w: &mut Window, cx: &mut App| me.update(cx, |s, cx| f(s, w, cx))
        };
        let events = c.info.events.iter().rev().map(|e| div().flex_none().rounded_full().bg(white(0.08)).px(px(10.0)).py(px(4.0)).t_xs().medium().text_color(INK).child(e.label()));
        let title = if self.doing == Doing::Naming {
            let field = div().flex().flex_1().h(px(36.0)).items_center().rounded_full().bg(white(0.08)).px(px(16.0)).reached().child(Input::new(&self.name).px_0().appearance(false));
            div().flex().items_center().gap(px(8.0)).child(field).child(btn("name-save", "Save").tone(Tone::Primary).on_click(act(|s, _, cx| s.rename(cx)))).child(
                btn("name-cancel", "Cancel").tone(Tone::Ghost).on_click(act(|s, _, cx| {
                    s.doing = Doing::Watching;
                    cx.notify();
                })),
            )
        } else {
            div().flex().items_center().gap(px(10.0)).child(div().min_w_0().truncate().t_head(20.0).text_color(INK).child(c.info.name())).child(round_button(
                "clip-name",
                "note-pencil-bold",
                14.0,
                "Rename",
                Some(click(act(|s, window, cx| {
                    let name = s.clip.info.title.clone().unwrap_or_else(|| s.clip.info.name());
                    s.name.update(cx, |i, cx| {
                        i.set_value(name, window, cx);
                        i.focus(window, cx);
                    });
                    s.doing = Doing::Naming;
                    cx.notify();
                }))),
            ))
        };
        let facts = [Some(about(c)).filter(|a| !a.is_empty()), Some(c.when()), Some(fmt_bytes(c.bytes))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let file = c.file.clone();
        let (copied, model) = (c.file.clone(), self.model.clone());
        let shell = self.shell.clone();
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(8.0))
            .child(btn("clip-copy", "Copy").tone(Tone::Primary).icon("copy-bold", 15.0).tip("Paste it into Discord or a folder with Ctrl+V").on_click(move |_, cx| {
                let said = if crate::out::copy_file(&copied) { (Level::Ok, "Copied. Paste it with Ctrl+V.") } else { (Level::Error, "The clip couldn’t be copied.") };
                model.read(cx).backend.toast(said.0, said.1);
            }))
            .child(btn("clip-cut", "Trim").icon("sliders-horizontal-bold", 15.0).on_click(act(|s, _, cx| {
                s.doing = Doing::Cutting(0.0, s.length());
                cx.notify();
            })))
            .child(btn("clip-show", "Show in folder").icon("folder-open-bold", 15.0).on_click(move |_, cx| crate::out::folder(&file, cx)))
            .child(btn("clip-delete", "Delete").tone(Tone::Ghost).icon("trash-bold", 15.0).on_click(act(|s, _, cx| {
                s.doing = Doing::Deleting;
                cx.notify();
            })))
            .child(div().flex_1())
            .child(btn("clip-close", "Close").tone(Tone::Ghost).icon("x-bold", 14.0).on_click(move |_, cx| _ = shell.update(cx, |s, cx| s.close_over(cx))));
        let below = match self.doing {
            Doing::Cutting(a, b) => self.cutter(a, b, cx),
            Doing::Deleting => div().flex().items_center().justify_between().gap(px(16.0)).child(div().t_sm().text_color(INK).child("Move this clip to the recycle bin?")).child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(btn("delete-no", "Keep").tone(Tone::Ghost).on_click(act(|s, _, cx| {
                        s.doing = Doing::Watching;
                        cx.notify();
                    })))
                    .child(btn("delete-yes", "Delete").tone(Tone::Danger).disabled(self.busy).on_click(act(|s, _, cx| s.delete(cx)))),
            ),
            _ => buttons,
        };
        let body = div().child(div().relative().w(px(w)).h(px(h)).overflow_hidden().rounded_t(px(CORNER)).bg(BLACK).children(still).child(self.player.clone())).child(
            div()
                .flex()
                .flex_col()
                .gap(px(18.0))
                .p(px(24.0))
                // The cut's bar needs the room in a small window.
                .when(!matches!(self.doing, Doing::Cutting(..)), |d| {
                    d.child(
                        div()
                            .child(title)
                            .child(div().mt(px(6.0)).t_sm().text_color(MUTED).child(facts))
                            .when(!c.info.events.is_empty(), |d| d.child(div().mt(px(12.0)).flex().gap(px(6.0)).children(events))),
                    )
                })
                .child(below),
        );
        // While the ends are dragged the pointer may leave the bar.
        let body = body
            .id("clip-body")
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some(end) = s.drag {
                    if e.pressed_button == Some(MouseButton::Left) {
                        let to = s.at(e.position.x);
                        s.pull(end, to, cx);
                    } else {
                        s.drag = None;
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, _| s.drag = None));
        let (player, naming) = (self.player.clone(), self.doing == Doing::Naming);
        let keys = move |e: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            // Letters belong to the name while it is written.
            if !naming {
                player.update(cx, |p, cx| p.on_key(e, window, cx));
            }
        };
        Frame { id: "clip-sheet", focus: self.focus.clone(), since: self.since, width: w, shell: self.shell.clone() }.show(body, keys, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Clip, FILTERS, about, passes};
    use std::path::PathBuf;
    use sv_shared::highlights::{Event, Info};

    fn clip(events: &[Event], f: impl FnOnce(&mut Info)) -> Clip {
        let mut info = Info { events: events.to_vec(), agent: Some("Jett".into()), map: Some("Ascent".into()), queue: Some("competitive".into()), ..Default::default() };
        f(&mut info);
        Clip { file: PathBuf::from("a.mp4"), info, bytes: 1 }
    }

    #[test]
    fn every_filter_finds_its_own() {
        let all = [clip(&[Event::Ace], |_| {}), clip(&[Event::K3, Event::Clutch], |_| {}), clip(&[Event::K4], |i| i.favorite = true), clip(&[], |i| i.manual = true)];
        let of = |f: usize| all.iter().enumerate().filter(|(_, c)| passes(c, f)).map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!((0..FILTERS.len()).map(of).collect::<Vec<_>>(), [vec![0, 1, 2, 3], vec![0], vec![2], vec![1], vec![1], vec![2], vec![3]]);
        assert_eq!(about(&all[0]), "Jett · Ascent · Competitive");
    }
}
