//! What you have equipped (`screens/Loadout.tsx`): skins, levels, variants and buddies of what you own, card, title,
//! sprays, presets. Nothing reaches Riot until Apply is pressed.

use crate::backend::Model;
use crate::load::{self, Load};
use crate::motion::{Scroller, entered};
use crate::pictures::{Look, Pictures};
use crate::preview;
use crate::shell::{OpenSkin, Shell, SkinContext};
use crate::theme::white;
use crate::theme::*;
use crate::thumb::{card, previewed};
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_shared::collection::{chroma_owned, is_skin_owned, level_owned};
use sv_shared::loadout::{Gun, Loadout, Preset, gun_art, is_effect_still, is_top_level, level_index, move_to_level};
use sv_shared::types::{Catalog, CatalogSkin, CatalogWeapon, ExtraKind};

const GROUPS: [(&str, &str); 7] = [("Sidearm", "Sidearms"), ("SMG", "SMGs"), ("Shotgun", "Shotguns"), ("Rifle", "Rifles"), ("Sniper", "Snipers"), ("Heavy", "Heavy"), ("Melee", "Melee")];

/// Riot's answer: whose it is, and whether it is the one from last time.
#[derive(Clone)]
struct Server {
    who: String,
    loadout: Loadout,
    saved: bool,
}

#[derive(Clone, PartialEq, Eq)]
enum Menu {
    Buddy,
    Card,
    Title,
    Spray(usize),
}

pub struct LoadoutScreen {
    model: Entity<Model>,
    shell: WeakEntity<Shell>,
    server: Load<Server>,
    draft: Option<Loadout>,
    owner: Option<String>,
    weapon: Option<String>,
    /// Variants put away when a gun left its top level, by weapon and skin.
    held: HashMap<(String, String), String>,
    /// Whether a level's picture shows the gun.
    gun_pictures: RefCell<HashMap<String, Option<bool>>>,
    message: Option<(bool, SharedString, Instant)>,
    hide: Task<()>,
    busy: bool,
    presets: Vec<Preset>,
    name: Entity<InputState>,
    menu: Option<(Menu, Instant)>,
    scroll: Scroller,
    side: Scroller,
    _subs: Vec<Subscription>,
}

fn label(item: Option<&String>, i: usize) -> String {
    if i == 0 {
        return "Base".into();
    }
    let raw = item.cloned().unwrap_or_else(|| format!("Level {}", i + 1));
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_uppercase() && out.ends_with(|p: char| p.is_ascii_lowercase()) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

impl LoadoutScreen {
    pub fn new(model: Entity<Model>, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name this loadout"));
        let subs = vec![
            cx.observe(&model, |s: &mut Self, m, cx| {
                let m = m.read(cx);
                let who = m.whose();
                // Another account, or the one from last time just signed in.
                let ready = m.is_connected() && s.server.v.as_ref().is_some_and(|v| v.saved) && !s.server.busy && s.server.err.is_none();
                if s.owner.is_some() && (who != s.owner || ready) {
                    s.show(cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&name, window, |s, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.save_preset(window, cx);
                }
            }),
        ];
        let presets = model.read(cx).backend.loadout.presets().unwrap_or_default();
        Self {
            model,
            shell,
            server: Load::default(),
            draft: None,
            owner: None,
            weapon: None,
            held: HashMap::new(),
            gun_pictures: RefCell::default(),
            message: None,
            hide: Task::ready(()),
            busy: false,
            presets,
            name,
            menu: None,
            scroll: Scroller::default(),
            side: Scroller::default(),
            _subs: subs,
        }
    }

    /// The screen was opened, or the account changed.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        let who = self.model.read(cx).whose();
        if who != self.owner {
            (self.server, self.draft, self.weapon, self.message) = (Load::default(), None, None, None);
            self.held.clear();
            self.owner = who;
        }
        self.reload(cx);
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let (first, owner) = (self.server.v.is_none(), self.owner.clone());
        let job = load::run(
            b,
            cx,
            move |b, show: load::Show<Server>| async move {
                if first && let (Some(who), Some(loadout)) = (owner, b.saved_view::<Loadout>("Collection", "loadout").await) {
                    show(Server { who, loadout, saved: true });
                }
                let (who, loadout) = b.loadout.read().await?;
                b.keep_view("Collection", "loadout", who.clone(), loadout.clone()).await;
                show(Server { who, loadout, saved: false });
                Ok(())
            },
            |s, r, cx| {
                match r {
                    Ok(v) if Some(&v.who) == s.owner.as_ref() => s.arrived(v),
                    Ok(_) => {}
                    Err(e) => (s.server.busy, s.server.err) = (false, e),
                }
                cx.notify();
            },
        );
        (self.server.busy, self.server.err, self.server.job) = (true, None, job);
        cx.notify();
    }

    /// Unsaved changes stay; otherwise the screen shows what Riot has.
    fn arrived(&mut self, v: Server) {
        let edited = self.changes() > 0;
        if !edited {
            self.draft = Some(v.loadout.clone());
        }
        self.server.v = Some(v);
    }

    pub fn changes(&self) -> usize {
        self.draft.as_ref().zip(self.server.v.as_ref()).map_or(0, |(d, s)| d.changes(&s.loadout))
    }

    fn say(&mut self, ok: bool, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.message = Some((ok, text.into(), Instant::now()));
        if ok {
            self.hide = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(3500)).await;
                _ = this.update(cx, |s, cx| {
                    s.message = None;
                    cx.notify();
                });
            });
        }
        cx.notify();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let (Some(d), Some(who)) = (self.draft.clone(), self.server.v.as_ref().map(|s| s.who.clone())) else { return };
        if self.busy {
            return;
        }
        self.busy = true;
        let b = self.model.read(cx).backend.clone();
        let sent = b.rt.spawn({
            let (b, who) = (b.clone(), who.clone());
            async move {
                let r = b.loadout.apply(&who, &d).await;
                if let Ok(l) = &r {
                    b.keep_view("Collection", "loadout", who, l.clone()).await;
                    b.refresh_owned();
                }
                r
            }
        });
        cx.spawn(async move |this, cx| {
            let r = sent.await.unwrap_or(Err("Something went wrong. Try again.".into()));
            _ = this.update(cx, |s, cx| {
                s.busy = false;
                if s.owner.as_ref() != Some(&who) {
                    return;
                }
                match r {
                    Ok(l) => {
                        s.draft = Some(l.clone());
                        s.server.v = Some(Server { who, loadout: l, saved: false });
                        s.say(true, "Loadout applied. It takes effect when your next game starts.", cx);
                    }
                    Err(e) => s.say(false, e, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn save_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.draft else { return };
        let b = &self.model.read(cx).backend;
        let r = b.loadout.save_preset(&self.name.read(cx).value(), d, b.time.wall_ms());
        match r {
            Ok(l) => {
                self.presets = l;
                self.name.update(cx, |i, cx| i.set_value("", window, cx));
                cx.notify();
            }
            Err(e) => self.say(false, e, cx),
        }
    }

    /// Esc: the open list, then the weapon.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_none() {
            self.weapon = None;
        }
        cx.notify();
    }

    fn catalog(&self, cx: &App) -> Arc<Catalog> {
        self.model.read(cx).catalog.clone()
    }

    fn skin_of<'a>(&self, c: &'a Catalog, g: Option<&Gun>, cx: &App) -> Option<&'a CatalogSkin> {
        self.model.read(cx).skin_at.get(&g?.skin_id).map(|i| &c.skins[*i])
    }

    fn pick_skin(&mut self, weapon: &str, skin: Option<&str>, cx: &mut Context<Self>) {
        let c = self.catalog(cx);
        let Some(w) = c.weapons.iter().find(|w| w.id == weapon) else { return };
        // The variant on the skin being left comes back when that skin does.
        let now = self.draft.as_ref().and_then(|d| d.gun(weapon)).cloned();
        if let (Some(g), Some(s)) = (&now, self.skin_of(&c, now.as_ref(), cx))
            && s.chromas.iter().skip(1).any(|v| v.id == g.chroma_id)
        {
            self.held.insert((weapon.into(), s.id.clone()), g.chroma_id.clone());
        }
        let owned = self.model.read(cx).owned.clone();
        let next = match skin.and_then(|s| self.model.read(cx).skin_at.get(s)).map(|i| &c.skins[*i]) {
            None => w.default_skin.as_ref().map(|d| (d.id.clone(), d.level_id.clone(), d.chroma_id.clone())),
            Some(s) => {
                // The highest level you have, with the variant it had here.
                let level = (0..s.levels.len()).rev().find(|i| owned.as_ref().is_some_and(|o| level_owned(s, *i, &o.sets))).unwrap_or(0);
                let mut g = Gun { chroma_id: s.chromas.first().map(|c| c.id.clone()).unwrap_or_default(), ..Default::default() };
                move_to_level(s, &mut g, level, self.held.get(&(weapon.to_owned(), s.id.clone())).map(String::as_str));
                Some((s.id.clone(), g.skin_level_id, g.chroma_id))
            }
        };
        if let Some((g, (skin, level, chroma))) = self.draft.as_mut().and_then(|d| d.gun_mut(weapon)).zip(next) {
            (g.skin_id, g.skin_level_id, g.chroma_id) = (skin, level, chroma);
        }
        cx.notify();
    }

    fn pick_level(&mut self, weapon: &str, level: usize, cx: &mut Context<Self>) {
        let c = self.catalog(cx);
        let gun = self.draft.as_ref().and_then(|d| d.gun(weapon)).cloned();
        let Some(s) = self.skin_of(&c, gun.as_ref(), cx) else { return };
        let key = (weapon.to_owned(), s.id.clone());
        if let Some(g) = self.draft.as_mut().and_then(|d| d.gun_mut(weapon)) {
            match move_to_level(s, g, level, self.held.get(&key).map(String::as_str)) {
                Some(v) => _ = self.held.insert(key, v),
                None => _ = self.held.remove(&key),
            }
        }
        cx.notify();
    }

    /// A variant needs the top level, so the gun goes there.
    fn pick_variant(&mut self, weapon: &str, variant: usize, cx: &mut Context<Self>) {
        let c = self.catalog(cx);
        let gun = self.draft.as_ref().and_then(|d| d.gun(weapon)).cloned();
        let Some(s) = self.skin_of(&c, gun.as_ref(), cx) else { return };
        self.held.remove(&(weapon.to_owned(), s.id.clone()));
        if let (Some(g), Some(v)) = (self.draft.as_mut().and_then(|d| d.gun_mut(weapon)), s.chromas.get(variant)) {
            g.chroma_id.clone_from(&v.id);
            if let Some(top) = s.levels.last().filter(|_| variant > 0) {
                g.skin_level_id.clone_from(&top.id);
            }
        }
        cx.notify();
    }

    fn pick_buddy(&mut self, weapon: &str, buddy: Option<&str>, cx: &mut Context<Self>) {
        let (c, owned) = (self.catalog(cx), self.model.read(cx).owned.clone());
        let Some(d) = &mut self.draft else { return };
        let Some(id) = buddy else {
            if let Some(g) = d.gun_mut(weapon) {
                g.take_buddy_off();
            }
            return cx.notify();
        };
        let level = c.buddies.iter().find(|b| b.id == id).and_then(|b| b.level_id.clone());
        let copies = level.as_ref().and_then(|l| owned.as_ref()?.copies.get(l)).cloned().unwrap_or_default();
        let (Some(level), false) = (level, copies.is_empty()) else { return self.say(false, "You don’t own that buddy.", cx) };
        let from = d.put_buddy(weapon, id, &level, &copies);
        if let Some(name) = from.and_then(|f| c.weapons.iter().find(|w| w.id == f)).map(|w| w.name.clone()) {
            let n = copies.len();
            self.say(
                true,
                format!(
                    "Buddy moved from your {name}. You own {}, so it fits {} at a time.",
                    if n == 1 { "one copy".into() } else { format!("{n} copies") },
                    if n == 1 { "one weapon".into() } else { format!("{n} weapons") }
                ),
                cx,
            );
        }
        cx.notify();
    }

    /// Whether a level's picture shows the gun; found out once, beside the screen.
    fn shows_gun(&self, url: &str, cx: &mut Context<Self>) -> Option<bool> {
        if let Some(known) = self.gun_pictures.borrow().get(url) {
            return *known;
        }
        self.gun_pictures.borrow_mut().insert(url.to_owned(), None);
        let (bytes, url) = (cx.global::<Pictures>().bytes(url), url.to_owned());
        cx.spawn(async move |this, cx| {
            let size = bytes.await.and_then(|b| image::ImageReader::new(std::io::Cursor::new(&b[..])).with_guessed_format().ok()?.into_dimensions().ok());
            _ = this.update(cx, |s, cx| {
                s.gun_pictures.borrow_mut().insert(url, Some(size.is_some_and(|(w, h)| !is_effect_still(w, h))));
                cx.notify();
            });
        })
        .detach();
        None
    }

    fn picture(&self, w: &CatalogWeapon, s: Option<&CatalogSkin>, g: Option<&Gun>, (pw, ph): (f32, f32), grow: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let list = gun_art(w, s, g, |u| self.shows_gun(u, cx));
        div().relative().w(px(pw)).h(px(ph)).children(art(&list, pw, ph, Look::Render, 0.0, grow, 0.0, window, cx))
    }

    fn color(c: &Catalog, s: Option<&CatalogSkin>) -> Option<Rgba> {
        let t = s?.tier_id.as_ref()?;
        c.tiers.iter().find(|x| x.id == *t).map(|t| hex(t.color.as_deref()))
    }

    fn tile(&self, w: &CatalogWeapon, c: &Arc<Catalog>, (tw, th): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let gun = self.draft.as_ref().and_then(|d| d.gun(&w.id)).cloned();
        let s = self.skin_of(c, gun.as_ref(), cx);
        let edited = self.draft.as_ref().zip(self.server.v.as_ref()).is_some_and(|(d, o)| d.is_gun_changed(&w.id, &o.loadout));
        let on = self.weapon.as_ref() == Some(&w.id);
        let id = ElementId::Name(format!("gun-{}", w.id).into());
        let clip = preview::layer(&id, cx);
        let playing = clip.is_some();
        let light = Self::color(c, s).map(|k| glow(tw, th, SURFACE, k, false, 22.0, window, cx));
        let picture = self.picture(w, s, gun.as_ref(), (tw - 32.0, th - 62.0), 1.0, window, cx);
        let key = w.id.clone();
        let pick = cx.listener(move |s, _, _, cx| {
            s.weapon = Some(key.clone());
            s.menu = None;
            s.side.jump(0.0);
            cx.notify();
        });
        let d = div().id(id.clone()).relative().w(px(tw)).h(px(th)).flex_none().overflow_hidden().rounded(px(22.0)).bg(SURFACE);
        previewed(d, id.clone(), s, (tw, th), window)
            .children(light)
            .child(picture.absolute().left(px(16.0)).top(px(12.0)))
            .children(clip)
            .children(s.map(|s| preview::watcher(card(&id, s, (tw, th), window))))
            .when(playing, |d| {
                d.child(div().absolute().left_0().right_0().bottom_0().h(px(64.0)).bg(linear_gradient(0.0, linear_color_stop(alpha(BLACK, 0.75), 0.0), linear_color_stop(alpha(BLACK, 0.0), 1.0))))
            })
            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .bottom(px(12.0))
                    .child(div().flex().items_center().gap(px(6.0)).t_sm().semibold().text_color(INK).child(div().truncate().child(w.name.clone())).when(edited, |d| d.child(dot(6.0, WHITE))))
                    .child(div().truncate().t_xs().text_color(MUTED).child(s.map_or("Standard".into(), |s| s.name.clone()))),
            )
            .child(div().absolute().size_full().rounded(px(22.0)).map(|d| if on { d.border_2().border_color(WHITE) } else { d.border_1().border_color(white(0.06)) }))
            .press_card(id, (22.0, 0.0), window, cx, pick)
    }

    fn select(&self, id: &'static str, which: Menu, shown: String, options: Vec<(String, String)>, now: &str, pick: fn(&mut Self, &Menu, &str, &mut Context<Self>), cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let open = self.menu.as_ref().filter(|m| m.0 == which).map(|m| m.1);
        let options = if open.is_none() {
            Vec::new()
        } else {
            options
                .into_iter()
                .map(|(key, name)| {
                    let (me, which, on) = (me.clone(), which.clone(), key == now);
                    (
                        name.into(),
                        None,
                        on,
                        click(move |_, cx| {
                            me.update(cx, |s, cx| {
                                s.menu = None;
                                pick(s, &which, &key, cx);
                                cx.notify();
                            })
                        }),
                    )
                })
                .collect()
        };
        let shut = me.clone();
        Select { id, label: shown.into(), width: 300.0, open, options }.show(
            move |_, cx| {
                me.update(cx, |s, cx| {
                    s.menu = if s.menu.as_ref().is_some_and(|m| m.0 == which) { None } else { Some((which.clone(), Instant::now())) };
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

    fn player(&self, c: &Catalog, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(d) = self.draft.clone() else { return div() };
        let owned = self.model.read(cx).owned.clone();
        let mine = |kind: ExtraKind, id: &str| owned.as_ref().and_then(|o| o.extras.get(&kind)).is_none_or(|s| s.contains(id));
        let set = |s: &mut Self, which: &Menu, id: &str, _: &mut Context<Self>| {
            let Some(d) = &mut s.draft else { return };
            match which {
                Menu::Card => d.card_id = Some(id.into()),
                Menu::Title => d.title_id = Some(id.into()),
                Menu::Spray(i) => {
                    if let Some(p) = d.sprays.get_mut(*i) {
                        p.spray_id = id.into();
                    }
                }
                Menu::Buddy => {}
            }
        };
        let (card_id, title_id) = (d.card_id.clone().unwrap_or_default(), d.title_id.clone().unwrap_or_default());
        let card = c.cards.iter().find(|x| x.id == card_id);
        let cards = c.cards.iter().filter(|x| mine(ExtraKind::Card, &x.id) || x.id == card_id).map(|x| (x.id.clone(), x.name.clone())).collect();
        let named = |t: &sv_shared::types::CatalogExtra| t.text.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| t.name.clone());
        let titles = c.titles.iter().filter(|x| mine(ExtraKind::Title, &x.id) || x.id == title_id).map(|x| (x.id.clone(), named(x))).collect();
        let title = c.titles.iter().find(|x| x.id == title_id).map_or("None".into(), named);
        let cw = 180.0;
        let ch = (cw * 640.0 / 268.0_f32).floor();
        let art_of = card.and_then(|x| x.large.clone().or_else(|| x.icon.clone())).and_then(|u| art(&[u], cw, ch, Look::Cover, 16.0, 1.0, 0.0, window, cx));
        let line = |t: &'static str| div().mb(px(6.0)).t_sm().text_color(MUTED).child(t);
        const SPRAYS: [&str; 6] = ["spray-0", "spray-1", "spray-2", "spray-3", "spray-4", "spray-5"];
        let cell = ((width - cw - 24.0 - 48.0 - 36.0 - 2.0) / 4.0).floor().max(104.0);
        let mut wheel = Vec::new();
        for (i, p) in d.sprays.iter().enumerate().take(SPRAYS.len()) {
            let now = c.sprays.iter().find(|x| x.id == p.spray_id);
            let icon = now.and_then(|x| x.icon.clone()).and_then(|u| art(&[u], 56.0, 56.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
            let options = c.sprays.iter().filter(|x| mine(ExtraKind::Spray, &x.id) || x.id == p.spray_id).map(|x| (x.id.clone(), x.name.clone())).collect();
            let pick = self.select(SPRAYS[i], Menu::Spray(i), "Change".into(), options, &p.spray_id, set, cx);
            wheel.push(
                div()
                    .w(px(cell))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(16.0))
                    .bg(white(0.04))
                    .p(px(12.0))
                    .child(div().relative().size(px(56.0)).children(icon))
                    .child(div().w_full().truncate().text_center().t_xs().text_color(MUTED).child(now.map_or("Empty".into(), |x| x.name.clone())))
                    .child(pick),
            );
        }
        let (a, b) = (cx.entity(), cx.entity());
        let hide = toggle("hide-level", d.hide_account_level, "Hide account level", "Other players do not see your level.", window, cx, move |on, _, cx| {
            a.update(cx, |s, cx| {
                if let Some(d) = &mut s.draft {
                    d.hide_account_level = on;
                }
                cx.notify();
            })
        });
        let incognito = toggle("incognito", d.incognito, "Incognito", "Your name is hidden in agent select and in game.", window, cx, move |on, _, cx| {
            b.update(cx, |s, cx| {
                if let Some(d) = &mut s.draft {
                    d.incognito = on;
                }
                cx.notify();
            })
        });
        let card_name = card.map_or("None".into(), |x| x.name.clone());
        let cards = self.select("card", Menu::Card, card_name, cards, &card_id, set, cx);
        let titles = self.select("title", Menu::Title, title, titles, &title_id, set, cx);
        panel()
            .p(px(24.0))
            .child(
                div().flex().gap(px(24.0)).child(div().relative().w(px(cw)).h(px(ch)).flex_none().rounded(px(16.0)).bg(white(0.04)).children(art_of)).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(20.0))
                        .child(div().child(line("Player card")).child(div().flex().child(cards)))
                        .child(div().child(line("Title")).child(div().flex().child(titles)))
                        .child(div().child(line("Sprays, in wheel order")).child(div().flex().flex_wrap().gap(px(12.0)).children(wheel))),
                ),
            )
            .child(div().mt(px(20.0)).border_t_1().border_color(white(0.06)).child(hide).child(div().border_t_1().border_color(white(0.06)).child(incognito)))
    }

    fn chip(&self, id: String, name: String, skin: Option<&CatalogSkin>, icon: Option<String>, color: Option<Rgba>, on: bool, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        const SIZE: (f32, f32) = (104.0, 84.0);
        let id = ElementId::Name(id.into());
        let picture = icon.and_then(|u| art(&[u], 88.0, 36.0, Look::Contain, 0.0, 1.0, 0.0, window, cx));
        let clip = preview::layer(&id, cx);
        let light = color.map(|c| glow(SIZE.0, SIZE.1, rgb(0x141416), c, false, 22.0, window, cx));
        let d = div().id(id.clone()).relative().w(px(SIZE.0)).h(px(SIZE.1)).flex_none().overflow_hidden().rounded(px(22.0)).bg(white(0.05));
        previewed(d, id, skin, SIZE, window)
            .children(light)
            .child(div().absolute().left(px(8.0)).top(px(14.0)).w(px(88.0)).h(px(36.0)).children(picture))
            .children(clip)
            .child(div().absolute().left(px(8.0)).right(px(8.0)).bottom(px(8.0)).truncate().text_center().t_2xs().text_color(MUTED).child(name.clone()))
            .child(div().absolute().size_full().rounded(px(22.0)).map(|d| if on { d.border_2().border_color(WHITE) } else { d.border_1().border_color(white(0.08)) }))
            .tooltip(tooltip(name))
    }

    fn editor(&self, c: &Arc<Catalog>, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let weapon = self.weapon.as_ref().and_then(|id| c.weapons.iter().find(|w| w.id == *id));
        let gun = weapon.and_then(|w| self.draft.as_ref()?.gun(&w.id)).cloned();
        let (Some(w), Some(g)) = (weapon, gun) else {
            return panel()
                .px(px(32.0))
                .py(px(64.0))
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .child(div().t_head(15.0).text_color(INK).child("Choose a weapon"))
                .child(div().mt(px(6.0)).t_sm().text_color(MUTED).child("Pick one on the left to change its skin, level, variant and buddy. Only what you own is offered."));
        };
        let owned = self.model.read(cx).owned.clone();
        let sets = owned.as_ref().map(|o| &o.sets);
        let s = self.skin_of(c, Some(&g), cx);
        let stage = glow(width - 2.0, 190.0, SURFACE, Self::color(c, s).unwrap_or(rgb(0x3a3a3c)), false, 20.0, window, cx);
        let picture = self.picture(w, s, Some(&g), ((width * 0.84).floor(), 132.0), 1.0, window, cx);
        let level = s.map_or(0, |s| level_index(s, &g.skin_level_id));
        let me = cx.entity();
        let shut = me.clone();
        let watch = s.map(|s| {
            let (shell, skin, start) = (self.shell.clone(), s.id.clone(), (level, g.chroma_id.clone()));
            btn("watch-skin", "Watch").small().icon("play-fill", 11.0).on_click(move |w, cx| {
                let ctx = SkinContext { start: Some(start.clone()), ..Default::default() };
                _ = shell.update(cx, |s, cx| s.open_skin(OpenSkin { skin: skin.clone(), ctx }, w, cx));
            })
        });
        let rank = |s: &CatalogSkin| s.tier_id.as_ref().and_then(|t| c.tiers.iter().find(|x| x.id == *t)).map_or(-1, |t| t.rank);
        let mut mine: Vec<&CatalogSkin> = c.skins.iter().filter(|k| k.weapon_id == w.id && sets.is_some_and(|o| is_skin_owned(k, o))).collect();
        mine.sort_by(|a, b| rank(b).cmp(&rank(a)).then_with(|| sv_shared::format::locale_compare(&a.name, &b.name)));
        let count = mine.len();
        let mut chips = Vec::new();
        let standard = w.default_skin.as_ref().and_then(|d| d.icon.clone()).or_else(|| w.icon.clone());
        let id = w.id.clone();
        chips.push(self.chip("skin-standard".into(), "Standard".into(), None, standard, None, s.is_none(), window, cx).press(cx.listener(move |s, _, _, cx| s.pick_skin(&id, None, cx))));
        for k in mine {
            let (id, skin) = (w.id.clone(), k.id.clone());
            chips.push(
                self.chip(format!("skin-{}", k.id), k.name.clone(), Some(k), k.icon.clone(), Self::color(c, Some(k)), s.is_some_and(|s| s.id == k.id), window, cx)
                    .press(cx.listener(move |s, _, _, cx| s.pick_skin(&id, Some(&skin), cx))),
            );
        }
        let head = |t: &'static str| div().mb(px(8.0)).t_sm().text_color(MUTED).child(t);
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .px(px(24.0))
            .pb(px(24.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .min_w_0()
                            .child(div().t_title(22.0).text_color(INK).child(s.map_or(w.name.clone(), |s| s.name.clone())))
                            .child(div().mt(px(2.0)).t_sm().text_color(MUTED).child(if s.is_some() { w.name.clone() } else { "Standard skin".into() })),
                    )
                    .children(watch),
            )
            .child(
                div()
                    .child(div().mb(px(8.0)).flex().justify_between().t_sm().child(div().text_color(MUTED).child("Skin")).child(div().tabular().text_color(FAINT).child(format!("{count} owned"))))
                    .child(div().id("skins").flex().gap(px(10.0)).overflow_x_scroll().pb(px(4.0)).children(chips))
                    .when(sets.is_none(), |d| d.child(div().mt(px(4.0)).t_xs().text_color(FAINT).child("Your owned skins appear here once the Riot Client is connected."))),
            );
        if let Some(s) = s {
            let levels: Vec<_> = s
                .levels
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let (can, on, id) = (sets.is_some_and(|o| level_owned(s, i, o)), g.skin_level_id == l.id, w.id.clone());
                    let name = label(l.item.as_ref(), i);
                    div()
                        .id(("level", i))
                        .flex()
                        .h(px(36.0))
                        .items_center()
                        .rounded_full()
                        .px(px(14.0))
                        .t_sm()
                        .medium()
                        .map(|d| if on { d.bg(WHITE).text_color(BLACK) } else { d.bg(white(0.1)).text_color(INK) })
                        .child((i + 1).to_string())
                        .tooltip(tooltip(if can { name } else { format!("{name} (not owned)") }))
                        .map(|d| if can { d.when(!on, |d| d.hover(|s| s.bg(white(0.16)))).press(cx.listener(move |s, _, _, cx| s.pick_level(&id, i, cx))) } else { d.opacity(0.3) })
                })
                .collect();
            let top = is_top_level(s, level);
            let under = format!(
                "Level {} of {} · {}{}",
                level + 1,
                s.levels.len(),
                label(s.levels.get(level).and_then(|l| l.item.as_ref()), level),
                if s.chromas.len() > 1 && !top { format!(" · Variants need level {}", s.levels.len()) } else { String::new() }
            );
            body = body.child(div().child(head("Level")).child(div().flex().flex_wrap().gap(px(6.0)).children(levels)).child(div().mt(px(6.0)).t_xs().text_color(FAINT).child(under)));
            if s.chromas.len() > 1 {
                let mut swatches = Vec::new();
                for (i, v) in s.chromas.iter().enumerate() {
                    // A variant needs the top level, so that has to be yours too.
                    let can = sets.is_some_and(|o| chroma_owned(s, i, o) && (i == 0 || level_owned(s, s.levels.len().saturating_sub(1), o)));
                    let (on, id) = (g.chroma_id == v.id && (i == 0 || top), w.id.clone());
                    let picture = v.swatch.clone().and_then(|u| art(&[u], 48.0, 48.0, Look::Cover, 24.0, 1.0, 0.0, window, cx));
                    swatches.push(
                        div()
                            .id(("chroma", i))
                            .relative()
                            .flex()
                            .size(px(48.0))
                            .items_center()
                            .justify_center()
                            .rounded(px(24.0))
                            .bg(white(0.06))
                            .map(|d| if v.swatch.is_some() { d.children(picture) } else { d.t_xs().text_color(MUTED).child((i + 1).to_string()) })
                            .child(div().absolute().size_full().rounded(px(24.0)).map(|d| if on { d.border_2().border_color(WHITE) } else { d.border_1().border_color(white(0.1)) }))
                            .tooltip(tooltip(if can { v.name.clone() } else { format!("{} (not owned)", v.name) }))
                            .map(|d| if can { d.press(cx.listener(move |s, _, _, cx| s.pick_variant(&id, i, cx))) } else { d.opacity(0.3) }),
                    );
                }
                body = body.child(div().child(head("Variant")).child(div().flex().flex_wrap().gap(px(10.0)).children(swatches)));
            }
        }
        if w.category != "Melee" {
            let now = g.charm_id.clone().unwrap_or_default();
            let have = |b: &&sv_shared::types::CatalogExtra| b.level_id.as_ref().is_some_and(|l| owned.as_ref().is_some_and(|o| o.copies.get(l).is_some_and(|c| !c.is_empty())));
            let options = std::iter::once((String::new(), "None".to_owned())).chain(c.buddies.iter().filter(have).map(|b| (b.id.clone(), b.name.clone()))).collect();
            let shown = c.buddies.iter().find(|b| b.id == now).map_or("None".into(), |b| b.name.clone());
            let pick = |s: &mut Self, _: &Menu, id: &str, cx: &mut Context<Self>| {
                if let Some(w) = s.weapon.clone() {
                    s.pick_buddy(&w, Some(id).filter(|i| !i.is_empty()), cx);
                }
            };
            body = body.child(div().child(head("Buddy")).child(div().flex().child(self.select("buddy", Menu::Buddy, shown, options, &now, pick, cx))));
        }
        panel()
            .overflow_hidden()
            .child(div().relative().flex().h(px(190.0)).items_center().justify_center().child(stage).child(picture).child(div().absolute().right(px(14.0)).top(px(14.0)).child(round_button(
                "close-weapon",
                "x-bold",
                16.0,
                "Close (Esc)",
                Some(click(move |_, cx| {
                    shut.update(cx, |s, cx| {
                        (s.menu, s.weapon) = (None, None);
                        cx.notify();
                    })
                })),
            ))))
            .child(body)
    }

    fn preset_panel(&self, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let save = me.clone();
        let rows = self.presets.iter().map(|p| {
            let (load, id, one, two) = (p.loadout.clone(), p.id.clone(), me.clone(), me.clone());
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(12.0))
                .py(px(4.0))
                .pl(px(14.0))
                .pr(px(6.0))
                .hover(|s| s.bg(white(0.05)))
                .child(div().flex_1().min_w_0().truncate().t_sm().text_color(INK).child(p.name.clone()))
                .child(btn(ElementId::Name(format!("load-{id}").into()), "Load").small().tone(Tone::Ghost).on_click(move |_, cx| {
                    one.update(cx, |s, cx| {
                        s.draft = Some(load.clone());
                        cx.notify();
                    })
                }))
                .child(
                    div()
                        .id(ElementId::Name(format!("drop-{id}").into()))
                        .flex()
                        .size(px(32.0))
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .hover(|s| s.bg(white(0.08)))
                        .tooltip(tooltip("Delete"))
                        .child(icon("trash-regular", 14.0, FAINT))
                        .press(move |_, _, cx| {
                            two.update(cx, |s, cx| {
                                match s.model.read(cx).backend.loadout.delete_preset(&id) {
                                    Ok(l) => s.presets = l,
                                    Err(e) => s.say(false, e, cx),
                                }
                                cx.notify();
                            })
                        }),
                )
        });
        panel()
            .p(px(20.0))
            .child(div().t_head(15.0).text_color(INK).child("Presets"))
            .child(div().mt(px(2.0)).t_xs().text_color(FAINT).child("Saved on this PC only."))
            .child(
                div()
                    .mt(px(12.0))
                    .flex()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .h(px(36.0))
                            .items_center()
                            .rounded_full()
                            .bg(white(0.08))
                            .px(px(14.0))
                            .reached()
                            .child(Input::new(&self.name).text_size(px(13.0)).px_0().appearance(false)),
                    )
                    .child(btn("save-preset", "Save").icon("floppy-disk-bold", 14.0).on_click(move |w, cx| save.update(cx, |s, cx| s.save_preset(w, cx)))),
            )
            .child(
                div()
                    .mt(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows)
                    .when(self.presets.is_empty(), |d| d.child(div().py(px(4.0)).t_sm().text_color(FAINT).child("None yet. Arrange a loadout, then save it."))),
            )
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let n = self.changes();
        let connected = self.model.read(cx).is_connected();
        if n == 0 && self.message.is_none() {
            return None;
        }
        let me = cx.entity();
        let act = |f: fn(&mut Self, &mut Context<Self>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| me.update(cx, f)
        };
        let mut d = div()
            .occlude()
            .flex()
            .items_center()
            .gap(px(12.0))
            .rounded_full()
            .bg(MENU)
            .border_1()
            .border_color(white(0.1))
            .shadow(vec![BoxShadow { color: crate::theme::hsla(alpha(BLACK, 0.9)), offset: point(px(0.0), px(18.0)), blur_radius: px(50.0), spread_radius: px(-8.0), inset: false }])
            .py(px(8.0))
            .pl(px(20.0))
            .pr(px(8.0));
        if let Some((ok, text, at)) = &self.message {
            let t = entered(*at, 240, crate::motion::ease_out, window, cx);
            let mark = if *ok { icon("check-bold", 12.0, BLACK).into_any_element() } else { div().t_xs().font_weight(FontWeight::BOLD).child("!").into_any_element() };
            d = d
                .opacity(t.max(0.01))
                .child(div().flex().size(px(20.0)).flex_none().items_center().justify_center().rounded_full().bg(if *ok { WIN } else { LOSS }).text_color(BLACK).child(mark))
                .child(div().max_w(px(380.0)).py(px(6.0)).pr(px(12.0)).t_sm().text_color(INK).child(text.clone()))
                .when(!ok, |d| {
                    d.child(btn("dismiss-loadout", "Dismiss").small().tone(Tone::Ghost).on_click(act(|s, cx| {
                        s.message = None;
                        cx.notify();
                    })))
                });
        }
        if n > 0 {
            d = d
                .when(self.message.is_some(), |d| d.child(div().h(px(20.0)).w(px(1.0)).bg(white(0.15))))
                .child(div().flex().gap(px(4.0)).t_sm().text_color(INK).child(div().semibold().tabular().child(n.to_string())).child(format!("unsaved change{}", if n == 1 { "" } else { "s" })))
                .child(btn("discard", "Discard").small().tone(Tone::Ghost).disabled(self.busy).on_click(act(|s, cx| {
                    s.draft = s.server.v.as_ref().map(|v| v.loadout.clone());
                    s.held.clear();
                    cx.notify();
                })))
                .child(
                    btn(
                        "apply",
                        if self.busy {
                            "Applying…"
                        } else if connected {
                            "Apply"
                        } else {
                            "Reconnect to apply"
                        },
                    )
                    .small()
                    .tone(Tone::Primary)
                    .disabled(self.busy || !connected)
                    .on_click(act(Self::apply)),
                );
        }
        Some(div().absolute().left_0().right_0().bottom(px(24.0)).flex().justify_center().child(d))
    }

    #[cfg(feature = "shots")]
    pub fn try_out(&mut self, what: &str, cx: &mut Context<Self>) -> String {
        let c = self.catalog(cx);
        let (verb, arg) = what.split_once(' ').unwrap_or((what, ""));
        let weapon = self.weapon.clone().unwrap_or_default();
        match verb {
            "weapon" => self.weapon = c.weapons.iter().find(|w| w.name == arg).map(|w| w.id.clone()),
            "skin" => {
                let id = c.skins.iter().find(|s| s.name == arg).map(|s| s.id.clone());
                self.pick_skin(&weapon, id.as_deref(), cx);
            }
            "level" => self.pick_level(&weapon, arg.parse().unwrap_or(1) - 1, cx),
            "variant" => self.pick_variant(&weapon, arg.parse().unwrap_or(1) - 1, cx),
            "buddy" => {
                let copies = self.model.read(cx).owned.as_ref().map(|o| o.copies.clone()).unwrap_or_default();
                let id = c.buddies.iter().find(|b| b.level_id.as_ref().is_some_and(|l| copies.contains_key(l))).map(|b| b.id.clone());
                self.pick_buddy(&weapon, id.as_deref(), cx);
            }
            "apply" => self.apply(cx),
            "scroll" => self.scroll.jump(arg.parse().unwrap_or(0.0)),
            _ => {}
        }
        cx.notify();
        format!("{} guns, {} changes, message {:?}, error {:?}", self.draft.as_ref().map_or(0, |d| d.guns.len()), self.changes(), self.message.as_ref().map(|m| &m.1), self.server.err)
    }
}

crate::shell::page!(LoadoutScreen);

impl Render for LoadoutScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::pictures::screen_drawn(cx);
        self.scroll.follow(window, cx);
        self.side.follow(window, cx);
        let c = self.catalog(cx);
        let m = self.model.read(cx);
        let connected = m.is_connected();
        let win = window.viewport_size();
        let view = self.scroll.view();
        let full = f32::from(if view.size.width > px(0.0) { view.size.width } else { win.width - px(236.0) });
        let pad = if win.width >= px(1280.0) { 40.0 } else { 24.0 };
        let width = (full - GUTTER).min(1280.0) - pad * 2.0;
        let side = (f32::from(win.width) * 0.3).clamp(320.0, 400.0);
        let left = width - side - 32.0;
        let me = cx.entity();
        let busy = self.server.busy;
        let mut head = div().flex().items_center().justify_between().child(div().t_page(win.width).text_color(INK).child("Loadout"));
        if connected {
            head = head.child(
                btn("reload-loadout", if busy { "Reading…" } else { "Reload" })
                    .icon("arrow-clockwise-bold", 15.0)
                    .tone(Tone::Ghost)
                    .disabled(busy)
                    .on_click(move |_, cx| me.update(cx, |s, cx| s.reload(cx))),
            );
        }
        let saved = self.server.v.as_ref().is_some_and(|s| s.saved);
        let mut page = div().w(px(width + pad * 2.0)).mx_auto().px(px(pad)).pt(px(24.0)).pb(px(128.0)).child(head);
        if saved {
            page = page.child(div().mt(px(8.0)).t_xs().text_color(WARN).child(if connected {
                "Your loadout from last time. Reading the current one…"
            } else {
                "Your loadout from last time. Sign in or start the Riot Client to change it."
            }));
        }
        if let Some(e) = &self.server.err {
            page = page.child(div().mt(px(16.0)).child(error_note(e.clone())));
        }
        let mut aside = None;
        if self.draft.is_none() {
            page = page.child(if busy && connected {
                div()
                    .mt(px(24.0))
                    .flex()
                    .gap(px(32.0))
                    .child(div().w(px(left)).h(px(520.0)).child(skeleton("loadout-a", 28.0)))
                    .child(div().w(px(side)).h(px(520.0)).child(skeleton("loadout-b", 28.0)))
            } else {
                div().mt(px(24.0)).when(!connected, |d| d.child(note("Sign in to see your loadout. ", "Start the Riot Client, or sign in from Settings. Valorant itself does not need to be open.")))
            });
        } else {
            let tw = ((left - 32.0) / 3.0).floor();
            let mut sections = Vec::new();
            for (category, name) in GROUPS {
                let mut list: Vec<&CatalogWeapon> = c.weapons.iter().filter(|w| w.category == category).collect();
                list.sort_by(|a, b| a.name.cmp(&b.name));
                if list.is_empty() {
                    continue;
                }
                let mut tiles = Vec::new();
                for w in list {
                    tiles.push(self.tile(w, &c, (tw, 168.0), window, cx));
                }
                sections.push(div().child(div().mb(px(14.0)).t_head(15.0).text_color(MUTED).child(name)).child(div().flex().flex_wrap().gap(px(16.0)).children(tiles)));
            }
            sections.push(div().child(div().mb(px(14.0)).t_head(15.0).text_color(MUTED).child("Player")).child(self.player(&c, left, window, cx)));
            page = page.child(div().mt(px(24.0)).w(px(left)).flex().flex_col().gap(px(40.0)).children(sections));
            // Stays beside the weapons while they scroll.
            let top = (86.0 - self.scroll.top()).max(16.0);
            let x = (full - GUTTER - (width + pad * 2.0)).max(0.0) / 2.0 + pad + left + 32.0;
            let editor = self.editor(&c, side, window, cx);
            let presets = self.preset_panel(cx);
            let room = f32::from(win.height) - 40.0 - top - 16.0;
            aside = Some(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(top))
                    .w(px(side))
                    .h(px(room))
                    .child(
                        div().id("loadout-side").size_full().overflow_y_scroll().track_scroll(&self.side.handle).child(
                            div()
                                .on_key_up(cx.listener(|s, e, _, cx| {
                                    if s.side.reveal(e) {
                                        cx.notify();
                                    }
                                }))
                                .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                                    if s.side.wheel(e) {
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                }))
                                .flex()
                                .flex_col()
                                .gap(px(20.0))
                                .child(editor)
                                .child(presets)
                                .child(div().h(px(60.0))),
                        ),
                    )
                    .children(self.side.bar()),
            );
        }
        let bar = self.scroll.bar();
        let floating = self.bar(window, cx);
        div()
            .relative()
            .size_full()
            .child(
                div().id("loadout").size_full().overflow_y_scroll().track_scroll(&self.scroll.handle).child(
                    div()
                        .on_key_up(cx.listener(|s, e, _, cx| {
                            if s.scroll.reveal(e) {
                                cx.notify();
                            }
                        }))
                        .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                            if s.scroll.wheel(e) {
                                preview::scrolled(cx.entity_id(), cx);
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .pr(px(GUTTER))
                        .child(page),
                ),
            )
            .children(aside)
            .children(bar)
            .children(floating)
    }
}
