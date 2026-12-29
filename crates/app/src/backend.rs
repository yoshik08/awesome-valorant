//! The services on their own threads, and the one place the screens read from (`Model`).

use crate::assets;
use crate::pictures::Pictures;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{BoxFuture, FutureExt};
use gpui_kit::{App, AppContext, Context, Entity, Global, SharedString, Task};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use sv_core::accounts::{AccountEvent, Accounts, AccountsOptions, SignIn};
use sv_core::files;
use sv_core::http::{Http, Net, Request};
use sv_core::images::{ImageStore, pick_real_art};
use sv_core::jar::Jars;
use sv_core::riot::{AccountMode, Session, SessionOptions, SessionState, item_types};
use sv_core::shop::{SkinLookup, parse_storefront, parse_wallet, view_of};
use sv_core::time::{SystemTimes, Time};
use sv_core::val_web_sync::{ValWebHost, ValWebOptions, ValWebStatus, ValWebSync};
use sv_shared::collection::{OwnedSets, parse_owned_items};
use sv_shared::connection::{AuthUrls, TokenSource};
use sv_shared::pricing::{ObservedPrice, OfferPrices, PriceList, PriceMap, build_price_map, record_prices};
use sv_shared::types::{AccountInfo, Catalog, ExtraKind, ShopBundle, ShopItem, ShopStatus, ShopView};
use sv_shared::val_web::ValCookie;

/// Where this run keeps its data and whom it talks to.
#[derive(Clone, Debug)]
pub struct Config {
    pub data: PathBuf,
    /// The mock Riot server. Without it nothing here talks to Riot: the owner's real account comes in phase 5, with
    /// their approval (PROMPT.md, "Mock first").
    pub mock: Option<String>,
    /// The /val Worker: a fake one in mock runs, else none.
    pub val_base: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let data = var("AWESOME_VALORANT_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(var("APPDATA").unwrap_or_default()).join("Awesome Valorant"));
        let local = |k: &str| var(k).filter(|u| u.starts_with("http://127.0.0.1:"));
        Self { data, mock: local("AV_MOCK"), val_base: local("SEXYVAL_VAL_BASE") }
    }
}

pub enum Event {
    Session(SessionState, Option<SharedString>),
    Shop(Box<ShopView>),
    Owned(Result<Owned, SharedString>),
    Accounts,
    Val,
    Toast(Level, SharedString),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Default)]
pub struct Owned {
    pub sets: OwnedSets,
    /// buddies, sprays, cards, titles
    pub extras: HashMap<ExtraKind, std::collections::HashSet<String>>,
}

/// `settings.json`. Keys this version doesn't use are kept as they are.
pub struct SettingsFile {
    file: PathBuf,
    values: Mutex<Map<String, Value>>,
}

impl SettingsFile {
    fn load(file: PathBuf) -> Self {
        let values = files::read_json(&file).ok().unwrap_or_default();
        Self { file, values: Mutex::new(values) }
    }
    pub fn bool(&self, key: &str, default: bool) -> bool {
        self.values.lock().unwrap().get(key).and_then(Value::as_bool).unwrap_or(default)
    }
    pub fn text(&self, key: &str) -> Option<String> {
        self.values.lock().unwrap().get(key).and_then(Value::as_str).map(str::to_owned)
    }
    pub fn set(&self, key: &str, v: Value) {
        let mut all = self.values.lock().unwrap();
        all.insert(key.into(), v);
        if let Err(e) = files::write_json(&self.file, &*all) {
            log::warn!("settings not saved: {e}");
        }
    }
}

struct Host {
    accounts: Arc<Accounts>,
    settings: Arc<SettingsFile>,
    shop: Arc<Mutex<ShopView>>,
    images: Arc<ImageStore>,
    events: UnboundedSender<Event>,
}

impl ValWebHost for Host {
    fn is_enabled(&self) -> bool {
        self.settings.bool("valWebSync", false)
    }
    fn set_enabled(&self, on: bool) {
        self.settings.set("valWebSync", json!(on));
    }
    fn active_sign_in(&self) -> Option<SignIn> {
        self.accounts.active_sign_in()
    }
    fn sign_in_by_puuid(&self, puuid: &str) -> Option<SignIn> {
        self.accounts.sign_in_by_puuid(puuid)
    }
    fn sso_cookies(&self, id: &str) -> Vec<ValCookie> {
        self.accounts.sso_cookies(id)
    }
    fn current_shop(&self) -> Option<ShopView> {
        Some(self.shop.lock().unwrap().clone()).filter(|s| s.status == ShopStatus::Done)
    }
    fn changed(&self) {
        _ = self.events.unbounded_send(Event::Val);
    }
    fn verify_art(&self, mut view: ShopView) -> BoxFuture<'_, ShopView> {
        async move {
            let night = view.night.iter_mut().flat_map(|n| &mut n.items);
            let bundles = view.bundles.iter_mut().flatten().flat_map(|b| &mut b.items);
            let items: Vec<&mut ShopItem> = view.daily.iter_mut().chain(night).chain(bundles).collect();
            for i in items {
                let art: Vec<String> = i.icon.iter().chain(i.icon_alts.iter().flatten()).cloned().collect();
                i.icon = pick_real_art(&self.images, &art).await;
            }
            view
        }
        .boxed()
    }
}

pub struct Backend {
    pub rt: tokio::runtime::Runtime,
    pub config: Config,
    pub accounts: Arc<Accounts>,
    pub session: Arc<Session>,
    pub val: Arc<ValWebSync>,
    pub settings: Arc<SettingsFile>,
    pub time: Arc<dyn Time>,
    http: Arc<dyn Http>,
    /// Name and picture of every bundle seen since the start.
    bundles: Mutex<HashMap<String, (String, Option<String>)>>,
    shop: Arc<Mutex<ShopView>>,
    events: UnboundedSender<Event>,
    recheck: Arc<tokio::sync::Notify>,
    catalog: Arc<OnceLock<Arc<Catalog>>>,
}

impl Backend {
    fn start(config: Config) -> (Arc<Self>, Arc<ImageStore>, UnboundedReceiver<Event>) {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).max_blocking_threads(6).thread_stack_size(1024 * 1024).thread_keep_alive(Duration::from_secs(5)).thread_name("services").enable_all().build().expect("threads");
        let _in = rt.enter();
        let d = &config.data;
        let http: Arc<dyn Http> = Arc::new(Net::new().expect("Windows' certificate store"));
        let time: Arc<dyn Time> = SystemTimes::new();
        let settings = Arc::new(SettingsFile::load(d.join("settings.json")));
        let images = Arc::new(ImageStore::new(d.join("assets").join("img"), http.clone()));
        let (events, inbox) = unbounded();
        let val: Arc<OnceLock<Arc<ValWebSync>>> = Arc::default();
        let recheck = Arc::new(tokio::sync::Notify::new());
        let nowhere = "http://127.0.0.1:9".to_owned();
        let (say, to_val, again) = (events.clone(), val.clone(), recheck.clone());
        let accounts = Accounts::load(AccountsOptions {
            file: d.join("accounts.json"),
            jars: Jars::new(d.join("sign-in")),
            urls: AuthUrls::mock(config.mock.as_ref().unwrap_or(&nowhere)),
            http: http.clone(),
            time: time.clone(),
            on_event: Box::new(move |e| {
                match e {
                    AccountEvent::Expired { label } => _ = say.unbounded_send(Event::Toast(Level::Warn, format!("{label}: Riot asked for a new login. Your account and its data are kept.").into())),
                    AccountEvent::SignedIn { puuid, .. } => {
                        if let Some(v) = to_val.get() {
                            v.on_reauth(&puuid);
                        }
                        again.notify_one();
                    }
                    AccountEvent::Changed => {}
                }
                _ = say.unbounded_send(Event::Accounts);
            }),
        });
        let shop: Arc<Mutex<ShopView>> = Arc::default();
        let host = Arc::new(Host { accounts: accounts.clone(), settings: settings.clone(), shop: shop.clone(), images: images.clone(), events: events.clone() });
        let sync = ValWebSync::load(ValWebOptions { file: d.join("val-web.json"), base: config.val_base.clone().unwrap_or(nowhere), page: sv_core::val_web_sync::REAL_PAGE.into(), http: http.clone(), time: time.clone(), host });
        _ = val.set(sync.clone());
        let modes = settings.clone();
        let session = Arc::new(Session::new(SessionOptions {
            lockfile: config.mock.as_ref().map_or_else(|| d.join("no-riot-client"), |_| std::env::temp_dir().join("sexyval-mock").join("lockfile")),
            shooter_log: d.join("no-shooter-log"),
            cache: d.join("connection-cache.json"),
            override_pd: Some(format!("{}/pd", config.mock.as_deref().unwrap_or("http://127.0.0.1:9"))),
            http: http.clone(),
            time: time.clone(),
            accounts: Some(accounts.clone()),
            mode: Box::new(move || if modes.text("accountMode").as_deref() == Some("pinned") { AccountMode::Pinned } else { AccountMode::Follow }),
        }));
        accounts.start();
        sync.start();
        drop(_in);
        let b = Arc::new(Self { rt, config, accounts, session, val: sync, settings, time, http, bundles: Mutex::default(), shop, events, recheck, catalog: Arc::default() });
        (b, images, inbox)
    }

    fn say(&self, e: Event) {
        _ = self.events.unbounded_send(e);
    }

    pub fn toast(&self, level: Level, text: impl Into<SharedString>) {
        self.say(Event::Toast(level, text.into()));
    }

    /// Looks at the connection every five seconds, and at once when something changed.
    fn watch(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        let recheck = self.recheck.clone();
        self.rt.spawn(async move {
            let (mut known, mut failed_at, mut first) = (0, None::<Instant>, true);
            loop {
                let Some(b) = b.upgrade() else { return };
                let trouble = b.session.ensure().await.err().map(|w| SharedString::from(w.0));
                let s = b.session.snapshot();
                b.say(Event::Session(s.clone(), trouble.clone()));
                let ends = b.shop.lock().unwrap().daily_ends_at;
                let rotated = ends.is_some_and(|e| b.time.wall_ms() > e + 60_000);
                let retry = failed_at.is_some_and(|t| t.elapsed() > Duration::from_secs(60));
                if s.generation != known || (trouble.is_none() && (rotated || retry)) {
                    if s.generation != known && !first {
                        *b.shop.lock().unwrap() = ShopView::default();
                        b.say(Event::Shop(Box::default()));
                    }
                    known = s.generation;
                    if let Some(p) = s.puuid.filter(|_| trouble.is_none()) {
                        b.val.on_account_active(&p);
                        let (shop, ()) = tokio::join!(b.load_shop(&p), b.load_owned(&p));
                        failed_at = (!shop).then(Instant::now);
                    }
                }
                first = false;
                drop(b);
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_secs(5)) => {}
                    () = recheck.notified() => {}
                }
            }
        });
    }

    async fn load_shop(&self, puuid: &str) -> bool {
        let generation = self.session.generation();
        let before = self.shop.lock().unwrap().clone();
        self.say(Event::Shop(Box::new(ShopView { status: ShopStatus::Loading, error: None, ..before.clone() })));
        let (sf, wallet) = tokio::join!(self.session.storefront(puuid), self.session.wallet(puuid));
        // Never put one account's store under another.
        if self.session.generation() != generation {
            return true;
        }
        let empty = Arc::default();
        let catalog = self.catalog.get().unwrap_or(&empty);
        let now = self.time.wall_ms();
        let view = match sf {
            Ok((sf, source)) => {
                let v = view_of(parse_storefront(&sf, &SkinLookup::new(catalog), now), wallet.ok().as_ref().and_then(parse_wallet), source, puuid, now);
                if v.daily.is_empty() { Err("Incomplete store. Try again shortly.".to_owned()) } else { Ok(v) }
            }
            Err(e) => Err(e.to_string()),
        };
        let ok = view.is_ok();
        let mut view = view.unwrap_or_else(|e| ShopView { status: ShopStatus::Error, error: Some(e), cached: Some(!before.daily.is_empty()), ..before });
        for b in view.bundles.iter_mut().flatten() {
            if let Some(k) = self.bundles.lock().unwrap().get(&b.id).cloned() {
                (b.name, b.icon) = k;
            }
        }
        *self.shop.lock().unwrap() = view.clone();
        self.say(Event::Shop(Box::new(view.clone())));
        if ok {
            // Riot only sends ids. The store is already on screen; names and pictures follow.
            let list = view.bundles.iter_mut().flatten();
            futures::future::join_all(list.map(|b| self.name_bundle(b))).await;
            if self.session.generation() != generation {
                return true;
            }
            *self.shop.lock().unwrap() = view.clone();
            self.say(Event::Shop(Box::new(view.clone())));
            self.val.on_shop(view, puuid);
        }
        ok
    }

    async fn name_bundle(&self, b: &mut ShopBundle) {
        let known = self.bundles.lock().unwrap().get(&b.id).cloned();
        let found = match known {
            Some(k) => k,
            None => {
                let Ok(r) = self.http.send(Request::get(format!("https://valorant-api.com/v1/bundles/{}", b.id))).await else { return };
                // A bundle newer than valorant-api.com is a 404: ask again next time.
                let json = r.json();
                let (Some(name), 200) = (json["data"]["displayName"].as_str(), r.status) else { return };
                let k = (name.to_owned(), json["data"]["displayIcon"].as_str().map(str::to_owned));
                self.bundles.lock().unwrap().insert(b.id.clone(), k.clone());
                k
            }
        };
        (b.name, b.icon) = found;
    }

    async fn load_owned(&self, puuid: &str) {
        let generation = self.session.generation();
        const TYPES: [(&str, Option<ExtraKind>); 6] = [
            (item_types::SKINS, None),
            (item_types::CHROMAS, None),
            (item_types::BUDDIES, Some(ExtraKind::Buddy)),
            (item_types::SPRAYS, Some(ExtraKind::Spray)),
            (item_types::CARDS, Some(ExtraKind::Card)),
            (item_types::TITLES, Some(ExtraKind::Title)),
        ];
        let got = futures::future::join_all(TYPES.map(|(t, _)| self.session.owned_items(puuid, t))).await;
        if self.session.generation() != generation {
            return;
        }
        let mut o = Owned::default();
        let mut failed = 0;
        for ((t, kind), res) in TYPES.into_iter().zip(got) {
            let Ok(json) = res else {
                failed += 1;
                continue;
            };
            let ids = parse_owned_items(&json, t).0.into_iter().map(|i| i.item_id).collect();
            match kind {
                Some(k) => _ = o.extras.insert(k, ids),
                None if t == item_types::SKINS => o.sets.levels = ids,
                None => o.sets.chromas = ids,
            }
        }
        self.say(Event::Owned(if failed == TYPES.len() { Err("Riot didn’t say what you own. Try Refresh in a moment.".into()) } else { Ok(o) }));
    }

    pub fn check_now(&self) {
        self.recheck.notify_one();
    }

    pub fn refresh_shop(self: &Arc<Self>) {
        self.for_me(|b, p| async move {
            b.load_shop(&p).await;
        });
    }

    pub fn refresh_owned(self: &Arc<Self>) {
        self.for_me(|b, p| async move { b.load_owned(&p).await });
    }

    fn for_me<F: Future<Output = ()> + Send + 'static>(self: &Arc<Self>, job: impl FnOnce(Arc<Self>, String) -> F) {
        if let Some(p) = self.session.snapshot().puuid {
            self.rt.spawn(job(self.clone(), p));
        }
    }
}

pub struct Toast {
    pub id: u64,
    pub level: Level,
    pub text: SharedString,
    pub at: Instant,
}

/// What the screens show.
pub struct Model {
    pub backend: Arc<Backend>,
    pub catalog: Arc<Catalog>,
    pub skin_at: Arc<HashMap<String, usize>>,
    pub prices: Arc<PriceMap>,
    pub owned: Option<Arc<Owned>>,
    pub owned_error: Option<SharedString>,
    pub shop: ShopView,
    pub session: Option<SessionState>,
    pub trouble: Option<SharedString>,
    pub accounts: Vec<AccountInfo>,
    pub val: ValWebStatus,
    pub toasts: Vec<Toast>,
    seen: HashMap<String, ObservedPrice>,
    list: PriceList,
    next_toast: u64,
    _events: Task<()>,
}

/// Keeps the model alive for as long as the app runs, windows or not.
#[cfg_attr(not(feature = "shots"), allow(dead_code, reason = "holding it is the point"))]
pub struct AppModel(pub Entity<Model>);
impl Global for AppModel {}

/// `prices.json`
fn load_prices(b: &Backend) -> HashMap<String, ObservedPrice> {
    let saved: Value = files::read_json(&b.config.data.join("prices.json")).ok().unwrap_or_default();
    let one = |(id, p): (&String, &Value)| Some((id.clone(), ObservedPrice { vp: p["vp"].as_f64().filter(|v| *v > 0.0)? as i64, at: p["at"].as_f64().unwrap_or(0.0) as i64 }));
    saved["prices"].as_object().into_iter().flatten().filter_map(one).collect()
}

pub fn init(config: Config, cx: &mut App) -> Entity<Model> {
    let (backend, images, mut inbox) = Backend::start(config);
    cx.set_global(Pictures::new(images, backend.rt.handle().clone()));
    let model = cx.new(|cx: &mut Context<Model>| {
        let _events = cx.spawn(async move |this, cx| {
            while let Some(first) = inbox.next().await {
                // Everything that is waiting, in one update and one redraw.
                let mut batch = vec![first];
                while let Ok(e) = inbox.try_recv() {
                    batch.push(e);
                }
                if this.update(cx, |m, cx| batch.into_iter().for_each(|e| m.on_event(e, cx))).is_err() {
                    return;
                }
            }
        });
        let list = serde_json::from_slice(&assets::data("data/skin-prices.json")).unwrap_or_default();
        Model {
            seen: load_prices(&backend),
            accounts: backend.accounts.list(),
            val: backend.val.status(),
            catalog: Arc::default(),
            skin_at: Arc::default(),
            prices: Arc::default(),
            owned: None,
            owned_error: None,
            shop: ShopView::default(),
            session: None,
            trouble: None,
            toasts: Vec::new(),
            next_toast: 0,
            list,
            backend,
            _events,
        }
    });
    cx.set_global(AppModel(model.clone()));
    // The catalog is 3.7 MB of JSON: read beside the first frame, not before it.
    model.update(cx, |m, cx| {
        let file = m.backend.config.data.join("catalog").join("catalog.json");
        let load = m.backend.rt.spawn_blocking(move || {
            let c = sv_core::catalog::load(&file);
            let at = sv_shared::collection::skin_index(&c.skins);
            (Arc::new(c), Arc::new(at))
        });
        cx.spawn(async move |this, cx| {
            let Ok((catalog, at)) = load.await else { return };
            _ = this.update(cx, |m, cx| {
                _ = m.backend.catalog.set(catalog.clone());
                m.catalog = catalog;
                m.skin_at = at;
                m.price();
                m.backend.watch();
                cx.notify();
            });
        })
        .detach();
    });
    model
}

impl Model {
    fn price(&mut self) {
        self.prices = Arc::new(build_price_map(&self.catalog.skins, &self.catalog.weapons, &self.seen, &OfferPrices::default(), &self.list));
    }

    fn on_event(&mut self, e: Event, cx: &mut Context<Self>) {
        match e {
            Event::Session(s, trouble) => {
                if self.session.as_ref() == Some(&s) && self.trouble == trouble {
                    return;
                }
                if self.session.as_ref().is_some_and(|old| old.puuid != s.puuid) {
                    self.owned = None;
                }
                self.session = Some(s);
                self.trouble = trouble;
            }
            Event::Shop(v) => {
                self.shop = *v;
                if self.shop.status == ShopStatus::Done && record_prices(&mut self.seen, &self.shop, self.backend.time.wall_ms()) {
                    self.price();
                    let (file, seen) = (self.backend.config.data.join("prices.json"), json!({ "v": 1, "prices": self.seen }));
                    self.backend.rt.spawn_blocking(move || files::write_json(&file, &seen));
                }
            }
            Event::Owned(Ok(o)) => {
                self.owned = Some(Arc::new(o));
                self.owned_error = None;
            }
            Event::Owned(Err(e)) => self.owned_error = Some(e),
            Event::Accounts => self.accounts = self.backend.accounts.list(),
            Event::Val => self.val = self.backend.val.status(),
            Event::Toast(level, text) => return self.toast(level, text, cx),
        }
        cx.notify();
    }

    pub fn toast(&mut self, level: Level, text: SharedString, cx: &mut Context<Self>) {
        // A repeat of the same message replaces it instead of stacking.
        self.toasts.retain(|t| t.text != text || t.level != level);
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        self.next_toast += 1;
        let id = self.next_toast;
        self.toasts.push(Toast { id, level, text, at: Instant::now() });
        let ms = match level {
            Level::Error => 8000,
            Level::Ok => 1800,
            _ => 4500,
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            _ = this.update(cx, |m, cx| m.dismiss(id, cx));
        })
        .detach();
        cx.notify();
    }

    pub fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|t| t.id != id);
        cx.notify();
    }

    pub fn is_connected(&self) -> bool {
        self.trouble.is_none() && self.session.as_ref().is_some_and(|s| s.puuid.is_some())
    }

    /// The Riot ID on the connection pill: a saved sign-in knows its own.
    pub fn account_name(&self) -> Option<String> {
        let s = self.session.as_ref()?;
        let saved = self.accounts.iter().find(|a| a.puuid.is_some() && a.puuid == s.puuid);
        s.label.clone().or_else(|| Some(format!("{}#{}", saved?.name.as_deref()?, saved?.tag.as_deref().unwrap_or_default())))
    }

    pub fn source(&self) -> TokenSource {
        self.session.as_ref().map_or(TokenSource::None, |s| s.source)
    }
}
