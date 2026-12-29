//! Sixty matches through SexyVal 3.0.1's own MMR, team and insight code and through this crate (`tools/record-mmr.mjs`).

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Read;
use sv_shared::career::Update;
use sv_shared::insights::*;
use sv_shared::matches::Details;
use sv_shared::mmr::*;
use sv_shared::rounds::PlayerMatch;
use sv_shared::team::{PremadeInfo, team_facts};

/// The first of our fields that says something else than theirs. Missing and null are the same.
fn difference(at: &str, ours: &Value, theirs: &Value) -> Option<String> {
    match (ours, theirs) {
        (Value::Object(x), _) if theirs.is_object() => x.iter().find_map(|(k, v)| difference(&format!("{at}.{k}"), v, theirs.get(k).unwrap_or(&Value::Null))),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| difference(&format!("{at}[{i}]"), a, b)),
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9 => None,
        _ if ours == theirs => None,
        _ => Some(format!("{at}: {ours} here, {theirs} there")),
    }
}

fn recorded() -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("../fixtures/mmr.json.gz")[..]).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn the_estimate_the_squad_and_every_reason_are_sexyvals() {
    let r = recorded();
    let me = r["me"].as_str().unwrap();
    let updates: Vec<Update> = serde_json::from_value(r["updates"].clone()).unwrap();
    let details: HashMap<String, Details> = serde_json::from_value::<Vec<Details>>(r["details"].clone()).unwrap().into_iter().map(|d| (d.match_id.clone(), d)).collect();
    for (i, run) in r["runs"].as_array().unwrap().iter().enumerate() {
        let list: Vec<Update> = run["list"].as_array().unwrap().iter().map(|id| updates.iter().find(|u| u.match_id == id.as_str().unwrap()).unwrap().clone()).collect();
        let premades: HashMap<String, PremadeInfo> = serde_json::from_value(run["premades"].clone()).unwrap();
        let lines: Vec<PlayerMatch> = run["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| PlayerMatch { rounds: l["rounds"].as_f64().unwrap(), swing: l["swing"].as_f64().unwrap(), trs: l["trs"].as_f64().unwrap(), ..Default::default() })
            .collect();
        let mut input = Input {
            facts: list.iter().filter_map(|u| Some((u.match_id.clone(), facts(&details[&u.match_id], me)?))).collect(),
            tier: list[0].tier_after,
            rr: list[0].rr_after,
            act: Some((r["act"]["id"].as_str().unwrap().into(), r["act"]["start"].as_i64().unwrap())),
            now: r["now"].as_i64().unwrap(),
            updates: list.clone(),
            ..Default::default()
        };
        let mut solo = with_performance(estimate(&input), &lines);
        assert_eq!(climb_sentence(&solo), run["climb"]);
        solo.matches.iter_mut().for_each(|m| m.enemy_stacks = None);
        assert_eq!(difference(&format!("run {i} solo"), &json!(solo), &run["solo"]), None);
        input.team = Some(list.iter().filter_map(|u| Some((u.match_id.clone(), team_facts(&details[&u.match_id], me)?))).collect());
        input.premades = premades;
        input.penalty = run["penalty"].as_f64();
        let mut full = with_performance(estimate(&input), &lines);
        // Names have a form of their own here.
        full.team.as_mut().unwrap().squad.iter_mut().for_each(|s| s.name = None);
        assert_eq!(difference(&format!("run {i} team"), &json!(full), &run["full"]), None);
    }
}

#[test]
fn the_history_and_what_stands_out_in_it() {
    let r = recorded();
    let me = r["me"].as_str().unwrap();
    let updates: Vec<Update> = serde_json::from_value(r["updates"].clone()).unwrap();
    let details: Vec<Details> = serde_json::from_value(r["details"].clone()).unwrap();
    let mut rows: Vec<HistoryRow> = details.iter().filter_map(|d| history_row(d, me)).collect();
    join_updates(&mut rows, &updates);
    assert_eq!(difference("rows", &json!(rows), &r["rows"]), None);
    let all: Vec<&HistoryRow> = rows.iter().collect();
    let maps = group_by(&all, |r| r.map.clone());
    let maps: Vec<Value> =
        maps.iter().map(|g| json!({ "key": g.key, "games": g.games, "wins": g.wins, "losses": g.losses, "kd": g.kd, "acs": g.acs, "rr": g.rr, "atk": g.atk, "def": g.def })).collect();
    assert_eq!(difference("maps", &json!(maps), &r["maps"]), None);
    let (map, agent) = (|m: &str| m.rsplit('/').next().map(str::to_owned), |a: &str| Some(a[..4].to_owned()));
    let (found, notes) = insights(&all, map, agent);
    assert_eq!(difference("insights", &json!(found), &r["insights"]), None);
    // SexyVal's note on duels goes on about its own version 1.7.
    let theirs: Vec<&str> = r["notes"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|n| !n.starts_with("Opening")).collect();
    assert_eq!(notes.iter().filter(|n| !n.starts_with("Opening")).collect::<Vec<_>>(), theirs);
    assert_eq!(to_csv(&rows[..5], map, agent), r["csv"]);
    assert_eq!(gaps(&rows[1..], &updates).map(|g| g.0), Some(1));
}
