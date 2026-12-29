//! The building half of `core/services/catalog.ts`: valorant-api.com's lists into the compact catalog and the extra data
//! the Hub, missions and replays read (`browse.json`). Pure. One list is held at a time, so a rebuild stays small.

use crate::skin_art::skin_art_candidates;
use crate::types::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};

/// Bumped when the saved catalog gains fields or one changes meaning. The same numbers as SexyVal's.
pub const SCHEMA: i64 = 4;

/// What a rebuild asks for, under `https://valorant-api.com/v1/`.
pub const LISTS: [&str; 14] = [
    "weapons",
    "contenttiers",
    "themes",
    "buddies",
    "sprays",
    "playercards",
    "playertitles",
    "agents?isPlayableCharacter=true",
    "maps",
    "missions",
    "contracts",
    "seasons",
    "competitivetiers",
    "version",
];
const AGENTS: &str = LISTS[7];

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}
fn lc(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_lowercase()
}
fn id(v: &Value) -> Option<String> {
    Some(lc(v)).filter(|s| !s.is_empty())
}
fn name(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}
/// "EEquippableCategory::Rifle" -> "Rifle".
fn last(v: &Value) -> String {
    v.as_str().unwrap_or_default().rsplit("::").next().unwrap_or_default().to_owned()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn count(v: &Value) -> Value {
    match v {
        Value::Number(_) => v.clone(),
        Value::String(s) => s.trim().parse::<f64>().map_or(json!(0), |n| json!(n)),
        _ => json!(0),
    }
}
fn color(v: &Value) -> Option<String> {
    v.as_str().filter(|c| (6..=8).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_hexdigit())).map(|c| format!("#{}", &c[..6]))
}
/// A JSON object without the fields that aren't there.
fn object<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    Value::Object(fields.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?))).collect::<Map<_, _>>())
}
fn opt(v: Option<String>) -> Option<Value> {
    v.map(Value::String)
}

/// Contract reward -> where a skin comes from (battle pass, event pass, agent gear), by level id.
pub fn skin_sources(contracts: &[Value]) -> HashMap<String, SkinSource> {
    let mut out = HashMap::new();
    for c in contracts {
        let kind = match c["content"]["relationType"].as_str() {
            Some("Season") => SourceKind::Battlepass,
            Some("Event") => SourceKind::Event,
            Some("Agent") => SourceKind::Agent,
            _ => continue,
        };
        let mut add = |reward: &Value, level: i64| {
            if let (Some(id), true) = (id(&reward["uuid"]), reward["type"].as_str().is_some_and(|t| t.contains("SkinLevel"))) {
                out.entry(id).or_insert_with(|| SkinSource { kind, name: name(&c["displayName"]), level });
            }
        };
        let mut n = 0;
        for ch in list(&c["content"]["chapters"]) {
            for l in list(&ch["levels"]) {
                n += 1;
                add(&l["reward"], n);
            }
            for f in list(&ch["freeRewards"]) {
                add(if f["reward"].is_null() { f } else { &f["reward"] }, n.max(1));
            }
        }
    }
    out
}

/// Agent developer name -> that agent's Agent Mastery player card (`shared/mastery.ts`): Riot files them under
/// `PlayerCards/Bloomline/Bloomline_<dev>_<n>/`.
fn mastery_cards(cards: &[Value]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for c in cards {
        let path = c["assetPath"].as_str().unwrap_or_default();
        let dev = path.split("/Bloomline/Bloomline_").skip(1).find_map(|rest| {
            let (dev, number) = rest.split_once('/')?.0.split_once('_')?;
            (!dev.is_empty() && dev.bytes().all(|b| b.is_ascii_alphanumeric()) && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| dev.to_lowercase())
        });
        if let (Some(dev), Some(id)) = (dev, id(&c["uuid"])) {
            out.entry(dev).or_insert(id);
        }
    }
    out
}

fn weapon(w: &Value) -> CatalogWeapon {
    let default = lc(&w["defaultSkinUuid"]);
    let std = list(&w["skins"]).iter().find(|s| lc(&s["uuid"]) == default);
    CatalogWeapon {
        id: lc(&w["uuid"]),
        name: name(&w["displayName"]),
        category: last(&w["category"]),
        icon: text(&w["displayIcon"]),
        default_skin: std.map(|s| DefaultSkin {
            id: lc(&s["uuid"]),
            level_id: lc(&s["levels"][0]["uuid"]),
            chroma_id: lc(&s["chromas"][0]["uuid"]),
            icon: text(&s["chromas"][0]["fullRender"]).or_else(|| text(&s["displayIcon"])).or_else(|| text(&w["displayIcon"])),
        }),
        default_skin_id: Some(default),
    }
}

fn skin(s: &Value, weapon_id: &str) -> CatalogSkin {
    CatalogSkin {
        id: lc(&s["uuid"]),
        name: name(&s["displayName"]),
        weapon_id: weapon_id.into(),
        tier_id: id(&s["contentTierUuid"]),
        theme_id: id(&s["themeUuid"]),
        // Base level first: the skin's own icon is Riot's grey X on some skins (Luxe Knife).
        icon: skin_art_candidates(s).into_iter().next(),
        wallpaper: text(&s["wallpaper"]),
        levels: list(&s["levels"])
            .iter()
            .map(|l| CatalogLevel {
                id: lc(&l["uuid"]),
                name: name(&l["displayName"]),
                item: text(&l["levelItem"]).map(|_| last(&l["levelItem"])),
                icon: text(&l["displayIcon"]),
                video: text(&l["streamedVideo"]),
            })
            .collect(),
        chromas: list(&s["chromas"])
            .iter()
            .map(|c| CatalogChroma {
                id: lc(&c["uuid"]),
                name: one_line(c["displayName"].as_str().unwrap_or_default()),
                icon: text(&c["displayIcon"]),
                render: text(&c["fullRender"]),
                swatch: text(&c["swatch"]),
                video: text(&c["streamedVideo"]),
            })
            .collect(),
        ..Default::default()
    }
}

/// Every run of spaces and line breaks becomes one space.
fn one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !c.is_whitespace() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

fn extra(kind: ExtraKind, x: &Value) -> CatalogExtra {
    let mut own_ids = vec![lc(&x["uuid"])];
    own_ids.extend(list(&x["levels"]).iter().map(|l| lc(&l["uuid"])));
    let t = |k: &str| text(&x[k]);
    let mut e = CatalogExtra {
        kind,
        id: lc(&x["uuid"]),
        name: x["displayName"].as_str().or(x["titleText"].as_str()).unwrap_or("Unknown").into(),
        icon: None,
        anim: None,
        wide: None,
        large: None,
        text: None,
        theme_id: id(&x["themeUuid"]),
        own_ids,
        level_id: None,
    };
    match kind {
        ExtraKind::Buddy => {
            e.icon = t("displayIcon");
            e.level_id = id(&x["levels"][0]["uuid"]);
        }
        ExtraKind::Spray => {
            e.icon = t("fullTransparentIcon").or_else(|| t("displayIcon")).or_else(|| t("fullIcon"));
            e.anim = t("animationGif").or_else(|| t("animationPng"));
        }
        ExtraKind::Card => {
            e.icon = t("smallArt").or_else(|| t("displayIcon"));
            e.wide = t("wideArt");
            e.large = t("largeArt");
        }
        ExtraKind::Title => {
            e.text = t("titleText");
            e.name = e.text.clone().unwrap_or_default();
        }
    }
    e
}

// ---------- browse.json ----------

fn browse_weapon(w: &Value) -> Value {
    let s = &w["weaponStats"];
    let stats = if s.is_null() {
        Value::Null
    } else {
        let damage: Vec<Value> = list(&s["damageRanges"])
            .iter()
            .map(|d| {
                object([
                    ("range", Some(format!("{}-{}m", d["rangeStartMeters"], d["rangeEndMeters"]).into())),
                    ("head", d.get("headDamage").cloned()),
                    ("body", d.get("bodyDamage").cloned()),
                    ("leg", d.get("legDamage").cloned()),
                ])
            })
            .collect();
        object([
            ("fireRate", s.get("fireRate").cloned()),
            ("magazine", s.get("magazineSize").cloned()),
            ("reload", s.get("reloadTimeSeconds").cloned()),
            ("equip", s.get("equipTimeSeconds").cloned()),
            ("damage", Some(damage.into())),
        ])
    };
    object([
        ("id", Some(lc(&w["uuid"]).into())),
        ("name", w.get("displayName").cloned()),
        ("category", Some(last(&w["category"]).into())),
        ("icon", opt(text(&w["displayIcon"]))),
        ("cost", Some(w["shopData"]["cost"].clone())),
        ("stats", Some(stats)),
    ])
}

fn browse_agent(a: &Value) -> Value {
    let abilities: Vec<Value> = list(&a["abilities"])
        .iter()
        .map(|b| object([("slot", b.get("slot").cloned()), ("name", b.get("displayName").cloned()), ("description", b.get("description").cloned()), ("icon", opt(text(&b["displayIcon"])))]))
        .collect();
    object([
        ("id", Some(lc(&a["uuid"]).into())),
        ("name", a.get("displayName").cloned()),
        ("developerName", a["developerName"].as_str().map(Into::into)),
        ("role", a["role"].get("displayName").cloned()),
        ("roleIcon", opt(text(&a["role"]["displayIcon"]))),
        ("description", a.get("description").cloned()),
        ("icon", opt(text(&a["displayIcon"]))),
        ("portrait", opt(text(&a["fullPortrait"]))),
        ("background", opt(text(&a["background"]))),
        ("colors", a.get("backgroundGradientColors").cloned()),
        ("abilities", Some(abilities.into())),
    ])
}

fn browse_map(m: &Value) -> Value {
    // Game coordinates -> minimap (0..1): the axes swap (`shared/replay.ts` toMinimap).
    let n = |k: &str| m[k].as_f64();
    let turn = (|| Some([n("xMultiplier")?, n("yMultiplier")?, n("xScalarToAdd")?, n("yScalarToAdd")?]))();
    // Named areas ("A Main"), already on the minimap: replays say where a kill happened.
    let callouts: Vec<Value> = turn
        .iter()
        .flat_map(|[xm, ym, xa, ya]| {
            list(&m["callouts"]).iter().filter_map(move |c| {
                let name = [&c["superRegionName"], &c["regionName"]].into_iter().filter_map(text).collect::<Vec<_>>().join(" ");
                let (x, y) = (c["location"]["x"].as_f64()?, c["location"]["y"].as_f64()?);
                let short = |v: f64| (v * 1e4 + 0.5).floor() / 1e4;
                (!name.is_empty()).then(|| json!({ "name": name, "x": short(y * xm + xa), "y": short(x * ym + ya) }))
            })
        })
        .collect();
    object([
        ("id", m.get("mapUrl").cloned()),
        ("uuid", Some(lc(&m["uuid"]).into())),
        ("name", m.get("displayName").cloned()),
        ("sites", m.get("tacticalDescription").cloned()),
        ("splash", opt(text(&m["splash"]))),
        ("icon", opt(text(&m["displayIcon"]))),
        ("coordinates", m.get("coordinates").cloned()),
        ("transform", turn.map(|_| json!({ "xm": m["xMultiplier"], "ym": m["yMultiplier"], "xa": m["xScalarToAdd"], "ya": m["yScalarToAdd"] }))),
        ("callouts", Some(callouts.into())),
    ])
}

fn browse_mission(m: &Value) -> Value {
    let goals: Vec<Value> = list(&m["objectives"]).iter().map(|o| json!({ "id": lc(&o["objectiveUuid"]), "value": count(&o["value"]) })).collect();
    object([
        ("id", Some(lc(&m["uuid"]).into())),
        ("title", Some(m["title"].as_str().or(m["displayName"].as_str()).unwrap_or("Mission").into())),
        ("type", Some(last(&m["type"]).into())),
        ("xp", Some(count(&m["xpGrant"]))),
        ("target", Some(count(&m["progressToComplete"]))),
        ("activation", opt(text(&m["activationDate"]))),
        ("expiration", opt(text(&m["expirationDate"]))),
        ("objectives", Some(goals.into())),
    ])
}

fn browse_contract(c: &Value) -> Value {
    let levels: Vec<Value> = list(&c["content"]["chapters"])
        .iter()
        .flat_map(|ch| list(&ch["levels"]))
        .map(|l| object([("xp", Some(count(&l["xp"]))), ("rewardType", l["reward"].get("type").cloned()), ("rewardId", Some(lc(&l["reward"]["uuid"]).into()))]))
        .collect();
    object([
        ("id", Some(lc(&c["uuid"]).into())),
        ("name", c.get("displayName").cloned()),
        ("icon", opt(text(&c["displayIcon"]))),
        ("relationType", Some(c["content"]["relationType"].clone())),
        ("relationId", opt(id(&c["content"]["relationUuid"]))),
        ("levels", Some(levels.into())),
    ])
}

/// The newest set of ranks (`core/services/assets.ts`), kept with the rest instead of in a file of its own.
fn browse_ranks(sets: &[Value]) -> Vec<Value> {
    let rank = |t: &Value| object([("tier", Some(count(&t["tier"]))), ("name", t.get("tierName").cloned()), ("icon", opt(text(&t["smallIcon"]))), ("color", opt(color(&t["color"])))]);
    sets.last().map(|s| list(&s["tiers"]).iter().map(rank).collect()).unwrap_or_default()
}

fn browse_season(s: &Value) -> Value {
    object([
        ("id", Some(lc(&s["uuid"]).into())),
        ("name", s.get("displayName").cloned()),
        ("title", s.get("title").cloned()),
        ("type", Some(last(&s["type"]).into())),
        ("start", s.get("startTime").cloned()),
        ("end", s.get("endTime").cloned()),
        ("parentId", opt(id(&s["parentUuid"]))),
    ])
}

/// A bundle's name from its skins' when nothing else knows it (`shared/contentNames.ts`): the words every name starts with.
pub fn shared_name_prefix(names: &[&str]) -> Option<String> {
    let split: Vec<Vec<&str>> = names.iter().map(|n| n.split(' ').collect()).collect();
    let first = split.first().filter(|_| split.len() > 1)?;
    let same = |i: &usize| split.iter().all(|s| s.len() > i + 1 && s[*i] == first[*i]);
    let n = (0..first.len()).take_while(same).count();
    (n > 0).then(|| first[..n].join(" "))
}

pub struct Built {
    pub catalog: Catalog,
    pub browse: Value,
    /// Skins never seen before.
    pub new: usize,
}

/// `get` gives a list by its name in `LISTS`, `None` when it couldn't be had: then the one from `before` stays. Without
/// weapons and tiers there is no catalog. `first_seen` gains the new skins.
pub fn build(mut get: impl FnMut(&str) -> Option<Vec<Value>>, version: Option<String>, before: Option<Catalog>, old_browse: Value, first_seen: &mut BTreeMap<String, i64>, now: i64) -> Option<Built> {
    let tiers = get("contenttiers")?;
    let contracts = get("contracts");
    let sources = skin_sources(contracts.as_deref().unwrap_or_default());
    let mut browse = Map::new();
    let mut keep = |key: &str, fresh: Option<Vec<Value>>| {
        let v = fresh.map(Value::Array).or_else(|| old_browse.get(key).cloned()).unwrap_or_else(|| json!([]));
        browse.insert(key.into(), v);
    };
    keep("contracts", contracts.map(|l| l.iter().map(browse_contract).collect()));

    let old = before.unwrap_or_default();
    // The first load ever: every skin is an old one.
    let first_ever = first_seen.is_empty();
    let (mut weapons, mut skins, mut new) = (Vec::new(), Vec::<CatalogSkin>::new(), 0);
    let raw = get("weapons")?;
    for w in &raw {
        let weapon = weapon(w);
        // Without a tier: the standard look and "Random Favorite".
        for s in list(&w["skins"]).iter().filter(|s| text(&s["contentTierUuid"]).is_some()) {
            let mut k = skin(s, &weapon.id);
            k.order = skins.len() as i64;
            k.first_seen = *first_seen.entry(k.id.clone()).or_insert_with(|| {
                new += usize::from(!first_ever);
                if first_ever { 0 } else { now }
            });
            // The UI says "Battle Pass · Dimension Act 2" instead of a missing price.
            k.source = k.levels.iter().find_map(|l| sources.get(&l.id)).cloned();
            skins.push(k);
        }
        weapons.push(weapon);
    }
    keep("weapons", Some(raw.iter().map(browse_weapon).collect()));
    drop(raw);
    if sources.is_empty() {
        let known: HashMap<&str, &SkinSource> = old.skins.iter().filter_map(|s| Some((s.id.as_str(), s.source.as_ref()?))).collect();
        for s in &mut skins {
            s.source = known.get(s.id.as_str()).map(|s| (*s).clone());
        }
    }

    let mut extras = |list: &str, kind: ExtraKind, old: Vec<CatalogExtra>, wanted: fn(&Value) -> bool| match get(list) {
        Some(l) => (l.iter().filter(|x| wanted(x)).map(|x| extra(kind, x)).collect(), l),
        None => (old, Vec::new()),
    };
    let buddies = extras("buddies", ExtraKind::Buddy, old.buddies, |_| true).0;
    let sprays = extras("sprays", ExtraKind::Spray, old.sprays, |s| s["isNullSpray"].as_bool() != Some(true)).0;
    let titles = extras("playertitles", ExtraKind::Title, old.titles, |t| text(&t["titleText"]).is_some()).0;
    let (cards, raw) = extras("playercards", ExtraKind::Card, old.cards, |_| true);
    let mastery = if raw.is_empty() { old_browse.get("masteryCards").cloned() } else { Some(json!(mastery_cards(&raw))) };
    drop(raw);

    let themes = get("themes").map_or(old.themes, |l| l.iter().map(|t| (lc(&t["uuid"]), name(&t["displayName"]))).collect());
    keep("agents", get(AGENTS).map(|l| l.iter().map(browse_agent).collect()));
    keep("maps", get("maps").map(|l| l.iter().filter(|m| text(&m["tacticalDescription"]).is_some()).map(browse_map).collect()));
    keep("missions", get("missions").map(|l| l.iter().map(browse_mission).collect()));
    keep("seasons", get("seasons").map(|l| l.iter().map(browse_season).collect()));
    keep("ranks", get("competitivetiers").map(|l| browse_ranks(&l)));
    if let Some(m) = mastery {
        browse.insert("masteryCards".into(), m);
    }

    let tier = |t: &Value| CatalogTier {
        id: lc(&t["uuid"]),
        name: t["devName"].as_str().or(t["displayName"].as_str()).unwrap_or_default().into(),
        color: color(&t["highlightColor"]),
        icon: text(&t["displayIcon"]),
        rank: match t["devName"].as_str() {
            Some("Select") => 0,
            Some("Deluxe") => 1,
            Some("Premium") => 2,
            Some("Exclusive") => 3,
            Some("Ultra") => 4,
            _ => t["rank"].as_i64().unwrap_or(0),
        },
    };
    let catalog = Catalog {
        status: CatalogStatus::Ready,
        error: None,
        fetched_at: Some(now),
        version: version.or(old.version),
        schema: Some(SCHEMA),
        skins,
        weapons,
        tiers: tiers.iter().map(tier).collect(),
        themes,
        buddies,
        sprays,
        cards,
        titles,
    };
    Some(Built { catalog, browse: Value::Object(browse), new })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists(name: &str) -> Option<Vec<Value>> {
        let v = match name {
            "contenttiers" => json!([{ "uuid": "T1", "devName": "Premium", "highlightColor": "d1548d33", "rank": 9 }]),
            "weapons" => json!([{ "uuid": "W1", "displayName": "Vandal", "category": "EEquippableCategory::Rifle", "defaultSkinUuid": "S0", "skins": [
                { "uuid": "S0", "displayName": "Standard Vandal", "levels": [{ "uuid": "L0" }], "chromas": [{ "uuid": "C0", "fullRender": "r0" }] },
                { "uuid": "S1", "displayName": "Prime Vandal", "contentTierUuid": "T1", "displayIcon": "x", "levels": [{ "uuid": "L1", "displayIcon": "i1", "levelItem": "EEquippableSkinLevelItem::VFX" }],
                  "chromas": [{ "uuid": "C1", "displayName": "Prime\n(Variant 1  Blue)" }] }] }]),
            "contracts" => json!([{ "uuid": "K", "displayName": "Act 2", "content": { "relationType": "Season", "chapters": [
                { "levels": [{ "xp": 100, "reward": { "type": "Spray", "uuid": "P" } }], "freeRewards": [{ "type": "EquippableSkinLevel", "uuid": "L1" }] }] } }]),
            "playercards" => json!([{ "uuid": "PC", "displayName": "Card", "smallArt": "s", "assetPath": "ShooterGame/Content/PlayerCards/Bloomline/Bloomline_Wushu_01/x" }]),
            "sprays" => json!([{ "uuid": "N", "isNullSpray": true }, { "uuid": "Y", "displayName": "Hi" }]),
            _ => return None,
        };
        Some(serde_json::from_value(v).unwrap())
    }

    #[test]
    fn lists_become_a_catalog_and_missing_ones_keep_what_was_there() {
        let old = Catalog { themes: [("t".to_owned(), "Prime".to_owned())].into(), version: Some("1".into()), ..Default::default() };
        let mut seen = BTreeMap::new();
        let b = build(lists, None, Some(old), json!({ "maps": ["kept"] }), &mut seen, 77).unwrap();
        let s = &b.catalog.skins[0];
        assert_eq!((b.catalog.skins.len(), s.name.as_str(), s.icon.as_deref(), s.first_seen, b.new), (1, "Prime Vandal", Some("i1"), 0, 0));
        assert_eq!((s.levels[0].item.as_deref(), s.chromas[0].name.as_str()), (Some("VFX"), "Prime (Variant 1 Blue)"));
        assert_eq!(s.source, Some(SkinSource { kind: SourceKind::Battlepass, name: "Act 2".into(), level: 1 }));
        assert_eq!((b.catalog.tiers[0].rank, b.catalog.tiers[0].color.as_deref()), (2, Some("#d1548d")));
        assert_eq!(b.catalog.weapons[0].default_skin.as_ref().unwrap().icon.as_deref(), Some("r0"));
        assert_eq!((b.catalog.themes.len(), b.catalog.version.as_deref(), b.catalog.sprays.len()), (1, Some("1"), 1));
        assert_eq!((&b.browse["maps"], &b.browse["masteryCards"]["wushu"]), (&json!(["kept"]), &json!("pc")));
    }

    #[test]
    fn a_skin_that_appears_later_is_new_and_the_others_stay_old() {
        let mut seen: BTreeMap<String, i64> = [("other".to_owned(), 0)].into();
        let once = build(lists, None, None, Value::Null, &mut seen, 77).unwrap();
        assert_eq!((once.new, once.catalog.skins[0].first_seen), (1, 77));
        let twice = build(lists, None, Some(once.catalog), Value::Null, &mut seen, 99).unwrap();
        assert_eq!((twice.new, twice.catalog.skins[0].first_seen, seen["other"]), (0, 77, 0));
    }

    #[test]
    fn a_bundle_is_named_after_what_its_skins_share() {
        assert_eq!(shared_name_prefix(&["Prime Warden", "Prime Ghost"]).as_deref(), Some("Prime"));
        assert_eq!(shared_name_prefix(&["Nova Core Vandal", "Nova Core Ghost"]).as_deref(), Some("Nova Core"));
        assert_eq!([&["Prime Warden"][..], &["Prime Warden", "Reaver Ghost"], &["Prime", "Prime"]].map(shared_name_prefix), [None, None, None]);
    }

    #[test]
    fn without_weapons_or_tiers_there_is_no_catalog() {
        for gone in ["weapons", "contenttiers"] {
            assert!(build(|n| if n == gone { None } else { lists(n) }, None, None, Value::Null, &mut BTreeMap::new(), 1).is_none());
        }
    }
}
