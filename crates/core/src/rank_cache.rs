//! `core/services/playerCache.ts` as `MmrService` uses it (`rank-cache.json`): each player's last known rank, so one
//! seen before shows at once while the fresh read runs. It holds no tokens or names, so it outlives an account change.

use crate::disk_cache::DiskCache;
use crate::files;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use sv_shared::live::Standing;

const MOST: usize = 1500;

#[derive(Default)]
struct State {
    all: HashMap<String, Standing>,
    /// Changed since the last write.
    dirty: bool,
}

pub struct RankCache {
    file: PathBuf,
    index: Arc<DiskCache>,
    s: Mutex<State>,
}

impl RankCache {
    pub fn load(file: PathBuf, index: Arc<DiskCache>) -> Self {
        let saved: HashMap<String, Value> = files::read_json(&file).ok().unwrap_or_default();
        let all = saved.into_iter().filter_map(|(p, v)| serde_json::from_value(v).ok().map(|v| (p, v))).collect();
        Self { file, index, s: Mutex::new(State { all, dirty: false }) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.s.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, who: &str) -> Option<Standing> {
        self.state().all.get(who).cloned()
    }

    /// `true`: the first change since the last write, so a write is to be arranged.
    pub fn set(&self, who: &str, v: Standing) -> bool {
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
            let mut ages: Vec<(i64, String)> = s.all.iter().map(|(p, v)| (v.at, p.clone())).collect();
            ages.sort_unstable_by(|a, b| b.cmp(a));
            for (_, p) in ages.drain(MOST..) {
                s.all.remove(&p);
            }
        }
        let done = serde_json::to_vec(&s.all).map_err(Into::into).and_then(|b| files::write_atomic(&self.file, &b).map(|()| b.len() as u64));
        match done {
            Ok(n) => self.index.wrote(&self.file, n),
            Err(e) => log::warn!("ranks not saved: {e}"),
        }
    }

    /// The cache was cleared: nothing kept here may write it again.
    pub fn clear(&self) {
        *self.state() = State::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use crate::time::SystemTimes;

    fn open(d: &std::path::Path) -> RankCache {
        RankCache::load(d.join("rank-cache.json"), DiskCache::load(d.into(), SystemTimes::new(), || 512))
    }

    fn standing(at: i64) -> Standing {
        Standing { at, current_tier: 15, rr: 40, peak_tier: 18, peak_season_id: Some("s1".into()) }
    }

    #[test]
    fn a_rank_survives_a_restart_in_the_originals_shape() {
        let d = TempDir::new("ranks");
        let c = open(d.path());
        assert!(c.set("p", standing(5)));
        c.save();
        assert_eq!(open(d.path()).get("p"), Some(standing(5)));
        let text = std::fs::read_to_string(d.path().join("rank-cache.json")).unwrap();
        assert!(text.contains(r#""currentTier":15"#) && text.contains(r#""peakSeasonId":"s1""#), "{text}");
    }

    #[test]
    fn a_damaged_file_is_an_empty_cache_and_the_oldest_go() {
        let d = TempDir::new("ranks");
        std::fs::write(d.path().join("rank-cache.json"), "{half").unwrap();
        let c = open(d.path());
        assert_eq!(c.get("p"), None);
        for i in 0..=MOST {
            c.set(&i.to_string(), standing(i as i64));
        }
        c.save();
        let c = open(d.path());
        assert!(c.get("0").is_none() && c.get("1").is_some() && c.get(&MOST.to_string()).is_some());
    }
}
