//! Today's whole catalog, built here and by SexyVal 3.0.1's own code (`tools/record-catalog.mjs`), compared field by field.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use sv_shared::catalog_build::build;

fn read(name: &str) -> Value {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scratch").join(name);
    serde_json::from_slice(&std::fs::read(&f).unwrap_or_else(|e| panic!("{}: {e}; run tools/record-catalog.mjs", f.display()))).unwrap()
}

/// The first place two answers differ. `1` and `1.0` are the same number.
fn difference(at: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<_> = x.keys().chain(y.keys()).collect();
            keys.into_iter().find_map(|k| match (x.get(k), y.get(k)) {
                (Some(a), Some(b)) => difference(&format!("{at}.{k}"), a, b),
                (a, b) => Some(format!("{at}.{k}: {a:?} here, {b:?} there")),
            })
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| difference(&format!("{at}[{i}]"), a, b)),
        (Value::Number(x), Value::Number(y)) if x.as_f64() == y.as_f64() => None,
        _ if a == b => None,
        _ => Some(format!("{at}: {a} here, {b} there")),
    }
}

#[test]
#[ignore = "needs today's lists: node tools/record-catalog.mjs"]
fn the_same_catalog_as_sexyval_builds() {
    let version = read("raw/version.json")["data"]["version"].as_str().map(str::to_owned);
    let list = |n: &str| match read(&format!("raw/{}.json", n.split('?').next().unwrap()))["data"].take() {
        Value::Array(l) => Some(l),
        _ => None,
    };
    let (theirs, browse) = (read("ref-catalog/catalog.json"), read("ref-catalog/browse.json"));
    let now = theirs["fetchedAt"].as_i64().unwrap();
    let mut mine = build(list, version, None, Value::Null, &mut BTreeMap::new(), now).unwrap();
    assert!(mine.catalog.skins.len() > 1300);
    assert_eq!(difference("catalog", &serde_json::to_value(&mine.catalog).unwrap(), &theirs), None);
    // SexyVal keeps the ranks in a file of their own.
    assert!(mine.browse.as_object_mut().unwrap().remove("ranks").is_some_and(|r| r.as_array().unwrap().len() > 20));
    assert_eq!(difference("browse", &mine.browse, &browse), None);
}
