//! `shared/offers.ts`: every skin's price from the HenrikDev API (unofficial, third party), in the two shapes it has had.
//!
//! HenrikDev's own description now says the list is gone ("RiotImplementationRemoved"). The reading stays, so prices come
//! back by themselves if the list ever does.

use crate::types::CatalogSkin;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

const VP: &str = "85ad13f7-3d1b-5128-9eb2-7cd8ee0b5741";
const SKIN_LEVEL: &str = "e7c63390-eda7-46e0-bb7a-a6abdacd2433";

/// Ids in lower case, prices in VP.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offers {
    pub levels: BTreeMap<String, i64>,
    /// Only where the answer names the skin itself.
    pub skins: BTreeMap<String, i64>,
}

impl Offers {
    pub fn len(&self) -> usize {
        self.levels.len() + self.skins.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `None` for anything that is neither shape, or holds no skin.
    ///
    /// The older one is Riot's own: `data.Offers[]` with a cost for each currency and what you get for it. The newer one is
    /// a flat list: `data[]` with a type, a price and ids.
    pub fn read(body: &Value) -> Option<Self> {
        let data = body.get("data").unwrap_or(body);
        let mut out = Self::default();
        if let Some(list) = data["Offers"].as_array() {
            for o in list {
                let Some(vp) = price(&o["Cost"][VP]) else { continue };
                let levels = o["Rewards"].as_array().into_iter().flatten().filter(|r| id(&r["ItemTypeID"]).as_deref() == Some(SKIN_LEVEL));
                out.levels.extend(levels.filter_map(|r| Some((id(&r["ItemID"])?, vp))));
            }
        } else {
            for o in data.as_array()?.iter().filter(|o| o["type"] == "skin_level") {
                let Some(vp) = price(&o["cost"]) else { continue };
                out.levels.extend(id(&o["offer_id"]).map(|i| (i, vp)));
                out.skins.extend(id(&o["skin_id"]).map(|i| (i, vp)));
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// By skin. What the store sells is a skin's first level.
    pub fn by_skin(&self, skins: &[CatalogSkin]) -> HashMap<String, i64> {
        let of = |s: &CatalogSkin| self.skins.get(&s.id).or_else(|| self.levels.get(&s.levels.first()?.id.to_lowercase())).copied();
        skins.iter().filter_map(|s| Some((s.id.clone(), of(s)?))).collect()
    }
}

fn id(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_lowercase)
}

fn price(v: &Value) -> Option<i64> {
    let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())?;
    (n.is_finite() && n > 0.0).then_some(n.round() as i64)
}

/// How many skins that are for sale (contract rewards aren't) have a price, and the names of those without one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    pub total: usize,
    pub priced: usize,
    pub missing: Vec<String>,
}

pub fn coverage(skins: &[CatalogSkin], prices: &HashMap<String, i64>) -> Coverage {
    let mut c = Coverage::default();
    for s in skins.iter().filter(|s| s.source.is_none()) {
        c.total += 1;
        if prices.contains_key(&s.id) {
            c.priced += 1;
        } else {
            c.missing.push(s.name.clone());
        }
    }
    c
}

/// `tests/pricing.test.ts`, "HenrikDev store offers"
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CatalogLevel, SkinSource, SourceKind};
    use serde_json::json;

    fn map(l: &[(&str, i64)]) -> BTreeMap<String, i64> {
        l.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn reads_riots_own_shape_and_takes_only_skins_with_a_vp_price() {
        let offer = |cost: Value, kind: &str, item: &str| json!({ "Cost": cost, "Rewards": [{ "ItemTypeID": kind, "ItemID": item, "Quantity": 1 }] });
        let body = json!({ "status": 200, "data": { "Offers": [
            offer(json!({ VP: 1775 }), SKIN_LEVEL, "A-L1"),
            offer(json!({ VP: 475 }), "dd3bf334-87f3-40bd-b043-682a57a8dc3a", "B1"),
            offer(json!({ VP: 0 }), SKIN_LEVEL, "free-l1"),
            offer(json!({ "other-currency": 10 }), SKIN_LEVEL, "kc-l1"),
        ] } });
        assert_eq!(Offers::read(&body), Some(Offers { levels: map(&[("a-l1", 1775)]), skins: map(&[]) }));
    }

    #[test]
    fn reads_the_flat_shape_and_nothing_else() {
        let flat = json!({ "data": [{ "offer_id": "B-L1", "cost": 4350, "type": "skin_level", "skin_id": "b" }, { "offer_id": "x", "cost": 9, "type": "buddy" }] });
        assert_eq!(Offers::read(&flat), Some(Offers { levels: map(&[("b-l1", 4350)]), skins: map(&[("b", 4350)]) }));
        for no in [json!({ "errors": [{ "message": "Unauthorized", "status": 401 }] }), json!({ "data": { "Offers": [] } }), json!({ "data": [null, 5] }), json!([]), Value::Null] {
            assert_eq!(Offers::read(&no), None, "{no}");
        }
    }

    #[test]
    fn a_skin_costs_what_its_first_level_does_and_rewards_dont_count_as_missing() {
        let skin = |id: &str, reward: bool| CatalogSkin {
            id: id.into(),
            name: id.to_uppercase(),
            levels: vec![CatalogLevel { id: format!("{id}-L1"), ..Default::default() }],
            source: reward.then(|| SkinSource { kind: SourceKind::Battlepass, name: "ACT 2".into(), level: 12 }),
            ..Default::default()
        };
        let skins = [skin("a", false), skin("b", false), skin("c", false), skin("d", true)];
        let prices = Offers { levels: map(&[("a-l1", 1875)]), skins: map(&[("b", 4350)]) }.by_skin(&skins);
        assert_eq!(prices, HashMap::from([("a".to_owned(), 1875), ("b".to_owned(), 4350)]));
        assert_eq!(coverage(&skins, &prices), Coverage { total: 3, priced: 2, missing: vec!["C".into()] });
    }
}
