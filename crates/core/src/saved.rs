//! What was last seen, shown at once on the next start and while Riot can't be reached: each account's last good store
//! (`ShopService.cache`, `store-cache.json`), what it owns, and whose account was on screen (`desktopCache.ts`).

use crate::disk_cache::DiskCache;
use crate::files;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use sv_shared::types::{ShopStatus, ShopView};

fn write<T: Serialize>(index: &DiskCache, file: &Path, data: &T) {
    let done = serde_json::to_vec(data).map_err(Into::into).and_then(|b| files::write_atomic(file, &b).map(|()| b.len() as u64));
    match done {
        Ok(n) => index.wrote(file, n),
        Err(e) => log::warn!("not saved for next time: {e}"),
    }
}

pub struct SavedStores {
    file: PathBuf,
    index: Arc<DiskCache>,
    all: Mutex<HashMap<String, ShopView>>,
}

fn is_whole(puuid: &str, v: &ShopView) -> bool {
    v.puuid.as_deref() == Some(puuid) && !v.daily.is_empty()
}

impl SavedStores {
    pub fn load(file: PathBuf, index: Arc<DiskCache>) -> Self {
        // One damaged store must not cost the other accounts theirs.
        let saved: HashMap<String, Value> = files::read_json(&file).ok().unwrap_or_default();
        let one = |(p, v): (String, Value)| serde_json::from_value(v).ok().filter(|v| is_whole(&p, v)).map(|v| (p, v));
        Self { file, index, all: Mutex::new(saved.into_iter().filter_map(one).collect()) }
    }

    fn all(&self) -> MutexGuard<'_, HashMap<String, ShopView>> {
        self.all.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// This account's last good store, marked as saved.
    pub fn get(&self, puuid: &str) -> Option<ShopView> {
        self.all().get(puuid).map(|v| ShopView { status: ShopStatus::Done, cached: Some(true), error: None, ..v.clone() })
    }

    /// Whether Riot's answer is whole: never fewer daily skins than last time, never without the balance. A half answer
    /// must not replace a good store. `balance`: the wallet arrived with VP in it.
    pub fn check(&self, puuid: &str, new: &ShopView, balance: bool) -> Result<(), &'static str> {
        let all = self.all();
        let before = all.get(puuid);
        let nothing = new.daily.is_empty() && new.bundles.iter().flatten().next().is_none() && new.night.as_ref().is_none_or(|n| n.items.is_empty());
        if nothing || before.is_some_and(|b| new.daily.len() < b.daily.len()) {
            Err("Incomplete store. Try again shortly.")
        } else if before.is_some_and(|b| b.wallet.is_some()) && !balance {
            Err("Wallet unavailable. Try again shortly.")
        } else {
            Ok(())
        }
    }

    /// Blocking.
    pub fn keep(&self, v: &ShopView) {
        let Some(p) = v.puuid.clone().filter(|p| is_whole(p, v)) else { return };
        let mut all = self.all();
        all.insert(p, v.clone());
        write(&self.index, &self.file, &*all);
    }

    /// The cache was cleared.
    pub fn clear(&self) {
        self.all().clear();
    }
}

/// Answers saved per account: `views/<group>/…`, named by a hash (Windows takes "A" and "a" for one file).
pub struct SavedViews {
    dir: PathBuf,
    index: Arc<DiskCache>,
}

impl SavedViews {
    pub fn new(data: &Path, index: Arc<DiskCache>) -> Self {
        Self { dir: data.join("views"), index }
    }

    fn file(&self, group: &str, key: &str) -> PathBuf {
        let name: String = Sha1::digest(key).iter().take(16).map(|b| format!("{b:02x}")).collect();
        self.dir.join(group).join(name + ".json")
    }

    /// Blocking. An unreadable one (cut short by a power loss) is dropped: the next answer writes a new one.
    pub fn get<T: DeserializeOwned>(&self, group: &str, key: &str) -> Option<T> {
        let f = self.file(group, key);
        match files::read_json(&f) {
            files::Saved::Ok(v) => {
                self.index.touch(&f);
                Some(v)
            }
            files::Saved::Missing => None,
            files::Saved::Unreadable(e) => {
                log::warn!("saved view dropped: {e}");
                _ = std::fs::remove_file(&f);
                self.index.gone(&f);
                None
            }
        }
    }

    /// Blocking.
    pub fn keep<T: Serialize>(&self, group: &str, key: &str, v: &T) {
        write(&self.index, &self.file(group, key), v);
    }
}

/// The account last on screen. Not a credential.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastAccount {
    pub puuid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

impl LastAccount {
    pub fn load(file: &Path) -> Option<Self> {
        let good = |a: &Self| (8..=64).contains(&a.puuid.len()) && a.puuid.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
        files::read_json(file).ok().filter(good)
    }

    pub fn save(file: &Path, v: Option<&Self>) {
        let done = match v {
            Some(v) => files::write_json(file, v),
            None => std::fs::remove_file(file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
        };
        if let Err(e) = done {
            log::warn!("last account not saved: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use crate::time::SystemTimes;
    use sv_shared::types::{ShopItem, Wallet};

    const ME: &str = "11111111-aaaa";

    fn store(puuid: &str, daily: usize) -> ShopView {
        let item = |i: usize| ShopItem { offer_id: i.to_string(), name: format!("Skin {i}"), ..Default::default() };
        ShopView {
            status: ShopStatus::Done,
            puuid: Some(puuid.into()),
            daily: (0..daily).map(item).collect(),
            wallet: Some(Wallet { vp: 5, rad: 0, kc: 0 }),
            fetched_at: Some(1),
            ..Default::default()
        }
    }

    fn at(d: &TempDir) -> SavedStores {
        SavedStores::load(d.path().join("store-cache.json"), DiskCache::load(d.path().into(), SystemTimes::new(), || 512))
    }

    #[test]
    fn a_good_store_comes_back_marked_as_saved_and_only_for_its_account() {
        let d = TempDir::new("saved");
        at(&d).keep(&store(ME, 4));
        let s = at(&d);
        let v = s.get(ME).unwrap();
        assert_eq!((v.status, v.cached, v.daily.len(), v.fetched_at), (ShopStatus::Done, Some(true), 4, Some(1)));
        assert!(s.get("someone-else").is_none());
        s.clear();
        assert!(s.get(ME).is_none());
    }

    #[test]
    fn a_half_answer_never_replaces_a_good_store() {
        let d = TempDir::new("saved");
        let s = at(&d);
        assert!(s.check(ME, &store(ME, 0), true).is_err());
        // Nothing to compare with yet: a store without its wallet is better than none.
        assert!(s.check(ME, &store(ME, 3), false).is_ok());
        s.keep(&store(ME, 4));
        assert!(s.check(ME, &store(ME, 3), true).unwrap_err().starts_with("Incomplete"));
        assert!(s.check(ME, &store(ME, 4), false).unwrap_err().starts_with("Wallet"));
        assert!(s.check(ME, &store(ME, 4), true).is_ok());
    }

    #[test]
    fn a_damaged_or_foreign_store_is_left_out() {
        let d = TempDir::new("saved");
        let all = serde_json::json!({ ME: store(ME, 4), "b": store(ME, 4), "c": { "daily": "x" }, "d": store("d", 0) });
        std::fs::write(d.path().join("store-cache.json"), all.to_string()).unwrap();
        let s = at(&d);
        assert_eq!(s.all().keys().collect::<Vec<_>>(), [ME]);
        std::fs::write(d.path().join("store-cache.json"), "{").unwrap();
        assert!(at(&d).all().is_empty());
    }

    #[test]
    fn views_are_kept_per_account_and_an_unreadable_one_is_dropped() {
        let d = TempDir::new("saved");
        let index = DiskCache::load(d.path().into(), SystemTimes::new(), || 512);
        let v = SavedViews::new(d.path(), index.clone());
        v.keep("Collection", "a", &vec!["x"]);
        assert_eq!(v.get::<Vec<String>>("Collection", "a").unwrap(), ["x"]);
        assert!(v.get::<Vec<String>>("Collection", "b").is_none());
        assert_eq!(index.info(None).groups["Collection"], 5);
        std::fs::write(v.file("Collection", "a"), "[").unwrap();
        assert!(v.get::<Vec<String>>("Collection", "a").is_none() && !v.file("Collection", "a").exists());
    }

    #[test]
    fn the_last_account_is_checked_when_read() {
        let d = TempDir::new("saved");
        let f = d.path().join("last-account.json");
        let a = LastAccount { puuid: ME.into(), label: Some("Me#1".into()), region: None };
        LastAccount::save(&f, Some(&a));
        assert_eq!(LastAccount::load(&f), Some(a));
        std::fs::write(&f, r#"{"puuid":"../../x"}"#).unwrap();
        assert_eq!(LastAccount::load(&f), None);
        LastAccount::save(&f, None);
        LastAccount::save(&f, None);
        assert!(!f.exists());
    }
}
