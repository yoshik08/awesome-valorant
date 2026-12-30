//! `core/services/offers.ts` and `contentNames.ts`: skin prices and new skins' names from the HenrikDev API (unofficial,
//! third party), with your own key.
//!
//! The key is a secret. It goes to HenrikDev as a header and nowhere else, the log included.

use crate::disk_cache::DiskCache;
use crate::http::{Http, Request};
use crate::time::Time;
use crate::{diary, files};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use sv_shared::content_names::{self, ContentNames};
use sv_shared::offers::{Offers, coverage};
use sv_shared::pricing::OfferPrices;
use sv_shared::types::{Catalog, CatalogSkin};

pub const HENRIK: &str = "https://api.henrikdev.xyz";
const DAY: i64 = 24 * 60 * 60_000;
/// The list of names is large: not more often than this, however long a skin stays unknown.
const REFUSED_FOR: i64 = 30 * 60_000;
const NAMES_EVERY: i64 = 15 * 60_000;

/// The two addresses the list of offers has had. The one that answered last is asked first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Api {
    #[default]
    V1,
    V2,
}

/// `offers.json`
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedOffers {
    v: u8,
    /// The game version the list is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    fetched_at: i64,
    api: Api,
    offers: Offers,
}

/// `content-names.json`
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedNames {
    v: u8,
    fetched_at: i64,
    names: ContentNames,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    NoKey,
    Asking,
    Ok,
    BadKey,
    /// HenrikDev says Riot took the list away.
    Removed,
    TooOften,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub fetched_at: Option<i64>,
    /// How many skins that are for sale have a price in the list, and how many there are.
    pub priced: Option<(usize, usize)>,
}

#[derive(Default)]
struct Inner {
    status: Status,
    offers: Option<SavedOffers>,
    /// What the last look was made with; none before the first.
    key: Option<String>,
    names: Arc<ContentNames>,
    refused_at: i64,
    names_asked: i64,
}

pub struct Henrik {
    http: Arc<dyn Http>,
    time: Arc<dyn Time>,
    base: String,
    /// Settings: `henrikKey`.
    key: Box<dyn Fn() -> String + Send + Sync>,
    changed: Box<dyn Fn() + Send + Sync>,
    data: PathBuf,
    index: Arc<DiskCache>,
    inner: Mutex<Inner>,
    one: tokio::sync::Mutex<()>,
}

impl Henrik {
    /// `data`: where `offers.json` and `content-names.json` are. Blocking.
    pub fn load(
        data: PathBuf,
        index: Arc<DiskCache>,
        base: String,
        http: Arc<dyn Http>,
        time: Arc<dyn Time>,
        key: Box<dyn Fn() -> String + Send + Sync>,
        changed: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        fn saved<T: DeserializeOwned>(f: PathBuf) -> Option<T> {
            files::read_json(&f).ok()
        }
        let offers = saved::<SavedOffers>(data.join("offers.json")).filter(|o| o.v == 1 && !o.offers.is_empty());
        let names = saved::<SavedNames>(data.join("content-names.json")).filter(|n| n.v == 1).map(|n| n.names).unwrap_or_default();
        let inner = Inner { status: Status { fetched_at: offers.as_ref().map(|o| o.fetched_at), ..Default::default() }, offers, names: Arc::new(names), ..Default::default() };
        Self { http, time, base, key, changed, data, index, inner: Mutex::new(inner), one: Default::default() }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Status {
        self.inner().status.clone()
    }

    pub fn prices(&self, skins: &[CatalogSkin]) -> OfferPrices {
        self.inner().offers.as_ref().map(|o| OfferPrices { by_skin: o.offers.by_skin(skins), loaded: true }).unwrap_or_default()
    }

    /// Names of skins valorant-api.com may not know yet, by the ids a store offer has.
    pub fn names(&self) -> Arc<ContentNames> {
        self.inner().names.clone()
    }

    fn put(&self, state: State, priced: Option<(usize, usize)>) {
        let mut i = self.inner();
        i.status = Status { state, fetched_at: i.offers.as_ref().map(|o| o.fetched_at), priced };
        drop(i);
        (self.changed)();
    }

    fn get(&self, path: &str, key: &str, seconds: u64) -> Request {
        Request::get(format!("{}{path}", self.base)).header("Authorization", key).header("User-Agent", "AwesomeValorant").timeout(Duration::from_secs(seconds))
    }

    async fn save(&self, name: &str, v: impl Serialize + Send + 'static) {
        let (file, index) = (self.data.join(name), self.index.clone());
        _ = tokio::task::spawn_blocking(move || index.write_json(&file, &v)).await;
    }

    /// Asks again for another key, another game version, a list that is a day old, or when told to. Otherwise the saved
    /// one is good, and it stays when nothing better comes: an exact price from an older list is still exact.
    pub async fn refresh(&self, catalog: &Catalog, force: bool) {
        let _one = self.one.lock().await;
        let key = (self.key)().trim().to_owned();
        let (another, saved, before) = {
            let mut i = self.inner();
            let was = i.key.replace(key.clone());
            (was.is_some_and(|w| w != key), i.offers.clone(), i.status.priced)
        };
        if key.is_empty() {
            return self.put(State::NoKey, None);
        }
        let covered = |o: &Offers| {
            let c = coverage(&catalog.skins, &o.by_skin(&catalog.skins));
            if !catalog.skins.is_empty() {
                let names = c.missing.iter().take(40).map(String::as_str).collect::<Vec<_>>().join(", ");
                log::info!("offers: {} of {} skins for sale have a price; without one: {names}{}", c.priced, c.total, if c.missing.len() > 40 { ", …" } else { "" });
                diary::keep("offersCoverage", self.time.wall_ms(), &json!({ "total": c.total, "priced": c.priced, "missing": c.missing }));
            }
            (!catalog.skins.is_empty()).then_some((c.priced, c.total))
        };
        let now = self.time.wall_ms();
        if let Some(o) = saved.as_ref().filter(|o| !force && !another && o.version == catalog.version && crate::time::age(now, o.fetched_at) < DAY) {
            return self.put(State::Ok, covered(&o.offers));
        }
        // It said no a moment ago: a new catalog or another start of the page is no reason to ask again.
        if !force && !another && crate::time::age(now, self.inner().refused_at) < REFUSED_FOR {
            return;
        }
        self.put(State::Asking, before);
        let mut last = State::Failed;
        for api in if saved.is_some_and(|o| o.api == Api::V2) { [Api::V2, Api::V1] } else { [Api::V1, Api::V2] } {
            let (path, name) = if api == Api::V1 { ("/valorant/v1/store-offers", "henrikOffers:v1") } else { ("/valorant/v2/store-offers", "henrikOffers:v2") };
            let r = match self.http.send(self.get(path, &key, 20)).await {
                Ok(r) => r,
                Err(e) => {
                    log::warn!("offers: {e}");
                    last = State::Failed;
                    continue;
                }
            };
            let body = r.json();
            diary::keep(name, self.time.wall_ms(), &json!({ "status": r.status, "body": body }));
            last = match r.status {
                200 => match Offers::read(&body) {
                    Some(offers) => {
                        log::info!("offers: {} skins from HenrikDev", offers.len());
                        let o = SavedOffers { v: 1, version: catalog.version.clone(), fetched_at: self.time.wall_ms(), api, offers };
                        let priced = covered(&o.offers);
                        self.inner().offers = Some(o.clone());
                        self.save("offers.json", o).await;
                        return self.put(State::Ok, priced);
                    }
                    None => State::Failed,
                },
                // One key for both addresses.
                401 | 403 => State::BadKey,
                429 => State::TooOften,
                404 if String::from_utf8_lossy(&r.body).to_lowercase().contains("removed") => State::Removed,
                _ => State::Failed,
            };
            log::warn!("offers: HTTP {}, {last:?}", r.status);
            if matches!(last, State::BadKey | State::TooOften) {
                break;
            }
        }
        self.inner().refused_at = self.time.wall_ms();
        self.put(last, None);
    }

    /// Another key: the next look for names may be right away.
    pub fn key_changed(&self) {
        self.inner().names_asked = 0;
    }

    /// The store has a skin nobody knows: whether Riot's own list taught us names we didn't have.
    pub async fn learn_names(&self) -> bool {
        let key = (self.key)().trim().to_owned();
        let now = self.time.wall_ms();
        {
            let mut i = self.inner();
            if key.is_empty() || crate::time::age(now, i.names_asked) < NAMES_EVERY {
                return false;
            }
            i.names_asked = now;
        }
        let names = match self.http.send(self.get("/valorant/v1/content?locale=en-US", &key, 30)).await {
            Ok(r) if r.status == 200 => content_names::read(&r.json()),
            r => {
                log::warn!("names of new skins: {}", r.map_or_else(|e| e.to_string(), |r| format!("HTTP {}", r.status)));
                return false;
            }
        };
        if names.is_empty() {
            log::warn!("names of new skins: none in the answer");
            return false;
        }
        log::info!("names of new skins: {} ids from HenrikDev", names.len());
        let more = {
            let mut i = self.inner();
            let more = names.len() > i.names.len();
            i.names = Arc::new(names.clone());
            more
        };
        self.save("content-names.json", SavedNames { v: 1, fetched_at: now, names }).await;
        more
    }
}

/// The answers of `mock/server.ts`, and the rules in `offers.ts` and `contentNames.ts`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{NoAnswer, Response};
    use crate::testing::TempDir;
    use crate::time::test::TestTime;
    use futures::future::{BoxFuture, FutureExt};
    use sv_shared::types::CatalogLevel;

    #[derive(Default)]
    struct Server {
        /// Status and body for `v1`, `v2` and the names.
        says: Mutex<[(u16, serde_json::Value); 3]>,
        asked: Mutex<Vec<String>>,
    }
    impl Http for Server {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            assert_eq!(r.headers.iter().find(|h| h.0 == "Authorization").map(|h| h.1.as_str()), Some("HDEV-key"));
            assert!(!r.url.contains("HDEV"));
            let which = if r.url.contains("/content?") { 2 } else { usize::from(r.url.contains("/v2/")) };
            self.asked.lock().unwrap().push(["v1", "v2", "names"][which].into());
            let (status, body) = self.says.lock().unwrap()[which].clone();
            futures::future::ready(if status == 0 { Err(NoAnswer::Connect) } else { Ok(Response { status, body: body.to_string().into_bytes(), ..Default::default() }) }).boxed()
        }
    }
    impl Server {
        fn asks(&self) -> Vec<String> {
            std::mem::take(&mut *self.asked.lock().unwrap())
        }
        fn say(&self, which: usize, status: u16, body: serde_json::Value) {
            self.says.lock().unwrap()[which] = (status, body);
        }
    }

    fn flat(vp: i64) -> serde_json::Value {
        json!({ "data": [{ "offer_id": "a-l1", "cost": vp, "type": "skin_level" }] })
    }

    fn catalog(version: &str) -> Catalog {
        let skin = |id: &str| CatalogSkin { id: id.into(), name: id.into(), levels: vec![CatalogLevel { id: format!("{id}-l1"), ..Default::default() }], ..Default::default() };
        Catalog { version: Some(version.into()), skins: vec![skin("a"), skin("b")], ..Default::default() }
    }

    fn open(d: &TempDir, server: &Arc<Server>, time: &Arc<TestTime>, key: &Arc<Mutex<&'static str>>) -> Henrik {
        let key = key.clone();
        let index = DiskCache::load(d.path().into(), time.clone(), || 512);
        Henrik::load(d.path().into(), index, "http://mock/henrik".into(), server.clone(), time.clone(), Box::new(move || key.lock().unwrap().to_string()), Box::new(|| {}))
    }

    #[tokio::test]
    async fn asks_once_a_day_or_for_a_new_game_version_and_not_at_every_start() {
        let (d, server, time, key) = (TempDir::new("offers"), Arc::new(Server::default()), TestTime::new("a"), Arc::new(Mutex::new("HDEV-key")));
        server.say(0, 200, flat(1775));
        let h = open(&d, &server, &time, &key);
        assert_eq!((h.status().state, h.prices(&catalog("1").skins).loaded), (State::NoKey, false));
        h.refresh(&catalog("1"), false).await;
        assert_eq!((server.asks(), h.status().state, h.status().priced), (vec!["v1".to_owned()], State::Ok, Some((1, 2))));
        assert_eq!(h.prices(&catalog("1").skins).by_skin["a"], 1775);
        // The next start: the saved list, without asking. Your own click asks.
        let h = open(&d, &server, &time, &key);
        h.refresh(&catalog("1"), false).await;
        assert_eq!((server.asks().len(), h.status().state, h.status().fetched_at.is_some()), (0, State::Ok, true));
        h.refresh(&catalog("1"), true).await;
        h.refresh(&catalog("2"), false).await;
        assert_eq!(server.asks().len(), 2);
        time.advance(25.0, 25.0);
        h.refresh(&catalog("2"), false).await;
        assert_eq!(server.asks().len(), 1);
    }

    #[tokio::test]
    async fn a_refusal_says_why_and_the_old_list_stays() {
        let (d, server, time, key) = (TempDir::new("offers-no"), Arc::new(Server::default()), TestTime::new("a"), Arc::new(Mutex::new("HDEV-key")));
        let (c, h) = (catalog("1"), open(&d, &server, &time, &key));
        // The first address changed its answer: the second is asked, and is the first one from then on.
        server.say(0, 200, json!({ "new": "shape" }));
        server.say(1, 200, flat(1775));
        h.refresh(&c, true).await;
        h.refresh(&c, true).await;
        assert_eq!((server.asks(), h.status().state), (vec!["v1".to_owned(), "v2".into(), "v2".into()], State::Ok));
        let gone = json!({ "errors": [{ "message": "RiotImplementationRemoved" }] });
        for (status, body, asks, state) in
            [(401, json!({}), 1, State::BadKey), (429, json!({}), 1, State::TooOften), (404, gone, 2, State::Removed), (404, json!({}), 2, State::Failed), (0, json!({}), 2, State::Failed)]
        {
            server.say(0, status, body.clone());
            server.say(1, status, body);
            h.refresh(&c, true).await;
            assert_eq!((server.asks().len(), h.status().state), (asks, state), "{status}");
            assert!(h.prices(&c.skins).by_skin["a"] == 1775 && h.status().fetched_at.is_some());
        }
        *key.lock().unwrap() = "";
        h.refresh(&c, true).await;
        assert_eq!((server.asks().len(), h.status().state), (0, State::NoKey));
        // A key again, without a click: it is tried at once.
        *key.lock().unwrap() = "HDEV-key";
        h.refresh(&c, false).await;
        assert_eq!(server.asks().len(), 2);
    }

    #[tokio::test]
    async fn names_are_asked_for_every_quarter_of_an_hour_at_most() {
        let (d, server, time, key) = (TempDir::new("names"), Arc::new(Server::default()), TestTime::new("a"), Arc::new(Mutex::new("")));
        let h = open(&d, &server, &time, &key);
        assert!(!h.learn_names().await && server.asks().is_empty());
        *key.lock().unwrap() = "HDEV-key";
        server.say(2, 500, json!({}));
        assert!(!h.learn_names().await && !h.learn_names().await);
        assert_eq!(server.asks().len(), 1);
        server.say(2, 200, json!({ "data": { "skinLevels": [{ "id": "L1", "name": "Prime Ghost" }] } }));
        h.key_changed();
        assert!(h.learn_names().await);
        assert_eq!(h.names()["l1"].name, "Prime Ghost");
        time.advance(0.3, 0.3);
        // The same names again teach nothing.
        assert!(!h.learn_names().await);
        assert_eq!(server.asks().len(), 2);
        assert_eq!(open(&d, &server, &time, &key).names().len(), 1);
    }
}
