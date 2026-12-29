//! Eight whole matches through SexyVal 3.0.1's own code and through this crate, compared number by number and word by word
//! (`tools/record-rounds.mjs`).

use serde_json::{Value, json};
use std::io::Read;
use sv_shared::matches::Details;
use sv_shared::rounds::*;

/// The first place two answers differ. Missing and null are the same; numbers may differ in the last digits.
fn difference(at: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<_> = x.keys().chain(y.keys()).collect();
            keys.into_iter().find_map(|k| difference(&format!("{at}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null)))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| difference(&format!("{at}[{i}]"), a, b)),
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9 => None,
        _ if a == b => None,
        _ => Some(format!("{at}: {a} here, {b} there")),
    }
}

fn recorded() -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("../fixtures/rounds.json.gz")[..]).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn matches_are_trimmed_analysed_and_summed_up_like_sexyval() {
    let r = recorded();
    let raw = r["raw"].as_array().unwrap();
    let trimmed: Vec<Details> = raw.iter().map(|m| Details::trim(m, "")).collect();
    assert_eq!(difference("trimmed", &json!(trimmed), &r["trimmed"]), None);
    // And read back from SexyVal's own files.
    let back: Vec<Details> = serde_json::from_value(r["trimmed"].clone()).unwrap();
    assert_eq!(back, trimmed);

    let played: Vec<&Details> = trimmed.iter().filter(|d| d.rounds.as_ref().is_some_and(|r| r.len() >= 3)).collect();
    let mut mine = Vec::new();
    let me = r["me"].as_str().unwrap();
    assert!(!played.is_empty());
    for (i, d) in played.iter().enumerate() {
        let a = analyze_match(d, &PRIOR).unwrap();
        assert_eq!(difference(&format!("match {i}"), &json!(a), &r["analyses"][i]), None);
        mine.extend(a.players.into_iter().filter(|p| d.players[p.p].subject == me));
    }
    let samples: Vec<_> = played.iter().flat_map(|d| match_samples(d, &PRIOR)).collect();
    assert_eq!(difference("model", &json!(fit_win_model(&samples, &PRIOR, 25.0)), &r["model"]), None);
    assert_eq!(difference("form", &json!(summarize_form(&mine).unwrap()), &r["form"]), None);
}
