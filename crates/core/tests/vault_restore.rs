//! Restoring stops every other writer in the process, so it is tested in one of its own.

use serde_json::{Value, json};
use sv_core::files;
use sv_core::time::SystemTimes;
use sv_core::vault::{Reason, Vault};

#[test]
fn restoring_keeps_what_belongs_to_this_pc_and_nothing_writes_over_it() {
    let dir = std::env::temp_dir().join(format!("awesome-valorant-restore-{}", std::process::id()));
    let data = dir.join("data");
    let put = |f: &str, v: Value| files::write_json(&data.join(f), &v);
    let get = |f: &str| files::read_json::<Value>(&data.join(f)).ok().unwrap_or_default();
    put("settings.json", json!({ "a": 1, "henrikKey": "old" })).unwrap();
    put("wishlist.json", json!(["then"])).unwrap();
    put("matches/78ed339b-8afa-4cd6-a4e4-9baecc04f1b5.v2.json", json!({ "m": 1 })).unwrap();
    let v = Vault::open(&data, dir.join("vault"), "1", SystemTimes::new());
    v.snapshot(Reason::Auto).unwrap();
    let everything = v.export(true).unwrap();
    assert!(everything.len() > v.export(false).unwrap().len());

    put("settings.json", json!({ "a": 2, "henrikKey": "mine", "window": 7 })).unwrap();
    put("wishlist.json", json!(["now"])).unwrap();
    std::fs::remove_dir_all(data.join("matches")).unwrap();
    assert_eq!(v.import(&everything), Ok(2));
    assert_eq!((get("settings.json"), get("wishlist.json")), (json!({ "a": 1, "henrikKey": "mine", "window": 7 }), json!(["then"])));
    assert!(data.join("matches/78ed339b-8afa-4cd6-a4e4-9baecc04f1b5.v2.json").exists());
    // Whatever this process still holds in memory is the old data.
    assert!(put("wishlist.json", json!(["stale"])).is_err());
    assert_eq!(get("wishlist.json"), json!(["then"]));
    // And it can be undone.
    let before = v.status().versions.into_iter().find(|v| v.made.as_ref().is_ok_and(|m| m.0 == "before-restore")).unwrap();
    assert_eq!(v.restore_version(&before.name), Ok(2));
    assert_eq!(get("wishlist.json"), json!(["now"]));
    _ = std::fs::remove_dir_all(dir);
}
