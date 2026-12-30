//! The first start on a PC that has SexyVal: its data comes along. Everything is copied, nothing in SexyVal's folder is
//! ever changed, so going back to SexyVal is starting SexyVal.
//!
//! Both apps keep the same files in the same formats. Not taken along: saved Riot sign-ins (they lie encrypted in
//! Electron's cookie store, and every account signs in again once), clips (they load again), and Stretch's
//! note about a display it is changing right now and Boost's journal, which are SexyVal's to undo.
//!
//! Everything here reads and writes files, before anything else opens the data folder.

use crate::files;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Your own files, then what makes the first start quick. `settings.json` comes last: it says that the rest is here.
const OWN: [&str; 20] = [
    "accounts.json",
    "wishlist.json",
    "lineups.json",
    "spending.json",
    "friend-watch.json",
    "loadout-presets.json",
    "shop-history.json",
    "bundles.json",
    "prices.json",
    "val-web.json",
    "last-account.json",
    "store-cache.json",
    "offers.json",
    "content-names.json",
    "skin-prices.json",
    "rank-cache.json",
    "last5-index.json",
    "fx.json",
    "last-version.txt",
    "settings.json",
];
const FOLDERS: [&str; 6] = ["mastery", "mmr-updates", "warehouse", "lineups", "views", "catalog"];
/// Can be thousands of files, and none of them ever changes: they follow while the app is already in use. The pictures
/// have the same names in both apps.
const LATER: [&str; 3] = ["matches", "match-archive", "assets"];
const NOTE: &str = "moved-in.json";
/// SexyVal 4 takes SexyVal 3's place (`tools/edition.mjs` sets this): its installer removes the old one, so what the old
/// one did by the user's wish goes on. Awesome Valorant is a program beside it.
pub const REPLACES: bool = false;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    from: PathBuf,
    /// Everything but the matches is here.
    ready: bool,
    done: bool,
}

/// Copies what the app needs to start. `true` if it did so just now. `vault`: snapshots of this app's own data, which
/// count more than SexyVal's.
pub fn bring_over(from: &Path, to: &Path, vault: &Path) -> bool {
    let mut note: Note = match files::read_json(&to.join(NOTE)) {
        files::Saved::Ok(n) => n,
        files::Saved::Missing => {
            let in_use = OWN.iter().any(|f| to.join(f).exists()) || vault.join("sexyval.sxyval").exists();
            let theirs = ["settings.json", "accounts.json", "shop-history.json"].iter().any(|f| from.join(f).is_file());
            if in_use || !theirs {
                return false;
            }
            Note { from: from.into(), ..Note::default() }
        }
        files::Saved::Unreadable(e) => {
            log::warn!("{NOTE} can’t be read ({e}), so nothing more is taken from SexyVal");
            return false;
        }
    };
    if note.ready {
        return false;
    }
    // Where the update found it: in the tray, or on which page.
    if REPLACES {
        _ = copy_own(&note.from, to, "resume.json");
    }
    if let Err(e) = files::write_json(&to.join(NOTE), &note) {
        log::warn!("SexyVal’s data can’t be brought over: {e}");
        return false;
    }
    let folders: usize = FOLDERS.iter().map(|d| copy_folder(&note.from.join(d), &to.join(d))).sum();
    let (mut own, mut whole) = (0, true);
    for f in OWN {
        match copy_own(&note.from, to, f) {
            Ok(there) => own += usize::from(there),
            // The rest comes along, and the next start tries this one again.
            Err(e) => {
                log::warn!("SexyVal’s {f} can’t be brought over now: {e}");
                whole = false;
            }
        }
    }
    note.ready = whole;
    if let Err(e) = files::write_json(&to.join(NOTE), &note) {
        log::warn!("{NOTE} not saved: {e}");
    }
    log::info!("brought over from SexyVal: {own} files of your own, {folders} saved ones");
    true
}

/// The matches, on a thread of their own. Goes on where an earlier start stopped.
pub fn bring_matches(to: &Path) {
    let Some(mut note) = files::read_json::<Note>(&to.join(NOTE)).ok().filter(|n| n.ready && !n.done) else { return };
    let n: usize = LATER.iter().map(|d| copy_folder(&note.from.join(d), &to.join(d))).sum();
    note.done = true;
    _ = files::write_json(&to.join(NOTE), &note);
    log::info!("brought over from SexyVal: {n} matches and pictures");
}

/// One whole file of yours. A damaged one is left out, or its backup taken. `Ok(false)`: there is none.
fn copy_own(from: &Path, to: &Path, name: &str) -> Result<bool, String> {
    if to.join(name).exists() {
        return Ok(true);
    }
    let there = from.join(name);
    for f in [there.clone(), files::backup_of(&there)] {
        match files::read_bytes(&f) {
            files::Saved::Ok(b) => {
                let text = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b);
                if name.ends_with(".json") && serde_json::from_slice::<serde::de::IgnoredAny>(text).is_err() {
                    log::warn!("SexyVal’s {name} is damaged");
                    continue;
                }
                let quiet = (name == "settings.json").then(|| start_quiet(text)).flatten();
                return files::write_atomic(&to.join(name), quiet.as_deref().unwrap_or(text)).map(|()| true).map_err(|e| e.to_string());
            }
            files::Saved::Missing => {}
            files::Saved::Unreadable(e) => return Err(e),
        }
    }
    Ok(false)
}

/// What changes Windows or sends something out starts switched off, whatever SexyVal had: nobody pressed it here yet,
/// and SexyVal may still be doing the same.
const PRESSED_FIRST: &[&str] = if REPLACES { &["stretchEnabled", "boostEnabled"] } else { &["stretchEnabled", "boostEnabled", "launchAtStartup", "valWebSync"] };

fn start_quiet(settings: &[u8]) -> Option<Vec<u8>> {
    let mut all: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(settings).ok()?;
    PRESSED_FIRST.iter().for_each(|k| _ = all.insert((*k).into(), false.into()));
    serde_json::to_vec(&all).ok()
}

/// Every file that isn't here yet. One that can't be copied is skipped: these can all be fetched or worked out again.
fn copy_folder(from: &Path, to: &Path) -> usize {
    let mut n = 0;
    for e in fs::read_dir(from).into_iter().flatten().flatten() {
        let (Ok(kind), dest) = (e.file_type(), to.join(e.file_name())) else { continue };
        if kind.is_dir() {
            n += copy_folder(&e.path(), &dest);
        } else if kind.is_file() && !dest.exists() {
            // Under another name until it is whole.
            let part = dest.with_extension("part");
            _ = fs::create_dir_all(to);
            if fs::copy(e.path(), &part).and_then(|_| fs::rename(&part, &dest)).is_ok() {
                n += 1;
            } else {
                _ = fs::remove_file(&part);
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::collections::BTreeMap;

    fn all(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
        let mut out = BTreeMap::new();
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                out.extend(all(&e.path()));
            } else {
                out.insert(e.path(), (fs::read(e.path()).unwrap(), e.metadata().unwrap().modified().unwrap()));
            }
        }
        out
    }

    fn sexyval() -> (TempDir, PathBuf, PathBuf, PathBuf) {
        let d = TempDir::new("moving");
        let (from, to, vault) = (d.path().join("SexyVal"), d.path().join("ours"), d.path().join("vault"));
        for (f, text) in [
            ("settings.json", r#"{"closeToTray":false,"valWebSync":true,"stretchEnabled":true,"launchAtStartup":true}"#),
            ("accounts.json", r#"{"accounts":[{"id":"a1"}],"activeId":"a1"}"#),
            ("spending.json", r#"{"entries":[1]}"#),
            ("val-web.json", r#"{"linked":true}"#),
            ("last-version.txt", "3.0.1"),
            ("stretch-state.txt", "1920x1080"),
            ("boost-journal.json", "{}"),
            ("Local State", "{}"),
            ("lineups/own.png", "picture"),
            ("views/Shop/a/1.json", "{}"),
            ("Partitions/acc-a1/Network/Cookies", "secret"),
            ("matches/1.v2.json", "{}"),
            ("matches/2.v2.json", "{}"),
        ] {
            fs::create_dir_all(from.join(f).parent().unwrap()).unwrap();
            fs::write(from.join(f), text).unwrap();
        }
        (d, from, to, vault)
    }

    #[test]
    fn the_first_start_brings_everything_and_leaves_sexyval_as_it_was() {
        let (_d, from, to, vault) = sexyval();
        let before = all(&from);
        assert!(bring_over(&from, &to, &vault));
        for f in ["accounts.json", "spending.json", "val-web.json", "last-version.txt", "lineups/own.png", "views/Shop/a/1.json"] {
            assert_eq!(fs::read(to.join(f)).unwrap(), before[&from.join(f)].0, "{f}");
        }
        // Switched off until it is pressed here; the rest of the settings as they were.
        let s: serde_json::Value = serde_json::from_slice(&fs::read(to.join("settings.json")).unwrap()).unwrap();
        assert_eq!((&s["closeToTray"], PRESSED_FIRST.iter().all(|k| s[k] == false)), (&serde_json::json!(false), true));
        assert!(!to.join("matches").exists());
        bring_matches(&to);
        assert!(to.join("matches/1.v2.json").exists() && to.join("matches/2.v2.json").exists());
        for f in ["Partitions", "Local State", "stretch-state.txt", "boost-journal.json"] {
            assert!(!to.join(f).exists(), "{f}");
        }
        assert_eq!(all(&from), before);
    }

    #[test]
    fn it_happens_once_and_later_changes_stay() {
        let (_d, from, to, vault) = sexyval();
        assert!(bring_over(&from, &to, &vault));
        bring_matches(&to);
        fs::write(to.join("settings.json"), "{}").unwrap();
        fs::remove_file(to.join("spending.json")).unwrap();
        fs::remove_file(to.join("matches/1.v2.json")).unwrap();
        assert!(!bring_over(&from, &to, &vault));
        bring_matches(&to);
        assert_eq!(fs::read_to_string(to.join("settings.json")).unwrap(), "{}");
        assert!(!to.join("spending.json").exists() && !to.join("matches/1.v2.json").exists());
    }

    #[test]
    fn data_of_this_app_is_never_mixed_with_sexyvals() {
        let (_d, from, to, vault) = sexyval();
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("wishlist.json"), "[]").unwrap();
        assert!(!bring_over(&from, &to, &vault));
        assert!(!to.join("settings.json").exists());
        // Reinstalled: the data folder is empty, but its own snapshots are there.
        fs::remove_file(to.join("wishlist.json")).unwrap();
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("sexyval.sxyval"), "x").unwrap();
        assert!(!bring_over(&from, &to, &vault));
    }

    #[test]
    fn no_sexyval_means_nothing_happens() {
        let d = TempDir::new("moving");
        assert!(!bring_over(&d.path().join("SexyVal"), &d.path().join("ours"), &d.path().join("vault")));
        assert!(!d.path().join("ours").exists());
    }

    #[test]
    fn a_damaged_file_gives_way_to_its_backup_or_is_left_out() {
        let (_d, from, to, vault) = sexyval();
        fs::write(from.join("accounts.json.bak"), fs::read(from.join("accounts.json")).unwrap()).unwrap();
        fs::write(from.join("accounts.json"), r#"{"acc"#).unwrap();
        fs::write(from.join("spending.json"), "").unwrap();
        assert!(bring_over(&from, &to, &vault));
        assert!(fs::read_to_string(to.join("accounts.json")).unwrap().contains("a1"));
        assert!(!to.join("spending.json").exists());
    }

    #[test]
    fn a_locked_file_follows_at_the_next_start() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_d, from, to, vault) = sexyval();
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(from.join("spending.json")).unwrap();
        assert!(bring_over(&from, &to, &vault));
        assert!(to.join("settings.json").exists() && !to.join("spending.json").exists());
        drop(lock);
        fs::write(to.join("settings.json"), "{}").unwrap();
        assert!(bring_over(&from, &to, &vault));
        assert!(to.join("spending.json").exists());
        assert_eq!(fs::read_to_string(to.join("settings.json")).unwrap(), "{}");
        assert!(!bring_over(&from, &to, &vault));
    }

    #[test]
    fn matches_go_on_after_the_app_was_closed_in_between() {
        let (_d, from, to, vault) = sexyval();
        assert!(bring_over(&from, &to, &vault));
        fs::create_dir_all(to.join("matches")).unwrap();
        fs::write(to.join("matches/1.v2.json"), "ours").unwrap();
        assert!(!bring_over(&from, &to, &vault));
        bring_matches(&to);
        assert_eq!(fs::read_to_string(to.join("matches/1.v2.json")).unwrap(), "ours");
        assert!(to.join("matches/2.v2.json").exists());
    }
}
