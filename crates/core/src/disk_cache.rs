//! `main/services/diskCache.ts`: one index of the disposable files (clips, art, saved views), so usage, "least recently
//! used" and the limit never need a folder scan while the app is used.
//!
//! What isn't here isn't cache: accounts, settings, watchlist, history, archives, presets and the vault are never
//! counted, evicted or cleared (`sv_shared::cache`).

use crate::files;
use crate::time::Time;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::UNIX_EPOCH;
use sv_shared::cache::{AREAS, Area, area, budget, category, evict, is_leftover, is_pinned};

const ROOTS: [&str; 6] = ["videos", "assets", "catalog", "views", "lineup-library", "replays"];
const INDEX: &str = "cache-index.json";

#[derive(Clone, Copy)]
struct Entry {
    bytes: u64,
    used: i64,
    /// When it was written.
    at: i64,
}

#[derive(Default)]
struct State {
    entries: HashMap<String, Entry>,
    /// Being written or played right now: a half-read clip must not vanish.
    busy: HashMap<String, usize>,
    dirty: bool,
    scanned: bool,
}

impl State {
    fn total(&self, of: Area) -> u64 {
        self.entries.iter().filter(|(rel, _)| area(rel) == Some(of)).map(|(_, e)| e.bytes).sum()
    }
}

/// What Settings shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Bytes per category.
    pub groups: BTreeMap<&'static str, u64>,
    pub limit_mb: u64,
    /// When the newest saved view was written.
    pub synced: i64,
    /// After clearing: files (and bytes) still in use.
    pub kept: Option<(usize, u64)>,
}

type Remove = Box<dyn Fn(&Path) -> std::io::Result<()> + Send + Sync>;

pub struct DiskCache {
    root: PathBuf,
    limit_mb: Box<dyn Fn() -> u64 + Send + Sync>,
    time: Arc<dyn Time>,
    remove: Remove,
    state: Mutex<State>,
}

/// Keeps a file from being evicted or cleared until dropped.
pub struct Hold(Arc<DiskCache>, String);

impl Drop for Hold {
    fn drop(&mut self) {
        let mut s = self.0.state();
        if let Some(n) = s.busy.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                s.busy.remove(&self.1);
            }
        }
    }
}

impl DiskCache {
    /// Starts from the last run's index; `scan` puts right what is wrong or missing in it.
    pub fn load(root: PathBuf, time: Arc<dyn Time>, limit_mb: impl Fn() -> u64 + Send + Sync + 'static) -> Arc<Self> {
        Self::load_with(root, time, limit_mb, Box::new(|f| std::fs::remove_file(f)))
    }

    fn load_with(root: PathBuf, time: Arc<dyn Time>, limit_mb: impl Fn() -> u64 + Send + Sync + 'static, remove: Remove) -> Arc<Self> {
        let saved: HashMap<String, [f64; 3]> = files::read_json(&root.join(INDEX)).ok().unwrap_or_default();
        let good = |(rel, v): &(String, [f64; 3])| area(rel).is_some() && v.iter().all(|n| n.is_finite() && *n >= 0.0);
        let entries = saved.into_iter().filter(good).map(|(rel, [b, u, a])| (rel, Entry { bytes: b as u64, used: u as i64, at: a as i64 })).collect();
        Arc::new(Self { root, limit_mb: Box::new(limit_mb), time, remove, state: Mutex::new(State { entries, ..Default::default() }) })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn rel(&self, file: &Path) -> String {
        file.strip_prefix(&self.root).unwrap_or(file).to_string_lossy().replace('\\', "/")
    }

    /// A cache file was written: counted, and its limit checked.
    pub fn wrote(&self, file: &Path, bytes: u64) {
        let rel = self.rel(file);
        let Some(a) = area(&rel) else { return };
        let now = self.time.wall_ms();
        {
            let mut s = self.state();
            s.entries.insert(rel, Entry { bytes, used: now, at: now });
            s.dirty = true;
        }
        self.trim(a);
    }

    /// Writes a cache file as JSON. What doesn't get saved is asked for again some time. Blocking.
    pub fn write_json<T: serde::Serialize + ?Sized>(&self, file: &Path, data: &T) {
        match serde_json::to_vec(data).map_err(Into::into).and_then(|b| crate::files::write_atomic(file, &b).map(|()| b.len() as u64)) {
            Ok(n) => self.wrote(file, n),
            Err(e) => log::warn!("{} not saved: {e}", file.file_name().unwrap_or_default().display()),
        }
    }

    pub fn touch(&self, file: &Path) {
        let now = self.time.wall_ms();
        let mut s = self.state();
        let Some(e) = s.entries.get_mut(&self.rel(file)) else { return };
        // An hour's precision on disk is plenty for "least recently used".
        let stale = now - e.used > 3_600_000;
        e.used = now;
        s.dirty |= stale;
    }

    /// The size it was written with; `None` for a file the index doesn't know yet.
    pub fn size(&self, file: &Path) -> Option<u64> {
        self.state().entries.get(&self.rel(file)).map(|e| e.bytes)
    }

    pub fn gone(&self, file: &Path) {
        let mut s = self.state();
        s.dirty |= s.entries.remove(&self.rel(file)).is_some();
    }

    pub fn hold(self: &Arc<Self>, file: &Path) -> Hold {
        let rel = self.rel(file);
        *self.state().busy.entry(rel.clone()).or_default() += 1;
        Hold(self.clone(), rel)
    }

    /// One pass over the cache folders per run: unknown files, files that are gone, leftovers of an interrupted save.
    /// Blocking.
    pub fn scan(&self) {
        if std::mem::replace(&mut self.state().scanned, true) {
            return;
        }
        let started = self.time.wall_ms();
        let mut found = Vec::new();
        for r in ROOTS {
            walk(&self.root.join(r), &mut found);
        }
        found.extend(std::fs::read_dir(&self.root).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()));
        let mut seen = HashSet::new();
        for f in found {
            let rel = self.rel(&f);
            let known = self.state().entries.contains_key(&rel);
            let stat = || {
                let m = std::fs::metadata(&f).ok()?;
                Some((m.len(), m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64))
            };
            let in_cache_folder = ROOTS.iter().any(|r| rel.starts_with(&format!("{r}/")));
            if is_leftover(&rel) {
                // Written before this run began: nobody will finish it.
                if in_cache_folder && !self.state().busy.contains_key(&rel) && stat().is_some_and(|(_, at)| at < started - 60_000) {
                    _ = (self.remove)(&f);
                }
            } else if area(&rel).is_some() {
                if !known && let Some((bytes, at)) = stat() {
                    self.state().entries.insert(rel.clone(), Entry { bytes, used: at, at });
                }
                seen.insert(rel);
            }
        }
        {
            let mut s = self.state();
            s.entries.retain(|rel, e| seen.contains(rel) || e.at >= started);
            s.dirty = true;
        }
        AREAS.into_iter().for_each(|a| self.trim(a));
    }

    /// Brings one area back under its limit. A file that can't be deleted stays counted and is tried next time.
    pub fn trim(&self, of: Area) {
        let limit = budget((self.limit_mb)(), of);
        let out = {
            let s = self.state();
            let total = s.total(of);
            if total <= limit {
                return;
            }
            let list: Vec<_> = s.entries.iter().filter(|(rel, _)| area(rel) == Some(of) && !s.busy.contains_key(*rel) && !is_pinned(rel)).map(|(rel, e)| (rel.clone(), e.bytes, e.used)).collect();
            let kept = total - list.iter().map(|f| f.1).sum::<u64>();
            evict(list, limit.saturating_sub(kept))
        };
        self.drop_files(out);
    }

    fn drop_files(&self, rels: Vec<String>) -> (usize, u64) {
        let mut kept = (0, 0);
        for rel in rels {
            match (self.remove)(&self.root.join(&rel)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    log::warn!("cache file kept, it couldn’t be deleted: {e}");
                    kept.0 += 1;
                    kept.1 += self.state().entries.get(&rel).map_or(0, |e| e.bytes);
                }
                _ => {
                    let mut s = self.state();
                    s.entries.remove(&rel);
                    s.dirty = true;
                }
            }
        }
        kept
    }

    /// Usage per category; `clear` first empties one ("all" for everything). Blocking.
    pub fn info(&self, clear: Option<&str>) -> CacheStats {
        self.scan();
        let kept = clear.map(|c| {
            let (open, free): (Vec<String>, Vec<String>) = {
                let s = self.state();
                s.entries.keys().filter(|rel| c == "all" || category(rel) == Some(c)).cloned().partition(|rel| s.busy.contains_key(rel))
            };
            let mut kept = self.drop_files(free);
            // Being played right now: said so, instead of counting as cleared.
            let s = self.state();
            for e in open.iter().filter_map(|rel| s.entries.get(rel)) {
                kept.0 += 1;
                kept.1 += e.bytes;
            }
            kept
        });
        if clear.is_none() {
            AREAS.into_iter().for_each(|a| self.trim(a));
        }
        let s = self.state();
        let mut stats = CacheStats { limit_mb: (self.limit_mb)(), kept, ..Default::default() };
        for (rel, e) in &s.entries {
            if let Some(g) = category(rel) {
                *stats.groups.entry(g).or_default() += e.bytes;
            }
            if rel.starts_with("views/") {
                stats.synced = stats.synced.max(e.at);
            }
        }
        stats
    }

    /// Whether this much more fits into an area without pushing anything out.
    pub fn has_room(&self, of: Area, bytes: u64) -> bool {
        self.state().total(of) + bytes <= budget((self.limit_mb)(), of)
    }

    /// Files and bytes of one area.
    pub fn count(&self, of: Area) -> (usize, u64) {
        let s = self.state();
        (s.entries.keys().filter(|rel| area(rel) == Some(of)).count(), s.total(of))
    }

    /// Saves the index if it changed. Called every 20 s and on the way out.
    pub fn flush(&self) {
        let out: HashMap<String, [i64; 3]> = {
            let mut s = self.state();
            if !std::mem::take(&mut s.dirty) {
                return;
            }
            s.entries.iter().map(|(rel, e)| (rel.clone(), [e.bytes as i64, e.used, e.at])).collect()
        };
        if let Err(e) = files::write_json(&self.root.join(INDEX), &out) {
            log::warn!("cache index not saved: {e}");
        }
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), out),
            Ok(t) if t.is_file() => out.push(e.path()),
            _ => {}
        }
    }
}

/// `tests/diskCache.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use crate::time::SystemTimes;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, SystemTime};

    const MB: u64 = 1024 * 1024;

    fn put(d: &TempDir, rel: &str, bytes: u64, age_min: u64) {
        let f = d.path().join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        let file = std::fs::File::create(f).unwrap();
        file.set_len(bytes).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age_min * 60)).unwrap();
    }
    fn open(d: &TempDir, mb: u64) -> Arc<DiskCache> {
        DiskCache::load(d.path().into(), SystemTimes::new(), move || mb)
    }
    fn has(d: &TempDir, rel: &str) -> bool {
        d.path().join(rel).exists()
    }

    #[test]
    fn each_area_evicts_only_its_own_least_recently_used_files() {
        let d = TempDir::new("cache");
        for (f, mb, age) in [("videos/old.mp4", 20, 60), ("videos/mid.mp4", 10, 30), ("videos/new.mp4", 10, 5), ("assets/img/a.png", 1, 999)] {
            put(&d, f, mb * MB, age);
        }
        let c = open(&d, 64);
        c.scan();
        assert_eq!(["videos/old.mp4", "videos/mid.mp4", "videos/new.mp4", "assets/img/a.png"].map(|f| has(&d, f)), [false, true, true, true]);
        c.touch(&d.path().join("videos/mid.mp4"));
        put(&d, "videos/b.mp4", 20 * MB, 0);
        c.wrote(&d.path().join("videos/b.mp4"), 20 * MB);
        assert_eq!(["videos/mid.mp4", "videos/new.mp4"].map(|f| has(&d, f)), [true, false]);
    }

    #[test]
    fn a_playing_file_is_kept_and_a_locked_one_goes_next_time() {
        let d = TempDir::new("cache");
        put(&d, "videos/play.mp4", 20 * MB, 60);
        put(&d, "videos/locked.mp4", 20 * MB, 50);
        let locked = Arc::new(AtomicBool::new(true));
        let l = locked.clone();
        let remove = Box::new(move |f: &Path| if l.load(Ordering::SeqCst) && f.ends_with("locked.mp4") { Err(std::io::ErrorKind::ResourceBusy.into()) } else { std::fs::remove_file(f) });
        let c = DiskCache::load_with(d.path().into(), SystemTimes::new(), || 64, remove);
        let hold = c.hold(&d.path().join("videos/play.mp4"));
        c.scan();
        assert_eq!(c.count(Area::Videos), (2, 40 * MB));
        locked.store(false, Ordering::SeqCst);
        c.trim(Area::Videos);
        assert_eq!(["videos/play.mp4", "videos/locked.mp4"].map(|f| has(&d, f)), [true, false]);
        // Clearing says what is still being played.
        assert_eq!(c.info(Some("all")).kept, Some((1, 20 * MB)));
        drop(hold);
        assert_eq!(c.info(Some("all")).kept, Some((0, 0)));
    }

    #[test]
    fn clears_one_category_and_keeps_everything_that_is_yours() {
        let d = TempDir::new("cache");
        for (f, b) in [
            ("videos/a.mp4", 100),
            ("views/Players/o/1.json", 50),
            ("views/Missions/o/1.json", 40),
            ("settings.json", 5),
            ("accounts.json", 5),
            ("sign-in/a1b2c3.jar", 5),
            ("catalog/first-seen.json", 5),
        ] {
            put(&d, f, b, 0);
        }
        let c = open(&d, 512);
        assert_eq!(c.info(None).groups, BTreeMap::from([("Videos", 100), ("Players", 50), ("Missions", 40)]));
        assert_eq!(c.info(Some("Players")).groups, BTreeMap::from([("Videos", 100), ("Missions", 40)]));
        assert!(c.info(Some("all")).groups.is_empty());
        assert!(["settings.json", "accounts.json", "sign-in/a1b2c3.jar", "catalog/first-seen.json"].iter().all(|f| has(&d, f)));
    }

    #[test]
    fn the_index_survives_a_restart_and_a_damaged_one_is_rebuilt() {
        let d = TempDir::new("cache");
        put(&d, "videos/a.mp4", 100, 0);
        let c = open(&d, 512);
        c.wrote(&d.path().join("videos/a.mp4"), 100);
        c.flush();
        assert_eq!(open(&d, 512).count(Area::Videos), (1, 100));
        std::fs::write(d.path().join(INDEX), r#"{"videos/a.mp4":[1"#).unwrap();
        put(&d, "videos/b.mp4.part", 10, 60);
        put(&d, "videos/fresh.mp4.part", 10, 0);
        let c = open(&d, 512);
        c.scan();
        assert_eq!(c.count(Area::Videos).0, 1);
        assert_eq!((has(&d, "videos/b.mp4.part"), has(&d, "videos/fresh.mp4.part")), (false, true));
    }
}
