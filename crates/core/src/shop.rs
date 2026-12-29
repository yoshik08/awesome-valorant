//! `parseStorefront` from `core/services/shop.ts`: Riot's storefront JSON as the store screen shows it.

use serde_json::Value;
use std::collections::HashMap;
use sv_shared::content_names::ContentNames;
use sv_shared::skin_art::catalog_skin_art;
use sv_shared::types::{Catalog, ItemTier, NightMarket, ShopBundle, ShopItem, ShopStatus, ShopView, Wallet};

pub const VP: &str = "85ad13f7-3d1b-5128-9eb2-7cd8ee0b5741";
pub const RAD: &str = "e59aa87c-4cbf-517a-5983-6e81511be9b7";
pub const KC: &str = "85ca954a-41f2-ce94-9b45-8ca3dd39a00d";
const SKIN_TYPE: &str = "e7c63390-eda7-46e0-bb7a-a6abdacd2433";

/// What a skin is called until its name is known.
pub const NEW_SKIN: &str = "New skin";

/// Store offers name level ids; this resolves them to skins.
pub struct SkinLookup<'a> {
    catalog: &'a Catalog,
    /// For what the catalog doesn't know yet.
    names: &'a ContentNames,
    index: HashMap<String, usize>,
}

impl<'a> SkinLookup<'a> {
    pub fn new(catalog: &'a Catalog, names: &'a ContentNames) -> Self {
        Self { catalog, names, index: sv_shared::collection::skin_index(&catalog.skins) }
    }

    /// `pending`: newer than the catalog. The item has at most a name, and the store looks again later.
    fn item(&self, offer_id: &str, level_id: &str) -> ShopItem {
        let level = level_id.to_lowercase();
        let base = ShopItem { offer_id: offer_id.into(), level_id: Some(level.clone()), ..Default::default() };
        let Some(s) = self.index.get(&level).map(|i| &self.catalog.skins[*i]) else {
            let name = self.names.get(&level).map_or(NEW_SKIN, |n| &n.name);
            return ShopItem { name: name.into(), pending: Some(true), ..base };
        };
        let mut art = catalog_skin_art(s).into_iter();
        let tier = s.tier_id.as_ref().and_then(|id| self.catalog.tiers.iter().find(|t| t.id == *id));
        ShopItem {
            skin_id: Some(s.id.clone()),
            name: s.name.clone(),
            icon: art.next(),
            icon_alts: Some(art.collect::<Vec<_>>()).filter(|a| !a.is_empty()),
            tier: tier.map(|t| ItemTier { name: t.name.clone(), icon: t.icon.clone(), color: t.color.clone() }),
            ..base
        }
    }
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

/// VP, else the first number there is.
fn cost_of(cost: &Value) -> i64 {
    let n = number(&cost[VP]).or_else(|| cost.as_object()?.values().find_map(number));
    n.unwrap_or(0.0).round() as i64
}

fn positive(n: i64) -> Option<i64> {
    (n > 0).then_some(n)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

pub struct Storefront {
    pub daily: Vec<ShopItem>,
    pub daily_ends_at: Option<i64>,
    pub night: Option<NightMarket>,
    pub bundles: Vec<ShopBundle>,
}

pub fn parse_storefront(sf: &Value, skins: &SkinLookup<'_>, now: i64) -> Storefront {
    let ends = |v: &Value| number(v).filter(|s| *s > 0.0).map(|s| now + (s * 1000.0) as i64);
    let is_skin = |v: &Value| text(v).eq_ignore_ascii_case(SKIN_TYPE);
    let panel = &sf["SkinsPanelLayout"];
    let offers = list(&panel["SingleItemStoreOffers"]);
    let mut ids: Vec<&str> = list(&panel["SingleItemOffers"]).iter().map(text).collect();
    if ids.is_empty() {
        ids = offers.iter().map(|o| text(&o["OfferID"])).collect();
    }
    let daily = ids
        .into_iter()
        .filter(|id| !id.is_empty())
        .map(|id| {
            let offer = offers.iter().find(|o| o["OfferID"] == id).unwrap_or(&Value::Null);
            let level = offer["Rewards"][0]["ItemID"].as_str().unwrap_or(id);
            ShopItem { cost: cost_of(&offer["Cost"]), ..skins.item(id, level) }
        })
        .collect();

    let bonus = &sf["BonusStore"];
    let night: Vec<ShopItem> = list(&bonus["BonusStoreOffers"])
        .iter()
        .map(|b| {
            let offer = &b["Offer"];
            let level = offer["Rewards"][0]["ItemID"].as_str().unwrap_or(text(&offer["OfferID"]));
            let id = b["BonusOfferID"].as_str().or(offer["OfferID"].as_str()).unwrap_or(level);
            let base = cost_of(&offer["Cost"]);
            ShopItem {
                cost: positive(cost_of(&b["DiscountCosts"])).unwrap_or(base),
                base_cost: Some(base),
                discount_percent: number(&b["DiscountPercent"]).map(|p| p.round() as i64).and_then(positive),
                ..skins.item(id, level)
            }
        })
        .collect();

    let featured = &sf["FeaturedBundle"];
    let raw = match featured["Bundles"].as_array() {
        Some(l) => l.as_slice(),
        None if featured["Bundle"].is_object() => std::slice::from_ref(&featured["Bundle"]),
        None => &[],
    };
    let bundles = raw
        .iter()
        .map(|b| {
            let items = if !list(&b["Items"]).is_empty() {
                list(&b["Items"]).iter().filter(|x| is_skin(&x["Item"]["ItemTypeID"])).map(|x| bundle_item(skins, x)).collect()
            } else {
                list(&b["ItemOffers"])
                    .iter()
                    .filter(|x| is_skin(&x["Offer"]["Rewards"][0]["ItemTypeID"]))
                    .map(|x| {
                        let level = text(&x["Offer"]["Rewards"][0]["ItemID"]);
                        let base = cost_of(&x["Offer"]["Cost"]);
                        let percent = number(&x["DiscountPercent"]).unwrap_or(0.0).round() as i64;
                        let cost = if percent >= 100 { 0 } else { positive(cost_of(&x["DiscountedCost"])).unwrap_or(base) };
                        ShopItem { cost, base_cost: Some(base), discount_percent: positive(percent), ..skins.item(x["BundleItemOfferID"].as_str().unwrap_or(level), level) }
                    })
                    .collect()
            };
            ShopBundle {
                id: b["DataAssetID"].as_str().or(b["ID"].as_str()).unwrap_or_default().into(),
                name: "Featured bundle".into(),
                icon: None,
                ends_at: ends(&b["DurationRemainingInSeconds"]),
                items,
                total: positive(cost_of(&b["TotalDiscountedCost"])),
                total_base: positive(cost_of(&b["TotalBaseCost"])),
            }
        })
        .collect();
    Storefront {
        daily,
        daily_ends_at: ends(&panel["SingleItemOffersRemainingDurationInSeconds"]),
        night: (!night.is_empty()).then(|| NightMarket { items: night, ends_at: ends(&bonus["BonusStoreRemainingDurationInSeconds"]) }),
        bundles,
    }
}

/// A 0 discounted price is real when the discount is 100 %: Riot gives some items away with the bundle.
fn bundle_item(skins: &SkinLookup<'_>, x: &Value) -> ShopItem {
    let id = text(&x["Item"]["ItemID"]);
    let base = number(&x["BasePrice"]).unwrap_or(0.0).round() as i64;
    let raw = number(&x["DiscountPercent"]).unwrap_or(0.0);
    let percent = (raw * if raw <= 1.0 { 100.0 } else { 1.0 }).round() as i64;
    let cost = match number(&x["DiscountedPrice"]) {
        Some(p) if p > 0.0 || percent >= 100 => p.round() as i64,
        _ if percent >= 100 => 0,
        _ => base,
    };
    ShopItem { cost, base_cost: positive(base), discount_percent: positive(percent), ..skins.item(id, id) }
}

pub fn parse_wallet(json: &Value) -> Option<Wallet> {
    let b = json["Balances"].as_object()?;
    let of = |id: &str| b.get(id).and_then(number).unwrap_or(0.0).round() as i64;
    Some(Wallet { vp: of(VP), rad: of(RAD), kc: of(KC) })
}

/// Whether the answer says how much VP there is.
pub fn has_balance(json: &Value) -> bool {
    !json["Balances"][VP].is_null()
}

/// Riot's two answers as one store.
pub fn view_of(sf: Storefront, wallet: Option<Wallet>, source: &str, puuid: &str, now: i64) -> ShopView {
    ShopView {
        status: ShopStatus::Done,
        daily: sf.daily,
        daily_ends_at: sf.daily_ends_at,
        night: sf.night,
        bundles: Some(sf.bundles),
        wallet,
        fetched_at: Some(now),
        source: Some(source.into()),
        puuid: Some(puuid.into()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sv_shared::content_names::ContentName;
    use sv_shared::types::{CatalogLevel, CatalogSkin, CatalogTier};

    fn catalog() -> Catalog {
        let skin = CatalogSkin {
            id: "s1".into(),
            name: "Reaver Vandal".into(),
            tier_id: Some("t".into()),
            icon: Some("icon".into()),
            levels: vec![CatalogLevel { id: "lvl-1".into(), icon: Some("alt".into()), ..Default::default() }],
            ..Default::default()
        };
        Catalog { skins: vec![skin], tiers: vec![CatalogTier { id: "t".into(), name: "Premium".into(), ..Default::default() }], ..Default::default() }
    }

    #[test]
    fn reads_the_daily_store_and_marks_skins_it_does_not_know() {
        let c = catalog();
        let sf = json!({ "SkinsPanelLayout": { "SingleItemOffers": ["LVL-1", "new", "NEW-2"], "SingleItemOffersRemainingDurationInSeconds": 60, "SingleItemStoreOffers": [{ "OfferID": "LVL-1", "Cost": { VP: 1775 }, "Rewards": [{ "ItemID": "LVL-1" }] }] } });
        let names = ContentNames::from([("new-2".to_owned(), ContentName { name: "Prime Ghost".into(), skin_id: None })]);
        let s = parse_storefront(&sf, &SkinLookup::new(&c, &names), 1000);
        assert_eq!((s.daily[0].name.as_str(), s.daily[0].cost, s.daily[0].skin_id.as_deref()), ("Reaver Vandal", 1775, Some("s1")));
        assert_eq!((s.daily[0].icon.as_deref(), s.daily[0].icon_alts.as_ref().map(|a| a[0].as_str())), (Some("icon"), Some("alt")));
        assert_eq!((s.daily[1].name.as_str(), s.daily[1].pending), ("New skin", Some(true)));
        assert_eq!((s.daily[2].name.as_str(), s.daily[2].pending, s.daily[2].icon.is_none()), ("Prime Ghost", Some(true), true));
        assert_eq!((s.daily_ends_at, s.night.is_none(), s.bundles.len()), (Some(61_000), true, 0));
    }

    #[test]
    fn a_free_bundle_item_is_free_and_a_missing_discount_is_full_price() {
        let c = catalog();
        let x = |p: Value| json!({ "Item": { "ItemTypeID": SKIN_TYPE, "ItemID": "lvl-1" }, "BasePrice": 4350, "DiscountPercent": p["pct"], "DiscountedPrice": p["price"] });
        let sf = json!({ "FeaturedBundle": { "Bundles": [{ "DataAssetID": "b", "Items": [x(json!({ "pct": 1, "price": 0 })), x(json!({ "pct": 0.33, "price": 2915 })), x(json!({ "pct": 0, "price": 0 })), { "Item": { "ItemTypeID": "buddy" } }] }] } });
        let s = parse_storefront(&sf, &SkinLookup::new(&c, &ContentNames::new()), 0);
        let got: Vec<_> = s.bundles[0].items.iter().map(|i| (i.cost, i.discount_percent)).collect();
        assert_eq!(got, [(0, Some(100)), (2915, Some(33)), (4350, None)]);
    }

    #[test]
    fn nonsense_never_panics() {
        let c = catalog();
        for v in [Value::Null, json!([]), json!({ "SkinsPanelLayout": 5, "BonusStore": { "BonusStoreOffers": [null, {}] }, "FeaturedBundle": { "Bundles": [null] } })] {
            parse_storefront(&v, &SkinLookup::new(&c, &ContentNames::new()), 0);
        }
        assert_eq!(parse_wallet(&Value::Null), None);
    }
}
