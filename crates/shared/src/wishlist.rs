//! The watchlist (`shared/wishlist.ts`): each account's own, and one alert for each time a skin is in its store.

use crate::types::{ShopItem, ShopView};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WishAccount {
    pub skin_ids: Vec<String>,
    /// When it was last in this account's store. Fresh stores only.
    pub seen: BTreeMap<String, i64>,
    /// One for each time in the store: when the alert went out.
    pub notified: BTreeMap<String, i64>,
}

/// `wishlist.json`, version 2. Version 1 was one list for everyone; it seeds each account when it is first used.
#[derive(Clone, Debug, Serialize)]
pub struct Wishlist {
    version: u8,
    accounts: BTreeMap<String, WishAccount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    legacy: Option<Vec<String>>,
}

impl Default for Wishlist {
    fn default() -> Self {
        Self { version: 2, accounts: BTreeMap::new(), legacy: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Daily,
    Night,
    Bundle,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub skin_id: String,
    pub name: String,
    pub kind: Kind,
}

const KEEP_MS: i64 = 45 * 86_400_000;

fn is_id(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s| is_id(s)).map(str::to_owned).collect()
}

impl WishAccount {
    /// Marks what is in this fresh store and says what is new in it.
    fn check(&mut self, shop: &ShopView, now: i64) -> Vec<Hit> {
        if self.skin_ids.is_empty() {
            return Vec::new();
        }
        let of = |items: &[ShopItem], kind: Kind, ends: Option<i64>| items.iter().filter_map(|i| Some((i.skin_id.clone()?, i.name.clone(), kind, ends))).collect::<Vec<_>>();
        let mut offers = of(&shop.daily, Kind::Daily, shop.daily_ends_at);
        offers.extend(shop.night.iter().flat_map(|n| of(&n.items, Kind::Night, n.ends_at)));
        offers.extend(shop.bundles.iter().flatten().flat_map(|b| of(&b.items, Kind::Bundle, b.ends_at)));
        let (mut hits, mut said) = (Vec::new(), HashSet::new());
        for (skin_id, name, kind, ends) in offers {
            if !self.skin_ids.contains(&skin_id) {
                continue;
            }
            self.seen.insert(skin_id.clone(), now);
            let end = ends.map_or_else(|| format!("d{}", now.div_euclid(86_400_000)), |e| ((e as f64 / 60_000.0).round() as i64).to_string());
            let word = match kind {
                Kind::Daily => "daily",
                Kind::Night => "night",
                Kind::Bundle => "bundle",
            };
            // Every place it is in is marked, also those told in one alert.
            if self.notified.insert(format!("{skin_id}:{word}:{end}"), now).is_none() && said.insert(skin_id.clone()) {
                hits.push(Hit { skin_id, name, kind });
            }
        }
        self.notified.retain(|_, t| now - *t <= KEEP_MS);
        hits
    }

    pub fn last_alert(&self, skin: &str) -> Option<i64> {
        self.notified.iter().filter(|(k, _)| k.split(':').next() == Some(skin)).map(|(_, t)| *t).max()
    }
}

impl Wishlist {
    pub fn read(raw: &Value) -> Self {
        let mut w = Self::default();
        if raw["version"] == 2 && raw["accounts"].is_object() {
            for (k, v) in raw["accounts"].as_object().into_iter().flatten().filter(|(k, v)| is_id(k) && v.is_object()) {
                let times = |v: &Value| v.as_object().into_iter().flatten().filter_map(|(k, t)| Some((k.clone(), t.as_f64()? as i64))).collect();
                w.accounts.insert(k.clone(), WishAccount { skin_ids: ids(&v["skinIds"]), seen: times(&v["seen"]), notified: times(&v["notified"]) });
            }
            w.legacy = raw["legacy"].is_array().then(|| ids(&raw["legacy"]));
        } else {
            w.legacy = Some(ids(&raw["skinIds"])).filter(|l| !l.is_empty());
        }
        w
    }

    pub fn account(&self, puuid: &str) -> Option<&WishAccount> {
        self.accounts.get(puuid)
    }

    pub fn ids(&self, puuid: Option<&str>) -> Vec<String> {
        puuid.and_then(|p| self.accounts.get(p)).map(|a| a.skin_ids.clone()).or_else(|| self.legacy.clone()).unwrap_or_default()
    }

    fn of(&mut self, puuid: &str) -> &mut WishAccount {
        let legacy = &self.legacy;
        self.accounts.entry(puuid.into()).or_insert_with(|| WishAccount { skin_ids: legacy.clone().unwrap_or_default(), ..Default::default() })
    }

    pub fn toggle(&mut self, puuid: &str, skin: &str) {
        let (a, id) = (self.of(puuid), skin.to_lowercase());
        match a.skin_ids.iter().position(|s| *s == id) {
            Some(i) => _ = a.skin_ids.remove(i),
            None => a.skin_ids.push(id),
        }
    }

    /// A store that just came from Riot. The new alerts, and whether anything has to be saved.
    pub fn check(&mut self, puuid: &str, shop: &ShopView, now: i64) -> (Vec<Hit>, bool) {
        if !self.accounts.contains_key(puuid) && self.legacy.as_ref().is_none_or(Vec::is_empty) {
            return (Vec::new(), false);
        }
        let a = self.of(puuid);
        let before = a.clone();
        let hits = a.check(shop, now);
        let changed = *a != before;
        (hits, changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::NightMarket;
    use serde_json::json;

    const ME: &str = "a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa";
    const SKIN: &str = "11111111-2222-3333-4444-555555555555";

    fn shop(ends: i64) -> ShopView {
        let i = ShopItem { skin_id: Some(SKIN.into()), name: "Reaver".into(), ..Default::default() };
        ShopView { daily: vec![i.clone()], daily_ends_at: Some(ends), night: Some(NightMarket { items: vec![i], ends_at: Some(ends) }), ..Default::default() }
    }

    #[test]
    fn one_alert_for_each_time_in_the_store() {
        let mut w = Wishlist::default();
        assert_eq!(w.check(ME, &shop(60_000), 1), (vec![], false));
        w.toggle(ME, &SKIN.to_uppercase());
        let (hits, changed) = w.check(ME, &shop(60_000), 5);
        assert_eq!((hits.len(), hits[0].kind, changed), (1, Kind::Daily, true));
        assert!(w.check(ME, &shop(60_000), 9).0.is_empty());
        assert_eq!((w.account(ME).unwrap().seen[SKIN], w.account(ME).unwrap().last_alert(SKIN)), (9, Some(9)));
        assert_eq!(w.check(ME, &shop(86_460_000), 10).0.len(), 1);
        w.toggle(ME, SKIN);
        assert!(w.ids(Some(ME)).is_empty() && w.check(ME, &shop(5), 11).0.is_empty());
    }

    #[test]
    fn the_old_shared_list_seeds_each_account() {
        let w = Wishlist::read(&json!({ "skinIds": [SKIN, "x", 4], "notified": [] }));
        assert_eq!((w.ids(None), w.ids(Some(ME))), (vec![SKIN.to_owned()], vec![SKIN.to_owned()]));
        let mut two = Wishlist::read(&serde_json::to_value(&w).unwrap());
        two.toggle(ME, SKIN);
        let two = Wishlist::read(&serde_json::to_value(&two).unwrap());
        assert_eq!((two.ids(Some(ME)).len(), two.ids(None).len()), (0, 1));
    }
}
