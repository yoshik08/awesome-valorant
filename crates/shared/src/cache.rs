//! `shared/cacheStorage.ts`, `shared/range.ts` and the area rules of `main/services/diskCache.ts`: what counts as cache,
//! how much of it may stay, and what goes first.

use serde_json::{Map, Value};

/// Offline cache sizes in Settings, in MB.
pub const CACHE_LIMITS: [u64; 7] = [64, 128, 256, 512, 1024, 2048, 4096];
const MB: u64 = 1024 * 1024;

/// What the two cache settings are on this profile: a new one saves clips within 512 MB; an older one keeps its video
/// limit (the total is twice that) and its choice about clips.
pub fn cache_settings(saved: &Map<String, Value>) -> (bool, u64) {
    if saved.is_empty() {
        return (true, 512);
    }
    let size = |k: &str| saved.get(k).and_then(Value::as_f64).filter(|n| *n > 0.0).map(|n| n as u64);
    let limit = size("cacheLimitMb").unwrap_or_else(|| 2 * size("videoCacheMaxMb").unwrap_or(2048));
    (saved.get("cacheVideos").and_then(Value::as_bool).unwrap_or(false), limit)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    Videos,
    Images,
    Data,
}
pub const AREAS: [Area; 3] = [Area::Videos, Area::Images, Area::Data];

/// Explicit allowlist, by path relative to the data folder. The vault, archives, settings, presets, spending, sign-ins
/// and your own lineups stay outside.
fn data_group(rel: &str) -> Option<&'static str> {
    let mut parts = rel.split('/');
    let (dir, group) = (parts.next()?, parts.next().unwrap_or_default());
    Some(match dir {
        // When a skin was first seen (Collection's "Newest"): not something a download can bring back.
        "catalog" if group == "first-seen.json" => return None,
        "views" => ["Players", "Matches", "Missions", "Collection", "Social", "Replays", "Lineups"].into_iter().find(|g| *g == group)?,
        "assets" | "catalog" | "skin-prices.json" | "offers.json" | "content-names.json" | "fx.json" => "Catalog",
        "store-cache.json" => "Store",
        "lineup-library" => "Lineups",
        "replays" => "Replays",
        "last5-index.json" | "last5-summaries-v1.json" | "rank-cache.json" => "Players",
        _ => return None,
    })
}

/// Half-written files are nobody's.
pub fn is_leftover(rel: &str) -> bool {
    rel.ends_with(".tmp") || rel.ends_with(".part")
}

/// Which budget a file counts against. `None`: not cache.
pub fn area(rel: &str) -> Option<Area> {
    if is_leftover(rel) {
        None
    } else if rel.starts_with("videos/") {
        rel.ends_with(".mp4").then_some(Area::Videos)
    } else if rel.starts_with("assets/img/") {
        Some(Area::Images)
    } else {
        data_group(rel).map(|_| Area::Data)
    }
}

/// The name Settings lists it under.
pub fn category(rel: &str) -> Option<&'static str> {
    match area(rel)? {
        Area::Videos => Some("Videos"),
        Area::Images => Some("Images"),
        Area::Data => data_group(rel),
    }
}

/// The catalog and the saved stores keep the app usable offline and are small: counted and clearable, never evicted.
pub fn is_pinned(rel: &str) -> bool {
    matches!(category(rel), Some("Catalog" | "Store"))
}

/// Half for videos, a quarter each for images and data.
pub fn budget(limit_mb: u64, area: Area) -> u64 {
    limit_mb * MB / if area == Area::Videos { 2 } else { 4 }
}

/// Which of `(name, bytes, last used)` go to fit the budget: the least recently used first.
pub fn evict(mut files: Vec<(String, u64, i64)>, budget: u64) -> Vec<String> {
    let mut bytes: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.2);
    let over = |f: &(String, u64, i64)| {
        let go = bytes > budget;
        bytes -= if go { f.1 } else { 0 };
        go
    };
    files.into_iter().take_while(over).map(|f| f.0).collect()
}

/// "bytes=a-b", "bytes=a-" or "bytes=-n" against a known size, both ends included. `None`: not satisfiable.
pub fn parse_range(range: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let number = |s: &str| if s.is_empty() { Some(None) } else { s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().ok()).flatten().map(Some) };
    let (start, end) = match (number(a)?, number(b)?) {
        (None, None) => return None,
        (None, Some(last)) => (size.saturating_sub(last), size.checked_sub(1)?),
        (Some(start), end) => (start, end.unwrap_or(u64::MAX)),
    };
    (start < size).then(|| (start, end.min(size - 1).max(start)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn never_counts_your_data() {
        for f in [
            "settings.json",
            "accounts.json",
            "wishlist.json",
            "store-archive.json",
            "matches/m.v2.json",
            "match-archive/p.json",
            "loadout-presets.json",
            "vault/x.svault",
            "lineups.json",
            "spending.json",
            "last-account.json",
            "catalog/first-seen.json",
            "sign-in/a1b2c3.jar",
            "val-web.json",
            "videos/a.mp4.part",
        ] {
            assert_eq!(area(f), None, "{f}");
        }
        assert_eq!(
            ["videos/a.mp4", "assets/img/a.png", "views/Players/x/1.json", "store-cache.json", "assets/agents.json"].map(category),
            [Some("Videos"), Some("Images"), Some("Players"), Some("Store"), Some("Catalog")]
        );
        assert!(is_pinned("store-cache.json") && is_pinned("catalog/catalog.json") && !is_pinned("videos/a.mp4"));
    }

    #[test]
    fn evicts_the_least_recently_used_until_it_fits() {
        let f = |n: &str, b, u| (n.to_owned(), b, u);
        let all = vec![f("new", 10, 9), f("old", 20, 1), f("mid", 10, 5)];
        assert_eq!(evict(all.clone(), 40), Vec::<String>::new());
        assert_eq!(evict(all.clone(), 32), ["old"]);
        assert_eq!(evict(all, 5), ["old", "mid", "new"]);
    }

    /// `tests/range.test.ts`
    #[test]
    fn reads_ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse_range("bytes=90-500", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=-500", 100), Some((0, 99)));
        for bad in ["bytes=100-", "bytes=-", "bytes=a-b", "0-10", "", "bytes=0-1,5-6"] {
            assert_eq!(parse_range(bad, 100), None, "{bad}");
        }
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn a_new_profile_saves_clips_and_an_old_one_keeps_its_choice() {
        let m = |v: Value| v.as_object().cloned().unwrap();
        assert_eq!(cache_settings(&Map::new()), (true, 512));
        assert_eq!(cache_settings(&m(json!({ "soundOn": true }))), (false, 4096));
        assert_eq!(cache_settings(&m(json!({ "videoCacheMaxMb": 1024, "cacheVideos": true }))), (true, 2048));
        assert_eq!(cache_settings(&m(json!({ "cacheLimitMb": 256 }))), (false, 256));
        assert_eq!(budget(64, Area::Videos), 32 * MB);
    }
}
