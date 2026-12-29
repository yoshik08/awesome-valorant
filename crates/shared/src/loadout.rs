//! What you have equipped (`core/services/loadout.ts`, `shared/loadoutArt.ts`): Riot's loadout read, changed and merged
//! back into Riot's own object, and what a gun looks like at the level and variant it is on. Pure.

use crate::skin_art::catalog_skin_art;
use crate::types::{CatalogSkin, CatalogWeapon};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const SPRAY: &str = "d5f120f8-ff8c-4aac-92ea-f2b5acbe9475";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Gun {
    pub weapon_id: String,
    pub skin_id: String,
    pub skin_level_id: String,
    pub chroma_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charm_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charm_level_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charm_instance_id: Option<String>,
}

impl Gun {
    fn is_like(&self, o: &Self) -> bool {
        let copy = |g: &Self| g.charm_instance_id.clone().unwrap_or_default();
        self.skin_id == o.skin_id && self.skin_level_id == o.skin_level_id && self.chroma_id == o.chroma_id && copy(self) == copy(o)
    }
    pub fn take_buddy_off(&mut self) {
        (self.charm_id, self.charm_level_id, self.charm_instance_id) = (None, None, None);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpraySlot {
    /// Older presets keep an id here; its place in the list counts then.
    #[serde(deserialize_with = "slot")]
    pub slot: usize,
    pub spray_id: String,
}

fn slot<'de, D: serde::Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    Ok(Value::deserialize(d)?.as_f64().map_or(usize::MAX, |n| n as usize))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Loadout {
    pub guns: Vec<Gun>,
    /// In wheel order.
    pub sprays: Vec<SpraySlot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level_border_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_level: Option<i64>,
    pub hide_account_level: bool,
    pub incognito: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub loadout: Loadout,
}

fn low(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_lowercase()
}
fn some(v: &Value) -> Option<String> {
    Some(low(v)).filter(|s| !s.is_empty())
}

impl Loadout {
    /// v3 (now): sprays among `ActiveExpressions`. v2: `Sprays`.
    pub fn read(j: &Value) -> Self {
        let sprays: Vec<String> = match j["ActiveExpressions"].as_array() {
            Some(l) => l.iter().filter(|e| low(&e["TypeID"]) == SPRAY).map(|e| low(&e["AssetID"])).collect(),
            None => j["Sprays"].as_array().into_iter().flatten().map(|e| low(&e["SprayID"])).collect(),
        };
        let gun = |g: &Value| Gun {
            weapon_id: low(&g["ID"]),
            skin_id: low(&g["SkinID"]),
            skin_level_id: low(&g["SkinLevelID"]),
            chroma_id: low(&g["ChromaID"]),
            charm_id: some(&g["CharmID"]),
            charm_level_id: some(&g["CharmLevelID"]),
            charm_instance_id: some(&g["CharmInstanceID"]),
        };
        let id = &j["Identity"];
        Self {
            guns: j["Guns"].as_array().into_iter().flatten().map(gun).collect(),
            sprays: sprays.into_iter().enumerate().map(|(slot, spray_id)| SpraySlot { slot, spray_id }).collect(),
            card_id: some(&id["PlayerCardID"]),
            title_id: some(&id["PlayerTitleID"]),
            level_border_id: some(&id["PreferredLevelBorderID"]),
            account_level: id["AccountLevel"].as_i64().filter(|n| *n > 0),
            hide_account_level: id["HideAccountLevel"] == true,
            incognito: j["Incognito"] == true,
        }
    }

    /// Riot's own current object with only our changes in it. Whatever isn't known here goes back untouched, so an
    /// unchanged loadout merges to exactly what Riot sent.
    pub fn merge_into(&self, raw: &Value) -> Value {
        let mut out = if raw.is_object() { raw.clone() } else { json!({}) };
        let mut guns = out["Guns"].as_array().cloned().unwrap_or_default();
        for rg in &mut guns {
            let id = low(&rg["ID"]);
            let Some(g) = self.guns.iter().find(|g| g.weapon_id == id) else { continue };
            let mut put = |key: &str, want: Option<&String>| {
                if some(&rg[key]).as_ref() == want {
                    return;
                }
                match (want, rg.as_object_mut()) {
                    (Some(w), Some(o)) => _ = o.insert(key.into(), json!(w)),
                    (None, Some(o)) => _ = o.remove(key),
                    _ => {}
                }
            };
            put("SkinID", Some(&g.skin_id));
            put("SkinLevelID", Some(&g.skin_level_id));
            put("ChromaID", Some(&g.chroma_id));
            let whole = g.charm_id.is_some() && g.charm_level_id.is_some() && g.charm_instance_id.is_some();
            put("CharmID", g.charm_id.as_ref().filter(|_| whole));
            put("CharmLevelID", g.charm_level_id.as_ref().filter(|_| whole));
            put("CharmInstanceID", g.charm_instance_id.as_ref().filter(|_| whole));
        }
        out["Guns"] = json!(guns);
        let spray = |slot: usize| self.sprays.iter().enumerate().find(|(i, s)| if s.slot == usize::MAX { *i == slot } else { s.slot == slot }).map(|(_, s)| &s.spray_id).filter(|s| !s.is_empty());
        if let Some(list) = out.get_mut("ActiveExpressions").and_then(Value::as_array_mut) {
            for (i, e) in list.iter_mut().filter(|e| low(&e["TypeID"]) == SPRAY).enumerate() {
                if let Some(want) = spray(i).filter(|w| low(&e["AssetID"]) != **w) {
                    e["AssetID"] = json!(want);
                }
            }
        } else if let Some(list) = out.get_mut("Sprays").and_then(Value::as_array_mut) {
            for (i, e) in list.iter_mut().enumerate() {
                if let Some(want) = spray(i).filter(|w| low(&e["SprayID"]) != **w) {
                    e["SprayID"] = json!(want);
                }
            }
        }
        if !out["Identity"].is_object() {
            out["Identity"] = json!({});
        }
        let id = &mut out["Identity"];
        for (key, want) in [("PlayerCardID", &self.card_id), ("PlayerTitleID", &self.title_id), ("PreferredLevelBorderID", &self.level_border_id)] {
            if let Some(w) = want.as_ref().filter(|w| low(&id[key]) != **w) {
                id[key] = json!(w);
            }
        }
        if (id["HideAccountLevel"] == true) != self.hide_account_level {
            id["HideAccountLevel"] = json!(self.hide_account_level);
        }
        if (out["Incognito"] == true) != self.incognito {
            out["Incognito"] = json!(self.incognito);
        }
        out
    }

    pub fn gun(&self, weapon: &str) -> Option<&Gun> {
        self.guns.iter().find(|g| g.weapon_id == weapon)
    }
    pub fn gun_mut(&mut self, weapon: &str) -> Option<&mut Gun> {
        self.guns.iter_mut().find(|g| g.weapon_id == weapon)
    }
    pub fn is_gun_changed(&self, weapon: &str, from: &Self) -> bool {
        self.gun(weapon).zip(from.gun(weapon)).is_some_and(|(a, b)| !a.is_like(b))
    }

    /// How many things differ from what Riot has.
    pub fn changes(&self, from: &Self) -> usize {
        let same = [self.card_id == from.card_id, self.title_id == from.title_id, self.incognito == from.incognito, self.hide_account_level == from.hide_account_level];
        self.guns.iter().filter(|g| self.is_gun_changed(&g.weapon_id, from)).count()
            + self.sprays.iter().enumerate().filter(|(i, s)| from.sprays.get(*i).is_none_or(|o| o.spray_id != s.spray_id)).count()
            + same.iter().filter(|s| !**s).count()
    }

    /// Puts a buddy on a weapon. You own a copy or two: when all are on other weapons, one moves over as in the game, and
    /// that weapon is the answer.
    pub fn put_buddy(&mut self, weapon: &str, buddy: &str, level: &str, copies: &[String]) -> Option<String> {
        let mine = self.gun(weapon).and_then(|g| g.charm_instance_id.clone());
        let used = |i: &String| self.guns.iter().any(|g| g.charm_instance_id.as_ref() == Some(i));
        let copy = copies.iter().find(|i| Some(*i) == mine.as_ref() || !used(i)).or(copies.first())?.clone();
        let mut from = None;
        for g in &mut self.guns {
            if g.weapon_id == weapon {
                (g.charm_id, g.charm_level_id, g.charm_instance_id) = (Some(buddy.into()), Some(level.into()), Some(copy.clone()));
            } else if g.charm_instance_id.as_ref() == Some(&copy) {
                g.take_buddy_off();
                from = Some(g.weapon_id.clone());
            }
        }
        from
    }
}

/// 0 when the level isn't known.
pub fn level_index(s: &CatalogSkin, level: &str) -> usize {
    s.levels.iter().position(|l| l.id == level).unwrap_or(0)
}
pub fn is_top_level(s: &CatalogSkin, i: usize) -> bool {
    i + 1 >= s.levels.len()
}

/// Some skins (Prime, Oni, Sovereign…) show a still of the level's effect instead of the gun; those are always one of
/// these sizes, and no gun is.
pub fn is_effect_still(width: u32, height: u32) -> bool {
    matches!((width, height), (540 | 240, 240))
}

/// The gun as it looks now, best picture first. Variants only exist at the top level; below it the level's own picture
/// counts, else the nearest lower one that shows the gun. `shows_gun`: `None` while a picture hasn't been measured.
pub fn gun_art(w: &CatalogWeapon, s: Option<&CatalogSkin>, g: Option<&Gun>, mut shows_gun: impl FnMut(&str) -> Option<bool>) -> Vec<String> {
    let mut out: Vec<Option<String>> = Vec::new();
    let standard = [w.default_skin.as_ref().and_then(|d| d.icon.clone()), w.icon.clone()];
    if let Some(s) = s {
        let level = g.map_or(0, |g| level_index(s, &g.skin_level_id));
        let variant = g.and_then(|g| s.chromas.iter().position(|c| c.id == g.chroma_id)).filter(|c| *c > 0 && is_top_level(s, level));
        if let Some(c) = variant {
            out.extend([s.chromas[c].render.clone(), s.chromas[c].icon.clone(), s.icon.clone()]);
        } else {
            let own = (1..=level).rev().filter_map(|i| s.levels.get(i)?.icon.clone()).find(|u| shows_gun(u) == Some(true));
            out.extend([own, s.levels.first().and_then(|l| l.icon.clone()), s.icon.clone(), s.chromas.first().and_then(|c| c.render.clone())]);
        }
        out.extend(catalog_skin_art(s).into_iter().map(Some));
    }
    out.extend(standard);
    let mut list: Vec<String> = Vec::new();
    for u in out.into_iter().flatten() {
        if !list.contains(&u) {
            list.push(u);
        }
    }
    list
}

/// Moves a gun to a level of its skin. Below the top one only the base look exists: going down puts the variant away and
/// returns it, landing on the top again brings `held` back.
pub fn move_to_level(s: &CatalogSkin, g: &mut Gun, level: usize, held: Option<&str>) -> Option<String> {
    let variant = |id: &str| s.chromas.iter().skip(1).find(|c| c.id == id).map(|c| c.id.clone());
    let Some(l) = s.levels.get(level) else { return held.map(str::to_owned) };
    g.skin_level_id.clone_from(&l.id);
    let kept = variant(&g.chroma_id).or_else(|| variant(held?));
    if is_top_level(s, level) {
        if let Some(v) = kept {
            g.chroma_id = v;
        }
        return None;
    }
    if let Some(base) = s.chromas.first() {
        g.chroma_id.clone_from(&base.id);
    }
    kept
}

/// `tests/loadoutArt.test.ts`, `tests/features.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CatalogChroma, CatalogLevel};

    fn skin() -> CatalogSkin {
        let level = |i: usize| CatalogLevel { id: format!("l{i}"), icon: Some(format!("icon{i}")), ..Default::default() };
        let chroma = |i: usize| CatalogChroma { id: format!("c{i}"), render: Some(format!("render{i}")), ..Default::default() };
        CatalogSkin { id: "s".into(), icon: Some("skin".into()), levels: (0..4).map(level).collect(), chromas: (0..3).map(chroma).collect(), ..Default::default() }
    }

    #[test]
    fn a_gun_looks_like_its_level_and_only_the_top_one_like_its_variant() {
        let (w, s) = (CatalogWeapon { icon: Some("weapon".into()), ..Default::default() }, skin());
        let at = |level: &str, chroma: &str, ok: &dyn Fn(&str) -> Option<bool>| {
            gun_art(&w, Some(&s), Some(&Gun { skin_level_id: level.into(), chroma_id: chroma.into(), ..Default::default() }), ok)[0].clone()
        };
        assert_eq!(at("l3", "c2", &|_| None), "render2");
        assert_eq!(at("l2", "c2", &|_| Some(true)), "icon2");
        assert_eq!(at("l2", "c0", &|u| Some(u == "icon1")), "icon1");
        assert_eq!(at("l2", "c0", &|_| None), "icon0");
        assert_eq!(gun_art(&w, None, None, |_| None), ["weapon"]);
        assert!(is_effect_still(540, 240) && is_effect_still(240, 240) && !is_effect_still(512, 171));
    }

    #[test]
    fn a_variant_survives_a_trip_down_and_up() {
        let s = skin();
        let mut g = Gun { skin_level_id: "l3".into(), chroma_id: "c2".into(), ..Default::default() };
        let held = move_to_level(&s, &mut g, 1, None);
        assert_eq!((g.skin_level_id.as_str(), g.chroma_id.as_str(), held.as_deref()), ("l1", "c0", Some("c2")));
        let held = move_to_level(&s, &mut g, 0, held.as_deref());
        assert_eq!(held.as_deref(), Some("c2"));
        assert_eq!(move_to_level(&s, &mut g, 3, held.as_deref()), None);
        assert_eq!(g.chroma_id, "c2");
    }

    fn riot() -> Value {
        json!({
            "Subject": "me", "Version": 7, "New": { "x": 1 },
            "Guns": [
                { "ID": "W1", "SkinID": "S1", "SkinLevelID": "L1", "ChromaID": "C1", "CharmID": "B1", "CharmLevelID": "BL1", "CharmInstanceID": "I1", "Attachments": ["a"] },
                { "ID": "W2", "SkinID": "S2", "SkinLevelID": "L2", "ChromaID": "C2", "Attachments": [] }
            ],
            "ActiveExpressions": [{ "TypeID": SPRAY, "AssetID": "P1" }, { "TypeID": "flex", "AssetID": "F" }, { "TypeID": SPRAY, "AssetID": "P2" }],
            "Identity": { "PlayerCardID": "CARD", "PlayerTitleID": "T", "AccountLevel": 5, "HideAccountLevel": false },
            "Incognito": true
        })
    }

    #[test]
    fn an_unchanged_loadout_goes_back_as_it_came() {
        let l = Loadout::read(&riot());
        assert_eq!(l.merge_into(&riot()), riot());
        assert_eq!((l.guns[0].skin_id.as_str(), l.sprays.len(), l.account_level, l.incognito), ("s1", 2, Some(5), true));
        let v2 = json!({ "Guns": [], "Sprays": [{ "EquipSlotID": "x", "SprayID": "P" }], "Identity": {}, "Incognito": false });
        let mut l = Loadout::read(&v2);
        assert_eq!(l.merge_into(&v2), v2);
        l.sprays[0].spray_id = "q".into();
        assert_eq!(l.merge_into(&v2)["Sprays"][0], json!({ "EquipSlotID": "x", "SprayID": "q" }));
    }

    #[test]
    fn only_changes_are_written() {
        let before = Loadout::read(&riot());
        let mut l = before.clone();
        assert_eq!(l.changes(&before), 0);
        assert_eq!(l.put_buddy("w2", "b1", "bl1", &["i1".into()]).as_deref(), Some("w1"));
        l.gun_mut("w2").unwrap().skin_id = "s9".into();
        l.sprays[1].spray_id = "p9".into();
        l.incognito = false;
        assert_eq!(l.changes(&before), 4);
        let out = l.merge_into(&riot());
        assert_eq!(out["Guns"][0], json!({ "ID": "W1", "SkinID": "S1", "SkinLevelID": "L1", "ChromaID": "C1", "Attachments": ["a"] }));
        assert_eq!((&out["Guns"][1]["SkinID"], &out["Guns"][1]["SkinLevelID"], &out["Guns"][1]["CharmInstanceID"]), (&json!("s9"), &json!("L2"), &json!("i1")));
        assert_eq!((&out["ActiveExpressions"][1]["AssetID"], &out["ActiveExpressions"][2]["AssetID"]), (&json!("F"), &json!("p9")));
        assert_eq!((&out["Incognito"], &out["New"]["x"], &out["Version"]), (&json!(false), &json!(1), &json!(7)));
    }

    #[test]
    fn old_presets_count_their_sprays_by_place() {
        let l: Loadout = serde_json::from_value(json!({ "status": "ready", "guns": [], "sprays": [{ "slot": "uuid", "sprayId": "a" }, { "slot": "uuid2", "sprayId": "b" }], "cardId": "c" })).unwrap();
        assert_eq!(l.merge_into(&json!({ "Sprays": [{ "SprayID": "x" }, { "SprayID": "y" }] }))["Sprays"][1]["SprayID"], "b");
    }
}
