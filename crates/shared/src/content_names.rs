//! `shared/contentNames.ts`: skin names from Riot's own list of content (HenrikDev `/valorant/v1/content`). On patch day it
//! knows new skins before valorant-api.com does. Names only, no pictures.

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentName {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_id: Option<String>,
}

/// By level id (what a store offer names) and by skin id, in lower case.
pub type ContentNames = BTreeMap<String, ContentName>;

/// A level's asset is called like its skin's with `_LvN` added: `Default__Burst_HypeBeast3_Lv1_PrimaryAsset_C` belongs to
/// `Default__Burst_HypeBeast3_PrimaryAsset_C`. Where no skin fits, the level's own name serves, without its " Level 3".
pub fn read(body: &Value) -> ContentNames {
    static LEVEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)_lv[0-9]+(_primaryasset)").expect("a good pattern"));
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+Level\s+[0-9]+$").expect("a good pattern"));
    let data = body.get("data").unwrap_or(body);
    let list = |k: &str| data[k].as_array().map_or(&[][..], Vec::as_slice);
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let of = |v: &Value| Some((v["id"].as_str()?.to_lowercase(), clean(v["name"].as_str()?)));

    let skins: HashMap<String, (String, String)> = list("skins").iter().filter_map(|s| Some((s["assetName"].as_str()?.to_lowercase(), of(s)?))).collect();
    let mut out = ContentNames::new();
    for l in list("skinLevels") {
        let Some((id, own)) = of(l) else { continue };
        let skin = l["assetName"].as_str().and_then(|a| skins.get(&LEVEL.replace(a, "$1").to_lowercase()));
        let name = skin.map_or_else(|| SUFFIX.replace(&own, "").into_owned(), |s| s.1.clone());
        if !name.is_empty() {
            out.insert(id, ContentName { name, skin_id: skin.map(|s| s.0.clone()) });
        }
    }
    for (id, name) in skins.into_values().filter(|s| !s.1.is_empty()) {
        out.entry(id.clone()).or_insert(ContentName { name, skin_id: Some(id) });
    }
    out
}

/// `tests/contentNames.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_stores_level_ids_find_their_skins_names() {
        // Trimmed from the real answer on 2026-12-03 (Prime 3.0, patch 13.11).
        let real = json!({ "status": 200, "data": {
            "skins": [
                { "id": "8CC15C34-4001-E285-6495-7C81DBF049CF", "name": "Prime Warden", "assetName": "Default__BattleRifle_HypeBeast3_PrimaryAsset_C" },
                { "id": "dec5f6a0-434d-44f9-4b32-02a78ed623f3", "name": "Prime Kunai", "assetName": "Default__Melee_HypeBeast3_PrimaryAsset_C" },
            ],
            "skinLevels": [
                { "id": "2625c46f-49e7-c8fc-842c-e98968cb0308", "name": "Prime Warden", "assetName": "Default__BattleRifle_HypeBeast3_Lv1_PrimaryAsset_C" },
                { "id": "0e5da88e-4c2f-c27c-c626-9e991db3bbd5", "name": "Prime Warden Level 2", "assetName": "Default__BattleRifle_HypeBeast3_Lv2_PrimaryAsset_C" },
                { "id": "d08d8dfe-456f-e3c0-932d-58bdb8a51c87", "name": "Prime Kunai", "assetName": "Default__Melee_HypeBeast3_Lv1_PrimaryAsset_C" },
                // No skin fits this one.
                { "id": "aaaaaaaa-0000-0000-0000-000000000000", "name": "Orphan Vandal Level 3", "assetName": "Default__AK_Orphan_Lv3_PrimaryAsset_C" },
                { "id": 42, "name": null },
            ],
        } });
        let n = read(&real);
        let warden = ContentName { name: "Prime Warden".into(), skin_id: Some("8cc15c34-4001-e285-6495-7c81dbf049cf".into()) };
        assert_eq!(n["2625c46f-49e7-c8fc-842c-e98968cb0308"], warden);
        assert_eq!(n["0e5da88e-4c2f-c27c-c626-9e991db3bbd5"], warden);
        assert_eq!(n["8cc15c34-4001-e285-6495-7c81dbf049cf"], warden);
        assert_eq!(n["d08d8dfe-456f-e3c0-932d-58bdb8a51c87"].name, "Prime Kunai");
        assert_eq!(n["aaaaaaaa-0000-0000-0000-000000000000"], ContentName { name: "Orphan Vandal".into(), skin_id: None });
        assert_eq!(n.len(), 6);
    }

    #[test]
    fn nonsense_is_no_names() {
        for v in [Value::Null, json!({ "data": { "skins": "x", "skinLevels": {} } }), json!([1]), json!({ "data": { "skins": [{ "id": "a", "name": " ", "assetName": "x" }] } })] {
            assert!(read(&v).is_empty(), "{v}");
        }
    }
}
