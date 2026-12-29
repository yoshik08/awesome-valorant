//! `shared/pricing.ts`. Riot no longer serves a price list, so prices come from these layers, best first:
//! your own store, HenrikDev offers, the bundled wiki list, "it's a contract reward", an approximation, nothing.

use crate::format::fmt_num;
use crate::types::{CatalogSkin, CatalogWeapon, ShopItem, ShopView, SkinSource, SourceKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// 'DIMENSION: ACT 2' -> 'Dimension Act 2', 'SEASON 2025 // ACT VI' -> 'Season 2025 Act VI'.
pub fn pretty_contract_name(raw: &str) -> String {
    const SMALL: [&str; 5] = ["of", "the", "and", "a", "in"];
    let text = raw.replace("//", " ").replace(':', " ").to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    let shown = |(i, w): (usize, &&str)| {
        // Roman numerals only follow "Act"; anywhere else "I" and "V" are ordinary words.
        if i > 0 && words[i - 1] == "act" && matches!(*w, "i" | "ii" | "iii" | "iv" | "v" | "vi" | "vii" | "viii" | "ix" | "x" | "xi" | "xii" | "xiii" | "xx" | "xxx") {
            return w.to_uppercase();
        }
        if i > 0 && SMALL.contains(w) {
            return (*w).to_owned();
        }
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    };
    words.iter().enumerate().map(shown).collect::<Vec<_>>().join(" ")
}

pub fn source_label(src: &SkinSource) -> String {
    let name = pretty_contract_name(&src.name);
    match src.kind {
        SourceKind::Battlepass => format!("Battle Pass · {name}"),
        SourceKind::Event => format!("Event Pass · {name}"),
        SourceKind::Agent => format!("{name} · Level {}", src.level),
    }
}

/// A price seen in the live store, remembered between sessions (`prices.json`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObservedPrice {
    pub vp: i64,
    pub at: i64,
}

/// Store-offer prices by skin id, and whether a complete list was loaded at all.
#[derive(Clone, Debug, Default)]
pub struct OfferPrices {
    pub by_skin: HashMap<String, i64>,
    pub loaded: bool,
}

/// `skin-prices.json`: the wiki price list.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PriceList {
    /// YYYY-MM-DD the list was built.
    pub date: String,
    pub prices: BTreeMap<String, i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceSource {
    Store,
    Offers,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApproxBasis {
    Collection,
    Tier,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PriceQuote {
    /// `seen` is when your store showed it.
    Exact {
        vp: i64,
        source: PriceSource,
        seen: Option<i64>,
    },
    Approx {
        vp: i64,
        basis: ApproxBasis,
    },
    /// Not sold: a contract reward.
    Reward {
        label: String,
        kind: SourceKind,
    },
    /// A full offers list lacks it.
    NotSold,
    Unavailable,
}

impl PriceQuote {
    pub fn vp(&self) -> Option<i64> {
        match self {
            Self::Exact { vp, .. } | Self::Approx { vp, .. } => Some(*vp),
            _ => None,
        }
    }
}

/// One skin's quote without approximation.
pub fn quote_for(skin: &CatalogSkin, observed: &HashMap<String, ObservedPrice>, offers: &OfferPrices, list: &PriceList) -> PriceQuote {
    if let Some(seen) = observed.get(&skin.id).filter(|s| s.vp > 0) {
        return PriceQuote::Exact { vp: seen.vp, source: PriceSource::Store, seen: Some(seen.at) };
    }
    if let Some(vp) = offers.by_skin.get(&skin.id).filter(|vp| **vp > 0) {
        return PriceQuote::Exact { vp: *vp, source: PriceSource::Offers, seen: None };
    }
    if let Some(vp) = list.prices.get(&skin.id).filter(|vp| **vp > 0) {
        return PriceQuote::Exact { vp: *vp, source: PriceSource::List, seen: None };
    }
    match &skin.source {
        Some(s) => PriceQuote::Reward { label: source_label(s), kind: s.kind },
        None if offers.loaded => PriceQuote::NotSold,
        None => PriceQuote::Unavailable,
    }
}

/// The most frequent value; the higher one on a tie.
fn most_common(values: &[i64]) -> Option<i64> {
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    for v in values {
        *counts.entry(*v).or_default() += 1;
    }
    counts.into_iter().max_by_key(|(v, n)| (*n, *v)).map(|(v, _)| v)
}

/// The upper median.
fn median(values: &[i64]) -> Option<i64> {
    let mut s = values.to_vec();
    s.sort_unstable();
    s.get(s.len() / 2).copied()
}

pub type PriceMap = HashMap<String, PriceQuote>;

/// Every catalog skin's quote. With no known price and no contract, a skin gets what its collection's other skins cost
/// (melee and guns apart), else its edition's usual price, and says that it is an approximation.
pub fn build_price_map(skins: &[CatalogSkin], weapons: &[CatalogWeapon], observed: &HashMap<String, ObservedPrice>, offers: &OfferPrices, list: &PriceList) -> PriceMap {
    let melee: HashSet<&str> = weapons.iter().filter(|w| w.category == "Melee").map(|w| w.id.as_str()).collect();
    let is_melee = |s: &CatalogSkin| melee.contains(s.weapon_id.as_str());
    let mut out = PriceMap::with_capacity(skins.len());
    let mut by_theme: HashMap<(&str, bool), Vec<i64>> = HashMap::new();
    let mut by_tier: HashMap<(&str, bool), Vec<i64>> = HashMap::new();
    let set = |id: &'_ Option<String>| id.as_deref().filter(|s| !s.is_empty()).map(str::to_owned);
    for s in skins {
        let q = quote_for(s, observed, offers, list);
        if let PriceQuote::Exact { vp, .. } = q {
            if let Some(t) = s.theme_id.as_deref().filter(|t| !t.is_empty()) {
                by_theme.entry((t, is_melee(s))).or_default().push(vp);
            }
            if let Some(t) = s.tier_id.as_deref().filter(|t| !t.is_empty()) {
                by_tier.entry((t, is_melee(s))).or_default().push(vp);
            }
        }
        out.insert(s.id.clone(), q);
    }
    for s in skins.iter().filter(|s| out.get(&s.id) == Some(&PriceQuote::Unavailable)).collect::<Vec<_>>() {
        let near = |m: &HashMap<(&str, bool), Vec<i64>>, id: Option<String>, pick: fn(&[i64]) -> Option<i64>| pick(m.get(&(id?.as_str(), is_melee(s)))?);
        let quote = near(&by_theme, set(&s.theme_id), most_common)
            .map(|vp| PriceQuote::Approx { vp, basis: ApproxBasis::Collection })
            .or_else(|| near(&by_tier, set(&s.tier_id), median).map(|vp| PriceQuote::Approx { vp, basis: ApproxBasis::Tier }));
        if let Some(q) = quote {
            out.insert(s.id.clone(), q);
        }
    }
    out
}

/// List prices (before any discount) the store just showed. True when something was new.
pub fn record_prices(seen: &mut HashMap<String, ObservedPrice>, view: &ShopView, now: i64) -> bool {
    let bundles = view.bundles.iter().flatten().flat_map(|b| &b.items);
    let night = view.night.iter().flat_map(|n| &n.items);
    let items: Vec<&ShopItem> = view.daily.iter().chain(night).chain(bundles).collect();
    let mut changed = false;
    for i in items {
        let vp = i.base_cost.filter(|v| *v > 0).unwrap_or(i.cost);
        let Some(id) = i.skin_id.as_ref().filter(|_| vp > 0) else {
            continue;
        };
        changed |= seen.insert(id.clone(), ObservedPrice { vp, at: now }).is_none_or(|p| p.vp != vp);
    }
    changed
}

/// What a price tag says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuoteText {
    pub primary: String,
    pub secondary: Option<&'static str>,
    pub short: Option<&'static str>,
}

pub fn describe_quote(q: Option<&PriceQuote>) -> QuoteText {
    let text = |primary: &str, short| QuoteText { primary: primary.into(), secondary: None, short };
    match q {
        None => text("—", None),
        Some(PriceQuote::Exact { vp, .. }) => QuoteText { primary: fmt_num(*vp), secondary: Some("VP"), short: None },
        Some(PriceQuote::Approx { vp, .. }) => QuoteText { primary: format!("≈ {}", fmt_num(*vp)), secondary: Some("VP"), short: None },
        Some(PriceQuote::Reward { label, kind }) => text(
            label,
            Some(match kind {
                SourceKind::Battlepass => "Battle Pass",
                SourceKind::Event => "Event Pass",
                SourceKind::Agent => "Agent gear",
            }),
        ),
        Some(PriceQuote::NotSold) => text("Not sold separately", Some("Not sold")),
        Some(PriceQuote::Unavailable) => text("Price not available", Some("No price")),
    }
}

/// `tests/pricing.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{NightMarket, ShopBundle};

    fn skin(id: &str, weapon: &str, tier: &str, theme: Option<&str>) -> CatalogSkin {
        CatalogSkin { id: id.into(), name: id.into(), weapon_id: weapon.into(), tier_id: (!tier.is_empty()).then(|| tier.into()), theme_id: theme.map(Into::into), ..Default::default() }
    }
    fn reward(id: &str, name: &str) -> CatalogSkin {
        CatalogSkin { source: Some(SkinSource { kind: SourceKind::Battlepass, name: name.into(), level: 5 }), ..skin(id, "w-rifle", "t-sel", None) }
    }
    fn weapons() -> Vec<CatalogWeapon> {
        [("w-rifle", "Rifle"), ("w-melee", "Melee"), ("w-pistol", "Sidearm")].map(|(id, c)| CatalogWeapon { id: id.into(), category: c.into(), ..Default::default() }).into()
    }
    fn seen(id: &str, vp: i64) -> HashMap<String, ObservedPrice> {
        HashMap::from([(id.to_owned(), ObservedPrice { vp, at: 1 })])
    }
    fn offers(list: &[(&str, i64)], loaded: bool) -> OfferPrices {
        OfferPrices { by_skin: list.iter().map(|(k, v)| (k.to_string(), *v)).collect(), loaded }
    }
    fn exact(vp: i64, source: PriceSource) -> impl Fn(&PriceQuote) -> bool {
        move |q| matches!(q, PriceQuote::Exact { vp: v, source: s, .. } if *v == vp && *s == source)
    }

    #[test]
    fn your_store_then_offers_then_reward_then_nothing() {
        let (a, d, none) = (skin("a", "w-rifle", "t-pre", None), reward("d", "DIMENSION: ACT 2"), PriceList::default());
        let o = offers(&[("a", 1875)], true);
        assert!(exact(1675, PriceSource::Store)(&quote_for(&a, &seen("a", 1675), &o, &none)));
        assert!(exact(1875, PriceSource::Offers)(&quote_for(&a, &HashMap::new(), &o, &none)));
        assert_eq!(quote_for(&d, &HashMap::new(), &o, &none), PriceQuote::Reward { label: "Battle Pass · Dimension Act 2".into(), kind: SourceKind::Battlepass });
        assert!(exact(999, PriceSource::Store)(&quote_for(&d, &seen("d", 999), &o, &none)));
        let c = skin("c", "w-rifle", "t-sel", None);
        assert_eq!(quote_for(&c, &HashMap::new(), &OfferPrices::default(), &none), PriceQuote::Unavailable);
        assert_eq!(quote_for(&c, &HashMap::new(), &offers(&[], true), &none), PriceQuote::NotSold);
    }

    #[test]
    fn approximates_newer_skins_from_their_collection_else_their_edition() {
        let skins = [
            skin("a", "w-rifle", "t-pre", None),
            skin("p1", "w-rifle", "t-ex", Some("prime")),
            skin("p2", "w-pistol", "t-ex", Some("prime")),
            skin("pNew", "w-pistol", "t-ex", Some("prime")),
            skin("k1", "w-melee", "t-ex", Some("other")),
            skin("kNew", "w-melee", "t-ex", Some("brand-new")),
            skin("gNew", "w-rifle", "t-ex", Some("brand-new")),
            reward("bp", "V26: ACT 3"),
            skin("noTier", "w-rifle", "", None),
        ];
        let list = PriceList { date: "2026-11-05".into(), prices: [("a", 1775), ("p1", 2175), ("p2", 2175), ("k1", 4350)].map(|(k, v)| (k.to_owned(), v)).into() };
        let m = build_price_map(&skins, &weapons(), &HashMap::new(), &OfferPrices::default(), &list);
        assert_eq!(m.len(), skins.len());
        assert_eq!(m["pNew"], PriceQuote::Approx { vp: 2175, basis: ApproxBasis::Collection });
        assert_eq!(m["gNew"], PriceQuote::Approx { vp: 2175, basis: ApproxBasis::Tier });
        assert_eq!(m["kNew"], PriceQuote::Approx { vp: 4350, basis: ApproxBasis::Tier });
        assert!(matches!(m["bp"], PriceQuote::Reward { .. }));
        assert_eq!(m["noTier"], PriceQuote::Unavailable);
        let m = build_price_map(&skins, &weapons(), &seen("gNew", 2675), &offers(&[("p1", 2475)], false), &list);
        assert!(exact(2675, PriceSource::Store)(&m["gNew"]) && exact(2475, PriceSource::Offers)(&m["p1"]) && exact(2175, PriceSource::List)(&m["p2"]));
    }

    #[test]
    fn only_approximations_carry_the_almost_equal_sign() {
        let d = |q: PriceQuote| describe_quote(Some(&q));
        assert_eq!(d(PriceQuote::Exact { vp: 1775, source: PriceSource::Offers, seen: None }), QuoteText { primary: "1,775".into(), secondary: Some("VP"), short: None });
        assert_eq!(d(PriceQuote::Approx { vp: 2175, basis: ApproxBasis::Tier }).primary, "≈ 2,175");
        assert_eq!(d(PriceQuote::NotSold).short, Some("Not sold"));
        assert_eq!(d(PriceQuote::Unavailable).primary, "Price not available");
        assert_eq!(d(PriceQuote::Reward { label: "Gekko Gear · Level 10".into(), kind: SourceKind::Agent }).short, Some("Agent gear"));
    }

    #[test]
    fn formats_contract_names() {
        for (raw, want) in [
            ("DIMENSION: ACT 2", "Dimension Act 2"),
            ("GEKKO GEAR", "Gekko Gear"),
            ("SEASON 2025 // ACT VI", "Season 2025 Act VI"),
            ("EPISODE 9: ACT III", "Episode 9 Act III"),
            ("THE DIVIDE", "The Divide"),
        ] {
            assert_eq!(pretty_contract_name(raw), want);
        }
        assert_eq!(source_label(&SkinSource { kind: SourceKind::Agent, name: "GEKKO GEAR".into(), level: 10 }), "Gekko Gear · Level 10");
    }

    #[test]
    fn remembers_list_prices_not_sale_prices() {
        let item = |id: Option<&str>, cost, base| ShopItem { skin_id: id.map(Into::into), cost, base_cost: base, ..Default::default() };
        let view = ShopView {
            daily: vec![item(Some("a"), 1775, None)],
            night: Some(NightMarket { items: vec![item(Some("c"), 600, Some(875))], ends_at: None }),
            bundles: Some(vec![ShopBundle { items: vec![item(Some("b"), 4455, Some(4950))], ..Default::default() }]),
            ..Default::default()
        };
        let mut book = HashMap::new();
        assert!(record_prices(&mut book, &view, 7));
        assert_eq!((book["a"].vp, book["c"].vp, book["b"].vp), (1775, 875, 4950));
        assert!(!record_prices(&mut book, &view, 8));
        let nothing = ShopView { daily: vec![item(None, 500, None), item(Some("z"), 0, None)], ..Default::default() };
        assert!(!record_prices(&mut book, &nothing, 9));
    }
}
