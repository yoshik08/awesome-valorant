//! `core/services/playerCache.ts`: what was last known about each player (`rank-cache.json`, `last5-index.json`), so one
//! seen before shows at once while Riot is asked again. It holds no tokens or names, so it outlives an account change.

use crate::disk_cache::DiskCache;
use crate::files;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use sv_shared::live::Standing;

const MOST: usize = 1500;

/// When it was learned: the oldest go first.
pub trait At {
    fn at(&self) -> i64;
}
impl At for Standing {
    fn at(&self) -> i64 {
        self.at
    }
}

/// A player's newest matches, newest first. The matches themselves are in `matches/`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastFive {
    pub at: i64,
    pub ids: Vec<String>,
}
impl At for LastFive {
    fn at(&self) -> i64 {
        self.at
    }
}

struct State<T> {
    all: HashMap<String, T>,
    /// Changed since the last write.
    dirty: bool,
}

pub struct PlayerCache<T> {
    file: PathBuf,
    index: Arc<DiskCache>,
    s: Mutex<State<T>>,
}

impl<T: At + Clone + Serialize + DeserializeOwned> PlayerCache<T> {
    pub fn load(file: PathBuf, index: Arc<DiskCache>) -> Self {
        let saved: HashMap<String, Value> = files::read_json(&file).ok().unwrap_or_default();
        let all = saved.into_iter().filter_map(|(p, v)| serde_json::from_value(v).ok().map(|v| (p, v))).collect();
        Self { file, index, s: Mutex::new(State { all, dirty: false }) }
    }

    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.s.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, who: &str) -> Option<T> {
        self.state().all.get(who).cloned()
    }

    /// `true`: the first change since the last write, so a write is to be arranged.
    pub fn set(&self, who: &str, v: T) -> bool {
        let mut s = self.state();
        s.all.insert(who.into(), v);
        !std::mem::replace(&mut s.dirty, true)
    }

    /// Writes what changed, the newest players only. Blocking.
    pub fn save(&self) {
        // Held while writing: two writes must not cross.
        let mut s = self.state();
        if !std::mem::take(&mut s.dirty) {
            return;
        }
        if s.all.len() > MOST {
            let mut ages: Vec<(i64, String)> = s.all.iter().map(|(p, v)| (v.at(), p.clone())).collect();
            ages.sort_unstable_by(|a, b| b.cmp(a));
            for (_, p) in ages.drain(MOST..) {
                s.all.remove(&p);
            }
        }
        self.index.write_json(&self.file, &s.all);
    }

    /// The cache was cleared: nothing kept here may write it again.
    pub fn clear(&self) {
        *self.state() = State { all: HashMap::new(), dirty: false };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use crate::time::SystemTimes;

    fn open<T: At + Clone + Serialize + DeserializeOwned>(d: &std::path::Path, name: &str) -> PlayerCache<T> {
        PlayerCache::load(d.join(name), DiskCache::load(d.into(), SystemTimes::new(), || 512))
    }

    fn standing(at: i64) -> Standing {
        Standing { at, current_tier: 15, rr: 40, peak_tier: 18, peak_season_id: Some("s1".into()) }
    }

    #[test]
    fn what_is_known_survives_a_restart_in_the_originals_shape() {
        let d = TempDir::new("players-known");
        let c = open(d.path(), "rank-cache.json");
        assert!(c.set("p", standing(5)) && !c.set("p", standing(5)));
        c.save();
        assert_eq!(open(d.path(), "rank-cache.json").get("p"), Some(standing(5)));
        let text = std::fs::read_to_string(d.path().join("rank-cache.json")).unwrap();
        assert!(text.contains(r#""currentTier":15"#) && text.contains(r#""peakSeasonId":"s1""#), "{text}");
        let five = open(d.path(), "last5-index.json");
        five.set("p", LastFive { at: 5, ids: vec!["m2".into(), "m1".into()] });
        five.save();
        assert_eq!(std::fs::read_to_string(d.path().join("last5-index.json")).unwrap(), r#"{"p":{"at":5,"ids":["m2","m1"]}}"#);
    }

    #[test]
    fn a_damaged_file_is_an_empty_cache_and_the_oldest_go() {
        let d = TempDir::new("players-damaged");
        std::fs::write(d.path().join("rank-cache.json"), "{half").unwrap();
        let c = open(d.path(), "rank-cache.json");
        assert_eq!(c.get("p"), None);
        for i in 0..=MOST {
            c.set(&i.to_string(), standing(i as i64));
        }
        c.save();
        let c: PlayerCache<Standing> = open(d.path(), "rank-cache.json");
        assert!(c.get("0").is_none() && c.get("1").is_some() && c.get(&MOST.to_string()).is_some());
    }
}
