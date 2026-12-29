//! The store archive and the spending tab against SexyVal 3.0.1's own answers (`tools/record-store.mjs`).

use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use sv_shared::archive::*;
use sv_shared::spending::{self, Purchase, Rates, Source, Zone};

/// The first of our fields that says something else than theirs. Missing and null are the same.
fn difference(at: &str, ours: &Value, theirs: &Value) -> Option<String> {
    match (ours, theirs) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys()).find_map(|k| difference(&format!("{at}.{k}"), &ours[k], &theirs[k])),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| difference(&format!("{at}[{i}]"), a, b)),
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-6 => None,
        _ if ours == theirs => None,
        _ => Some(format!("{at}: {ours} here, {theirs} there")),
    }
}

fn recorded() -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("../fixtures/store.json.gz")[..]).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The recording was made in UTC.
const UTC: Zone = Zone { midnight: |y, m, d| sv_shared::dates::parse_time(&format!("{y:04}-{m:02}-01T00:00:00Z")).unwrap() + (d - 1) * 86_400_000, date: |t| parts(&shop_date_at(t)) };

#[test]
fn stores_are_read_and_merged_like_sexyval() {
    let r = recorded();
    let now = r["now"].as_i64().unwrap();
    let raws = r["raws"].as_array().unwrap();
    let skin_of = |l: &str| (!u32::from_str_radix(&l[..1], 16).unwrap().is_multiple_of(3)).then(|| format!("skin-{}", &l[..6]));
    let clean = |b: &ArchivedBundle| {
        let mut v = json!(b);
        _ = ["firstSeen", "lastSeen", "seenBy"].map(|k| v.as_object_mut().unwrap().remove(k));
        v
    };
    let mut merged: std::collections::BTreeMap<String, ArchivedBundle> = Default::default();
    for (i, sf) in raws.iter().enumerate() {
        let list = bundles_in(sf, now);
        assert_eq!(difference("bundles", &Value::Array(list.iter().map(clean).collect()), &r["bundles"][i]), None);
        for b in list {
            let named = ArchivedBundle { name: (i > 0).then(|| "Named later".into()), ..b };
            let m = merge_bundle(merged.remove(&named.id), named.clone(), if i > 0 { "Two#2" } else { "One#1" }, now + i as i64 * 5);
            merged.insert(named.id, m);
        }
    }
    assert_eq!(difference("merged", &json!(merged), &r["merged"]), None);
    let days: Vec<ShopDay> = raws.iter().map(|sf| day_in(sf, r["me"].as_str().unwrap(), now, &skin_of).unwrap()).collect();
    let bare = |d: &ShopDay| {
        let mut v = json!(d);
        _ = ["firstSeen", "lastSeen"].map(|k| v.as_object_mut().unwrap().remove(k));
        v
    };
    assert_eq!(difference("days", &Value::Array(days.iter().map(bare).collect()), &r["days"]), None);
    let first = merge_day(None, days[1].clone(), now);
    let both = merge_day(Some(first), ShopDay { label: Some("One#1".into()), ..days[0].clone() }, now + 9);
    assert_eq!(difference("merged day", &json!(both), &r["mergedDay"]), None);
    for f in r["fetch"].as_array().unwrap() {
        let ends: Vec<i64> = f[1].as_array().unwrap().iter().map(|e| e.as_f64().unwrap() as i64).collect();
        assert_eq!(next_fetch(now, &ends, f[2].as_f64().unwrap() as i64), f[3].as_f64().unwrap() as i64);
    }
}

#[test]
fn sightings_night_markets_and_the_numbers() {
    let r = recorded();
    let days: Vec<ShopDay> = serde_json::from_value(r["history"].clone()).unwrap();
    let all: Vec<&ShopDay> = days.iter().collect();
    let one: Vec<&ShopDay> = days.iter().filter(|d| d.account == "one").collect();
    assert_eq!(difference("sightings", &json!(sightings(&all, true)), &r["sightings"]), None);
    assert_eq!(difference("daily", &json!(sightings(&one, false)), &r["dailyOnly"]), None);
    assert_eq!(json!(sightings(&one, true).iter().map(Sighting::text).collect::<Vec<_>>()), r["texts2"]);
    let s = stats(&one, &serde_json::from_value::<HashSet<String>>(r["watch"].clone()).unwrap());
    let ours = json!({ "captured": s.captured, "watchDays": s.watch_days, "nightMarkets": s.night_markets, "most": s.most_repeated, "best": s.best });
    assert_eq!(difference("stats", &ours, &r["stats"]), None);
}

#[test]
fn the_calendar_knows_its_months() {
    assert_eq!((add_months("2026-01-31", 1), add_months("2026-01-31", -11), add_days("2026-12-31", 1)), ("2026-02-28".into(), "2025-02-28".into(), "2027-01-01".into()));
    assert_eq!((weekday("2026-12-29"), weekday("2026-12-28"), days_in(2028, 2)), (1, 0, 29));
}

#[test]
fn payments_are_read_and_added_up_like_sexyval() {
    let r = recorded();
    let (rows, gifts) = spending::riot_history(&r["mockHistory"], "me").unwrap();
    assert_eq!(difference("riot", &json!(rows), &r["riot"]["purchases"]), None);
    assert_eq!(json!(gifts), r["riot"]["unmatchedCredits"]);
    assert!(spending::riot_history(&json!({ "account": {} }), "me").is_err());
    for (i, theirs) in r["parsed"].as_array().unwrap().iter().enumerate() {
        let text = r["texts"][i / 2].as_str().unwrap();
        assert_eq!(difference(&format!("text {i}"), &json!(spending::parse_purchases(text, Source::Paste, i % 2 == 1, &UTC)), theirs), None);
    }
    for m in r["money"].as_array().unwrap() {
        for c in &m.as_array().unwrap()[1..] {
            assert_eq!(spending::money(m[0].as_f64().unwrap(), c[0].as_str().unwrap()), c[1].as_str().unwrap());
        }
    }
    let mut list = rows.clone();
    let added = spending::merge(&mut list, rows.iter().cloned().chain([rows[0].clone()]).collect(), "x", &UTC);
    assert_eq!((json!(added), list.len()), (r["mergeAdded"].clone(), rows.len() + 1));
    let list: Vec<Purchase> = serde_json::from_value(r["list"].clone()).unwrap();
    let mut theirs = r["summary"].clone();
    theirs.as_object_mut().unwrap().remove("currency");
    assert_eq!(difference("summary", &json!(spending::summarize(&list, &Rates::default(), &UTC)), &theirs), None);
    let (base, value) = spending::account_value(5000.0, 2);
    assert_eq!((Some(base), Some(value)), (r["value"]["base"].as_f64(), r["value"]["value"].as_f64()));
    assert!(spending::csv(&list, &Rates::default()).starts_with("Date,VP,Paid,Currency,Paid (INR),Source,Refunded\r\n2026-11-21,3650,2905,INR,2905.00,riot,"));
}
