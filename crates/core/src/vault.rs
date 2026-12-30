//! `core/services/vault.ts` and `shared/vault.ts`: a checked copy of the app's own data, outside its folder, so a broken
//! file, a reinstall or a bad import can't take it along. A backup, not the live database.
//!
//! A `.sxyval` file is "SXYVAL1\n" and gzip(JSON): the payload as text with its SHA-256, so a damaged file is noticed
//! before anything is restored. SexyVal reads and writes the same files. Never in it: passwords, tokens, cookies.
//!
//! Everything here reads and writes files: call it from a blocking thread.

use crate::files;
use crate::time::{Time, local_date_time, random_hex};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const MAGIC: &str = "sexyval-vault";
const HEADER: &[u8] = b"SXYVAL1\n";
const SCHEMA: i64 = 1;
/// Refused above this once unpacked.
const MAX_BYTES: usize = 300 * 1024 * 1024;
const CURRENT: &str = "sexyval.sxyval";
const QUIET_MS: i64 = 2 * 60_000;
const MIN_INTERVAL_MS: i64 = 10 * 60_000;
const REMIND_EVERY: i64 = 30 * 86_400_000;
const DAY: i64 = 86_400_000;

/// Your own files. Caches and secrets are not here.
const FILES: [&str; 11] = [
    "accounts.json",
    "settings.json",
    "wishlist.json",
    "lineups.json",
    "spending.json",
    "friend-watch.json",
    "loadout-presets.json",
    "shop-history.json",
    "bundles.json",
    "prices.json",
    "boost-journal.json",
];
/// Secrets and what belongs to this PC.
const SKIP: [&str; 5] = ["henrikKey", "window", "stretchDevice", "overlayDisplay", "valWebSync"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Auto,
    Quit,
    Startup,
    BeforeRestore,
    Export,
}

impl Reason {
    fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Quit => "quit",
            Self::Startup => "startup",
            Self::BeforeRestore => "before-restore",
            Self::Export => "export",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Payload {
    pub files: Map<String, Value>,
    pub mmr_updates: Map<String, Value>,
    pub mastery: Option<Map<String, Value>>,
    pub matches: Option<Map<String, Value>>,
    pub match_count: i64,
}

#[derive(Clone, Debug)]
pub struct Checked {
    pub created_at: i64,
    pub app_version: String,
    pub reason: String,
    pub payload: Payload,
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}
fn is_id_file(f: &str) -> bool {
    f.len() == 41 && f.is_char_boundary(36) && f[36..].eq_ignore_ascii_case(".json") && is_uuid(&f[..36])
}
fn is_match_file(f: &str) -> bool {
    f.strip_suffix(".v2.json").is_some_and(|n| (20..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

fn sha(text: &str) -> String {
    Sha256::digest(text).iter().map(|b| format!("{b:02x}")).collect()
}

/// Only what a vault may hold: a file from outside can say anything.
fn sanitize(p: &Value) -> Result<Payload, String> {
    let o = p.as_object().ok_or("Empty vault payload")?;
    let named =
        |k: &str, ok: fn(&str) -> bool| -> Map<String, Value> { o.get(k).and_then(Value::as_object).into_iter().flatten().filter(|(k, _)| ok(k)).map(|(k, v)| (k.clone(), v.clone())).collect() };
    let mut files = named("files", |k| FILES.contains(&k));
    if let Some(s) = files.get_mut("settings.json").and_then(Value::as_object_mut) {
        SKIP.iter().for_each(|k| _ = s.remove(*k));
    }
    let matches = o.get("matches").is_some_and(Value::is_object).then(|| named("matches", is_match_file));
    Ok(Payload {
        files,
        mmr_updates: named("mmrUpdates", is_id_file),
        mastery: o.get("mastery").is_some_and(Value::is_object).then(|| named("mastery", is_id_file).into_iter().filter(|(_, v)| v.is_object() || v.is_array()).collect()),
        match_count: o.get("matchCount").and_then(Value::as_f64).map_or(matches.as_ref().map_or(0, |m| m.len() as i64), |n| n as i64),
        matches,
    })
}

/// SexyVal 1.6's "Backup" JSON, as the first payload.
fn from_backup(p: &Value) -> Value {
    let mut files = p["files"].as_object().cloned().unwrap_or_default();
    if p["settings"].is_object() {
        files.insert("settings.json".into(), p["settings"].clone());
    }
    json!({ "files": files, "mmrUpdates": {}, "matchCount": 0 })
}

fn check(env: &Value) -> Result<Checked, String> {
    if env["magic"] != MAGIC {
        return Err("Not a SexyVal vault file".into());
    }
    let (Some(text), Some(sum)) = (env["payloadText"].as_str(), env["sha256"].as_str()) else { return Err("Vault file is incomplete".into()) };
    let schema = env["schema"].as_i64().filter(|s| *s >= 0).ok_or("Unknown vault version")?;
    if schema > SCHEMA {
        return Err(format!("Made by a newer app (vault v{schema}); update Awesome Valorant to read it"));
    }
    if sha(text) != sum {
        return Err("Checksum mismatch: the file is damaged".into());
    }
    let mut p: Value = serde_json::from_str(text).map_err(|e| format!("Unreadable vault payload: {e}"))?;
    if schema == 0 {
        p = from_backup(&p);
    }
    let word = |k: &str| env[k].as_str().unwrap_or("?").to_owned();
    Ok(Checked { created_at: env["createdAt"].as_f64().unwrap_or(0.0) as i64, app_version: word("appVersion"), reason: word("reason"), payload: sanitize(&p)? })
}

/// A file's bytes, checked. SexyVal 1.6 backups count too.
pub fn decode(b: &[u8]) -> Result<Checked, String> {
    let bad = |e: String| format!("Unreadable file: {e}");
    if let Some(zipped) = b.strip_prefix(HEADER) {
        let mut text = String::new();
        let limit = MAX_BYTES + 1024 * 1024;
        GzDecoder::new(zipped).take(limit as u64 + 1).read_to_string(&mut text).map_err(|e| bad(e.to_string()))?;
        if text.len() > limit {
            return Err("Vault file is too large".into());
        }
        return check(&serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?);
    }
    if b.len() > MAX_BYTES {
        return Err("File is too large".into());
    }
    let old: Value = serde_json::from_slice(b).map_err(|e| bad(e.to_string()))?;
    if old["app"] != "SexyVal" || !old["files"].is_object() {
        return Err("Not a SexyVal vault or backup file".into());
    }
    Ok(Checked {
        created_at: old["exportedAt"].as_f64().unwrap_or(0.0) as i64,
        app_version: old["version"].as_str().unwrap_or("?").into(),
        reason: "export".into(),
        payload: sanitize(&from_backup(&old))?,
    })
}

/// The newest `recent`, and the newest one of each of the last `days` days.
pub fn keep(times: &[i64], recent: usize, days: usize, day_of: impl Fn(i64) -> String) -> HashSet<i64> {
    let mut l = times.to_vec();
    l.sort_unstable_by(|a, b| b.cmp(a));
    let mut out: HashSet<i64> = l.iter().take(recent).copied().collect();
    let mut seen = HashSet::new();
    for t in l {
        if !seen.contains(&day_of(t)) {
            if seen.len() >= days {
                break;
            }
            seen.insert(day_of(t));
            out.insert(t);
        }
    }
    out
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct State {
    last_snapshot_at: Option<i64>,
    last_error: Option<String>,
    reminders: Option<bool>,
    last_reminder_at: i64,
    recovered_at: Option<i64>,
    recovered_files: usize,
    /// What the newest snapshot holds: the start only reads the vault when one of these is missing.
    holds: Option<BTreeSet<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Ok,
    None,
    Recovered,
    Corrupt,
}

#[derive(Clone, Debug)]
pub struct Version {
    pub name: String,
    pub created_at: i64,
    pub size: u64,
    /// Its reason and app version, or why it can't be used.
    pub made: Result<(String, String), String>,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub location: PathBuf,
    pub condition: Condition,
    pub error: Option<String>,
    pub last: Option<i64>,
    pub size: Option<u64>,
    pub matches: usize,
    pub versions: Vec<Version>,
    pub reminders: bool,
    pub recovered: Option<(i64, usize)>,
}

pub struct Vault {
    data: PathBuf,
    root: PathBuf,
    version: String,
    time: Arc<dyn Time>,
    state: Mutex<State>,
    /// One snapshot or restore at a time.
    busy: Mutex<()>,
}

fn names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect()
}

fn read(f: &Path) -> Result<Checked, String> {
    decode(&fs::read(f).map_err(|e| e.to_string())?)
}

impl Vault {
    pub fn open(data: &Path, root: PathBuf, version: &str, time: Arc<dyn Time>) -> Self {
        for d in ["history", "matches"] {
            if let Err(e) = fs::create_dir_all(root.join(d)) {
                log::warn!("vault: {e}");
            }
        }
        // First run: the first reminder comes a few days in, not on day one.
        let fresh = State { last_reminder_at: time.wall_ms() - REMIND_EVERY + 3 * DAY, ..Default::default() };
        let state = files::read_json(&root.join("vault-state.json")).ok().unwrap_or(fresh);
        // Leftovers of an interrupted write.
        for f in names(&root).into_iter().filter(|f| f.ends_with(".tmp")) {
            _ = fs::remove_file(root.join(f));
        }
        Self { data: data.into(), root, version: version.into(), time, state: Mutex::new(state), busy: Mutex::default() }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        let now = {
            let mut s = self.state();
            f(&mut s);
            s.clone()
        };
        if let Ok(b) = serde_json::to_vec(&now) {
            _ = files::write_even_frozen(&self.root.join("vault-state.json"), &b);
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn current(&self) -> PathBuf {
        self.root.join(CURRENT)
    }

    /// Newest first.
    fn history(&self) -> Vec<String> {
        let mut l: Vec<String> = names(&self.root.join("history")).into_iter().filter(|f| f.ends_with(".sxyval")).collect();
        l.sort_unstable_by(|a, b| b.cmp(a));
        l
    }

    /// The newest snapshot that is still whole.
    fn best(&self) -> Option<(PathBuf, Checked)> {
        std::iter::once(self.current()).chain(self.history().into_iter().map(|h| self.root.join("history").join(h))).find_map(|f| read(&f).ok().map(|c| (f, c)))
    }

    // ---------- collecting ----------

    fn collect(&self, with_matches: bool) -> Value {
        let json = |f: PathBuf| files::read_json::<Value>(&f).ok();
        // Missing or half written: the snapshot before still has it.
        let mut own: Map<String, Value> = FILES.iter().filter_map(|f| Some(((*f).to_owned(), json(self.data.join(f))?))).collect();
        if let Some(s) = own.get_mut("settings.json").and_then(Value::as_object_mut) {
            SKIP.iter().for_each(|k| _ = s.remove(*k));
        }
        let folder = |d: &str| -> Map<String, Value> { names(&self.data.join(d)).into_iter().filter(|f| is_id_file(f)).filter_map(|f| Some((f.clone(), json(self.data.join(d).join(&f))?))).collect() };
        let here: BTreeSet<String> = names(&self.data.join("matches")).into_iter().filter(|f| is_match_file(f)).collect();
        let mut p = json!({ "files": own, "mmrUpdates": folder("mmr-updates"), "mastery": folder("mastery"), "matchCount": here.len() });
        if with_matches {
            let all: BTreeSet<String> = names(&self.root.join("matches")).into_iter().filter(|f| is_match_file(f)).chain(here.iter().cloned()).collect();
            let list: Map<String, Value> = all.into_iter().filter_map(|f| Some((f.clone(), json(if here.contains(&f) { &self.data } else { &self.root }.join("matches").join(&f))?))).collect();
            p["matchCount"] = json!(list.len());
            p["matches"] = Value::Object(list);
        }
        p
    }

    fn pack(&self, payload: &Value, reason: Reason) -> Result<(Vec<u8>, i64), String> {
        let text = payload.to_string();
        let at = self.time.wall_ms();
        let env = json!({ "magic": MAGIC, "schema": SCHEMA, "createdAt": at, "appVersion": self.version, "reason": reason.id(), "sha256": sha(&text), "payloadText": text });
        let mut z = GzEncoder::new(HEADER.to_vec(), flate2::Compression::default());
        serde_json::to_writer(&mut z, &env).map_err(|e| e.to_string())?;
        z.flush().map_err(|e| e.to_string())?;
        Ok((z.finish().map_err(|e| e.to_string())?, at))
    }

    // ---------- snapshots ----------

    /// Written beside the old one, read back and checked, the old one moved to the history, then renamed: whenever it
    /// stops, the snapshot before is still there.
    pub fn snapshot(&self, reason: Reason) -> Result<(), String> {
        let _one = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        self.snapshot_now(reason)
    }

    fn snapshot_now(&self, reason: Reason) -> Result<(), String> {
        let done = (|| {
            let payload = self.collect(false);
            let holds = ["files", "mmrUpdates", "mastery"]
                .iter()
                .flat_map(|k| {
                    payload[k].as_object().into_iter().flatten().map(move |(f, _)| match *k {
                        "files" => f.clone(),
                        "mastery" => format!("mastery/{f}"),
                        _ => format!("mmr-updates/{f}"),
                    })
                })
                .collect();
            let (bytes, at) = self.pack(&payload, reason)?;
            let tmp = self.root.join(format!("{CURRENT}.{}.tmp", random_hex(4)));
            let to = self.current();
            let written = (|| {
                fs::create_dir_all(&self.root)?;
                let mut f = fs::File::create(&tmp)?;
                f.write_all(&bytes)?;
                f.sync_all()
            })();
            let moved = written.map_err(|e| e.to_string()).and_then(|()| read(&tmp).map_err(|e| format!("verification failed: {e}"))).and_then(|_| {
                if let Ok(old) = read(&to) {
                    fs::copy(&to, self.root.join("history").join(history_name(old.created_at))).map_err(|e| e.to_string())?;
                } else if to.exists() {
                    _ = fs::rename(&to, self.root.join(format!("{CURRENT}.corrupt-{at}")));
                }
                fs::rename(&tmp, &to).map_err(|e| e.to_string())
            });
            if moved.is_err() {
                _ = fs::remove_file(&tmp);
            }
            moved?;
            self.prune();
            let new = self.mirror();
            log::info!("vault: snapshot ({}), {} KB, {new} new matches", reason.id(), bytes.len() / 1024);
            Ok((at, holds))
        })();
        self.change(|s| match &done {
            Ok((at, holds)) => (s.last_snapshot_at, s.last_error, s.holds) = (Some(*at), None, Some(BTreeSet::clone(holds))),
            Err(e) => s.last_error = Some(String::clone(e)),
        });
        done.map(|_| ()).inspect_err(|e| log::warn!("vault: snapshot failed: {e}"))
    }

    fn prune(&self) {
        let l: Vec<(i64, String)> = self.history().into_iter().filter_map(|f| Some((time_of(&f)?, f))).collect();
        let stay = keep(&l.iter().map(|x| x.0).collect::<Vec<_>>(), 6, 14, |t| local_date_time(t).split(',').next().unwrap_or_default().to_owned());
        for (_, f) in l.iter().filter(|x| !stay.contains(&x.0)) {
            _ = fs::remove_file(self.root.join("history").join(f));
        }
    }

    /// A match never changes once it is saved: only new ones are copied.
    fn mirror(&self) -> usize {
        let have: HashSet<String> = names(&self.root.join("matches")).into_iter().collect();
        names(&self.data.join("matches"))
            .into_iter()
            .filter(|f| is_match_file(f) && !have.contains(f))
            .filter(|f| fs::copy(self.data.join("matches").join(f), self.root.join("matches").join(f)).is_ok())
            .count()
    }

    /// Something of yours changed since the last snapshot, a quiet moment ago, and the last one is ten minutes old.
    pub fn is_due(&self) -> bool {
        let now = self.time.wall_ms();
        // One from the future was made while the PC's clock was wrong.
        let last = self.state().last_snapshot_at.filter(|t| *t <= now + 60_000).unwrap_or(0);
        let changed = |p: PathBuf| fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
        // Files are replaced, never written in place: a folder's own time says whether anything in it is new.
        let newest = FILES.iter().chain(["mmr-updates", "mastery", "matches"].iter()).filter_map(|f| changed(self.data.join(f))).max().unwrap_or(0);
        newest > last && crate::time::age(now, newest) >= QUIET_MS && now - last >= MIN_INTERVAL_MS
    }

    /// A last one that is six hours old, or none yet.
    pub fn is_old(&self) -> bool {
        self.state().last_snapshot_at.is_none_or(|t| crate::time::age(self.time.wall_ms(), t) > 6 * 3_600_000)
    }

    // ---------- recovery ----------

    /// Before anything else reads the data folder: what is missing comes back from the newest whole snapshot. Files that
    /// are there are newer and stay. Says how many came back.
    pub fn recover_missing(&self) -> usize {
        let _one = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        // Cut off by a crash or a dying disk: as good as missing. A locked file is neither, and stays.
        for f in FILES.map(|f| self.data.join(f)) {
            if let files::Saved::Ok(b) = files::read_bytes(&f)
                && let Err(e) = serde_json::from_slice::<serde::de::IgnoredAny>(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b))
            {
                _ = crate::archive::set_aside(&f, &e.to_string());
            }
        }
        let whole = self.state().holds.as_ref().is_some_and(|h| h.iter().all(|f| self.data.join(f).exists())) && self.current().exists();
        // The cache's own limit removes matches; only an empty folder means that they were lost.
        let mut n = 0;
        if names(&self.data.join("matches")).is_empty() {
            let mut some = 0;
            for f in names(&self.root.join("matches")).into_iter().filter(|f| is_match_file(f)) {
                _ = fs::create_dir_all(self.data.join("matches"));
                some += usize::from(fs::copy(self.root.join("matches").join(&f), self.data.join("matches").join(&f)).is_ok());
            }
            n += usize::from(some > 0);
        }
        if !whole && let Some((file, c)) = self.best() {
            if file != self.current() {
                log::warn!("vault: the newest snapshot is damaged, using an older one");
                _ = fs::rename(self.current(), self.root.join(format!("{CURRENT}.corrupt-{}", self.time.wall_ms())));
                _ = fs::copy(&file, self.current());
            }
            for (f, v) in each(&c.payload).filter(|(f, _)| !self.data.join(f).exists()) {
                n += usize::from(files::write_json(&self.data.join(f), v).is_ok());
            }
        }
        if n > 0 {
            log::info!("vault: restored {n} missing item(s)");
            let now = self.time.wall_ms();
            self.change(|s| (s.recovered_at, s.recovered_files) = (Some(now), n));
        }
        n
    }

    /// Puts a snapshot's data in place of the current one, after a snapshot of that. From then on nothing else is written
    /// until the app starts again: what it still has in memory is the old data.
    fn restore(&self, c: &Checked) -> Result<usize, String> {
        let _one = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        self.snapshot_now(Reason::BeforeRestore)?;
        files::freeze();
        let mut n = 0;
        for (f, v) in each(&c.payload) {
            let mut v = v.clone();
            if f == "settings.json"
                && let Some(new) = v.as_object_mut()
            {
                // This PC's own stay as they are.
                let here: Map<String, Value> = files::read_json(&self.data.join(&f)).ok().unwrap_or_default();
                new.extend(here.into_iter().filter(|(k, _)| SKIP.contains(&k.as_str())));
            }
            files::write_even_frozen(&self.data.join(&f), &serde_json::to_vec(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            n += 1;
        }
        for (f, v) in c.payload.matches.iter().flatten() {
            let to = self.data.join("matches").join(f);
            if !to.exists() {
                _ = files::write_even_frozen(&to, &serde_json::to_vec(v).unwrap_or_default());
            }
        }
        Ok(n)
    }

    pub fn restore_version(&self, name: &str) -> Result<usize, String> {
        let name = Path::new(name).file_name().unwrap_or_default();
        let file = if name == CURRENT { self.current() } else { self.root.join("history").join(name) };
        self.restore(&read(&file)?)
    }

    pub fn import(&self, bytes: &[u8]) -> Result<usize, String> {
        self.restore(&decode(bytes)?)
    }

    /// A copy to keep elsewhere, checked before it is handed out.
    pub fn export(&self, with_matches: bool) -> Result<Vec<u8>, String> {
        let (b, _) = self.pack(&self.collect(with_matches), Reason::Export)?;
        decode(&b).map_err(|e| format!("Export didn’t verify: {e}"))?;
        Ok(b)
    }

    // ---------- status and reminder ----------

    pub fn status(&self) -> Status {
        let look = |f: &Path, name: String| {
            let m = fs::metadata(f).ok();
            let c = read(f);
            let at = m.as_ref().and_then(|m| m.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
            Version { name, created_at: c.as_ref().map_or(at, |c| c.created_at), size: m.map_or(0, |m| m.len()), made: c.map(|c| (c.reason, c.app_version)) }
        };
        let there = self.current().exists();
        let cur = there.then(|| look(&self.current(), CURRENT.into()));
        let old: Vec<Version> = self.history().into_iter().map(|h| look(&self.root.join("history").join(&h), h)).collect();
        let s = self.state().clone();
        let good = cur.as_ref().filter(|c| c.made.is_ok());
        let any = old.iter().any(|v| v.made.is_ok());
        Status {
            location: self.root.clone(),
            condition: match (good.is_some(), any, there) {
                (true, ..) => Condition::Ok,
                (false, true, _) => Condition::Recovered,
                (false, false, false) => Condition::None,
                _ => Condition::Corrupt,
            },
            error: cur.as_ref().and_then(|c| c.made.as_ref().err().cloned()).or(s.last_error),
            last: good.map(|c| c.created_at).or(s.last_snapshot_at),
            size: cur.as_ref().map(|c| c.size),
            matches: names(&self.root.join("matches")).len(),
            versions: cur.into_iter().filter(|c| c.made.is_ok()).chain(old).collect(),
            reminders: s.reminders.unwrap_or(true),
            recovered: s.recovered_at.map(|t| (t, s.recovered_files)),
        }
    }

    /// The last snapshot and what went wrong since, without reading a file.
    pub fn quick(&self) -> (Option<i64>, Option<String>) {
        let s = self.state();
        (s.last_snapshot_at, s.last_error.clone())
    }

    pub fn reminder_due(&self) -> bool {
        let s = self.state();
        s.reminders.unwrap_or(true) && s.last_snapshot_at.is_some() && crate::time::age(self.time.wall_ms(), s.last_reminder_at) > REMIND_EVERY
    }

    pub fn reminder_seen(&self, never_again: bool) {
        let now = self.time.wall_ms();
        self.change(|s| {
            s.last_reminder_at = now;
            if never_again {
                s.reminders = Some(false);
            }
        });
    }

    pub fn set_reminders(&self, on: bool) {
        self.change(|s| s.reminders = Some(on));
    }
}

/// Every file in a payload but the matches, by its place in the data folder.
fn each(p: &Payload) -> impl Iterator<Item = (String, &Value)> {
    let own = p.files.iter().map(|(f, v)| (f.clone(), v));
    let mmr = p.mmr_updates.iter().map(|(f, v)| (format!("mmr-updates/{f}"), v));
    own.chain(mmr).chain(p.mastery.iter().flatten().map(|(f, v)| (format!("mastery/{f}"), v)))
}

/// `sexyval-2026-12-29T10-20-30-123Z.sxyval`
fn history_name(t: i64) -> String {
    let (day, ms) = (sv_shared::dates::utc_date(t), t.rem_euclid(DAY));
    format!("sexyval-{day}T{:02}-{:02}-{:02}-{:03}Z.sxyval", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn time_of(name: &str) -> Option<i64> {
    let s = name.strip_prefix("sexyval-")?.strip_suffix("Z.sxyval")?;
    let (day, time) = s.split_once('T')?;
    let n: Vec<i64> = time.split('-').map(str::parse).collect::<Result<_, _>>().ok()?;
    let &[h, m, sec, ms] = n.as_slice() else { return None };
    Some(sv_shared::dates::parse_time(&format!("{day}T00:00:00Z"))? + ((h * 60 + m) * 60 + sec) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use crate::time::SystemTimes;

    const MMR: &str = "a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa.json";
    const MATCH: &str = "78ed339b-8afa-4cd6-a4e4-9baecc04f1b5.v2.json";

    fn setup(d: &TempDir) -> (PathBuf, PathBuf, Vault) {
        let (data, root) = (d.path().join("data"), d.path().join("vault"));
        let put = |f: &str, v: Value| files::write_json(&data.join(f), &v).unwrap();
        put("settings.json", json!({ "autoUpdate": true, "henrikKey": "SECRET", "window": { "width": 1 } }));
        put("wishlist.json", json!({ "skinIds": ["s1"] }));
        put(&format!("mmr-updates/{MMR}"), json!({ "v": 1, "updates": [1] }));
        put(&format!("matches/{MATCH}"), json!({ "matchId": "m" }));
        let v = Vault::open(&data, root.clone(), "9.9.9", SystemTimes::new());
        (data, root, v)
    }
    fn json_of(f: PathBuf) -> Value {
        files::read_json(&f).ok().unwrap_or_default()
    }
    fn pause() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    #[test]
    fn snapshots_hold_your_data_and_no_secrets() {
        let d = TempDir::new("vault");
        let (_, root, v) = setup(&d);
        assert_eq!(v.status().condition, Condition::None);
        v.snapshot(Reason::Auto).unwrap();
        let c = read(&root.join(CURRENT)).unwrap();
        assert_eq!((&c.payload.files["wishlist.json"], &c.payload.files["settings.json"]), (&json!({ "skinIds": ["s1"] }), &json!({ "autoUpdate": true })));
        assert_eq!((c.payload.mmr_updates.len(), c.payload.match_count, c.reason.as_str(), c.app_version.as_str()), (1, 1, "auto", "9.9.9"));
        pause();
        v.snapshot(Reason::Quit).unwrap();
        assert_eq!((names(&root.join("history")).len(), names(&root.join("matches")).len()), (1, 1));
        let s = v.status();
        assert_eq!((s.condition, s.versions.len(), s.matches), (Condition::Ok, 2, 1));
        assert!(!v.is_due() && !v.is_old());
    }

    #[test]
    fn half_a_file_and_a_damaged_one_never_win() {
        let d = TempDir::new("vault");
        let (data, root, v) = setup(&d);
        v.snapshot(Reason::Auto).unwrap();
        pause();
        v.snapshot(Reason::Auto).unwrap();
        fs::write(root.join("sexyval.sxyval.123.tmp"), "half a file").unwrap();
        fs::write(root.join(CURRENT), b"SXYVAL1\nnot gzip").unwrap();
        let v = Vault::open(&data, root.clone(), "9.9.9", SystemTimes::new());
        assert!(!names(&root).iter().any(|f| f.ends_with(".tmp")));
        assert_eq!(v.status().condition, Condition::Recovered);
        fs::remove_file(data.join("wishlist.json")).unwrap();
        assert_eq!(v.recover_missing(), 1);
        assert_eq!((v.status().condition, json_of(data.join("wishlist.json"))), (Condition::Ok, json!({ "skinIds": ["s1"] })));
    }

    #[test]
    fn after_a_reinstall_only_what_is_missing_comes_back() {
        let d = TempDir::new("vault");
        let (data, _, v) = setup(&d);
        v.snapshot(Reason::Auto).unwrap();
        assert_eq!(v.recover_missing(), 0);
        fs::remove_dir_all(&data).unwrap();
        files::write_json(&data.join("settings.json"), &json!({ "newer": 1 })).unwrap();
        // wishlist, the MMR history, and the matches as one.
        assert_eq!(v.recover_missing(), 3);
        assert_eq!((json_of(data.join("settings.json")), json_of(data.join("mmr-updates").join(MMR))["v"].clone()), (json!({ "newer": 1 }), json!(1)));
        assert!(data.join("matches").join(MATCH).exists());
        assert_eq!(v.status().recovered.unwrap().1, 3);
    }

    #[test]
    fn a_file_cut_off_by_a_crash_comes_back_and_the_broken_one_is_kept() {
        let d = TempDir::new("vault");
        let (data, _, v) = setup(&d);
        v.snapshot(Reason::Auto).unwrap();
        fs::write(data.join("wishlist.json"), r#"{"skinIds": ["s"#).unwrap();
        fs::write(data.join("settings.json"), "").unwrap();
        assert_eq!(v.recover_missing(), 2);
        assert_eq!((json_of(data.join("wishlist.json")), json_of(data.join("settings.json"))["autoUpdate"].clone()), (json!({ "skinIds": ["s1"] }), json!(true)));
        assert_eq!(names(&data).iter().filter(|f| f.contains(".corrupt-")).count(), 2);
    }

    #[test]
    fn foreign_changed_and_newer_files_are_refused() {
        let env = |schema: i64, text: &str, sum: String| json!({ "magic": MAGIC, "schema": schema, "createdAt": 1, "appVersion": "1", "reason": "auto", "sha256": sum, "payloadText": text });
        let text = json!({ "files": { "../evil.json": 1, "wishlist.json": [], "settings.json": { "henrikKey": "x", "a": 1 } }, "mmrUpdates": { "..\\x.json": 1 }, "matches": { "a/b.v2.json": 1 } })
            .to_string();
        let p = check(&env(1, &text, sha(&text))).unwrap().payload;
        assert_eq!((p.files.keys().collect::<Vec<_>>().len(), &p.files["settings.json"], p.mmr_updates.len(), p.matches.unwrap().len()), (2, &json!({ "a": 1 }), 0, 0));
        assert!(check(&env(1, &text, sha("other"))).unwrap_err().contains("damaged"));
        assert!(check(&env(2, &text, sha(&text))).unwrap_err().contains("newer"));
        assert!(check(&json!({})).is_err() && decode(b"{}").is_err() && decode(b"\x00\x01").is_err());
    }

    #[test]
    fn a_backup_of_sexyval_1_6_still_reads() {
        let old = json!({ "app": "SexyVal", "version": "1.6.0", "exportedAt": 5, "settings": { "a": 1 }, "files": { "wishlist.json": { "x": 1 }, "nope.json": 1 } });
        let c = decode(&serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!((c.created_at, c.payload.files.len(), &c.payload.files["settings.json"]), (5, 2, &json!({ "a": 1 })));
    }

    #[test]
    fn six_recent_ones_and_one_a_day_for_two_weeks_stay() {
        let times: Vec<i64> = (0..30).flat_map(|day| [day * DAY, day * DAY + 1000]).collect();
        let k = keep(&times, 6, 14, |t| (t / DAY).to_string());
        assert_eq!((k.len(), k.contains(&(29 * DAY)), k.contains(&(20 * DAY)), k.contains(&(20 * DAY + 1000)), k.contains(&(10 * DAY + 1000))), (17, true, false, true, false));
        let t = 1_767_225_601_500;
        assert_eq!((history_name(t).as_str(), time_of(&history_name(t)), time_of("sexyval-x.sxyval")), ("sexyval-2026-01-01T00-00-01-500Z.sxyval", Some(t), None));
    }
}
