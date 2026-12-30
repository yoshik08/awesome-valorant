//! The real public catalog through SexyVal 3.0.1's compiled TypeScript and through this crate, compared item by item.
//! Recorded by `tools/record-reference.mjs`.

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use sv_shared::collection::*;
use sv_shared::pricing::{OfferPrices, PriceList, PriceQuote, build_price_map, describe_quote};
use sv_shared::types::{CatalogSkin, CatalogTier, CatalogWeapon};

#[derive(Deserialize)]
struct Count {
    owned: usize,
    total: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Counted {
    all: Count,
    by_weapon: BTreeMap<String, Count>,
    by_theme: BTreeMap<String, Count>,
}

#[derive(Deserialize)]
struct Recorded {
    skins: Vec<CatalogSkin>,
    weapons: Vec<CatalogWeapon>,
    tiers: Vec<CatalogTier>,
    order: BTreeMap<String, Vec<usize>>,
    counts: Counted,
    tags: Vec<String>,
    clips: Vec<Vec<String>>,
}

fn recorded() -> Recorded {
    serde_json::from_str(include_str!("../fixtures/collection.json")).expect("the recorded fixture parses")
}

fn owned(r: &Recorded) -> OwnedSets {
    OwnedSets { levels: r.skins.iter().step_by(3).map(|s| s.levels[0].id.clone()).collect(), ..Default::default() }
}

fn prices(r: &Recorded) -> HashMap<String, PriceQuote> {
    // The list SexyVal had when it was recorded. The app ships a newer one.
    let list: PriceList = serde_json::from_str(include_str!("../fixtures/skin-prices-3.0.1.json")).unwrap();
    build_price_map(&r.skins, &r.weapons, &HashMap::new(), &OfferPrices::default(), &list)
}

#[test]
fn every_filter_and_sort_gives_the_same_skins_in_the_same_order() {
    let r = recorded();
    let (o, p) = (owned(&r), prices(&r));
    let filters = [
        ("default", SkinFilter { exclude_bp: true, ..Default::default() }),
        ("all_tier", SkinFilter { sort: SkinSort::Tier, ..Default::default() }),
        ("name", SkinFilter { sort: SkinSort::Name, ..Default::default() }),
        ("newest", SkinFilter { sort: SkinSort::Newest, ..Default::default() }),
        ("price_desc", SkinFilter { sort: SkinSort::PriceDesc, ..Default::default() }),
        ("price_asc_owned", SkinFilter { owned: OwnedFilter::Owned, sort: SkinSort::PriceAsc, exclude_bp: true, ..Default::default() }),
        ("not_owned_search", SkinFilter { owned: OwnedFilter::NotOwned, sort: SkinSort::Name, search: " prime ".into(), ..Default::default() }),
        ("rewards", SkinFilter { sort: SkinSort::Name, tier_ids: vec!["reward".into()], ..Default::default() }),
    ];
    assert_eq!(filters.len(), r.order.len());
    for (name, f) in filters {
        let got = filter_skins(&r.skins, &f, Some(&o), &r.tiers, |id| p[id].vp());
        let want = &r.order[name];
        let first = got.iter().zip(want).position(|(a, b)| a != b);
        assert!(
            got == *want,
            "{name}: {} skins, {} expected, first difference at {first:?}: {:?} instead of {:?}",
            got.len(),
            want.len(),
            first.map(|i| &r.skins[got[i]].name),
            first.map(|i| &r.skins[want[i]].name)
        );
    }
}

#[test]
fn counts_agree() {
    let r = recorded();
    let c = count_skins(&r.skins, Some(&owned(&r)));
    let same = |a: &Counter, b: &Count| a.owned == b.owned && a.total == b.total;
    assert!(same(&c.all, &r.counts.all));
    assert_eq!((c.by_weapon.len(), c.by_theme.len()), (r.counts.by_weapon.len(), r.counts.by_theme.len()));
    assert!(r.counts.by_weapon.iter().all(|(k, v)| same(&c.by_weapon[k], v)));
    assert!(r.counts.by_theme.iter().all(|(k, v)| same(&c.by_theme[k], v)));
}

#[test]
fn every_price_tag_reads_the_same() {
    let r = recorded();
    let p = prices(&r);
    for (s, want) in r.skins.iter().zip(&r.tags) {
        let d = describe_quote(p.get(&s.id));
        let got = [Some(d.primary.as_str()), d.secondary, d.short].into_iter().flatten().collect::<Vec<_>>().join("|");
        assert_eq!(&got, want, "{}", s.name);
    }
}

#[test]
fn every_skin_previews_the_same_clips() {
    let r = recorded();
    for (s, want) in r.skins.iter().zip(&r.clips) {
        assert_eq!(&level_videos(s), want, "{}", s.name);
    }
}

#[test]
fn the_newer_price_list_has_everything_the_older_one_had() {
    let [old, new]: [PriceList; 2] = [include_str!("../fixtures/skin-prices-3.0.1.json"), include_str!("../../../assets/data/skin-prices.json")].map(|t| serde_json::from_str(t).unwrap());
    assert!(new.date > old.date && new.prices.len() > old.prices.len());
    assert!(old.prices.keys().all(|k| new.prices.contains_key(k)));
}
