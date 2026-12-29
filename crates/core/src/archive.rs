//! What is kept for good (`core/services/bundles.ts`, `jsonStore.ts`, `wishlist.ts`): every bundle and store ever seen,
//! and each account's watchlist.

use crate::files::{self, Saved};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use sv_shared::archive::{ArchivedBundle, BundleFile, HistoryFile, ShopDay, UNNAMED, bundles_in, day_in, merge_bundle, merge_day};
use sv_shared::types::ShopView;
use sv_shared::wishlist::{Hit, Wishlist};

/// A file that must never lose anything. One that can't be understood is put aside, not dropped; a write that fails is
/// tried again later from memory.
pub struct Kept<T> {
    file: PathBuf,
    pub v: T,
    dirty: bool,
    /// There, but locked by something: writing would replace what we haven't read.
    unread: bool,
}

impl<T: Serialize + DeserializeOwned> Kept<T> {
    /// Blocking.
    pub fn load(file: PathBuf, empty: T, good: impl Fn(&T) -> bool) -> Self {
        let (mut v, mut unread) = (empty, false);
        let why = match files::read_bytes(&file) {
            Saved::Missing => None,
            Saved::Unreadable(e) => {
                log::error!("{} can’t be read, so it isn’t changed: {e}", file.display());
                unread = true;
                None
            }
            Saved::Ok(b) => match serde_json::from_slice::<T>(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)) {
                Ok(t) if good(&t) => {
                    v = t;
                    None
                }
                Ok(_) => Some("unexpected shape".to_owned()),
                Err(e) => Some(e.to_string()),
            },
        };
        if let Some(e) = why {
            unread = set_aside(&file, &e).is_err();
        }
        Self { file, v, dirty: false, unread }
    }

    pub fn change(&mut self) -> &mut T {
        self.dirty = true;
        &mut self.v
    }

    /// Blocking. Nothing to do most of the time.
    pub fn save(&mut self) {
        if !self.dirty || self.unread {
            return;
        }
        match files::write_json(&self.file, &self.v) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("{} not saved yet: {e}", self.file.display()),
        }
    }
}

/// A damaged file is kept beside the fresh one: someone may still get something out of it.
pub(crate) fn set_aside(file: &Path, why: &str) -> std::io::Result<()> {
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let to = file.with_file_name(format!("{name}.corrupt-{at}.json"));
    log::warn!("{name}.json was unreadable ({why}); kept as {} and started fresh", to.display());
    std::fs::rename(file, &to).or_else(|_| std::fs::copy(file, &to).map(|_| ()))
}

pub struct StoreArchive {
    bundles: Mutex<Kept<BundleFile>>,
    days: Mutex<Kept<HistoryFile>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl StoreArchive {
    /// Blocking.
    pub fn load(dir: &Path) -> Self {
        let bundles = Kept::load(dir.join("bundles.json"), BundleFile { v: 1, ..Default::default() }, |f| f.v == 1);
        let days = Kept::load(dir.join("shop-history.json"), HistoryFile { v: 1, ..Default::default() }, |f| f.v == 1);
        Self { bundles: Mutex::new(bundles), days: Mutex::new(days) }
    }

    /// One account's raw store. The bundles never seen before; none on the very first store, which fills an empty archive.
    pub fn ingest(&self, sf: &Value, account: &str, label: &str, now: i64, bundle: &dyn Fn(&str) -> Option<(String, Option<String>)>, skin_of: &dyn Fn(&str) -> Option<String>) -> Vec<ArchivedBundle> {
        let mut fresh = Vec::new();
        {
            let mut kept = lock(&self.bundles);
            let f = kept.change();
            let first = f.last_fetch_at.is_none();
            for mut b in bundles_in(sf, now) {
                if let Some((name, icon)) = bundle(&b.id) {
                    (b.name, b.icon) = (Some(name), icon);
                }
                for i in b.items.iter_mut().filter(|i| i.kind == "skin") {
                    i.skin_id = skin_of(&i.item_id);
                }
                let id = b.id.clone();
                let prev = f.bundles.remove(&id);
                let is_new = prev.is_none() && !first;
                let b = merge_bundle(prev, b, label, now);
                if is_new {
                    fresh.push(b.clone());
                }
                f.bundles.insert(id, b);
            }
            f.last_fetch_at = f.last_fetch_at.max(Some(now));
        }
        if let Some(d) = day_in(sf, account, now, skin_of) {
            let mut kept = lock(&self.days);
            let days = &mut kept.change().days;
            let key = format!("{account}|{}", d.date);
            let prev = days.remove(&key);
            days.insert(key, merge_day(prev, ShopDay { label: Some(label.to_owned()).filter(|l| !l.is_empty()), ..d }, now));
        }
        fresh
    }

    /// Names arrive a moment after the store.
    pub fn name(&self, id: &str, name: &str, icon: Option<&String>) {
        let mut kept = lock(&self.bundles);
        let Some(b) = kept.v.bundles.get(id) else { return };
        let (no_name, no_icon) = (b.name.as_deref().is_none_or(|n| n.is_empty() || n == UNNAMED), b.icon.is_none() && icon.is_some());
        if (no_name || no_icon)
            && let Some(b) = kept.change().bundles.get_mut(id)
        {
            if no_name {
                b.name = Some(name.into());
            }
            if no_icon {
                b.icon = icon.cloned();
            }
        }
    }

    pub fn unnamed(&self) -> Vec<String> {
        lock(&self.bundles).v.bundles.values().filter(|b| b.name.as_deref().is_none_or(|n| n.is_empty() || n == UNNAMED)).map(|b| b.id.clone()).collect()
    }

    /// Newest first.
    pub fn bundles(&self) -> Vec<ArchivedBundle> {
        let mut all: Vec<_> = lock(&self.bundles).v.bundles.values().cloned().collect();
        all.sort_by_key(|b| std::cmp::Reverse(b.first_seen));
        all
    }

    pub fn days(&self) -> Vec<ShopDay> {
        lock(&self.days).v.days.values().cloned().collect()
    }

    /// When the bundles still in the store leave it.
    pub fn ends(&self, now: i64) -> Vec<i64> {
        lock(&self.bundles).v.bundles.values().filter_map(|b| b.ends_at).filter(|e| *e > now - 7 * 86_400_000).collect()
    }

    /// Blocking.
    pub fn save(&self) {
        lock(&self.bundles).save();
        lock(&self.days).save();
    }
}

/// `wishlist.json`
pub struct Watchlist(Mutex<Kept<Value>>, Mutex<Wishlist>);

impl Watchlist {
    /// Blocking.
    pub fn load(file: PathBuf) -> Self {
        let kept = Kept::load(file, Value::Null, Value::is_object);
        let list = Wishlist::read(&kept.v);
        Self(Mutex::new(kept), Mutex::new(list))
    }

    fn changed(&self, list: &Wishlist) {
        if let Ok(v) = serde_json::to_value(list) {
            *lock(&self.0).change() = v;
        }
    }

    pub fn ids(&self, puuid: Option<&str>) -> Vec<String> {
        lock(&self.1).ids(puuid)
    }

    pub fn toggle(&self, puuid: &str, skin: &str) -> Vec<String> {
        let mut list = lock(&self.1);
        list.toggle(puuid, skin);
        self.changed(&list);
        list.ids(Some(puuid))
    }

    /// A store that just came from Riot: what to say about it.
    pub fn check(&self, puuid: &str, shop: &ShopView, now: i64) -> Vec<Hit> {
        let mut list = lock(&self.1);
        let (hits, changed) = list.check(puuid, shop, now);
        if changed {
            self.changed(&list);
        }
        hits
    }

    /// (last in the store, last alert)
    pub fn times(&self, puuid: &str, skin: &str) -> (Option<i64>, Option<i64>) {
        lock(&self.1).account(puuid).map_or((None, None), |a| (a.seen.get(skin).copied(), a.last_alert(skin)))
    }

    /// Blocking.
    pub fn save(&self) {
        lock(&self.0).save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use serde_json::json;

    const ME: &str = "a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa";

    fn store(bundle: &str) -> Value {
        json!({
            "FeaturedBundle": { "Bundles": [{ "DataAssetID": bundle, "Items": [{ "Item": { "ItemTypeID": "e7c63390-eda7-46e0-bb7a-a6abdacd2433", "ItemID": "L1" }, "BasePrice": 1775, "DiscountedPrice": 1775 }], "DurationRemainingInSeconds": 100 }] },
            "SkinsPanelLayout": { "SingleItemOffers": ["L1"], "SingleItemStoreOffers": [{ "OfferID": "L1", "Cost": { "x": 1775 } }], "SingleItemOffersRemainingDurationInSeconds": 3600 }
        })
    }

    #[test]
    fn everything_seen_is_there_after_a_restart_and_new_bundles_are_told_once() {
        let d = TempDir::new("archive");
        let a = StoreArchive::load(d.path());
        let skin = |l: &str| (l == "l1").then(|| "S1".to_owned());
        assert!(a.ingest(&store("B1"), ME, "Me#1", 1_000_000, &|_| None, &skin).is_empty(), "the first store fills the archive");
        assert_eq!(a.ingest(&store("B2"), ME, "Me#1", 2_000_000, &|_| None, &skin).len(), 1);
        assert!(a.ingest(&store("B2"), ME, "Me#1", 3_000_000, &|_| None, &skin).is_empty());
        a.name("b2", "Reaver", None);
        assert_eq!(a.unnamed(), ["b1"]);
        a.save();
        let a = StoreArchive::load(d.path());
        assert_eq!(a.bundles().iter().map(|b| (b.id.as_str(), b.last_seen, b.name.as_deref())).collect::<Vec<_>>(), [("b2", 3_000_000, Some("Reaver")), ("b1", 1_000_000, None)]);
        assert_eq!((a.days().len(), a.days()[0].daily[0].skin_id.as_deref(), a.days()[0].label.as_deref()), (1, Some("S1"), Some("Me#1")));
        assert_eq!(a.ends(3_000_000).len(), 2);
    }

    #[test]
    fn an_unreadable_archive_is_put_aside_and_a_locked_one_is_left_alone() {
        let d = TempDir::new("archive");
        let f = d.path().join("bundles.json");
        std::fs::write(&f, r#"{"v":1,"bundles":"#).unwrap();
        StoreArchive::load(d.path());
        assert!(!f.exists() && std::fs::read_dir(d.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("bundles.corrupt-")));
        std::fs::write(&f, r#"{"v":1,"bundles":{},"lastFetchAt":5}"#).unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        let a = StoreArchive::load(d.path());
        drop(held);
        a.ingest(&store("B1"), ME, "", 9, &|_| None, &|_| None);
        a.save();
        assert!(std::fs::read_to_string(&f).unwrap().contains(r#""lastFetchAt":5"#));
    }

    #[test]
    fn the_watchlist_comes_back() {
        let d = TempDir::new("watch");
        let f = d.path().join("wishlist.json");
        let w = Watchlist::load(f.clone());
        assert_eq!(w.toggle(ME, "11111111-2222-3333-4444-555555555555").len(), 1);
        w.save();
        assert_eq!(Watchlist::load(f).ids(Some(ME)).len(), 1);
    }
}
