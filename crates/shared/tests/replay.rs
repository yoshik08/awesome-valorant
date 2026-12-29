//! Replays and Valorant's own replay files against SexyVal 3.0.1's answers (`tools/record-replay.mjs`).

use base64::Engine;
use serde_json::{Value, json};
use std::io::Read;
use sv_shared::replay::*;
use sv_shared::vrf;

/// The first of our fields that says something else than theirs. Missing, null and an empty place are the same.
fn difference(at: &str, ours: &Value, theirs: &Value) -> Option<String> {
    match (ours, theirs) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys()).filter(|k| *k != "utilKills" && *k != "magic").find_map(|k| difference(&format!("{at}.{k}"), &ours[k], &theirs[k])),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| difference(&format!("{at}[{i}]"), a, b)),
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9 => None,
        (Value::Bool(false), Value::Null) => None,
        _ if ours == theirs => None,
        _ => Some(format!("{at}: {ours} here, {theirs} there")),
    }
}

fn recorded() -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("../fixtures/replay.json.gz")[..]).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn replays(r: &Value) -> Vec<Replay> {
    (0..2).map(|i| build(&r["raws"][i], serde_json::from_value::<Option<Transform>>(r["tfs"][i].clone()).unwrap().as_ref())).collect()
}

#[test]
fn a_match_becomes_the_same_replay() {
    let r = recorded();
    for (i, d) in replays(&r).iter().enumerate() {
        assert_eq!(difference(&format!("replay {i}"), &json!(d), &r["replays"][i]), None);
        assert_eq!(serde_json::from_value::<Replay>(json!(d)).unwrap(), *d, "it comes back from disk as it was");
        for f in r["frames"][i].as_array().unwrap() {
            let round = d.rounds.iter().find(|x| x.n == f["n"].as_i64().unwrap()).unwrap();
            let snaps = snapshots(round);
            let t = f["t"].as_i64().unwrap();
            for p in &d.players {
                let ours = frame_at(round, &snaps, &p.puuid, t, f["exact"] == true);
                assert_eq!(difference(&format!("round {} at {t} exact {} {}", round.n, f["exact"], p.puuid), &json!(ours), &f["frame"][&p.puuid]), None);
            }
        }
        let name = |p: Option<&str>| p.map_or("?".into(), |p| p[..6].to_owned());
        assert_eq!(difference("events", &json!(events(d, None, &name)), &r["events"][i][0]), None);
        assert_eq!(difference("one player's", &json!(events(d, r["firstPlayer"][i].as_str(), &name)), &r["events"][i][1]), None);
        let mut ours = json!(utility(d));
        for u in ours.as_array_mut().unwrap() {
            let k = u["kills"].clone();
            u["kills"] = json!({ "Grenade": k[0], "Ability1": k[1], "Ability2": k[2], "Ultimate": k[3] });
        }
        assert_eq!(difference("utility", &ours, &r["utility"][i]), None);
    }
}

#[test]
fn a_replay_file_lines_up_with_the_match() {
    let r = recorded();
    let bytes = base64::engine::general_purpose::STANDARD.decode(r["vrf"].as_str().unwrap()).unwrap();
    let f = vrf::parse(&bytes).unwrap();
    assert_eq!(difference("file", &json!(f), &r["parsed"]), None);
    let t = vrf::align(&f, &replays(&r)[0].rounds);
    assert_eq!(difference("timeline", &json!(t), &r["timeline"]), None);
    assert!(!t.ults.is_empty() && !t.explosions.is_empty());
    // Cut short in the middle: what is whole counts, and nothing panics at any length.
    assert_eq!(difference("cut", &json!(vrf::parse(&bytes[..900])), &r["cut"]), None);
    for n in 0..1200 {
        _ = vrf::parse(&bytes[..n]);
    }
    assert!(vrf::parse(b"not a replay file at all").is_none());
}
