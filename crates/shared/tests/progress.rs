//! Missions, passes and Agent Mastery against SexyVal 3.0.1's own answers (`tools/record-progress.mjs`).

use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use sv_shared::dates::parse_time;
use sv_shared::insights::HistoryRow;
use sv_shared::mastery::*;
use sv_shared::progression;

/// The first of our fields that says something else than theirs. Missing and null are the same.
fn difference(at: &str, ours: &Value, theirs: &Value) -> Option<String> {
    match (ours, theirs) {
        (Value::Object(x), Value::Object(_)) => x.iter().find_map(|(k, v)| difference(&format!("{at}.{k}"), v, &theirs[k])),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| difference(&format!("{at}[{i}]"), a, b)),
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9 => None,
        // Times are numbers here and Riot's text there.
        (Value::Number(x), Value::String(y)) if parse_time(y).is_some_and(|t| Some(t) == x.as_i64()) => None,
        _ if ours == theirs => None,
        _ => Some(format!("{at}: {ours} here, {theirs} there")),
    }
}

fn recorded() -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("../fixtures/progress.json.gz")[..]).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn missions_passes_and_contracts() {
    let r = recorded();
    let now = r["now"].as_i64().unwrap();
    let agent = |id: &str| r["browse"]["agents"].as_array().unwrap().iter().find(|a| a["id"] == id).map(|a| a["name"].as_str().unwrap().to_owned());
    let p = progression::read(&r["contracts"], Some(&r["xp"]), Some(&r["ticket"]), &r["browse"], now, &agent);
    let theirs = &r["progress"];
    let mut ours = json!(p);
    // Shaped differently: steps instead of objects, and the next reward by its id.
    let ticket = p.daily_ticket.clone().unwrap();
    assert_eq!(json!(ticket.milestones), Value::Array(theirs["dailyTicket"]["milestones"].as_array().unwrap().iter().map(|m| m["progress"].clone()).collect()));
    assert_eq!(ticket.refills_at.unwrap_or(0) as f64, theirs["dailyTicket"]["refillsAt"].as_f64().unwrap());
    ours.as_object_mut().unwrap().remove("dailyTicket");
    let next = |c: &Value| c["next"].as_array().map(|n| json!(format!("{} {}", n[0].as_str().unwrap(), n[1].as_str().unwrap()))).unwrap_or(Value::Null);
    for k in ["battlepass", "eventpass"] {
        assert_eq!(next(&ours[k]), theirs[k]["nextReward"]["name"]);
        ours[k].as_object_mut().unwrap().remove("next");
    }
    for (a, b) in ours["agentContracts"].as_array_mut().unwrap().iter_mut().zip(theirs["agentContracts"].as_array().unwrap()) {
        assert_eq!(next(a), b["nextReward"]["name"]);
        a.as_object_mut().unwrap().remove("next");
    }
    assert_eq!(difference("progress", &ours, theirs), None);
    assert_eq!(difference("future", &json!(progression::weeklies_of(&r["browse"], now + 7 * 86_400_000)), &r["future"]), None);
    assert!(!p.weeklies.is_empty() && p.battlepass.is_some());
}

#[test]
fn mastery_is_read_kept_and_shown_like_sexyval() {
    let r = recorded();
    let me = r["me"].as_str().unwrap();
    let (records, dropped) = read_player(&r["player"], me).unwrap();
    assert_eq!(difference("records", &json!(records), &r["parsed"]["value"]), None);
    assert_eq!(json!(dropped), r["parsed"]["dropped"]);
    assert_eq!(json!(read_queues(&r["queues"])), r["processed"]);
    assert_eq!(difference("stats", &json!(read_stats(&r["bonsai"], me, r["one"].as_str().unwrap()).unwrap()), &r["stats"]), None);
    let now = r["now"].as_i64().unwrap();
    let act = |n: i64| ActName { id: format!("act-{n}"), label: format!("Act {n}") };
    let mut file = MasteryFile::new(me);
    let low = records.iter().cloned().map(|a| Record { act_level: a.lifetime_level.min(3), ..a }).collect();
    file.record(Snapshot { at: now - 9, act: Some(act(0)), agents: low });
    file.record(Snapshot { at: now, act: Some(act(1)), agents: records });
    assert_eq!(difference("file", &json!(file), &r["file"]), None);
    // And SexyVal's own file is read back the same.
    assert_eq!(serde_json::from_value::<MasteryFile>(r["file"].clone()).unwrap(), file);
    let agents: Vec<Agent> = serde_json::from_value(r["agents"].clone()).unwrap();
    for n in [1, 2] {
        let (list, from) = view(&file, &agents, Some(&act(n)));
        assert_eq!(difference("view", &json!(list), &r["views"][n as usize - 1]["agents"]), None);
        assert_eq!(json!(from), r["views"][n as usize - 1]["actChanged"]["from"]);
    }
    for (i, by) in [Sort::Act, Sort::Lifetime, Sort::Name].into_iter().enumerate() {
        let (mut list, _) = view(&file, &agents, Some(&act(1)));
        sort(&mut list, by);
        assert_eq!(json!(list.iter().map(|a| &a.agent.id).collect::<Vec<_>>()), r["sorted"][i]);
    }
}

#[test]
fn levels_rewards_and_our_own_count() {
    let r = recorded();
    for l in r["levels"].as_array().unwrap() {
        let level = l[0].as_i64().unwrap();
        for (points, theirs) in [(l[1].as_i64().unwrap(), &l[2]), (5, &l[3])] {
            let ours = match progress(level, points) {
                Ok(p) => json!({ "progress": p }),
                Err(e) => json!({ "reason": e }),
            };
            assert_eq!(difference(&format!("level {level}"), &ours, theirs), None);
        }
    }
    let card = Item { kind: "card", id: "cc".into(), name: "Mastery card".into(), ..Default::default() };
    for (i, x) in r["rewards"].as_array().unwrap().iter().enumerate() {
        let kind = |k: &Value| ["spray", "card", "title", "buddy", "skin"].into_iter().find(|n| k == n).unwrap();
        let gear: Vec<Item> = x["gear"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| Item { kind: kind(&g["type"]), id: g["id"].as_str().unwrap().into(), name: g["name"].as_str().unwrap().into(), ..Default::default() })
            .collect();
        let owned: Option<HashSet<String>> = serde_json::from_value(x["owned"].clone()).unwrap();
        assert_eq!(difference(&format!("rewards {i}"), &json!(rewards(x["lifetime"].as_i64(), Some(&card), owned.as_ref(), &gear)), &x["rows"]), None);
    }
    let rows: Vec<HistoryRow> = serde_json::from_value(r["rows"].clone()).unwrap();
    let queues = QUEUES.map(str::to_owned);
    for (i, a) in ["A", "B", "C"].into_iter().enumerate() {
        assert_eq!(difference(a, &json!(own_stats(&rows, a, LAUNCH, LAUNCH + 3_000_000_000, &queues)), &r["own"][i]), None);
    }
    assert_eq!(stats().count(), 13);
}

#[test]
fn broken_answers_are_refused() {
    let me = "a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa";
    let agent = "11111111-2222-3333-4444-555555555555";
    assert!(read_player(&json!({ "Subject": agent, "Bonsais": [] }), me).unwrap_err().contains("different account"));
    assert!(read_player(&json!({}), me).is_err() && read_player(&json!([]), me).is_err());
    assert_eq!(read_player(&json!({ "Subject": me }), me), Ok((vec![], 0)));
    let good = json!({ "BonsaiID": agent.replace('-', "").to_uppercase(), "Flourish": { "ShortLevel": 2, "LongLevel": 3 } });
    let ahead = json!({ "BonsaiID": agent, "Flourish": { "ShortLevel": 4, "LongLevel": 3 } });
    let (l, dropped) = read_player(&json!({ "Subject": me, "Bonsais": [good, ahead] }), me).unwrap();
    assert_eq!((l.len(), l[0].agent_id.as_str(), dropped), (1, agent, 1));
    assert!(read_player(&json!({ "Subject": me, "Bonsais": [ahead] }), me).unwrap_err().contains("malformed"));
}
