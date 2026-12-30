//! `shared/wikiPrices.ts`: the "Store" tables of the Valorant wiki's weapon pages as skin prices.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

pub const WIKI: &str = "https://valorant.fandom.com/api.php";
pub const SOURCE: &str = "valorant.fandom.com weapon pages (Store tables)";

/// `skin-prices.json` as this PC made it: which game version it is for, and what it was made from.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Scraped {
    /// YYYY-MM-DD
    pub date: String,
    pub game_version: Option<String>,
    pub source: String,
    pub count: usize,
    pub prices: BTreeMap<String, i64>,
}

/// valorant-api.com's `weapons`, the part this needs.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeaponSkins {
    pub display_name: String,
    pub skins: Vec<Skin>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Skin {
    pub uuid: String,
    pub display_name: Option<String>,
    pub content_tier_uuid: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// From the picture's file name: "Prime Vandal".
    pub name: String,
    pub collection: String,
    pub vp: i64,
}

/// Letters and digits only, without accents and case.
fn norm(s: &str) -> String {
    s.to_lowercase().replace("&amp;", "").nfkd().filter(char::is_ascii_alphanumeric).collect()
}

/// The rows of a page's "Store" section.
pub fn rows(text: &str) -> Vec<Row> {
    fn re(p: &str) -> Regex {
        Regex::new(p).expect("a good pattern")
    }
    static START: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^===\s*(?:\[\[Store\]\]|Store)\s*==="));
    static NEXT: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^===?[^=]"));
    static ROW: LazyLock<Regex> = LazyLock::new(|| re(r"\n\|-|\|-[ \t]*\n"));
    static FILE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\[\[File:([^|\]]+?)\.(?:png|jpg|jpeg|webp|gif)"));
    static PRICE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\{\{VP\|([0-9,]+)\}\}"));
    static EDITION: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\{\{ci\|"));
    static SORT: LazyLock<Regex> = LazyLock::new(|| re(r"^data-sort-value=[^|]*\|"));
    static COLLECTION: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\{\{collection\|([^|}]+)(?:\|([^}]+))?\}\}"));
    static LINK: LazyLock<Regex> = LazyLock::new(|| re(r"\[\[(?:[^|\]]*\|)?([^\]]+)\]\]"));

    let Some(start) = START.find(text) else { return Vec::new() };
    let rest = &text[start.end()..];
    let section = NEXT.find(rest).map_or(rest, |m| &rest[..m.start()]);
    let row = |row: &str| {
        let vp = PRICE.captures(row)?[1].replace(',', "").parse().ok()?;
        // Newer rows often have no picture yet. Then the collection, on the line after the edition, says which skin it is.
        let mut lines = row.split('\n').skip_while(|l| !EDITION.is_match(l)).skip(1);
        let cell = lines.next().unwrap_or_default();
        let cell = SORT.replace(cell.strip_prefix('|').unwrap_or(cell), "");
        let collection = match COLLECTION.captures(&cell) {
            Some(c) => c.get(2).or(c.get(1)).map_or("", |m| m.as_str()).to_owned(),
            None => LINK.replace_all(&cell, "$1").into_owned(),
        };
        let name = FILE.captures(row).map(|c| c[1].trim().to_owned()).unwrap_or_default();
        Some(Row { name, collection: collection.trim().to_owned(), vp })
    };
    // Now and then a row ends without a new line: "…White|-".
    ROW.split(section).filter_map(row).collect()
}

/// One weapon page's rows as prices, and the rows that fit no skin.
pub fn place(w: &WeaponSkins, rows: &[Row]) -> (BTreeMap<String, i64>, Vec<String>) {
    let mut all: Vec<(String, &str)> = Vec::new();
    for s in w.skins.iter().filter(|s| s.content_tier_uuid.is_some()) {
        let n = norm(s.display_name.as_deref().unwrap_or_default());
        match all.iter_mut().find(|a| a.0 == n) {
            _ if n.is_empty() => {}
            Some(a) => a.1 = &s.uuid,
            None => all.push((n, &s.uuid)),
        }
    }
    let exactly = |n: &str| all.iter().find(|a| a.0 == n);
    let (mut prices, mut left) = (BTreeMap::new(), Vec::new());
    for r in rows {
        // Pictures are named after the skin; a melee's sometimes leaves the weapon's name out.
        let (name, collection) = (norm(&r.name), norm(&r.collection));
        let by_name = || exactly(&name).or_else(|| all.iter().find(|a| a.0.starts_with(&name) || name.starts_with(&a.0)));
        // "Rogue" on the Vandal's page is the Rogue Vandal. A collection has one melee.
        let by_collection = || {
            let mut hits = all.iter().filter(|a| a.0.starts_with(&collection));
            match (hits.next(), hits.next()) {
                (Some(one), None) => Some(one),
                _ => exactly(&norm(&format!("{} {}", r.collection, w.display_name))),
            }
        };
        let skin = Some(()).filter(|()| !name.is_empty()).and_then(|()| by_name()).or_else(|| Some(()).filter(|()| !collection.is_empty()).and_then(|()| by_collection()));
        match skin {
            Some((_, id)) if r.vp > 0 => _ = prices.insert(id.to_lowercase(), r.vp),
            _ => left.push(format!("{}: {} ({})", w.display_name, if r.name.is_empty() { &r.collection } else { &r.name }, r.vp)),
        }
    }
    (prices, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weapon(name: &str, skins: &[&str]) -> WeaponSkins {
        let skin = |s: &&str| Skin { uuid: format!("ID-{}", norm(s)), display_name: Some(s.to_string()), content_tier_uuid: Some("t".into()) };
        WeaponSkins { display_name: name.into(), skins: skins.iter().map(skin).collect() }
    }

    const VANDAL: &str = "== Skins ==
=== [[Store]] ===
{| class=\"wikitable\"
! Image !! Edition
|-
|[[File:Prime Vandal.png|200px]]
|{{ci|Premium}}
|{{Collection|Prime}}
|{{VP|1,775}}
|-
|
|{{CI|Exclusive}}
|data-sort-value=\"Araxys 2\"|{{collection|Araxys//2.0|Araxys 2.0}}
|{{VP|2175}}
|-
|
|{{ci|Select}}
|[[Rogue (collection)|Rogue]]
|{{VP|875}}
|-
|[[File:Nobody Knows.png]]
|{{ci|Select}}
|Nowhere
|{{VP|875}}
|-
|[[File:Prime Vandal.png]]
|{{ci|Premium}}
|no price yet
|}
=== Battle Pass ===
|-
|[[File:Ruin Vandal.png]]
|{{VP|1}}
";

    #[test]
    fn reads_the_store_table_and_stops_at_the_next_heading() {
        let row = |name: &str, collection: &str, vp| Row { name: name.into(), collection: collection.into(), vp };
        assert_eq!(rows(VANDAL), [row("Prime Vandal", "Prime", 1775), row("", "Araxys 2.0", 2175), row("", "Rogue", 875), row("Nobody Knows", "Nowhere", 875)]);
        assert_eq!(rows("===Store===\n|-\n|{{VP|5}}"), [row("", "", 5)]);
        let run_together = "=== Store ===\n|-\n|{{ci|Exclusive}}\n|Blackspyre\n|{{VP|2,175}}\n|White|-\n|[[File:BlastX Phantom.png]]\n|{{VP|1}}";
        assert_eq!(rows(run_together), [row("", "Blackspyre", 2175), row("BlastX Phantom", "", 1)]);
        assert!(rows("== Skins ==\n{{VP|5}}").is_empty() && rows("").is_empty());
    }

    #[test]
    fn rows_find_their_skins_by_picture_then_by_collection() {
        let w = weapon("Vandal", &["Prime Vandal", "Araxys 2.0 Vandal", "Rogue Vandal", "Ruin Vandal"]);
        let (prices, left) = place(&w, &rows(VANDAL));
        assert_eq!(prices, BTreeMap::from([("id-araxys20vandal".to_owned(), 2175), ("id-primevandal".to_owned(), 1775), ("id-roguevandal".to_owned(), 875)]));
        assert_eq!(left, ["Vandal: Nobody Knows (875)"]);
    }

    #[test]
    fn a_melee_goes_by_its_collection_and_a_row_that_says_nothing_prices_nothing() {
        let w = weapon("Melee", &["Prime Axe", "Reaver Knife", "Reaver Karambit"]);
        let row = |name: &str, collection: &str| Row { name: name.into(), collection: collection.into(), vp: 3550 };
        // The original gives a picture called "???" to whichever skin comes first.
        let (prices, left) = place(&w, &[row("", "Prime"), row("", "Reaver"), row("???", ""), row("", "")]);
        assert_eq!((prices.into_keys().collect::<Vec<_>>(), left.len()), (vec!["id-primeaxe".to_owned()], 3));
    }

    #[test]
    fn accents_case_and_signs_dont_matter_and_skins_without_an_edition_arent_sold() {
        assert_eq!(norm("Élderflame &amp; Vandal’s"), "elderflamevandals");
        let mut w = weapon("Vandal", &["Standard Vandal"]);
        w.skins[0].content_tier_uuid = None;
        assert!(place(&w, &[Row { name: "Standard Vandal".into(), collection: String::new(), vp: 5 }]).0.is_empty());
    }
}
