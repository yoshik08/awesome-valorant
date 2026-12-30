//! `core/services/priceScrape.ts`: the Valorant wiki's prices, read again for each new game version, in the background.
//! What ships with the app stays the base, and a failed or thin answer changes nothing.

use crate::disk_cache::DiskCache;
use crate::files;
use crate::http::{Http, Request};
use crate::time::Time;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use sv_shared::dates::utc_date;
use sv_shared::pricing::PriceList;
use sv_shared::wiki_prices::{SOURCE, Scraped, WIKI, WeaponSkins, place, rows};

/// Fewer prices than this are no list.
const FEWEST: usize = 100;

pub struct Wiki {
    file: PathBuf,
    index: Arc<DiskCache>,
    http: Arc<dyn Http>,
    time: Arc<dyn Time>,
    /// Between two pages: it is somebody else's website.
    pause: Duration,
    list: Mutex<Option<Scraped>>,
    one: tokio::sync::Mutex<()>,
}

impl Wiki {
    /// `file`: `skin-prices.json` in the data folder. Blocking.
    pub fn load(file: PathBuf, index: Arc<DiskCache>, http: Arc<dyn Http>, time: Arc<dyn Time>) -> Self {
        let list = files::read_json::<Scraped>(&file).ok().filter(|l| l.prices.len() > FEWEST);
        Self { file, index, http, time, pause: Duration::from_millis(400), list: Mutex::new(list), one: Default::default() }
    }

    fn list(&self) -> MutexGuard<'_, Option<Scraped>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The wiki's prices over the ones that ship with the app: a skin no page matched keeps its old price.
    pub fn over(&self, base: &PriceList) -> PriceList {
        let mut out = base.clone();
        if let Some(l) = &*self.list() {
            out.date = l.date.clone();
            out.prices.extend(l.prices.iter().map(|(k, v)| (k.clone(), *v)));
        }
        out
    }

    /// One look for each game version. True when there is a new list.
    pub async fn ensure(&self, version: &str) -> bool {
        let Ok(_one) = self.one.try_lock() else { return false };
        if self.list().as_ref().is_some_and(|l| l.game_version.as_deref() == Some(version)) {
            return false;
        }
        match self.read(version).await {
            Ok(n) => log::info!("wiki: {n} prices for {version}"),
            Err(e) => {
                log::warn!("wiki: {e}; the list from before stays");
                return false;
            }
        }
        true
    }

    async fn read(&self, version: &str) -> Result<usize, String> {
        #[derive(Deserialize)]
        struct Weapons {
            data: Vec<WeaponSkins>,
        }
        let r = self.http.send(Request::get("https://valorant-api.com/v1/weapons").timeout(Duration::from_secs(30))).await.map_err(|e| e.to_string())?;
        let weapons = serde_json::from_slice::<Weapons>(&r.body).ok().map(|w| w.data).filter(|w| !w.is_empty()).ok_or_else(|| format!("no weapons, HTTP {}", r.status))?;
        let (mut prices, mut pages) = (BTreeMap::new(), 0);
        for w in &weapons {
            let page: String = url::form_urlencoded::byte_serialize(w.display_name.as_bytes()).collect();
            let ask = Request::get(format!("{WIKI}?action=parse&page={page}&prop=wikitext&format=json&redirects=1"))
                .header("User-Agent", "Awesome Valorant price list (personal use)")
                .timeout(Duration::from_secs(20));
            match self.http.send(ask).await {
                Ok(r) => {
                    let body = r.json();
                    let text = body["parse"]["wikitext"]["*"].as_str().unwrap_or_default();
                    pages += usize::from(!text.is_empty());
                    prices.extend(place(w, &rows(text)).0);
                }
                Err(e) => log::warn!("wiki: {}: {e}", w.display_name),
            }
            tokio::time::sleep(self.pause).await;
        }
        // The wiki down, or its pages built differently: a good list isn't replaced by a thin one.
        let (n, before) = (prices.len(), self.list().as_ref().map_or(0, |l| l.prices.len()));
        if n < FEWEST.max(before * 4 / 5) {
            return Err(format!("only {n} prices from {pages} pages"));
        }
        let list = Scraped { date: utc_date(self.time.wall_ms()), game_version: Some(version.into()), source: SOURCE.into(), count: n, prices };
        *self.list() = Some(list.clone());
        let (file, index) = (self.file.clone(), self.index.clone());
        _ = tokio::task::spawn_blocking(move || index.write_json(&file, &list)).await;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{NoAnswer, Response};
    use crate::testing::TempDir;
    use crate::time::SystemTimes;
    use futures::future::{BoxFuture, FutureExt};
    use serde_json::json;

    /// A Vandal and a Melee page; the Vandal's names this many skins, for this price.
    struct Site {
        skins: Mutex<usize>,
        vp: Mutex<i64>,
        asked: Mutex<Vec<String>>,
    }
    impl Http for Site {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            self.asked.lock().unwrap().push(r.url.clone());
            let n = *self.skins.lock().unwrap();
            let body = if r.url.contains("valorant-api.com") {
                let skins: Vec<_> = (0..200).map(|i| json!({ "uuid": format!("S{i}"), "displayName": format!("No{i}x Vandal"), "contentTierUuid": "t" })).collect();
                json!({ "data": [{ "displayName": "Vandal", "skins": skins }, { "displayName": "Bucky & co", "skins": [] }] })
            } else {
                let row = |i| format!("\n|-\n|[[File:No{i}x Vandal.png]]\n|{{{{VP|{}}}}}", self.vp.lock().unwrap());
                json!({ "parse": { "wikitext": { "*": format!("=== [[Store]] ==={}", (0..n).map(row).collect::<String>()) } } })
            };
            futures::future::ready(Ok(Response { status: 200, body: body.to_string().into_bytes(), ..Default::default() })).boxed()
        }
    }

    #[tokio::test]
    async fn one_look_for_each_game_version_and_a_thin_answer_changes_nothing() {
        let d = TempDir::new("wiki");
        let site = Arc::new(Site { skins: Mutex::new(150), vp: Mutex::new(1775), asked: Mutex::default() });
        let open = || Wiki { pause: Duration::ZERO, ..Wiki::load(d.path().join("skin-prices.json"), DiskCache::load(d.path().into(), SystemTimes::new(), || 512), site.clone(), SystemTimes::new()) };
        let base = PriceList { date: "2026-11-05".into(), prices: BTreeMap::from([("s0".to_owned(), 875), ("old".to_owned(), 5350)]) };
        let w = open();
        assert_eq!(w.over(&base).prices, base.prices);
        assert!(w.ensure("13.11").await && !w.ensure("13.11").await);
        let asked = std::mem::take(&mut *site.asked.lock().unwrap());
        assert_eq!((asked.len(), asked[2].contains("page=Bucky+%26+co&")), (3, true));
        // The next start knows it too. The wiki's price goes first, and what it doesn't have stays.
        let (w, seen) = (open(), |w: &Wiki| w.over(&base).prices);
        assert_eq!((w.ensure("13.11").await, seen(&w)["s0"], seen(&w)["old"], seen(&w).len()), (false, 1775, 5350, 151));
        assert_ne!(w.over(&base).date, base.date);
        // Half the rows are gone: not believed.
        (*site.skins.lock().unwrap(), *site.vp.lock().unwrap()) = (110, 1);
        assert!(!w.ensure("13.12").await);
        assert_eq!(seen(&w)["s0"], 1775);
        *site.skins.lock().unwrap() = 130;
        assert!(w.ensure("13.12").await);
        assert_eq!(seen(&w)["s0"], 1);
    }

    /// Not a check: reads the real wiki and writes the list that ships with the app.
    /// `NEW_LIST=<file> cargo test -p sv-core the_list_that_ships -- --ignored`
    #[tokio::test]
    #[ignore = "asks the real wiki"]
    async fn the_list_that_ships() {
        let Some(to) = std::env::var_os("NEW_LIST") else { return };
        let d = TempDir::new("wiki-real");
        let file = d.path().join("skin-prices.json");
        let w = Wiki::load(file.clone(), DiskCache::load(d.path().into(), SystemTimes::new(), || 512), Arc::new(crate::http::Net::new().unwrap()), SystemTimes::new());
        assert!(w.ensure("ships").await);
        std::fs::copy(file, to).unwrap();
    }
}
