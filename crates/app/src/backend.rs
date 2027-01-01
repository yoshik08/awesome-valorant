//! The services on their own threads, and the one place the screens read from (`Model`).

use crate::assets;
use crate::pictures::Pictures;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{BoxFuture, FutureExt};
use gpui_kit::{App, AppContext, Context, Entity, Global, SharedString, Task};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use sv_core::accounts::{AccountEvent, Accounts, AccountsOptions, SignIn};
use sv_core::archive::{StoreArchive, Watchlist};
use sv_core::career::CareerService;
use sv_core::catalog::CatalogService;
use sv_core::clips::{ClipOptions, Clips};
use sv_core::disk_cache::{CacheStats, DiskCache};
use sv_core::files;
use sv_core::henrik::{HENRIK, Henrik};
use sv_core::highlights::{Camera, Highlights, News, Pretend, Quality, Wishes};
use sv_core::http::{Http, Net, Request};
use sv_core::images::{ImageStore, pick_real_art};
use sv_core::jar::Jars;
use sv_core::lineups::LineupService;
use sv_core::live::LiveService;
use sv_core::loadout::LoadoutService;
use sv_core::mastery::MasteryService;
use sv_core::net_route::Router;
use sv_core::pc::{Pc, ThisPc, Wanted};
use sv_core::players::Players;
use sv_core::progression::ProgressionService;
use sv_core::replays::ReplayService;
use sv_core::riot::{AccountMode, RiotError, Session, SessionOptions, SessionState, item_types};
use sv_core::saved::{LastAccount, SavedStores, SavedViews};
use sv_core::shop::{NEW_SKIN, SkinLookup, has_balance, parse_storefront, parse_wallet, view_of};
use sv_core::social::SocialService;
use sv_core::spending::{PageJar, SpendingOptions, SpendingService};
use sv_core::time::{SystemTimes, Time};
use sv_core::update::Updater;
use sv_core::val_web_sync::{ValWebHost, ValWebOptions, ValWebStatus, ValWebSync};
use sv_core::vault::{Reason, Vault};
use sv_core::warp::Warp;
use sv_core::wiki::Wiki;
use sv_shared::archive::{ArchivedBundle, ShopDay, next_fetch};
use sv_shared::cache::{Area, budget, cache_settings};
use sv_shared::catalog_build::shared_name_prefix;
use sv_shared::collection::{OwnedSets, parse_owned_items};
use sv_shared::connection::{AuthUrls, TokenSource};
use sv_shared::live::{Live, Names, Phase, Row};
use sv_shared::net_route::{NetMode, Route};
use sv_shared::plain_error::store_error_text;
use sv_shared::pricing::{ObservedPrice, PriceList, PriceMap, build_price_map, record_prices};
use sv_shared::stretch::Res;
use sv_shared::types::{AccountInfo, Catalog, CatalogStatus, ExtraKind, ShopBundle, ShopItem, ShopStatus, ShopView};
use sv_shared::val_web::ValCookie;

/// In your Videos folder. Not written at the place of use: there `tools/edition.mjs` turns the name into the data folder's.
const CLIP_FOLDER: &str = "Awesome Valorant";

/// Where this run keeps its data and whom it talks to.
#[derive(Clone, Debug)]
pub struct Config {
    pub data: PathBuf,
    /// The mock Riot server of checks and demo runs. Without it this is the real thing: the Riot Client on this PC, or a
    /// saved sign-in.
    pub mock: Option<String>,
    /// The /val Worker: a fake one in mock runs, else the real one. Nothing is sent there until "Web store" is on.
    pub val_base: Option<String>,
    /// Where Valorant keeps downloaded replays; mock runs have a folder of their own. Only read.
    pub demos: PathBuf,
    /// Where new versions come from: the releases on GitHub, for a copy that was installed. A list on this PC for checks.
    pub feed: Option<String>,
    /// Valorant's own settings folder. Only read.
    pub valorant: PathBuf,
    /// Snapshots of your data, outside the data folder.
    pub vault: PathBuf,
    /// Where clips go unless you choose a folder.
    pub clips: PathBuf,
    /// SexyVal's data folder: read once, on the first start, and never written.
    pub sexyval: Option<PathBuf>,
    /// The same folder as `valorant`, only where Stretch and Boost may write to it.
    pub game_files: Option<PathBuf>,
}

impl Config {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let data = var("AWESOME_VALORANT_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(var("APPDATA").unwrap_or_default()).join("Awesome Valorant"));
        let local = |k: &str| var(k).filter(|u| u.starts_with("http://127.0.0.1:"));
        let mock = local("AV_MOCK");
        let game = if mock.is_some() { data.join("valorant") } else { PathBuf::from(var("LOCALAPPDATA").unwrap_or_default()).join("VALORANT").join("Saved") };
        let local_app = PathBuf::from(var("LOCALAPPDATA").unwrap_or_default());
        // A run on other data never touches the real vault.
        let vault = if mock.is_some() || var("AWESOME_VALORANT_DATA").is_some() { data.join("Vault") } else { local_app.join("Awesome Valorant").join("Vault") };
        let demos = if mock.is_some() { data.join("demos") } else { game.join("Demos") };
        // Only the app on its own data may change this PC, and what brings SexyVal's data along.
        let own_data = mock.is_none() && var("AWESOME_VALORANT_DATA").is_none() && !crate::is_off_screen();
        if own_data {
            sv_core::pc::allow();
        }
        let game_files = (mock.is_some() || sv_core::pc::is_real()).then(|| game.join("Config"));
        let sexyval = var("AV_SEXYVAL").map(PathBuf::from).or_else(|| own_data.then(|| PathBuf::from(var("APPDATA").unwrap_or_default()).join("SexyVal")));
        // Under your videos, where other programs look for them too.
        let clips = if own_data { sv_core::highlights::videos().unwrap_or_else(|| data.clone()).join(CLIP_FOLDER) } else { data.join("Clips") };
        let val_base = if mock.is_some() { local("SEXYVAL_VAL_BASE") } else { Some(sv_core::val_web_sync::REAL_BASE.to_owned()) };
        // A copy started from some other folder can't replace itself.
        let installed = std::env::current_exe().is_ok_and(|e| e.with_file_name("Uninstall.exe").exists());
        let released = (own_data && installed).then(|| format!("{}/latest/download", crate::general::RELEASES));
        Self { clips, sexyval, data, demos, valorant: game.join("Config"), vault, game_files, mock, feed: local("AV_UPDATE_FEED").or(released), val_base }
    }
}

impl Config {
    pub fn auth_urls(&self) -> AuthUrls {
        self.mock.as_ref().map_or_else(AuthUrls::real, |m| AuthUrls::mock(m))
    }
}

fn local_app() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
}

pub enum Event {
    Session(SessionState, Option<SharedString>),
    Shop(Box<ShopView>),
    /// What an account owns: saved from before (`true`) or just answered.
    Owned(Owned, bool),
    OwnedFailed(SharedString),
    /// The account last on screen, while nobody is signed in yet.
    Last(Option<LastAccount>),
    Catalog(Arc<Catalog>, Arc<HashMap<String, usize>>),
    /// Another list of prices, or HenrikDev's answer to a look for one.
    Prices,
    /// The game now, and what is known about you.
    Live(Box<Live>, Option<Box<Row>>),
    /// A name or rank arrived for someone who isn't in the game.
    Players,
    Accounts,
    /// This saved sign-in needs a new login.
    Expired(String),
    Val,
    /// Every bundle and store seen so far.
    Archive(Vec<ArchivedBundle>, Vec<ShopDay>),
    Spending,
    /// New mastery numbers are saved.
    Mastery,
    /// A match ended a moment ago, and Riot has its details.
    MatchOver,
    /// Stretch or Boost did something.
    Pc,
    /// The store's way out, other accounts' stores, or WARP.
    Network,
    /// Lightweight mode began or ended.
    Lite(bool),
    /// A new version is on its way, or ready.
    Update,
    /// Time for the tip about a backup.
    VaultTip,
    /// The Riot Client's event socket connected or dropped.
    Instant,
    /// The list of clips, or what is being recorded, is another one.
    Clips,
    /// A Windows notification.
    Tell(String, String),
    Toast(Level, SharedString),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Owned {
    pub sets: OwnedSets,
    /// buddies, sprays, cards, titles
    pub extras: HashMap<ExtraKind, std::collections::HashSet<String>>,
    /// Every copy of each buddy level: one copy fits one weapon.
    #[serde(default)]
    pub copies: HashMap<String, Vec<String>>,
    /// When Riot said so, so an old saved copy can say its age.
    #[serde(default)]
    pub at: i64,
}

/// `settings.json`. Keys this version doesn't use are kept as they are.
pub struct SettingsFile {
    kept: Arc<KeptSettings>,
    /// To the thread that writes: flushing a file to the disk takes 30 ms and more, which is five frames.
    write: std::sync::mpsc::Sender<Option<std::sync::mpsc::Sender<()>>>,
    /// Hears which setting was written.
    changed: OnceLock<Box<dyn Fn(&str) + Send + Sync>>,
}

struct KeptSettings {
    file: PathBuf,
    values: Mutex<Map<String, Value>>,
    /// The file was there but locked by something: what was changed since, to go on top of it once it can be read.
    unread: Mutex<Option<Map<String, Value>>>,
}

impl KeptSettings {
    fn save(&self) {
        let mut unread = self.unread.lock().unwrap();
        if unread.is_some() {
            let there = files::read_json::<Map<String, Value>>(&self.file);
            if let files::Saved::Unreadable(e) = there {
                return log::warn!("settings not saved, the file is still locked: {e}");
            }
            let mut mine = unread.take().unwrap_or_default();
            if let Some(mut there) = there.ok() {
                there.append(&mut mine);
                *self.values.lock().unwrap() = there;
            }
        }
        drop(unread);
        let all = self.values.lock().unwrap().clone();
        if let Err(e) = files::write_json(&self.file, &all) {
            log::warn!("settings not saved: {e}");
        }
    }
}

impl SettingsFile {
    fn load(file: PathBuf) -> Self {
        let read = files::read_json(&file);
        let unread = matches!(read, files::Saved::Unreadable(_)).then(Map::new);
        if unread.is_some() {
            log::error!("settings.json can’t be read now, so it isn’t changed either");
        }
        let mut values: Map<String, Value> = read.ok().unwrap_or_default();
        // Decided once: writing another setting must not make this profile look like an old one.
        let (clips, limit) = cache_settings(&values);
        values.entry("cacheVideos").or_insert(json!(clips));
        values.entry("cacheLimitMb").or_insert(json!(limit));
        let kept = Arc::new(KeptSettings { file, values: Mutex::new(values), unread: Mutex::new(unread) });
        let (write, asked) = std::sync::mpsc::channel::<Option<std::sync::mpsc::Sender<()>>>();
        let k = kept.clone();
        let writer = move || {
            while let Ok(first) = asked.recv() {
                // Several changes in a row are one write.
                let mut all = vec![first];
                all.extend(asked.try_iter());
                if all.iter().any(Option::is_none) {
                    k.save();
                }
                all.into_iter().flatten().for_each(|done| _ = done.send(()));
            }
        };
        if let Err(e) = std::thread::Builder::new().name("settings".into()).stack_size(256 * 1024).spawn(writer) {
            log::error!("settings can’t be saved: {e}");
        }
        Self { kept, write, changed: OnceLock::new() }
    }

    /// Waits until everything changed so far is on the disk.
    pub fn flush(&self) {
        let (done, wait) = std::sync::mpsc::channel();
        if self.write.send(Some(done)).is_ok() {
            _ = wait.recv_timeout(Duration::from_secs(3));
        }
    }
    pub fn bool(&self, key: &str, default: bool) -> bool {
        self.kept.values.lock().unwrap().get(key).and_then(Value::as_bool).unwrap_or(default)
    }
    pub fn text(&self, key: &str) -> Option<String> {
        self.kept.values.lock().unwrap().get(key).and_then(Value::as_str).map(str::to_owned)
    }
    pub fn number(&self, key: &str) -> Option<f64> {
        self.kept.values.lock().unwrap().get(key).and_then(Value::as_f64)
    }
    pub fn value(&self, key: &str) -> Option<Value> {
        self.kept.values.lock().unwrap().get(key).cloned()
    }
    #[cfg(feature = "shots")]
    pub fn all(&self) -> Map<String, Value> {
        self.kept.values.lock().unwrap().clone()
    }
    pub fn cache_limit_mb(&self) -> u64 {
        self.kept.values.lock().unwrap().get("cacheLimitMb").and_then(Value::as_f64).map_or(512, |n| n as u64)
    }
    pub fn set(&self, key: &str, v: Value) {
        if let Some(mine) = self.kept.unread.lock().unwrap().as_mut() {
            mine.insert(key.into(), v.clone());
        }
        self.kept.values.lock().unwrap().insert(key.into(), v);
        _ = self.write.send(None);
        if let Some(f) = self.changed.get() {
            f(key);
        }
    }

    /// What Settings › Clips says, checked as well. `own`: the folder unless you chose one.
    pub fn clip_wishes(&self, own: &std::path::Path) -> Wishes {
        let within = |k: &str, default: f64, min: f64, max: f64| self.number(k).unwrap_or(default).clamp(min, max) as u32;
        let key = self.text("clipKey").unwrap_or("F8".into());
        // F1 is 0x70, and F12 belongs to Windows' debuggers.
        let code = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=11).contains(n)).map(|n| 0x6f + n);
        Wishes {
            on: self.bool("clipsOn", false),
            events: sv_shared::highlights::wanted(self.value("clipEvents").as_ref()),
            key: code.map(|c| (c, within("clipKeySeconds", 30.0, 10.0, 120.0))),
            chirp: self.bool("clipChirp", true),
            before: within("clipBefore", 8.0, 3.0, 20.0),
            after: within("clipAfter", 4.0, 2.0, 15.0),
            lines: within("clipLines", 1080.0, 0.0, 2160.0),
            fps: within("clipFps", 60.0, 30.0, 120.0),
            quality: match self.text("clipQuality").as_deref() {
                Some("light") => Quality::Light,
                Some("best") => Quality::Best,
                _ => Quality::High,
            },
            sound: self.bool("clipSound", true),
            microphone: self.text("clipMicrophone"),
            voice: within("clipVoice", 100.0, 0.0, 300.0) as i32,
            endless: self.bool("clipDeathmatch", false),
            folder: self.text("clipFolder").filter(|f| !f.trim().is_empty()).map_or_else(|| own.to_owned(), PathBuf::from),
            limit: u64::from(within("clipLimitGb", 0.0, 0.0, 4000.0)) << 30,
        }
    }

    /// Stretch and Boost, checked: the file may have been edited by hand.
    pub fn wanted(&self) -> Wanted {
        let res = self.value("stretchRes").and_then(|r| serde_json::from_value::<Res>(r).ok()).filter(|r| (640..=7680).contains(&r.w) && (480..=4320).contains(&r.h));
        let is_display = |d: &String| d.strip_prefix(r"\\.\DISPLAY").is_some_and(|n| (1..=2).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
        let tweaks = self.value("boostTweaks").unwrap_or_default();
        Wanted {
            stretch: self.bool("stretchEnabled", false),
            res: res.unwrap_or(sv_shared::stretch::PRESETS[0]),
            device: self.text("stretchDevice").filter(is_display),
            native_on_alt_tab: self.bool("stretchNativeOnAltTab", false),
            boost: self.bool("boostEnabled", false),
            tweaks: sv_shared::boost::TWEAKS.iter().filter_map(|t| Some((t.id, tweaks[t.key].as_bool()?))).collect(),
        }
    }
}

/// What Stretch, Boost and "Launch at startup" changed on this PC goes back, and nothing else happens.
pub fn undo_everything(config: &Config) {
    let d = &config.data;
    let settings = SettingsFile::load(d.join("settings.json"));
    sv_core::pc::undo_everything(sv_core::pc::Options {
        data: d.clone(),
        valorant: config.game_files.clone(),
        windows: Box::new(ThisPc::new(d, config.mock.is_some(), None)),
        wanted: Box::new(move || settings.wanted()),
        quiet: Box::new(|_| {}),
        changed: Box::new(|| {}),
    });
}

/// "Close to tray", read before anything else has started.
pub fn stays_in_tray(data: &std::path::Path) -> bool {
    let v: Value = files::read_json(&data.join("settings.json")).ok().unwrap_or_default();
    v["closeToTray"].as_bool().unwrap_or(true)
}

/// How reading another saved account's store went last (Settings › Network).
#[derive(Clone, Debug, Default)]
pub struct AccountSync {
    pub label: String,
    pub ok_at: Option<i64>,
    pub tried_at: i64,
    pub error: Option<String>,
    pub by_proxy: bool,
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
        Some(self.shop.lock().unwrap().clone()).filter(|s| s.status == ShopStatus::Done && s.cached != Some(true))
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
    pub clips: Arc<Clips>,
    index: Arc<DiskCache>,
    stores: SavedStores,
    views: SavedViews,
    last: Mutex<Option<LastAccount>>,
    /// The store failure last said out loud: one outage is one message.
    told: Mutex<Option<String>>,
    http: Arc<dyn Http>,
    me: Weak<Self>,
    /// Name and picture of every bundle seen since the start.
    bundles: Mutex<HashMap<String, (String, Option<String>)>>,
    shop: Arc<Mutex<ShopView>>,
    events: UnboundedSender<Event>,
    recheck: Arc<tokio::sync::Notify>,
    catalog: Mutex<Arc<Catalog>>,
    pub catalogs: Arc<CatalogService>,
    pub henrik: Arc<Henrik>,
    wiki: Wiki,
    /// The game version seen last, from the game itself.
    version: Mutex<Option<String>>,
    pub archive: StoreArchive,
    pub watch: Watchlist,
    pub spending: Arc<SpendingService>,
    /// When the other accounts' stores were last read; 0 asks for it now.
    others_at: std::sync::atomic::AtomicI64,
    syncing: tokio::sync::Mutex<()>,
    pub syncs: Mutex<std::collections::BTreeMap<String, AccountSync>>,
    pub vault: Arc<Vault>,
    pub pc: Pc,
    pub route: Arc<Router>,
    pub warp: Arc<Warp>,
    pub updater: Arc<Updater>,
    /// Boost's "gets out of the way" is on.
    quiet: Arc<AtomicBool>,
    /// Lightweight mode as it was applied last.
    lite: AtomicBool,
    /// What lightweight mode is holding back.
    waits: Mutex<std::collections::BTreeSet<&'static str>>,
    pub live: Arc<LiveService>,
    pub loadout: LoadoutService,
    pub progression: ProgressionService,
    pub mastery: Arc<MasteryService>,
    pub social: Arc<SocialService>,
    pub replays: Arc<ReplayService>,
    pub highlights: Arc<Highlights>,
    pub lineups: Arc<LineupService>,
    images: Arc<ImageStore>,
    pub players: Arc<Players>,
    pub career: Arc<CareerService>,
    live_changed: Arc<tokio::sync::Notify>,
    /// A match ended and isn't in your history yet.
    new_match: AtomicBool,
    pub riot_events: Arc<sv_core::riot::RiotEvents>,
    /// An event says the game moved on: look now.
    moved: Arc<tokio::sync::Notify>,
    /// For the event socket, which isn't a plain request.
    net: Arc<Net>,
}

impl Backend {
    fn start(config: Config) -> (Arc<Self>, Arc<ImageStore>, UnboundedReceiver<Event>) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(6)
            .thread_stack_size(1024 * 1024)
            .thread_keep_alive(Duration::from_secs(5))
            .thread_name("services")
            .enable_all()
            .build()
            .expect("threads");
        let _in = rt.enter();
        let d = &config.data;
        let net = Arc::new(Net::new().expect("Windows' certificate store"));
        let http: Arc<dyn Http> = net.clone();
        let clip_net = net.clone();
        let time: Arc<dyn Time> = SystemTimes::new();
        // Before anything reads the data folder: what is missing comes back.
        let vault = Arc::new(Vault::open(d, config.vault.clone(), crate::news::VERSION, time.clone()));
        let recovered = vault.recover_missing();
        let settings = Arc::new(SettingsFile::load(d.join("settings.json")));
        let limit = settings.clone();
        let index = DiskCache::load(d.clone(), time.clone(), move || limit.cache_limit_mb());
        let images = Arc::new(ImageStore::new(d.join("assets").join("img"), http.clone(), index.clone()).with_own(d.join("lineups")));
        let catalogs = Arc::new(CatalogService::new(d.join("catalog"), http.clone(), time.clone(), index.clone()));
        let wiki = Wiki::load(d.join("skin-prices.json"), index.clone(), http.clone(), time.clone());
        let (archive, watch) = (StoreArchive::load(d), Watchlist::load(d.join("wishlist.json")));
        let stores = SavedStores::load(d.join("store-cache.json"), index.clone());
        let views = SavedViews::new(d, index.clone());
        let last = Mutex::new(LastAccount::load(&d.join("last-account.json")));
        let (events, inbox) = unbounded();
        let (own_key, news) = (settings.clone(), events.clone());
        let henrik = Arc::new(Henrik::load(
            d.clone(),
            index.clone(),
            config.mock.as_ref().map_or_else(|| HENRIK.to_owned(), |m| format!("{m}/henrik")),
            http.clone(),
            time.clone(),
            Box::new(move || own_key.text("henrikKey").unwrap_or_default()),
            Box::new(move || _ = news.unbounded_send(Event::Prices)),
        ));
        let val: Arc<OnceLock<Arc<ValWebSync>>> = Arc::default();
        let recheck = Arc::new(tokio::sync::Notify::new());
        let nowhere = "http://127.0.0.1:9".to_owned();
        let (say, to_val, again) = (events.clone(), val.clone(), recheck.clone());
        let accounts = Accounts::load(AccountsOptions {
            file: d.join("accounts.json"),
            jars: Jars::new(d.join("sign-in")),
            urls: config.auth_urls(),
            http: http.clone(),
            time: time.clone(),
            on_event: Box::new(move |e| {
                match e {
                    AccountEvent::Expired { label } => _ = say.unbounded_send(Event::Expired(label)),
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
        let sync = ValWebSync::load(ValWebOptions {
            file: d.join("val-web.json"),
            base: config.val_base.clone().unwrap_or(nowhere),
            page: sv_core::val_web_sync::REAL_PAGE.into(),
            http: http.clone(),
            time: time.clone(),
            host,
        });
        _ = val.set(sync.clone());
        let (modes, platforms) = (settings.clone(), settings.clone());
        let (way, news) = (settings.clone(), events.clone());
        let route = Arc::new(Router::new(
            http.clone(),
            time.clone(),
            Box::new(move || (NetMode::read(way.text("netMode").as_deref()), way.text("proxyUrl").unwrap_or_default())),
            Box::new(move || _ = news.unbounded_send(Event::Network)),
        ));
        let news = events.clone();
        // On the mock WARP is a pretend one. Otherwise its state is read, and changed when asked.
        let machine: Box<dyn sv_core::warp::Machine> = if config.mock.is_some() { Box::<sv_core::warp::Pretend>::default() } else { Box::new(sv_core::warp::ThisPc) };
        let warp =
            Arc::new(Warp::new(machine, http.clone(), net.clone(), std::env::temp_dir(), config.mock.is_some() || sv_core::pc::is_real(), Box::new(move || _ = news.unbounded_send(Event::Network))));
        let session = Arc::new(Session::new(SessionOptions {
            lockfile: match &config.mock {
                Some(_) => std::env::temp_dir().join("sexyval-mock").join("lockfile"),
                None => local_app().join("Riot Games").join("Riot Client").join("Config").join("lockfile"),
            },
            shooter_log: match &config.mock {
                Some(_) => d.join("no-shooter-log"),
                None => local_app().join("VALORANT").join("Saved").join("Logs").join("ShooterGame.log"),
            },
            cache: d.join("connection-cache.json"),
            override_pd: config.mock.as_ref().map(|m| format!("{m}/pd")),
            override_glz: config.mock.as_ref().map(|m| format!("{m}/glz")),
            http: http.clone(),
            store_http: route.clone(),
            time: time.clone(),
            accounts: Some(accounts.clone()),
            mode: Box::new(move || if modes.text("accountMode").as_deref() == Some("pinned") { AccountMode::Pinned } else { AccountMode::Follow }),
            platform: Box::new(move || platforms.text("platformType").filter(|p| matches!(p.as_str(), "xbox" | "playstation")).unwrap_or("PC".into())),
        }));
        let quiet = Arc::new(AtomicBool::new(false));
        let (saving, max, lite, game, out_of_the_way) = (settings.clone(), settings.clone(), settings.clone(), session.clone(), quiet.clone());
        let clips = Clips::new(
            ClipOptions {
                dir: d.join("videos"),
                cdn: net.clone(),
                saving: Box::new(move || saving.bool("cacheVideos", false) && !saving.bool("dataSaver", false)),
                background: Box::new(move || !is_lite(&lite, &game, &out_of_the_way)),
                max_bytes: Box::new(move || budget(max.cache_limit_mb(), Area::Videos)),
                index: Some(index.clone()),
                linger: ClipOptions::LINGER,
                handoff: ClipOptions::HANDOFF,
            },
            rt.handle().clone(),
        );
        let live_changed = Arc::new(tokio::sync::Notify::new());
        let poke = live_changed.clone();
        let news = live_changed.clone();
        let players = Players::new(session.clone(), time.clone(), d.join("matches"), move || news.notify_one());
        players.keep_known(d, index.clone());
        let live = LiveService::new(players.clone(), time.clone(), move || poke.notify_one());
        let loadout = LoadoutService::new(session.clone(), d.join("loadout-presets.json"));
        let career = CareerService::new(players.clone(), d.clone(), index.clone(), time.clone());
        let progression = ProgressionService::new(session.clone(), catalogs.clone(), players.clone(), time.clone());
        let mastery = MasteryService::new(session.clone(), catalogs.clone(), players.clone(), career.clone(), time.clone(), d.join("mastery"));
        let social = Arc::new(SocialService::new(session.clone(), players.clone(), catalogs.clone(), d.join("friend-watch.json")));
        let lineups = Arc::new(LineupService::new(http.clone(), time.clone(), index.clone(), d));
        let saved_accounts = accounts.clone();
        let own = Box::new(move || saved_accounts.list().into_iter().filter_map(|a| a.puuid).collect());
        let replays = Arc::new(ReplayService::new(session.clone(), players.clone(), catalogs.clone(), index.clone(), d.join("replays"), config.demos.clone(), own));
        let (wishes, own_folder, news) = (settings.clone(), config.clips.clone(), events.clone());
        // On the mock there is no game to record.
        let camera: Box<dyn Camera> = if config.mock.is_some() { Box::new(Pretend) } else { Box::new(sv_core::highlights::ThisPc) };
        let highlights = Highlights::new(
            session.clone(),
            time.clone(),
            camera,
            // The mock writes no such log.
            (d.join("clips-waiting"), if config.mock.is_some() { d.join("ShooterGame.log") } else { local_app().join("VALORANT").join("Saved").join("Logs").join("ShooterGame.log") }),
            Box::new(move || wishes.clip_wishes(&own_folder)),
            Box::new(move |n| {
                _ = news.unbounded_send(match n {
                    News::Changed => Event::Clips,
                    News::Saved(name) => Event::Toast(Level::Ok, format!("Clip saved: {name}").into()),
                    News::Trouble(t) => Event::Toast(Level::Warn, t.into()),
                });
            }),
        );
        let (jars, folder, to_spending, own) = (accounts.clone(), d.clone(), events.clone(), accounts.clone());
        let spending = SpendingService::new(
            session.clone(),
            http.clone(),
            time.clone(),
            catalogs.clone(),
            SpendingOptions {
                data: d.clone(),
                support: if config.mock.is_some() { config.val_base.clone() } else { Some(sv_core::spending::SUPPORT.to_owned()) },
                page: Box::new(move |job| {
                    let (cookies, folder) = match &job.jar {
                        PageJar::Account(id) => (jars.sso_cookies(id), folder.join(format!("riot-page-{}", sv_core::time::random_hex(4)))),
                        PageJar::Support => (Vec::new(), folder.join("riot-support")),
                    };
                    let said = crate::riot_page::open(crate::riot_page::Ask {
                        url: job.url,
                        script: job.script,
                        folder,
                        keep: job.jar == PageJar::Support,
                        cookies,
                        visible: job.visible,
                        off_screen: crate::is_off_screen(),
                    });
                    async move { said.await.unwrap_or_else(|_| sv_core::spending::PageResult::failed("http")) }.boxed()
                }),
                sign_in: Box::new(move |p| own.sign_in_by_puuid(p).map(|s| s.id)),
                changed: Box::new(move || _ = to_spending.unbounded_send(Event::Spending)),
            },
        );
        let (wanted, hush, to_pc, mock_game) = (settings.clone(), quiet.clone(), events.clone(), session.clone());
        // On the mock its phase is the game; Windows' own list of programs has nothing to do with it.
        let game: Option<Box<dyn Fn() -> bool + Send>> = config.mock.is_some().then(|| Box::new(move || mock_game.snapshot().valorant_running) as _);
        let pc = Pc::start(sv_core::pc::Options {
            data: d.clone(),
            valorant: config.game_files.clone(),
            windows: Box::new(ThisPc::new(d, config.mock.is_some(), game)),
            wanted: Box::new(move || wanted.wanted()),
            quiet: Box::new(move |on| hush.store(on, Relaxed)),
            changed: Box::new(move || _ = to_pc.unbounded_send(Event::Pc)),
        });
        let news = events.clone();
        let updater =
            Arc::new(Updater::new(http.clone(), clip_net, time.clone(), config.feed.clone(), d.join("updates"), crate::news::VERSION, Box::new(move || _ = news.unbounded_send(Event::Update))));
        accounts.start();
        sync.start();
        drop(_in);
        let b = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            rt,
            config,
            accounts,
            session,
            val: sync,
            settings,
            time,
            clips,
            index,
            stores,
            views,
            last,
            told: Mutex::default(),
            http,
            bundles: Mutex::default(),
            shop,
            events,
            recheck,
            catalog: Mutex::default(),
            catalogs,
            henrik,
            wiki,
            version: Mutex::default(),
            archive,
            watch,
            spending,
            others_at: Default::default(),
            syncing: Default::default(),
            syncs: Mutex::default(),
            vault,
            pc,
            route,
            warp,
            updater,
            quiet,
            lite: AtomicBool::new(false),
            waits: Mutex::default(),
            live,
            loadout,
            progression,
            mastery,
            social,
            replays,
            highlights,
            lineups,
            images: images.clone(),
            players,
            career,
            live_changed,
            new_match: AtomicBool::new(false),
            riot_events: Default::default(),
            moved: Default::default(),
            net,
        });
        sv_core::pc::startup::sync(b.settings.bool("launchAtStartup", false));
        let me = Arc::downgrade(&b);
        _ = b.settings.changed.set(Box::new(move |key| {
            let Some(b) = me.upgrade() else { return };
            match key {
                k if k.starts_with("stretch") || k.starts_with("boost") => b.pc.settings_changed(),
                "netMode" | "proxyUrl" => b.route.forget(),
                "perfMode" => b.apply_lite(),
                "platformType" => b.check_now(),
                "launchAtStartup" => sv_core::pc::startup::sync(b.settings.bool("launchAtStartup", false)),
                k if k.starts_with("clip") => {
                    b.moved.notify_one();
                    b.say(Event::Clips);
                }
                "henrikKey" => b.another_key(),
                _ => {}
            }
        }));
        if recovered > 0 {
            b.toast(Level::Ok, format!("Restored {recovered} missing item{} from your vault", if recovered == 1 { "" } else { "s" }));
        }
        (b, images, inbox)
    }

    /// Keeps the cache's index: saved every 20 s, and checked against the folders once, after the first screens are up.
    /// Lightweight mode puts that off until the game closes.
    fn keep_index(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        self.rt.spawn(async move {
            let mut scanned = false;
            for tick in 1u64.. {
                tokio::time::sleep(Duration::from_secs(4)).await;
                let Some(b) = b.upgrade() else { return };
                if tick % 2 == 0 {
                    b.save_kept().await;
                }
                let scan = !scanned && tick >= 3 && !b.holds("the check of the offline cache");
                scanned |= scan;
                if scan || tick % 5 == 0 {
                    _ = tokio::task::spawn_blocking(move || {
                        if scan {
                            b.index.scan();
                        }
                        b.index.flush();
                    })
                    .await;
                }
            }
        });
    }

    /// Snapshots of your data: soon after the start when the last one is old, then some minutes after a change.
    fn keep_vault(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(45)).await;
            let mut first = true;
            loop {
                let Some(b) = b.upgrade() else { return };
                let why = if first && b.vault.is_old() { Some(Reason::Startup) } else { b.vault.is_due().then_some(Reason::Auto) };
                if let Some(why) = why {
                    let v = b.vault.clone();
                    _ = tokio::task::spawn_blocking(move || v.snapshot(why)).await;
                }
                if std::mem::take(&mut first) && b.vault.reminder_due() {
                    b.say(Event::VaultTip);
                }
                drop(b);
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        });
    }

    /// Writes the archive and the watchlist when something in them changed.
    async fn save_kept(self: &Arc<Self>) {
        let b = self.clone();
        _ = tokio::task::spawn_blocking(move || {
            b.archive.save();
            b.watch.save();
        })
        .await;
    }

    fn show_archive(&self) {
        self.say(Event::Archive(self.archive.bundles(), self.archive.days()));
    }

    /// One account's store into the archive, and what is worth a notification in it.
    fn archive_store(&self, sf: &Value, puuid: &str, label: &str, view: &ShopView, other: bool) {
        let c = self.known();
        let at = sv_shared::collection::skin_index(&c.skins);
        let bundle = |id: &str| self.bundles.lock().unwrap().get(id).cloned();
        let skin_of = |l: &str| at.get(l).map(|i| c.skins[*i].id.clone());
        let now = self.time.wall_ms();
        let fresh = self.archive.ingest(sf, puuid, label, now, &bundle, &skin_of);
        if !fresh.is_empty() {
            let named = |b: &ArchivedBundle| {
                b.name.clone().or_else(|| view.bundles.iter().flatten().find(|v| v.id.eq_ignore_ascii_case(&b.id)).map(|v| v.name.clone())).unwrap_or(sv_shared::archive::UNNAMED.into())
            };
            self.say(Event::Tell("New bundle in the store".into(), fresh.iter().map(named).collect::<Vec<_>>().join(", ")));
        }
        let hits = self.watch.check(puuid, view, now);
        if !hits.is_empty() {
            use sv_shared::wishlist::Kind;
            let title = if other { format!("Watchlist skin in {label}’s store") } else { "Watchlist skin in your store".into() };
            let place = |k| match k {
                Kind::Daily => "",
                Kind::Night => " (Night Market)",
                Kind::Bundle => " (bundle)",
            };
            self.say(Event::Tell(title, hits.iter().map(|h| format!("{}{}", h.name, place(h.kind))).collect::<Vec<_>>().join(", ")));
        }
        self.show_archive();
    }

    /// Names from valorant-api.com for bundles that were newer than it.
    async fn name_archive(&self) {
        for id in self.archive.unnamed().into_iter().take(12) {
            let mut b = ShopBundle { id: id.clone(), ..Default::default() };
            self.name_bundle(&mut b).await;
            if !b.name.is_empty() {
                self.archive.name(&id, &b.name, b.icon.as_ref());
            }
        }
        self.show_archive();
    }

    /// The other saved accounts' stores, for the archive and their watchlists: at the start, a minute after every
    /// rotation and at least once an hour. Lightweight mode puts it off.
    fn keep_others(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                let Some(b) = b.upgrade() else { return };
                let (now, last) = (b.time.wall_ms(), b.others_at.load(Relaxed));
                let met = |p: &Option<String>| p.as_ref().is_none_or(|p| b.syncs.lock().unwrap().contains_key(p));
                let new = b.accounts.list().iter().any(|a| !a.active && a.status == sv_shared::types::AccountStatus::Ok && !met(&a.puuid));
                let due = last == 0 || new || next_fetch(last, &b.archive.ends(now), last) <= now;
                if !due || b.session.snapshot().region.is_none() || (last != 0 && b.holds("your other accounts’ stores")) {
                    continue;
                }
                b.sync_others().await;
            }
        });
    }

    /// Every other saved account's store, one after another.
    async fn sync_others(&self) {
        let _one = self.syncing.lock().await;
        let now = self.time.wall_ms();
        self.others_at.store(now, Relaxed);
        for a in self.accounts.list() {
            let Some(who) = a.puuid.as_ref().and_then(|p| self.accounts.sign_in_by_puuid(p)) else { continue };
            let still =
                || self.session.snapshot().puuid.as_ref() != Some(&who.puuid) && self.accounts.sign_in_by_puuid(&who.puuid).is_some_and(|w| w.status != sv_shared::types::AccountStatus::Expired);
            if !still() {
                continue;
            }
            let got = match self.accounts.tokens_for(&who.id).await {
                None => Err("Waiting for sign-in (network or session)".to_owned()),
                Some(t) => self.session.storefront_for(&who, &t).await.map_err(|e| sv_core::career::plain(&e)),
            };
            // It may have been removed or become the active one meanwhile.
            if !still() {
                continue;
            }
            let mut was = self.syncs.lock().unwrap().get(&who.puuid).cloned().unwrap_or_default();
            (was.label, was.tried_at) = (who.label.clone(), self.time.wall_ms());
            match got {
                Ok(sf) => {
                    let view = view_of(parse_storefront(&sf, &SkinLookup::new(&self.known(), &self.henrik.names()), now), None, "other", &who.puuid, now);
                    self.archive_store(&sf, &who.puuid, &who.label, &view, true);
                    (was.ok_at, was.error) = (Some(was.tried_at), None);
                    was.by_proxy = self.route.status().last == Some(Route::Proxy);
                }
                Err(e) => {
                    log::warn!("another account's store: {e}");
                    was.error = Some(e);
                }
            }
            self.syncs.lock().unwrap().insert(who.puuid.clone(), was);
        }
        self.say(Event::Network);
        if !self.archive.unnamed().is_empty() {
            self.name_archive().await;
        }
    }

    /// Settings › Network: your store and everyone else's, now.
    pub fn sync_now(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let b = self.clone();
        self.rt.spawn(async move {
            if let Some(p) = b.session.snapshot().puuid {
                b.load_shop(&p).await;
            }
            b.sync_others().await;
        })
    }

    /// Adds a skin to the watchlist of the account on screen, or takes it off.
    pub fn toggle_watch(self: &Arc<Self>, puuid: &str, skin: &str) {
        self.watch.toggle(puuid, skin);
        let b = self.clone();
        self.rt.spawn(async move { b.save_kept().await });
    }

    /// Boost keeps this app out of the way while the game runs.
    pub fn is_boost_quiet(&self) -> bool {
        self.quiet.load(Relaxed)
    }

    pub fn is_lite(&self) -> bool {
        is_lite(&self.settings, &self.session, &self.quiet)
    }

    /// Whether this has to wait for Valorant to close; Settings › Performance names it meanwhile.
    fn holds(&self, what: &'static str) -> bool {
        let on = self.is_lite();
        let mut w = self.waits.lock().unwrap();
        if on {
            w.insert(what)
        } else {
            w.remove(what)
        };
        on
    }

    pub fn waiting(&self) -> Vec<&'static str> {
        self.waits.lock().unwrap().iter().copied().collect()
    }

    /// Lightweight mode may have begun or ended.
    fn apply_lite(&self) {
        let on = self.is_lite();
        if self.lite.swap(on, Relaxed) != on {
            log::info!("lightweight mode {}", if on { "on" } else { "off" });
            crate::usage::step_aside(on);
            self.say(Event::Lite(on));
        }
    }

    fn known(&self) -> Arc<Catalog> {
        self.catalog.lock().unwrap().clone()
    }

    /// A new catalog, for the store's names and the screens.
    async fn adopt(&self, c: Catalog) {
        if let Some(b) = self.me.upgrade() {
            // Agents, maps and ranks for the Live screen: written together with the catalog.
            tokio::task::spawn_blocking(move || b.players.set_content(Names::read(&b.catalogs.browse())));
        }
        let made = tokio::task::spawn_blocking(move || {
            let at = sv_shared::collection::skin_index(&c.skins);
            (Arc::new(c), Arc::new(at))
        });
        if let Ok((c, at)) = made.await {
            *self.catalog.lock().unwrap() = c.clone();
            self.career.set_catalog(c.clone());
            self.say(Event::Catalog(c, at));
            self.look_for_offers(false);
            self.fetch_pictures();
        }
    }

    /// Every skin's picture, before the Collection is opened. Quietly: not at once, never while Valorant runs or with
    /// Data saver on, and only as many as the cache has room for.
    fn fetch_pictures(&self) {
        // A check that isn't about this measures without it.
        if self.config.mock.is_some() && std::env::var_os("AV_PRELOAD").is_none() {
            return;
        }
        let me = self.me.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(8)).await;
            loop {
                let Some(b) = me.upgrade() else { return };
                if b.settings.bool("dataSaver", false) {
                    return;
                }
                if !b.holds("the pictures of all skins") {
                    let all = b.known().skins.iter().map(sv_shared::skin_art::catalog_skin_art).collect();
                    let n = b.images.fill(all, || !b.is_lite() && !b.settings.bool("dataSaver", false)).await;
                    if n > 0 {
                        log::info!("{n} pictures of skins saved for later");
                    }
                    if !b.is_lite() {
                        return;
                    }
                }
                drop(b);
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        });
    }

    /// HenrikDev's list of offers, when there is a key and a reason to ask (or a click).
    pub fn look_for_offers(&self, force: bool) {
        let Some(b) = self.me.upgrade() else { return };
        self.rt.spawn(async move { b.henrik.refresh(&b.known(), force).await });
    }

    /// Another HenrikDev key, or none. It may also name what the store still calls a new skin.
    fn another_key(self: &Arc<Self>) {
        self.henrik.key_changed();
        self.look_for_offers(true);
        if self.shop.lock().unwrap().is_pending() {
            self.refresh_shop();
        }
    }

    /// The game was updated: its new skins, everyone's stores, and one look at the wiki's prices for this version. What
    /// can wait does so until Valorant closes.
    fn game_version(self: &Arc<Self>, version: &str) {
        let before = self.version.lock().unwrap().replace(version.to_owned());
        if before.as_deref() == Some(version) {
            return;
        }
        let updated = before.is_some();
        if updated {
            log::info!("the game was updated to {version}");
            self.bundles.lock().unwrap().clear();
            self.sync_now();
        }
        // Somebody else's website has nothing to do with a made-up game.
        let wiki = self.config.mock.is_none();
        if !wiki && !updated {
            return;
        }
        let (b, version) = (Arc::downgrade(self), version.to_owned());
        self.rt.spawn(async move {
            loop {
                let Some(b) = b.upgrade() else { return };
                if !b.holds("the look for game updates") {
                    if wiki && b.wiki.ensure(&version).await {
                        b.say(Event::Prices);
                    }
                    if updated {
                        match b.catalogs.update(true).await {
                            Ok(Some(c)) => b.adopt(c).await,
                            Ok(None) => {}
                            Err(e) => log::warn!("catalog: {e}"),
                        }
                    }
                    return;
                }
                drop(b);
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        });
    }

    /// Listens to the Riot Client, so a popped queue shows at once.
    fn keep_events(self: &Arc<Self>) {
        let (socket, moved, net, file, b) = (self.riot_events.clone(), self.moved.clone(), self.net.clone(), self.session.client_file().to_owned(), Arc::downgrade(self));
        let told = move || {
            if let Some(b) = b.upgrade() {
                b.say(Event::Instant);
            }
        };
        self.rt.spawn(async move { socket.run(&file, &net, || moved.notify_one(), told).await });
    }

    /// Follows the game: menus, queue, agent select, match.
    fn keep_live(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        let changed = self.live_changed.clone();
        self.rt.spawn(async move {
            let (mut wait, mut trouble, mut in_game) = (0u64, None::<String>, false);
            loop {
                let Some(b) = b.upgrade() else { return };
                let poll = b.settings.number("pollMs").map_or(5000, |n| (n as u64).clamp(2000, 30_000));
                // The game opening or closing shows at the next look, not at the connection check after it.
                _ = b.session.ensure().await;
                let next = match b.live.look().await {
                    Ok(phase) => {
                        (wait, trouble) = (0, None);
                        phase.delay_ms(poll)
                    }
                    Err(RiotError::Waiting(_) | RiotError::AccountChanged) => 3000,
                    Err(e) => {
                        // What is on screen stays; asking again too soon only makes it worse.
                        wait = (wait * 2).clamp(10_000, 60_000);
                        let text = sv_core::career::plain(&e);
                        log::warn!("live: {e}");
                        if trouble.as_ref() != Some(&text) {
                            b.toast(Level::Warn, text.clone());
                            trouble = Some(text);
                        }
                        wait
                    }
                };
                let view = b.live.view();
                // It may have to wait for files, and the next look doesn't wait for it.
                let (clips, v, me) = (b.highlights.clone(), view.clone(), b.session.snapshot().puuid);
                b.rt.spawn_blocking(move || clips.follow(&v, me.as_deref()));
                let playing = view.phase() == Phase::InGame;
                if in_game && !playing {
                    b.match_ended();
                }
                in_game = playing;
                b.say(Event::Live(Box::new(view), b.live.me().map(Box::new)));
                let until = tokio::time::Instant::now() + Duration::from_millis(next);
                // Names and ranks arrive in bursts: one redraw for each burst.
                loop {
                    tokio::select! {
                        () = tokio::time::sleep_until(until) => break,
                        () = b.moved.notified() => {
                            // Events come in bursts: one look for each.
                            tokio::time::sleep(Duration::from_millis(120)).await;
                            _ = tokio::time::timeout(Duration::ZERO, b.moved.notified()).await;
                            break;
                        }
                        () = changed.notified() => {
                            tokio::time::sleep(Duration::from_millis(80)).await;
                            b.say(Event::Live(Box::new(b.live.view()), b.live.me().map(Box::new)));
                            b.say(Event::Players);
                        }
                    }
                }
            }
        });
    }

    /// Friends you watch: coming online or finishing a match is worth a notification. Quiet in lightweight mode.
    fn keep_friends(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(20)).await;
                let Some(b) = b.upgrade() else { return };
                if !b.is_lite() {
                    b.social.news().await.into_iter().for_each(|m| b.say(Event::Tell("Friend".into(), m)));
                }
            }
        });
    }

    /// Your finished matches (`warehouse/`), kept up without opening the MMR screen. Lightweight mode puts it off.
    fn keep_history(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        self.rt.spawn(async move {
            let mut last = Instant::now();
            loop {
                tokio::time::sleep(Duration::from_secs(20)).await;
                let Some(b) = b.upgrade() else { return };
                let due = last.elapsed() > Duration::from_secs(15 * 60) || b.new_match.load(Relaxed);
                if due && !b.holds("your match history") {
                    b.new_match.store(false, Relaxed);
                    last = Instant::now();
                    b.career.store_matches().await;
                }
            }
        });
    }

    /// Clips that an earlier run left waiting for Riot's details, once somebody is signed in.
    fn check_old_clips(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let Some(b) = b.upgrade() else { return };
                if b.session.snapshot().puuid.is_some() {
                    return b.highlights.catch_up().await;
                }
            }
        });
    }

    /// A game just ended. A minute and a half later its details are there, after two Riot has counted it.
    fn match_ended(self: &Arc<Self>) {
        // What was read before is from before this match.
        if let Some(me) = self.session.snapshot().puuid {
            self.players.forget(&me);
        }
        let (b, ended) = (Arc::downgrade(self), self.highlights.last_match());
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(90)).await;
            if let Some(b) = b.upgrade() {
                b.new_match.store(true, Relaxed);
                b.say(Event::MatchOver);
                if let Some(id) = ended {
                    let clips = b.highlights.clone();
                    b.rt.spawn(async move { clips.check(&id).await });
                }
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
            let Some(b) = b.upgrade() else { return };
            if let Some(me) = b.session.snapshot().puuid {
                match b.mastery.refresh(&me).await {
                    Ok(()) => b.say(Event::Mastery),
                    Err(e) => log::warn!("mastery after a match: {e}"),
                }
            }
        });
    }

    /// The saved catalog, then a newer one when there is reason to look: at the start, and every six hours after that.
    fn keep_catalog(self: &Arc<Self>) {
        let b = Arc::downgrade(self);
        self.rt.spawn(async move {
            // The Riot side starts once names are known, or a moment later when they have to be downloaded first.
            if let Some(b) = b.upgrade() {
                let me = b.clone();
                let saved = tokio::task::spawn_blocking(move || me.catalogs.saved()).await.unwrap_or_default();
                if !saved.skins.is_empty() {
                    b.adopt(saved).await;
                }
                b.watch();
            }
            let mut start = true;
            loop {
                let Some(b) = b.upgrade() else { return };
                let none = b.known().skins.is_empty();
                // Only the first look may happen while Valorant runs.
                if start || none || !b.holds("the look for game updates") {
                    match b.catalogs.update(false).await {
                        Ok(Some(c)) => {
                            b.adopt(c).await;
                            b.refresh_shop();
                        }
                        Ok(None) => {}
                        Err(e) => {
                            log::warn!("catalog: {e}");
                            if none {
                                b.say(Event::Catalog(
                                    Arc::new(Catalog { status: CatalogStatus::Error, error: Some(format!("{e}. Awesome Valorant tries again in a minute.")), ..Default::default() }),
                                    Arc::default(),
                                ));
                            }
                        }
                    }
                }
                start = false;
                let wait = if b.known().skins.is_empty() { 60 } else { 30 * 60 };
                drop(b);
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
        });
    }

    /// Cache usage for Settings; `clear` first empties one category, or "all".
    pub fn cache(self: &Arc<Self>, clear: Option<String>) -> tokio::task::JoinHandle<CacheStats> {
        let b = self.clone();
        self.rt.spawn_blocking(move || {
            let is = |n: &str| clear.as_deref().is_some_and(|c| c == "all" || c == n);
            if is("Videos") {
                b.clips.stop();
            }
            if is("Store") {
                b.stores.clear();
            }
            if is("Players") {
                b.players.clear_known();
            }
            b.index.info(clear.as_deref())
        })
    }

    /// Quitting: unfinished clips take their files with them, and the index is saved.
    pub fn close(&self) {
        // First: a native desktop matters more than anything saved below.
        self.pc.stop();
        self.highlights.stop();
        self.settings.flush();
        self.clips.stop();
        self.players.save_known();
        self.index.flush();
        self.archive.save();
        self.watch.save();
        _ = self.vault.snapshot(Reason::Quit);
    }

    /// Nobody is signed in: the last account's store and collection, from disk, until Riot answers.
    async fn show_saved(self: &Arc<Self>) {
        // An account whose sign-in was removed isn't shown again: `forget` took it out.
        let last = self.last.lock().unwrap().clone();
        let pinned = (self.settings.text("accountMode").as_deref() == Some("pinned")).then(|| self.accounts.list().into_iter().find(|a| a.active)).flatten();
        let who = match pinned {
            Some(a) if a.puuid.is_some() => Some(LastAccount { puuid: a.puuid.unwrap_or_default(), label: a.name.map(|n| format!("{n}#{}", a.tag.unwrap_or_default())), region: None }),
            _ => last,
        };
        let puuid = who.as_ref().map(|w| w.puuid.clone());
        self.say(Event::Last(who));
        self.show_account(puuid.as_deref()).await;
    }

    /// What is known about an account from before, at once; never the previous account's.
    async fn show_account(self: &Arc<Self>, puuid: Option<&str>) {
        let generation = self.session.generation();
        let signed_in = self.session.snapshot().puuid;
        if (puuid.is_some() && self.shop.lock().unwrap().puuid.as_deref() == puuid) || (signed_in.is_some() && signed_in.as_deref() != puuid) {
            return;
        }
        let v = puuid.and_then(|p| self.stores.get(p)).unwrap_or_default();
        *self.shop.lock().unwrap() = v.clone();
        self.say(Event::Shop(Box::new(v)));
        let Some(p) = puuid.map(str::to_owned) else { return };
        let b = self.clone();
        let saved = tokio::task::spawn_blocking(move || b.views.get::<Owned>("Collection", &p)).await.ok().flatten();
        if let Some(o) = saved.filter(|_| self.session.generation() == generation) {
            self.say(Event::Owned(o, true));
        }
    }

    fn remember(&self, s: &SessionState) {
        let Some(puuid) = s.puuid.clone() else { return };
        let mut last = self.last.lock().unwrap();
        let before = last.as_ref().filter(|l| l.puuid == puuid);
        let now = LastAccount { label: s.label.clone().or_else(|| before.and_then(|l| l.label.clone())), region: s.region.clone(), puuid };
        if last.as_ref() != Some(&now) {
            LastAccount::save(&self.config.data.join("last-account.json"), Some(&now));
            *last = Some(now);
        }
    }

    /// Its sign-in was removed: not shown again unless somebody signs in to it.
    pub fn forget(&self, puuid: &str) {
        let mut last = self.last.lock().unwrap();
        if last.as_ref().is_some_and(|l| l.puuid == puuid) {
            *last = None;
            LastAccount::save(&self.config.data.join("last-account.json"), None);
        }
    }

    /// What a screen showed last time, for the account on screen. `group`: where Settings counts it.
    pub async fn saved_view<T: serde::de::DeserializeOwned + Send + 'static>(self: &Arc<Self>, group: &'static str, name: &str) -> Option<T> {
        let who = self.session.snapshot().puuid.or_else(|| self.last.lock().unwrap().as_ref().map(|l| l.puuid.clone()))?;
        let (b, key) = (self.clone(), format!("{name}:{who}"));
        tokio::task::spawn_blocking(move || b.views.get::<T>(group, &key)).await.ok().flatten()
    }

    pub async fn keep_view<T: Serialize + Send + 'static>(self: &Arc<Self>, group: &'static str, name: &str, who: String, v: T) {
        let (b, key) = (self.clone(), format!("{name}:{who}"));
        _ = tokio::task::spawn_blocking(move || b.views.keep(group, &key, &v)).await;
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
            let (mut known, mut failed_at) = (None, None::<Instant>);
            // The Riot Client says who is playing within a moment. Without it, or when it takes long, the last account is
            // shown straight away.
            if let Some(b) = b.upgrade() {
                let wait = if b.session.client_file().exists() && b.settings.text("accountMode").as_deref() != Some("pinned") { 1500 } else { 0 };
                b.rt.spawn({
                    let b = b.clone();
                    async move {
                        tokio::time::sleep(Duration::from_millis(wait)).await;
                        if b.session.snapshot().puuid.is_none() {
                            b.show_saved().await;
                        }
                    }
                });
            }
            loop {
                let Some(b) = b.upgrade() else { return };
                let trouble = b.session.ensure().await.err().map(|w| SharedString::from(w.0));
                let s = b.session.snapshot();
                b.apply_lite();
                b.say(Event::Session(s.clone(), trouble.clone()));
                if trouble.is_none() {
                    b.remember(&s);
                    s.version.iter().for_each(|v| b.game_version(v));
                }
                let ends = b.shop.lock().unwrap().daily_ends_at;
                let rotated = ends.is_some_and(|e| b.time.wall_ms() > e + 60_000) && failed_at.is_none();
                let retry = failed_at.is_some_and(|t| t.elapsed() > Duration::from_secs(60));
                // Something in it has no name yet: valorant-api.com may know it by now. And at least once an hour.
                let due = {
                    let shop = b.shop.lock().unwrap();
                    let wait = if shop.is_pending() || shop.bundles.iter().flatten().any(|x| !b.bundles.lock().unwrap().contains_key(&x.id)) { 30 } else { 60 };
                    shop.status == ShopStatus::Done && shop.cached != Some(true) && shop.fetched_at.is_some_and(|t| sv_core::time::age(b.time.wall_ms(), t) > wait * 60_000)
                };
                if known != Some(s.generation) || (trouble.is_none() && (rotated || retry || due)) {
                    let switched = known.is_some_and(|k| k != s.generation);
                    known = Some(s.generation);
                    if s.puuid.is_some() {
                        b.show_account(s.puuid.as_deref()).await;
                    } else if switched {
                        b.show_saved().await;
                    }
                    if let Some(p) = s.puuid.filter(|_| trouble.is_none()) {
                        b.val.on_account_active(&p);
                        let (shop, _) = tokio::join!(b.load_shop(&p), b.load_owned(&p));
                        failed_at = (!shop).then(Instant::now);
                    }
                }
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
        let before = Some(self.shop.lock().unwrap().clone()).filter(|s| s.puuid.as_deref() == Some(puuid)).or_else(|| self.stores.get(puuid)).unwrap_or_default();
        self.say(Event::Shop(Box::new(ShopView { status: ShopStatus::Loading, error: None, ..before.clone() })));
        let (sf, wallet) = tokio::join!(self.session.storefront(puuid), self.session.wallet(puuid));
        // Never put one account's store under another.
        if self.session.generation() != generation {
            return true;
        }
        let now = self.time.wall_ms();
        let wallet = wallet.inspect_err(|e| log::warn!("wallet failed: {e}")).ok();
        let raw = sf.as_ref().ok().map(|s| s.0.clone());
        let view = match sf {
            Ok((sf, source)) => {
                let v = view_of(parse_storefront(&sf, &SkinLookup::new(&self.known(), &self.henrik.names()), now), wallet.as_ref().and_then(parse_wallet), source, puuid, now);
                self.stores.check(puuid, &v, wallet.as_ref().is_some_and(has_balance)).map(|()| v).map_err(str::to_owned)
            }
            Err(e) => {
                log::warn!("store refresh failed: {e}");
                Err(match &e {
                    RiotError::Http(status) => store_error_text(Some(*status), ""),
                    RiotError::NoAnswer(_) => store_error_text(None, ""),
                    RiotError::Garbled => sv_core::career::plain(&e),
                    e => store_error_text(None, &e.to_string()),
                })
            }
        };
        let ok = view.is_ok();
        if let Err(e) = &view {
            // The minute-by-minute retries of one outage say so once.
            if self.told.lock().unwrap().replace(e.clone()).as_ref() != Some(e) {
                self.toast(Level::Error, e.clone());
            }
        } else {
            *self.told.lock().unwrap() = None;
        }
        let mut view = view.unwrap_or_else(|e| ShopView { status: ShopStatus::Error, error: Some(e), cached: Some(!before.daily.is_empty()), ..before });
        for b in view.bundles.iter_mut().flatten() {
            if let Some(k) = self.bundles.lock().unwrap().get(&b.id).cloned() {
                (b.name, b.icon) = k;
            } else if ok {
                // Not on valorant-api.com yet: named after what its skins share.
                let names: Vec<&str> = b.items.iter().map(|i| i.name.as_str()).filter(|n| *n != NEW_SKIN).collect();
                if let Some(n) = shared_name_prefix(&names) {
                    b.name = n;
                }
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
            self.val.on_shop(view.clone(), puuid);
            if let Some(sf) = &raw {
                let label = self
                    .session
                    .snapshot()
                    .label
                    .or_else(|| self.players.name(puuid).map(|(n, t)| format!("{n}#{t}")))
                    .or_else(|| self.last.lock().unwrap().as_ref().filter(|l| l.puuid == puuid)?.label.clone());
                self.archive_store(sf, puuid, &label.unwrap_or_default(), &view, false);
            }
            // Less VP than a moment ago: something was bought.
            if before.cached != Some(true) && before.wallet.zip(view.wallet).is_some_and(|(a, b)| b.vp != a.vp) {
                self.load_owned(puuid).await;
            }
            // Last: with its bundles' names.
            if let Some(b) = self.me.upgrade() {
                // A bundle newer than the catalog: on screen as "New skin", and looked up right away. (Without any catalog
                // the first one is already on its way.)
                if view.is_pending() {
                    let b = b.clone();
                    self.rt.spawn(async move {
                        let newer = async {
                            let c = if b.known().skins.is_empty() { None } else { b.catalogs.learn().await };
                            let found = c.is_some();
                            if let Some(c) = c {
                                b.adopt(c).await;
                            }
                            found
                        };
                        let (found, named) = tokio::join!(newer, b.henrik.learn_names());
                        if found || named {
                            b.refresh_shop();
                        }
                    });
                }
                _ = tokio::task::spawn_blocking(move || b.stores.keep(&view)).await;
            }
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

    /// Says whether Riot answered.
    async fn load_owned(&self, puuid: &str) -> bool {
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
            return false;
        }
        let mut o = Owned { at: self.time.wall_ms(), ..Default::default() };
        let mut failed = 0;
        for ((t, kind), res) in TYPES.into_iter().zip(got) {
            let Ok(json) = res else {
                failed += 1;
                continue;
            };
            let items = parse_owned_items(&json, t).0;
            if kind == Some(ExtraKind::Buddy) {
                for i in &items {
                    o.copies.entry(i.item_id.clone()).or_default().extend(i.instance_id.as_ref().map(|c| c.to_lowercase()));
                }
            }
            let ids = items.into_iter().map(|i| i.item_id).collect();
            match kind {
                Some(k) => _ = o.extras.insert(k, ids),
                None if t == item_types::SKINS => o.sets.levels = ids,
                None => o.sets.chromas = ids,
            }
        }
        if failed == TYPES.len() {
            self.say(Event::OwnedFailed("Riot didn’t say what you own. Try Refresh in a moment.".into()));
            return false;
        }
        self.say(Event::Owned(o.clone(), false));
        // Only a whole answer is worth keeping.
        if let Some(b) = self.me.upgrade().filter(|_| failed == 0 && !o.sets.levels.is_empty()) {
            let key = puuid.to_owned();
            _ = tokio::task::spawn_blocking(move || b.views.keep("Collection", &key, &o)).await;
        }
        failed == 0
    }

    /// The mock's own controls: Settings › General shows them on mock runs.
    pub fn ask(self: &Arc<Self>, url: String) {
        let b = self.clone();
        self.rt.spawn(async move { _ = b.http.send(Request::get(url)).await });
    }

    pub fn check_now(&self) {
        self.recheck.notify_one();
    }

    pub fn refresh_shop(self: &Arc<Self>) {
        self.for_me(|b, p| async move {
            b.load_shop(&p).await;
        });
    }

    /// Settings › General: your profile, missions, loadout, store and collection from Riot, now. How many of the five came.
    pub fn refresh_all(self: &Arc<Self>) -> tokio::task::JoinHandle<Result<usize, String>> {
        let b = self.clone();
        self.rt.spawn(async move {
            let who = b.session.snapshot().puuid.ok_or("Reconnect to refresh.")?;
            let queue = sv_shared::career::career_queue(b.settings.text("historyQueue").as_deref());
            let missions = async {
                let (p, v) = b.progression.read().await.ok()?;
                b.keep_view("Missions", "missions", p, v).await;
                Some(())
            };
            let loadout = async {
                let (p, v) = b.loadout.read().await.ok()?;
                b.keep_view("Collection", "loadout", p, v).await;
                Some(())
            };
            let (profile, missions, loadout, store, owned) = tokio::join!(b.career.open(&who, &queue, |_| {}), missions, loadout, b.load_shop(&who), b.load_owned(&who));
            if b.session.snapshot().puuid.as_ref() != Some(&who) {
                return Err("Account changed.".into());
            }
            Ok([profile.is_ok(), missions.is_some(), loadout.is_some(), store, owned].into_iter().filter(|x| *x).count())
        })
    }

    pub fn refresh_owned(self: &Arc<Self>) {
        self.for_me(|b, p| async move { _ = b.load_owned(&p).await });
    }

    fn for_me<F: Future<Output = ()> + Send + 'static>(self: &Arc<Self>, job: impl FnOnce(Arc<Self>, String) -> F) {
        if let Some(p) = self.session.snapshot().puuid {
            self.rt.spawn(job(self.clone(), p));
        }
    }
}

/// Lightweight mode (`shared/perf.ts`): by itself while Valorant runs, unless Settings say otherwise.
fn is_lite(settings: &SettingsFile, session: &Session, quiet: &AtomicBool) -> bool {
    if quiet.load(Relaxed) {
        return true;
    }
    match settings.text("perfMode").as_deref() {
        Some("always") => true,
        Some("normal") => false,
        _ => session.snapshot().valorant_running,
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
    pub bundles: Arc<Vec<ArchivedBundle>>,
    pub days: Arc<Vec<ShopDay>>,
    /// Skins the account on screen watches for.
    pub watch: Arc<std::collections::HashSet<String>>,
    /// Goes up when purchases changed.
    pub spending: u64,
    /// Goes up when a match added to the saved mastery.
    pub mastery: u64,
    /// Goes up after every match.
    pub matches: u64,
    /// Goes up when a clip came, went or changed, or the recorder did.
    pub clips: u64,
    pub live: Arc<Live>,
    pub me: Option<Box<Row>>,
    /// Whose saved store and collection are shown while nobody is signed in.
    last: Option<LastAccount>,
    pub session: Option<SessionState>,
    pub trouble: Option<SharedString>,
    pub accounts: Vec<AccountInfo>,
    /// Who has to sign in again; asked once.
    pub expired: Option<String>,
    pub val: ValWebStatus,
    /// Lightweight mode is on.
    pub lite: bool,
    /// The tip about a backup is on screen.
    pub vault_tip: bool,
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

/// The price list that ships with the app, under what the wiki said for this game version.
fn price_list(b: &Backend) -> PriceList {
    b.wiki.over(&serde_json::from_slice(&assets::data("data/skin-prices.json")).unwrap_or_default())
}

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
        let list = price_list(&backend);
        Model {
            seen: load_prices(&backend),
            accounts: backend.accounts.list(),
            expired: None,
            val: backend.val.status(),
            catalog: Arc::default(),
            skin_at: Arc::default(),
            prices: Arc::default(),
            owned: None,
            owned_error: None,
            shop: ShopView::default(),
            bundles: Arc::default(),
            days: Arc::default(),
            watch: Arc::default(),
            spending: 0,
            mastery: 0,
            matches: 0,
            clips: 0,
            live: Arc::default(),
            me: None,
            last: None,
            session: None,
            trouble: None,
            lite: false,
            vault_tip: false,
            toasts: Vec::new(),
            next_toast: 0,
            list,
            backend,
            _events,
        }
    });
    cx.set_global(AppModel(model.clone()));
    cx.on_app_quit({
        let model = model.clone();
        move |cx| {
            crate::remember_place(cx);
            let b = model.read(cx).backend.clone();
            b.close();
            crate::updates::at_quit(&b);
            async {}
        }
    })
    .detach();
    // The catalog is 3.7 MB of JSON: read beside the first frame, not before it.
    let backend = model.read(cx).backend.clone();
    backend.keep_catalog();
    backend.keep_index();
    backend.keep_live();
    backend.keep_events();
    backend.keep_others();
    backend.keep_friends();
    backend.keep_history();
    backend.check_old_clips();
    backend.keep_vault();
    backend.show_archive();
    model
}

impl Model {
    fn price(&mut self) {
        let offers = self.backend.henrik.prices(&self.catalog.skins);
        self.prices = Arc::new(build_price_map(&self.catalog.skins, &self.catalog.weapons, &self.seen, &offers, &self.list));
    }

    fn on_event(&mut self, e: Event, cx: &mut Context<Self>) {
        match e {
            Event::Session(s, trouble) => {
                if self.session.as_ref() == Some(&s) && self.trouble == trouble {
                    return;
                }
                // Another account; the saved view of the same one stays while it signs in.
                let shown = self.session.as_ref().and_then(|s| s.puuid.as_ref()).or(self.last.as_ref().map(|l| &l.puuid));
                if s.puuid.is_some() && s.puuid.as_ref() != shown {
                    self.owned = None;
                }
                self.session = Some(s);
                self.trouble = trouble;
                self.read_watch();
            }
            Event::Shop(v) => {
                self.shop = *v;
                if self.shop.status == ShopStatus::Done && self.shop.cached != Some(true) && record_prices(&mut self.seen, &self.shop, self.backend.time.wall_ms()) {
                    self.price();
                    let (file, seen) = (self.backend.config.data.join("prices.json"), json!({ "v": 1, "prices": self.seen }));
                    self.backend.rt.spawn_blocking(move || files::write_json(&file, &seen));
                }
            }
            // A saved answer never replaces a newer one.
            Event::Owned(o, saved) => {
                if !saved || self.owned.is_none() {
                    self.owned = Some(Arc::new(o));
                }
                self.owned_error = None;
            }
            Event::OwnedFailed(e) => self.owned_error = Some(e),
            Event::Last(l) => {
                if self.last != l {
                    self.owned = None;
                }
                self.last = l;
                self.read_watch();
            }
            Event::Archive(b, d) => (self.bundles, self.days) = (Arc::new(b), Arc::new(d)),
            Event::Spending => self.spending += 1,
            Event::Mastery => self.mastery += 1,
            Event::MatchOver => self.matches += 1,
            Event::Clips => self.clips += 1,
            Event::Pc | Event::Network | Event::Update | Event::Instant => {}
            Event::Lite(on) => {
                self.lite = on;
                cx.set_reduce_motion(on);
            }
            Event::VaultTip => self.vault_tip = true,
            Event::Tell(title, text) => {
                if self.backend.settings.bool("notifications", true) {
                    log::info!("notification: {title}: {text}");
                    crate::tray::tell(&title, &text);
                }
                // In the app too: Windows may be told to keep quiet.
                return self.toast(Level::Info, format!("{title}: {text}").into(), cx);
            }
            Event::Catalog(c, at) => {
                self.catalog = c;
                self.skin_at = at;
                self.price();
            }
            Event::Prices => {
                self.list = price_list(&self.backend);
                self.price();
            }
            Event::Live(l, me) => {
                if *self.live == *l && self.me == me {
                    return;
                }
                self.live = Arc::new(*l);
                self.me = me;
            }
            Event::Players => {}
            Event::Expired(label) => {
                self.backend.say(Event::Tell("Sign-in needed".into(), format!("Riot asked {label} to log in again. Your account and its data are kept.")));
                self.expired = Some(label);
            }
            Event::Accounts => self.accounts = self.backend.accounts.list(),
            Event::Val => self.val = self.backend.val.status(),
            Event::Toast(level, text) => return self.toast(level, text, cx),
        }
        cx.notify();
    }

    fn read_watch(&mut self) {
        self.watch = Arc::new(self.backend.watch.ids(self.whose().as_deref()).into_iter().collect());
    }

    pub fn toggle_watch(&mut self, skin: &str, cx: &mut Context<Self>) {
        match self.whose() {
            Some(p) => self.backend.toggle_watch(&p, skin),
            None => return self.toast(Level::Warn, "Start the Riot Client or sign in first: every account has its own watchlist.".into(), cx),
        }
        self.read_watch();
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

    /// The account on screen: signed in, or the last one while nobody is.
    pub fn whose(&self) -> Option<String> {
        self.session.as_ref().and_then(|s| s.puuid.clone()).or_else(|| self.last.as_ref().map(|l| l.puuid.clone()))
    }

    pub fn is_connected(&self) -> bool {
        self.trouble.is_none() && self.session.as_ref().is_some_and(|s| s.puuid.is_some())
    }

    /// The Riot ID on the connection pill: a saved sign-in knows its own.
    pub fn account_name(&self) -> Option<String> {
        let s = self.session.as_ref()?;
        if s.puuid.is_none() {
            return self.last.as_ref()?.label.clone();
        }
        let saved = self.accounts.iter().find(|a| a.puuid.is_some() && a.puuid == s.puuid);
        let known = || self.backend.players.name(s.puuid.as_ref()?).map(|(n, t)| format!("{n}#{t}"));
        s.label.clone().or_else(known).or_else(|| Some(format!("{}#{}", saved?.name.as_deref()?, saved?.tag.as_deref().unwrap_or_default())))
    }

    pub fn source(&self) -> TokenSource {
        self.session.as_ref().map_or(TokenSource::None, |s| s.source)
    }
}

#[cfg(test)]
mod tests {
    use super::SettingsFile;
    use serde_json::{Value, json};

    #[test]
    fn a_locked_settings_file_is_never_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("av-settings-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("settings.json");
        std::fs::write(&f, r#"{"closeToTray":false,"liveDensity":"compact"}"#).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        let s = SettingsFile::load(f.clone());
        s.set("notifications", json!(false));
        s.flush();
        drop(held);
        // The next change finds it free again: the file's own values are back, with both changes on top.
        s.set("liveDensity", json!("detailed"));
        s.flush();
        assert_eq!((s.bool("closeToTray", true), s.bool("notifications", true), s.text("liveDensity").as_deref()), (false, false, Some("detailed")));
        let on_disk: Value = sv_core::files::read_json(&f).ok().unwrap();
        assert_eq!((&on_disk["closeToTray"], &on_disk["notifications"], &on_disk["liveDensity"]), (&json!(false), &json!(false), &json!("detailed")));
        std::fs::remove_dir_all(d).unwrap();
    }
}
