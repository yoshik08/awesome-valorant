//! `core/services/catalog.ts`: the public catalog, saved in `catalog/` and rebuilt from valorant-api.com when the game
//! was updated, after three days, or when the store sells a skin it doesn't know. Needs no login.

use crate::disk_cache::DiskCache;
use crate::files::{self, Saved};
use crate::http::{Http, Request};
use crate::time::Time;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use sv_shared::catalog_build::{Built, LISTS, SCHEMA, build};
use sv_shared::types::{Catalog, CatalogStatus};

const BASE: &str = "https://valorant-api.com/v1";
const MINUTE: i64 = 60_000;
/// How often the game version is looked at; a new one means a new catalog.
const CHECK_EVERY: i64 = 6 * 60 * MINUTE;
/// Weekly and event content lands without a patch.
const MAX_AGE: i64 = 3 * 24 * 60 * MINUTE;
/// The store naming unknown skins asks for a new catalog at most this often.
const LISTS_VERSION: i64 = 1;
const ASK_EVERY: i64 = 15 * MINUTE;

pub fn load(file: &Path) -> Catalog {
    match files::read_json::<Catalog>(file) {
        Saved::Ok(c) if !c.skins.is_empty() => Catalog { status: CatalogStatus::Ready, ..c },
        Saved::Unreadable(e) => Catalog { status: CatalogStatus::Error, error: Some(format!("the saved copy can’t be read: {e}")), ..Default::default() },
        _ => Catalog { status: CatalogStatus::Error, error: Some("no saved copy yet".into()), ..Default::default() },
    }
}

/// The few fields that say whether the saved catalog is still good.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Head {
    fetched_at: f64,
    version: Option<String>,
    schema: Option<i64>,
}

#[derive(Default, Serialize, Deserialize)]
struct Checked {
    at: i64,
    /// Bumped when `browse.json` gains a list, so an older one is rebuilt. (1: ranks.)
    #[serde(default)]
    lists: i64,
}

pub struct CatalogService {
    dir: PathBuf,
    http: Arc<dyn Http>,
    time: Arc<dyn Time>,
    index: Arc<DiskCache>,
    asked: AtomicI64,
    /// One update at a time.
    updating: tokio::sync::Mutex<()>,
    /// Between tries of one list.
    pause: Duration,
}

impl CatalogService {
    /// `dir`: `catalog`.
    pub fn new(dir: PathBuf, http: Arc<dyn Http>, time: Arc<dyn Time>, index: Arc<DiskCache>) -> Self {
        Self { dir, http, time, index, asked: AtomicI64::new(0), updating: Default::default(), pause: Duration::from_millis(400) }
    }

    /// The saved one. Blocking.
    pub fn saved(&self) -> Catalog {
        load(&self.dir.join("catalog.json"))
    }

    /// Agents, maps, ranks and seasons. Blocking.
    pub fn browse(&self) -> Value {
        files::read_json(&self.dir.join("browse.json")).ok().unwrap_or_default()
    }

    /// Two retries: the API is public but sometimes resets or answers 5xx.
    async fn fetch(&self, name: &str) -> Result<Vec<u8>, String> {
        let mut last = String::new();
        for attempt in 1..=3u32 {
            match self.http.send(Request::get(format!("{BASE}/{name}")).timeout(Duration::from_secs(30))).await {
                Ok(r) if r.status == 200 => return Ok(r.body),
                Ok(r) => {
                    last = format!("HTTP {}", r.status);
                    if r.status < 500 && r.status != 429 {
                        break;
                    }
                }
                Err(e) => last = e.to_string(),
            }
            if attempt < 3 {
                tokio::time::sleep(self.pause * attempt * attempt).await;
            }
        }
        Err(last)
    }

    /// A newer catalog when there is reason to look for one. `Ok(None)`: the saved one is still right.
    pub async fn update(&self, force: bool) -> Result<Option<Catalog>, String> {
        let _one = self.updating.lock().await;
        let now = self.time.wall_ms();
        let (catalog, checked) = (self.dir.join("catalog.json"), self.dir.join("checked.json"));
        let (head, seen) = {
            let (a, b) = (catalog.clone(), checked.clone());
            let read = move || (files::read_json::<Head>(&a).ok(), files::read_json::<Checked>(&b).ok().unwrap_or_default());
            tokio::task::spawn_blocking(read).await.map_err(|e| e.to_string())?
        };
        if let Some(h) = head.filter(|h| !force && h.schema == Some(SCHEMA) && h.version.is_some() && seen.lists == LISTS_VERSION) {
            let built = h.fetched_at as i64;
            if crate::time::age(now, built) < MAX_AGE {
                if now - built.max(seen.at) < CHECK_EVERY {
                    return Ok(None);
                }
                // Offline: what there is stays.
                let Ok(live) = self.fetch("version").await else { return Ok(None) };
                if version_of(&live) == h.version {
                    self.write(checked, &Checked { at: now, lists: LISTS_VERSION }).await;
                    return Ok(None);
                }
            }
        }
        let got = futures::future::join_all(LISTS.map(|n| async move { (n, self.fetch(n).await) })).await;
        let mut raw = HashMap::new();
        let mut failed = Vec::new();
        for (n, r) in got {
            match r {
                Ok(b) => _ = raw.insert(n, b),
                Err(e) => failed.push(format!("{n} ({e})")),
            }
        }
        if !failed.is_empty() {
            log::warn!("catalog: not everything arrived: {}", failed.join(", "));
        }
        let dir = self.dir.clone();
        let built = tokio::task::spawn_blocking(move || rebuild(&dir, raw, now)).await.map_err(|e| e.to_string())?;
        let Some((Built { catalog: new, browse, new: fresh }, seen)) = built else {
            return Err("valorant-api.com can’t be reached".into());
        };
        log::info!("catalog: {} skins, {fresh} new, version {:?}", new.skins.len(), new.version);
        self.write(self.dir.join("first-seen.json"), &seen).await;
        self.write(self.dir.join("browse.json"), &browse).await;
        self.write(catalog, &new).await;
        self.write(checked, &Checked { at: now, lists: LISTS_VERSION }).await;
        Ok(Some(new))
    }

    /// The store sells something the catalog doesn't know: a bundle newer than the saved copy.
    pub async fn learn(&self) -> Option<Catalog> {
        let now = self.time.wall_ms();
        let last = self.asked.load(Ordering::Relaxed);
        if crate::time::age(now, last) < ASK_EVERY || self.asked.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return None;
        }
        self.update(true).await.inspect_err(|e| log::warn!("catalog: {e}")).ok().flatten()
    }

    async fn write<T: Serialize>(&self, file: PathBuf, data: &T) {
        let Ok(bytes) = serde_json::to_vec(data) else { return };
        let index = self.index.clone();
        _ = tokio::task::spawn_blocking(move || match files::write_atomic(&file, &bytes) {
            Ok(()) => index.wrote(&file, bytes.len() as u64),
            Err(e) => log::warn!("catalog not saved: {e}"),
        })
        .await;
    }
}

fn version_of(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<Value>(body).ok()?["data"]["version"].as_str().map(str::to_owned)
}

fn rebuild(dir: &Path, mut raw: HashMap<&'static str, Vec<u8>>, now: i64) -> Option<(Built, BTreeMap<String, i64>)> {
    #[derive(Deserialize)]
    struct Answer {
        data: Vec<Value>,
    }
    let before = Some(load(&dir.join("catalog.json"))).filter(|c| !c.skins.is_empty());
    let browse = files::read_json(&dir.join("browse.json")).ok().unwrap_or_default();
    let seen: BTreeMap<String, f64> = files::read_json(&dir.join("first-seen.json")).ok().unwrap_or_default();
    let mut seen = seen.into_iter().map(|(k, v)| (k, v as i64)).collect();
    let version = raw.remove("version").and_then(|b| version_of(&b));
    let list = |n: &str| Some(serde_json::from_slice::<Answer>(&raw.remove(n)?).ok()?.data);
    Some((build(list, version, before, browse, &mut seen, now)?, seen))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{NoAnswer, Response};
    use crate::testing::TempDir;
    use crate::time::SystemTimes;
    use futures::future::{BoxFuture, FutureExt};
    use serde_json::json;
    use std::sync::Mutex;

    /// valorant-api.com with one skin per entry of `skins`.
    #[derive(Default)]
    struct Api {
        version: Mutex<&'static str>,
        skins: Mutex<Vec<&'static str>>,
        down: Mutex<bool>,
        asked: Mutex<Vec<String>>,
    }
    impl Http for Api {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            let name = r.url.rsplit('/').next().unwrap().split('?').next().unwrap().to_owned();
            let data = match name.as_str() {
                "version" => json!({ "version": *self.version.lock().unwrap() }),
                "contenttiers" => json!([{ "uuid": "t", "devName": "Deluxe" }]),
                "weapons" => json!([{ "uuid": "w", "skins": self.skins.lock().unwrap().iter().map(|s| json!({ "uuid": s, "displayName": s, "contentTierUuid": "t" })).collect::<Vec<_>>() }]),
                _ => json!([]),
            };
            self.asked.lock().unwrap().push(name);
            let down = *self.down.lock().unwrap();
            let body = json!({ "status": 200, "data": data }).to_string().into_bytes();
            futures::future::ready(if down { Err(NoAnswer::Connect) } else { Ok(Response { status: 200, body, ..Default::default() }) }).boxed()
        }
    }
    impl Api {
        fn asks(&self) -> usize {
            std::mem::take(&mut *self.asked.lock().unwrap()).len()
        }
    }

    fn service(d: &TempDir, api: &Arc<Api>) -> CatalogService {
        let time = SystemTimes::new();
        CatalogService { pause: Duration::ZERO, ..CatalogService::new(d.path().into(), api.clone(), time.clone(), DiskCache::load(d.path().into(), time, || 512)) }
    }

    /// Makes the saved catalog look this old.
    fn age(d: &TempDir, by: i64) {
        let f = d.path().join("catalog.json");
        let mut c = load(&f);
        c.fetched_at = c.fetched_at.map(|t| t - by);
        files::write_json(&f, &c).unwrap();
    }

    #[tokio::test]
    async fn it_is_built_once_and_again_only_with_a_reason() {
        let d = TempDir::new("catalog");
        let api = Arc::new(Api { version: Mutex::new("1"), skins: Mutex::new(vec!["a"]), ..Default::default() });
        let s = service(&d, &api);
        assert_eq!(s.update(false).await.unwrap().unwrap().skins.len(), 1);
        assert_eq!((s.saved().status, s.saved().version.as_deref(), api.asks()), (CatalogStatus::Ready, Some("1"), LISTS.len()));
        // Fresh: nothing is asked. After six hours: only the version.
        assert!(s.update(false).await.unwrap().is_none());
        assert_eq!(api.asks(), 0);
        let forget = || files::write_json(&d.path().join("checked.json"), &Checked { at: 0, lists: LISTS_VERSION }).unwrap();
        age(&d, CHECK_EVERY + 1);
        forget();
        assert!(s.update(false).await.unwrap().is_none());
        assert!(s.update(false).await.unwrap().is_none());
        assert_eq!(api.asks(), 1);
        // A new game version: a new catalog, and only its new skin counts as new.
        forget();
        *api.version.lock().unwrap() = "2";
        api.skins.lock().unwrap().push("b");
        let c = s.update(false).await.unwrap().unwrap();
        assert_eq!((c.version.as_deref(), c.skins[0].first_seen, c.skins[1].first_seen > 0), (Some("2"), 0, true));
        // Three days without a patch.
        api.asks();
        age(&d, MAX_AGE + 1);
        assert!(s.update(false).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn offline_keeps_the_saved_one_and_without_one_says_so() {
        let d = TempDir::new("catalog");
        let api = Arc::new(Api { version: Mutex::new("1"), skins: Mutex::new(vec!["a"]), down: Mutex::new(true), ..Default::default() });
        let s = service(&d, &api);
        assert!(s.update(false).await.is_err());
        *api.down.lock().unwrap() = false;
        s.update(false).await.unwrap();
        *api.down.lock().unwrap() = true;
        age(&d, CHECK_EVERY + 1);
        assert!(s.update(false).await.unwrap().is_none());
        assert!(s.update(true).await.is_err());
        assert_eq!(s.saved().skins.len(), 1);
    }

    #[tokio::test]
    async fn an_unknown_skin_asks_again_but_not_every_time() {
        let d = TempDir::new("catalog");
        let api = Arc::new(Api { version: Mutex::new("1"), skins: Mutex::new(vec!["a"]), ..Default::default() });
        let s = service(&d, &api);
        s.update(false).await.unwrap();
        api.skins.lock().unwrap().push("b");
        assert_eq!(s.learn().await.unwrap().skins.len(), 2);
        assert!(s.learn().await.is_none());
    }

    #[test]
    fn a_missing_or_damaged_catalog_says_so() {
        let d = TempDir::new("catalog");
        let f = d.path().join("catalog.json");
        assert_eq!(load(&f).error.as_deref(), Some("no saved copy yet"));
        std::fs::write(&f, "{").unwrap();
        assert!(load(&f).error.is_some_and(|e| e.contains("can’t be read")));
        std::fs::write(&f, r#"{"status":"loading","fetchedAt":1.0,"skins":[{"id":"a","name":"A","firstSeen":0}]}"#).unwrap();
        assert_eq!((load(&f).status, load(&f).skins.len()), (CatalogStatus::Ready, 1));
    }
}
