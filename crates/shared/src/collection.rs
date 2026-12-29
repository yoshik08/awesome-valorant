//! `shared/collection.ts`: what you own, and how the Collection filters, sorts and counts.

use crate::format::locale_key;
use crate::types::{CatalogExtra, CatalogSkin, CatalogTier};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub const TIER_REWARD: &str = "reward";
pub const TIER_STANDARD: &str = "standard";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedItem {
    pub item_id: String,
    pub instance_id: Option<String>,
}

/// Owned Items: the documented `{ EntitlementsByTypes: [...] }` or the flat `{ ItemTypeID, Entitlements }` real clients
/// get for one type. The second value names the shape for diagnostics.
pub fn parse_owned_items(json: &Value, item_type_id: &str) -> (Vec<OwnedItem>, &'static str) {
    fn read(list: &Value) -> impl Iterator<Item = OwnedItem> + '_ {
        list.as_array().into_iter().flatten().filter_map(|e| {
            let id = e["ItemID"].as_str().filter(|s| !s.is_empty())?;
            Some(OwnedItem { item_id: id.to_lowercase(), instance_id: e["InstanceID"].as_str().map(str::to_owned) })
        })
    }
    if let Some(groups) = json["EntitlementsByTypes"].as_array() {
        let wanted = |g: &&Value| g["ItemTypeID"].as_str().is_none_or(|t| t.is_empty() || t.eq_ignore_ascii_case(item_type_id));
        return (groups.iter().filter(|g| !g.is_null()).filter(wanted).flat_map(|g| read(&g["Entitlements"])).collect(), "EntitlementsByTypes");
    }
    if json["Entitlements"].is_array() {
        return (read(&json["Entitlements"]).collect(), "Entitlements");
    }
    (Vec::new(), "unknown")
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OwnedSets {
    pub levels: HashSet<String>,
    pub chromas: HashSet<String>,
}

/// A skin counts as owned when its level 1 (base) is owned.
pub fn is_skin_owned(skin: &CatalogSkin, owned: &OwnedSets) -> bool {
    level_owned(skin, 0, owned)
}

pub fn level_owned(skin: &CatalogSkin, index: usize, owned: &OwnedSets) -> bool {
    skin.levels.get(index).is_some_and(|l| !l.id.is_empty() && owned.levels.contains(&l.id.to_lowercase()))
}

/// Chroma 0 is the base look and comes with the skin; variants need their own entitlement.
pub fn chroma_owned(skin: &CatalogSkin, index: usize, owned: &OwnedSets) -> bool {
    match skin.chromas.get(index) {
        None => false,
        Some(_) if index == 0 => is_skin_owned(skin, owned),
        Some(c) => owned.chromas.contains(&c.id.to_lowercase()),
    }
}

pub fn extra_owned(item: &CatalogExtra, owned: &HashSet<String>) -> bool {
    item.own_ids.iter().any(|id| owned.contains(&id.to_lowercase()))
}

/// The tier-filter key of a skin: its content tier, else "reward" for contract rewards, else "standard".
pub fn tier_key(s: &CatalogSkin) -> &str {
    s.tier_id.as_deref().unwrap_or(if s.source.is_some() { TIER_REWARD } else { TIER_STANDARD })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OwnedFilter {
    #[default]
    All,
    Owned,
    NotOwned,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkinSort {
    #[default]
    Owned,
    Tier,
    Name,
    Newest,
    PriceDesc,
    PriceAsc,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinFilter {
    pub owned: OwnedFilter,
    pub weapon_id: Option<String>,
    pub tier_id: Option<String>,
    /// Any of these (tier ids, "reward", "standard"); empty = every tier.
    pub tier_ids: Vec<String>,
    pub theme_id: Option<String>,
    pub search: String,
    pub sort: SkinSort,
    /// Hide contract rewards (Battle Pass, Event Pass, agent gear): they aren't bought with VP.
    pub exclude_bp: bool,
}

/// Indexes into `skins`, filtered and sorted. `price_of` gives a skin's VP for the price sorts; skins without one go
/// last in both directions.
pub fn filter_skins(skins: &[CatalogSkin], f: &SkinFilter, owned: Option<&OwnedSets>, tiers: &[CatalogTier], price_of: impl Fn(&str) -> Option<i64>) -> Vec<usize> {
    let q = f.search.trim().to_lowercase();
    let keep = |s: &CatalogSkin| {
        if (f.exclude_bp && s.source.is_some())
            || f.weapon_id.as_ref().is_some_and(|w| *w != s.weapon_id)
            || (f.tier_id.is_some() && f.tier_id != s.tier_id)
            || (f.theme_id.is_some() && f.theme_id != s.theme_id)
            || (!q.is_empty() && !s.name.to_lowercase().contains(&q))
        {
            return false;
        }
        let picked = |t: &str| f.tier_ids.iter().any(|x| x == t);
        if !f.tier_ids.is_empty() && !picked(tier_key(s)) && !(s.source.is_some() && picked(TIER_REWARD)) {
            return false;
        }
        match (owned, f.owned) {
            (Some(o), OwnedFilter::Owned) => is_skin_owned(s, o),
            (Some(o), OwnedFilter::NotOwned) => !is_skin_owned(s, o),
            _ => true,
        }
    };
    let rank: HashMap<&str, i64> = tiers.iter().map(|t| (t.id.as_str(), t.rank)).collect();
    let rank_of = |s: &CatalogSkin| s.tier_id.as_deref().and_then(|t| rank.get(t)).copied().unwrap_or(-1);
    let mut out: Vec<usize> = (0..skins.len()).filter(|i| keep(&skins[*i])).collect();
    // The place of each name in the alphabet, looked up from here on.
    let mut names: Vec<usize> = out.clone();
    names.sort_by_cached_key(|i| locale_key(&skins[*i].name));
    let mut place = vec![0; skins.len()];
    names.iter().enumerate().for_each(|(n, i)| place[*i] = n);
    let by_name = |a: usize, b: usize| place[a].cmp(&place[b]);
    let by_tier = |a: usize, b: usize| rank_of(&skins[b]).cmp(&rank_of(&skins[a])).then_with(|| by_name(a, b));
    match f.sort {
        SkinSort::Name => out.sort_by(|a, b| by_name(*a, *b)),
        SkinSort::Tier => out.sort_by(|a, b| by_tier(*a, *b)),
        SkinSort::Owned => {
            let mine: Vec<bool> = skins.iter().map(|s| owned.is_some_and(|o| is_skin_owned(s, o))).collect();
            out.sort_by(|a, b| mine[*b].cmp(&mine[*a]).then_with(|| by_tier(*a, *b)));
        }
        SkinSort::PriceDesc | SkinSort::PriceAsc => {
            let vp: Vec<Option<i64>> = skins.iter().map(|s| price_of(&s.id)).collect();
            out.sort_by(|a, b| match (vp[*a], vp[*b]) {
                (None, None) => by_tier(*a, *b),
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(x), Some(y)) => if f.sort == SkinSort::PriceDesc { y.cmp(&x) } else { x.cmp(&y) }.then_with(|| by_name(*a, *b)),
            });
        }
        // No release date exists in the catalog: first time SexyVal saw the skin, then catalog order.
        SkinSort::Newest => out.sort_by(|a, b| skins[*b].first_seen.cmp(&skins[*a].first_seen).then(skins[*a].order.cmp(&skins[*b].order))),
    }
    out
}

/// Indexes into `items` for the buddies, sprays, cards and titles tabs.
pub fn filter_extras(items: &[CatalogExtra], owned_filter: OwnedFilter, search: &str, owned: Option<&HashSet<String>>) -> Vec<usize> {
    let q = search.trim().to_lowercase();
    let keep = |i: &CatalogExtra| {
        if !q.is_empty() && !i.name.to_lowercase().contains(&q) && !i.text.as_deref().unwrap_or_default().to_lowercase().contains(&q) {
            return false;
        }
        match (owned, owned_filter) {
            (Some(o), OwnedFilter::Owned) => extra_owned(i, o),
            (Some(o), OwnedFilter::NotOwned) => !extra_owned(i, o),
            _ => true,
        }
    };
    (0..items.len()).filter(|i| keep(&items[*i])).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counter {
    pub owned: usize,
    pub total: usize,
}

impl Counter {
    fn add(&mut self, owned: bool) {
        self.total += 1;
        self.owned += usize::from(owned);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub all: Counter,
    pub by_weapon: HashMap<String, Counter>,
    pub by_theme: HashMap<String, Counter>,
}

/// Owned/total overall, per weapon and per collection.
pub fn count_skins(skins: &[CatalogSkin], owned: Option<&OwnedSets>) -> Counts {
    let mut c = Counts::default();
    for s in skins {
        let o = owned.is_some_and(|sets| is_skin_owned(s, sets));
        c.all.add(o);
        c.by_weapon.entry(s.weapon_id.clone()).or_default().add(o);
        if let Some(t) = &s.theme_id {
            c.by_theme.entry(t.clone()).or_default().add(o);
        }
    }
    c
}

/// The level a skin opens on and previews with: its highest upgrade that has a video, else its top level.
pub fn best_level(skin: &CatalogSkin) -> usize {
    skin.levels.iter().rposition(|l| l.video.is_some()).unwrap_or(skin.levels.len().saturating_sub(1))
}

/// A card's hover clips: the level the skin opens on, then each lower one with a clip of its own. Never a variant's:
/// that would show another look than the card.
pub fn level_videos(skin: &CatalogSkin) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in skin.levels.iter().take(best_level(skin) + 1).rev().filter_map(|l| l.video.as_ref()) {
        if !out.contains(v) {
            out.push(v.clone());
        }
    }
    out
}

/// The next upgrade to show when the clip at `index` can't be played.
pub fn lower_level(skin: &CatalogSkin, index: usize, failed: &HashSet<String>) -> Option<usize> {
    (0..index.min(skin.levels.len())).rev().find(|i| skin.levels[*i].video.as_ref().is_some_and(|v| !failed.contains(v)))
}

/// Any level or chroma id (or the skin's own) -> index into `skins`. Shop offers use level ids.
pub fn skin_index(skins: &[CatalogSkin]) -> HashMap<String, usize> {
    let ids = |s: &CatalogSkin| -> Vec<String> { std::iter::once(&s.id).chain(s.levels.iter().map(|l| &l.id)).chain(s.chromas.iter().map(|c| &c.id)).map(|i| i.to_lowercase()).collect() };
    skins.iter().enumerate().flat_map(|(i, s)| ids(s).into_iter().map(move |id| (id, i))).collect()
}

/// `tests/collection.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CatalogChroma, CatalogLevel, ExtraKind, SkinSource, SourceKind};
    use serde_json::json;

    fn tier(id: &str, rank: i64) -> CatalogTier {
        CatalogTier { id: id.into(), rank, ..Default::default() }
    }

    fn skin(id: &str, name: &str, weapon: &str, tier: &str, theme: &str, video: bool, order: i64, first_seen: i64) -> CatalogSkin {
        let clip = |s: &str| video.then(|| format!("https://cdn/{id}-{s}.mp4"));
        CatalogSkin {
            id: id.into(),
            name: name.into(),
            weapon_id: weapon.into(),
            tier_id: Some(tier.into()),
            theme_id: Some(theme.into()),
            order,
            first_seen,
            levels: ["l1", "l2"].map(|l| CatalogLevel { id: format!("{id}-{l}"), video: clip(l), ..Default::default() }).into(),
            chromas: ["c0", "c1"].map(|c| CatalogChroma { id: format!("{id}-{c}"), ..Default::default() }).into(),
            ..Default::default()
        }
    }

    fn skins() -> Vec<CatalogSkin> {
        vec![
            skin("a", "Prime Vandal", "vandal", "premium", "prime", true, 0, 100),
            skin("b", "Prime Spectre", "spectre", "premium", "prime", true, 1, 100),
            skin("c", "Basic Vandal", "vandal", "select", "basic", false, 2, 300),
            skin("d", "Zenith Phantom", "phantom", "ultra", "zenith", true, 3, 200),
        ]
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    fn owned() -> OwnedSets {
        OwnedSets { levels: set(&["a-l1", "a-l2", "c-l1", "b-l2"]), chromas: set(&["a-c1"]) }
    }

    fn ids(f: SkinFilter, owned: Option<&OwnedSets>) -> String {
        let s = skins();
        let tiers = [tier("select", 0), tier("premium", 2), tier("ultra", 4)];
        filter_skins(&s, &f, owned, &tiers, |_| None).iter().map(|i| s[*i].id.as_str()).collect()
    }

    fn by_name() -> SkinFilter {
        SkinFilter { sort: SkinSort::Name, ..Default::default() }
    }

    #[test]
    fn a_skin_is_owned_when_level_one_is() {
        let (s, o) = (skins(), owned());
        assert_eq!(s.iter().map(|s| is_skin_owned(s, &o)).collect::<Vec<_>>(), [true, false, true, false]);
        assert!(level_owned(&s[0], 1, &o) && !level_owned(&s[2], 1, &o));
        assert!(chroma_owned(&s[0], 0, &o) && chroma_owned(&s[0], 1, &o));
        assert!(!chroma_owned(&s[2], 1, &o) && !chroma_owned(&s[3], 0, &o));
    }

    #[test]
    fn counts_overall_per_weapon_and_per_collection() {
        let c = count_skins(&skins(), Some(&owned()));
        assert_eq!(c.all, Counter { owned: 2, total: 4 });
        assert_eq!(c.by_weapon["vandal"], Counter { owned: 2, total: 2 });
        assert_eq!(c.by_weapon["spectre"], Counter { owned: 0, total: 1 });
        assert_eq!(c.by_theme["prime"], Counter { owned: 1, total: 2 });
        assert_eq!(count_skins(&skins(), None).all, Counter { owned: 0, total: 4 });
    }

    #[test]
    fn filters_by_ownership_weapon_tier_collection_and_search() {
        let o = owned();
        assert_eq!(ids(SkinFilter { owned: OwnedFilter::Owned, ..by_name() }, Some(&o)), "ca");
        assert_eq!(ids(SkinFilter { owned: OwnedFilter::NotOwned, ..by_name() }, Some(&o)), "bd");
        assert_eq!(ids(SkinFilter { owned: OwnedFilter::Owned, ..by_name() }, None).len(), 4);
        assert_eq!(ids(SkinFilter { weapon_id: Some("vandal".into()), ..by_name() }, Some(&o)), "ca");
        assert_eq!(ids(SkinFilter { tier_id: Some("premium".into()), ..by_name() }, Some(&o)), "ba");
        assert_eq!(ids(SkinFilter { theme_id: Some("zenith".into()), ..by_name() }, Some(&o)), "d");
        assert_eq!(ids(SkinFilter { search: "  prime ".into(), ..by_name() }, Some(&o)), "ba");
    }

    #[test]
    fn sorts_by_tier_newest_and_owned_first() {
        assert_eq!(ids(SkinFilter { sort: SkinSort::Tier, ..Default::default() }, None), "dbac");
        assert_eq!(ids(SkinFilter { sort: SkinSort::Newest, ..Default::default() }, None), "cdab");
        assert_eq!(ids(SkinFilter::default(), Some(&owned())), "acdb");
    }

    #[test]
    fn sorts_by_price_with_unpriced_skins_last_and_filters_rewards() {
        let tiers = [tier("t1", 0), tier("t3", 2)];
        let sk = |id: &str, tier: Option<&str>, bp: bool| CatalogSkin {
            id: id.into(),
            name: id.into(),
            tier_id: tier.map(Into::into),
            source: bp.then(|| SkinSource { kind: SourceKind::Battlepass, name: "X".into(), level: 1 }),
            ..Default::default()
        };
        let s = [sk("cheap", Some("t1"), false), sk("pricey", Some("t3"), false), sk("bp", Some("t3"), true), sk("free", None, false), sk("unknown", Some("t3"), false)];
        let run = |f: SkinFilter| -> Vec<&str> {
            filter_skins(&s, &f, None, &tiers, |id| match id {
                "cheap" => Some(875),
                "pricey" => Some(1775),
                _ => None,
            })
            .iter()
            .map(|i| s[*i].id.as_str())
            .collect()
        };
        assert_eq!(run(SkinFilter { sort: SkinSort::PriceDesc, ..Default::default() })[..2], ["pricey", "cheap"]);
        assert_eq!(run(SkinFilter { sort: SkinSort::PriceAsc, ..Default::default() })[..2], ["cheap", "pricey"]);
        assert!(!run(SkinFilter { exclude_bp: true, ..by_name() }).contains(&"bp"));
        assert_eq!(run(SkinFilter { tier_ids: vec!["t1".into(), "standard".into()], ..by_name() }), ["cheap", "free"]);
        assert_eq!(run(SkinFilter { tier_ids: vec!["reward".into()], ..by_name() }), ["bp"]);
    }

    #[test]
    fn extras_match_any_level_id_and_titles_match_their_text() {
        let x = |kind, id: &str, text: &str, own: &[&str]| CatalogExtra {
            kind,
            id: id.into(),
            name: text.into(),
            text: Some(text.into()),
            own_ids: own.iter().map(|s| s.to_string()).collect(),
            icon: None,
            anim: None,
            wide: None,
            large: None,
            theme_id: None,
            level_id: None,
        };
        let buddy = x(ExtraKind::Buddy, "bud", "Buddy", &["bud", "bud-l1"]);
        assert!(extra_owned(&buddy, &set(&["bud-l1"])) && !extra_owned(&buddy, &set(&["other"])));
        let titles = [x(ExtraKind::Title, "t1", "Tiger", &["t1"]), x(ExtraKind::Title, "t2", "Duelist", &["t2"])];
        assert_eq!(filter_extras(&titles, OwnedFilter::Owned, "", Some(&set(&["t2"]))), [1]);
        assert_eq!(filter_extras(&titles, OwnedFilter::All, "tig", None), [0]);
    }

    #[test]
    fn previews_the_best_level_with_a_video() {
        let with = |videos: &[Option<&str>]| CatalogSkin { levels: videos.iter().map(|v| CatalogLevel { video: v.map(Into::into), ..Default::default() }).collect(), ..Default::default() };
        assert_eq!(best_level(&with(&[None, Some("l2"), Some("l3"), Some("l4"), Some("l5")])), 4);
        assert_eq!(best_level(&with(&[None, Some("l2"), None])), 1);
        assert_eq!(best_level(&with(&[None, None])), 1);
        assert_eq!(best_level(&with(&[])), 0);
        let s = skins();
        assert_eq!(level_videos(&s[0]), ["https://cdn/a-l2.mp4", "https://cdn/a-l1.mp4"]);
        assert!(level_videos(&s[2]).is_empty());
        assert_eq!(lower_level(&s[0], 1, &HashSet::new()), Some(0));
        assert_eq!(lower_level(&s[0], 1, &set(&["https://cdn/a-l1.mp4"])), None);
        let index = skin_index(&s);
        assert_eq!((index["a-l2"], index["d-c1"]), (0, 3));
    }

    #[test]
    fn reads_both_owned_item_shapes() {
        const T: &str = "e7c63390-eda7-46e0-bb7a-a6abdacd2433";
        let docs = json!({ "EntitlementsByTypes": [{ "ItemTypeID": "other", "Entitlements": [{ "ItemID": "zzz" }] }, { "ItemTypeID": T, "Entitlements": [{ "ItemID": "ABC" }, { "ItemID": "def", "InstanceID": "i1" }] }] });
        let (items, shape) = parse_owned_items(&docs, T);
        assert_eq!(shape, "EntitlementsByTypes");
        assert_eq!(items, [OwnedItem { item_id: "abc".into(), instance_id: None }, OwnedItem { item_id: "def".into(), instance_id: Some("i1".into()) }]);
        assert_eq!(parse_owned_items(&json!({ "ItemTypeID": T, "Entitlements": [{ "ItemID": "q" }] }), T).0.len(), 1);
        assert_eq!(parse_owned_items(&Value::Null, T), (vec![], "unknown"));
        assert!(parse_owned_items(&json!({ "Entitlements": [null, { "ItemID": 5 }] }), T).0.is_empty());
    }
}
