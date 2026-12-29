//! Replays (`core/services/replays.ts`): your recent matches and the files Valorant saved, and any of them drawn again
//! from match details. The files are only read, and of them only the plain part (`sv_shared::vrf`).

use crate::career::plain;
use crate::catalog::CatalogService;
use crate::disk_cache::DiskCache;
use crate::files;
use crate::players::{Players, priority};
use crate::riot::Session;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};
use sv_shared::matches::Outcome;
use sv_shared::replay::{Replay, build};
use sv_shared::vrf::{self, Timeline};

/// Goes up when `Replay` or `Timeline` changes shape: older copies are made again.
const VERSION: u32 = 1;

#[derive(Clone, Debug, Default)]
pub struct ReplayItem {
    pub match_id: String,
    pub start_time: i64,
    pub map_id: Option<String>,
    pub queue: Option<String>,
    pub agent: Option<String>,
    pub result: Option<Outcome>,
    pub score: Option<String>,
    pub kda: Option<String>,
    /// Its replay file on this PC, in bytes.
    pub file: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct ReplayList {
    pub items: Vec<ReplayItem>,
    pub folder_found: bool,
    /// Your recent matches couldn't be read; what is on this PC still shows.
    pub trouble: Option<String>,
}

/// A named area on the minimap.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Callout {
    pub name: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ReplayView {
    pub replay: Replay,
    pub me: Option<String>,
    pub map: String,
    pub minimap: Option<String>,
    pub callouts: Vec<Callout>,
    /// Weapon id, or "agent:slot" in lower case: name and icon.
    pub icons: HashMap<String, (String, Option<String>)>,
    pub has_file: bool,
    pub timeline: Option<Timeline>,
}

#[derive(Serialize, Deserialize)]
struct SavedReplay {
    v: u32,
    data: Replay,
}

#[derive(Serialize, Deserialize)]
struct SavedTimeline {
    v: u32,
    size: u64,
    mtime: u64,
    timeline: Timeline,
}

struct Local {
    size: u64,
    saved_at: u64,
    path: PathBuf,
}

pub struct ReplayService {
    session: Arc<Session>,
    players: Arc<Players>,
    catalogs: Arc<CatalogService>,
    index: Arc<DiskCache>,
    dir: PathBuf,
    /// Where Valorant keeps downloaded replays.
    pub demos: PathBuf,
    /// Your other saved accounts: a match one of them played shows its agent and score.
    accounts: Box<dyn Fn() -> Vec<String> + Send + Sync>,
}

fn is_match_id(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })
}

fn local_files(dir: &Path) -> HashMap<String, Local> {
    let one = |e: std::fs::DirEntry| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let id = name.strip_suffix(".vrf").filter(|i| is_match_id(i))?.to_owned();
        let m = e.metadata().ok()?;
        let at = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
        Some((id, Local { size: m.len(), saved_at: at, path: e.path() }))
    };
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(one).collect()
}

/// A replay file without its network stream, which is nearly all of its 40 to 70 MB: that part is stepped over.
fn plain_part(path: &Path) -> std::io::Result<Vec<u8>> {
    // Valorant may be writing it.
    let mut f = std::fs::File::open(path)?;
    let mut out = Vec::new();
    f.by_ref().take(64 * 1024).read_to_end(&mut out)?;
    let Some(start) = vrf::chunks_at(&out) else { return Ok(out) };
    out.truncate(start);
    f.seek(SeekFrom::Start(start as u64))?;
    let mut mark = [0u8; 8];
    while f.read_exact(&mut mark).is_ok() {
        let size = i32::from_le_bytes([mark[4], mark[5], mark[6], mark[7]]);
        let (Ok(size), kind) = (u64::try_from(size), mark[0]) else { break };
        if mark[1..4] == [0; 3] && matches!(kind, 0 | 3) {
            // Events are a few hundred bytes; a huge one is a broken file.
            if size > 1 << 20 {
                break;
            }
            out.extend_from_slice(&mark);
            if f.by_ref().take(size).read_to_end(&mut out)? as u64 != size {
                break;
            }
        } else {
            f.seek_relative(size as i64)?;
        }
    }
    Ok(out)
}

impl ReplayService {
    pub fn new(
        session: Arc<Session>,
        players: Arc<Players>,
        catalogs: Arc<CatalogService>,
        index: Arc<DiskCache>,
        dir: PathBuf,
        demos: PathBuf,
        accounts: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    ) -> Self {
        Self { session, players, catalogs, index, dir, demos, accounts }
    }

    async fn local(&self) -> HashMap<String, Local> {
        let dir = self.demos.clone();
        tokio::task::spawn_blocking(move || local_files(&dir)).await.unwrap_or_default()
    }

    /// Files first, then your recent matches in every mode.
    pub async fn list(&self) -> ReplayList {
        let local = self.local().await;
        let me = self.session.snapshot().puuid;
        let (mut recent, mut trouble) = (Vec::new(), None);
        if let Some(me) = &me {
            match self.players.history(me, 0, 15, "", priority::LIST).await {
                Ok(j) => recent = j["History"].as_array().into_iter().flatten().filter_map(|h| h["MatchID"].as_str().map(str::to_lowercase)).collect(),
                Err(e) => trouble = Some(plain(&e)),
            }
        }
        let mut ids: Vec<String> = local.keys().cloned().collect();
        ids.extend(recent.iter().filter(|i| !local.contains_key(*i)).cloned());
        let own: Vec<String> = me.into_iter().chain((self.accounts)()).collect();
        let one = |id: String| {
            let (asked, own, file) = (recent.contains(&id), &own, local.get(&id));
            async move {
                let d = if asked { self.players.details(&id, priority::LIST).await.ok().flatten() } else { self.players.saved_details(&id).await };
                let mine = d.as_ref().and_then(|d| own.iter().find_map(|p| d.summary(p)));
                // None of your accounts was in it: the score without a side.
                let neutral = d.as_ref().filter(|d| d.teams.len() == 2).map(|d| {
                    let (a, b) = (d.teams[0].rounds_won, d.teams[1].rounds_won);
                    format!("{}-{}", a.max(b), a.min(b))
                });
                ReplayItem {
                    start_time: d.as_ref().map(|d| d.start_time).filter(|t| *t > 0).or(file.map(|f| f.saved_at as i64)).unwrap_or(0),
                    map_id: d.as_ref().and_then(|d| d.map_id.clone()),
                    queue: d.as_ref().map(|d| d.queue_id.clone().unwrap_or_default()),
                    agent: mine.as_ref().and_then(|s| s.character_id.clone()),
                    result: mine.as_ref().map(|s| s.result),
                    kda: mine.as_ref().map(|s| format!("{}/{}/{}", s.kills, s.deaths, s.assists)),
                    score: mine.map(|s| s.score).or(neutral),
                    file: file.map(|f| f.size),
                    match_id: id,
                }
            }
        };
        let mut items = futures::future::join_all(ids.into_iter().map(one)).await;
        items.sort_by_key(|i| (i.file.is_none(), std::cmp::Reverse(i.start_time)));
        ReplayList { items, folder_found: self.demos.is_dir(), trouble }
    }

    pub async fn get(&self, id: &str) -> Result<ReplayView, String> {
        let id = id.to_lowercase();
        if !is_match_id(&id) {
            return Err("That isn’t a match".into());
        }
        let file = self.dir.join(format!("{id}.json"));
        let (saved, catalogs) = (file.clone(), self.catalogs.clone());
        let (saved, browse) = tokio::task::spawn_blocking(move || (files::read_json::<SavedReplay>(&saved).ok(), catalogs.browse())).await.map_err(|e| e.to_string())?;
        let map_of = |m: Option<&str>| browse["maps"].as_array().into_iter().flatten().find(|x| x["id"].as_str() == m && m.is_some()).unwrap_or(&Value::Null);
        let replay = match saved.filter(|s| s.v == VERSION && s.data.match_id.eq_ignore_ascii_case(&id)) {
            Some(s) => {
                self.index.touch(&file);
                s.data
            }
            None => {
                let me = self.session.snapshot().puuid.ok_or("This match isn’t saved on this PC yet. Start the Riot Client or sign in to read it.")?;
                let raw = self.session.match_details(&me, &id, priority::FIRST).await.map_err(|e| plain(&e))?.ok_or("Riot has no details for this match (yet).")?;
                let tf = serde_json::from_value(map_of(raw["matchInfo"]["mapId"].as_str())["transform"].clone()).ok();
                let data = build(&raw, tf.as_ref());
                // Only one that could be placed on its map is worth keeping.
                if tf.is_some() && !data.players.is_empty() && !data.rounds.is_empty() {
                    self.keep(file, &SavedReplay { v: VERSION, data: data.clone() }).await;
                }
                data
            }
        };
        let unnamed: Vec<String> = replay.players.iter().filter(|p| p.name.is_none()).map(|p| p.puuid.clone()).collect();
        if self.session.snapshot().puuid.is_some() && !unnamed.is_empty() {
            self.players.want_names(unnamed.iter().map(String::as_str));
            self.players.wait_names(&unnamed, Duration::from_secs(3)).await;
        }
        let mut replay = replay;
        for p in replay.players.iter_mut().filter(|p| p.name.is_none()) {
            if let Some((n, t)) = self.players.name(&p.puuid) {
                (p.name, p.tag) = (Some(n), Some(t));
            }
        }
        let word = |v: &Value| v.as_str().map(str::to_owned);
        let mut icons = HashMap::new();
        for w in browse["weapons"].as_array().into_iter().flatten() {
            icons.insert(word(&w["id"]).unwrap_or_default(), (word(&w["name"]).unwrap_or_default(), word(&w["icon"])));
        }
        for a in browse["agents"].as_array().into_iter().flatten() {
            for ab in a["abilities"].as_array().into_iter().flatten() {
                let key = format!("{}:{}", a["id"].as_str().unwrap_or_default(), ab["slot"].as_str().unwrap_or_default()).to_lowercase();
                icons.insert(key, (word(&ab["name"]).unwrap_or_default(), word(&ab["icon"])));
            }
        }
        let map = map_of(replay.map_id.as_deref());
        let local = self.local().await.remove(&id);
        let has_file = local.is_some();
        let timeline = match local {
            Some(l) => self.timeline(&id, l, &replay).await,
            None => None,
        };
        Ok(ReplayView {
            me: self.session.snapshot().puuid,
            map: word(&map["name"]).or_else(|| self.players.content().map(replay.map_id.as_deref()?).map(|m| m.name)).unwrap_or("Match".into()),
            minimap: word(&map["icon"]),
            callouts: serde_json::from_value(map["callouts"].clone()).unwrap_or_default(),
            icons,
            has_file,
            timeline,
            replay,
        })
    }

    async fn keep<T: Serialize>(&self, file: PathBuf, v: &T) {
        let (Ok(text), index) = (serde_json::to_vec(v), self.index.clone()) else { return };
        _ = tokio::task::spawn_blocking(move || match files::write_atomic(&file, &text) {
            Ok(()) => index.wrote(&file, text.len() as u64),
            Err(e) => log::warn!("replay not saved: {e}"),
        })
        .await;
    }

    /// Ults and the spike from the file. Read once; Valorant writes the file anew when it is downloaded again.
    async fn timeline(&self, id: &str, l: Local, replay: &Replay) -> Option<Timeline> {
        let cache = self.dir.join(format!("{id}.vrf.json"));
        let (saved, rounds, size, mtime) = (cache.clone(), replay.rounds.clone(), l.size, l.saved_at);
        let (timeline, known) = tokio::task::spawn_blocking(move || {
            if let Some(s) = files::read_json::<SavedTimeline>(&saved).ok().filter(|s| s.v == VERSION && s.size == size && s.mtime == mtime) {
                return Some((s.timeline, true));
            }
            let bytes = plain_part(&l.path).inspect_err(|e| log::warn!("replay file: {e}")).ok()?;
            Some((vrf::align(&vrf::parse(&bytes)?, &rounds), false))
        })
        .await
        .ok()??;
        if !known {
            self.keep(cache, &SavedTimeline { v: VERSION, size, mtime, timeline: timeline.clone() }).await;
        }
        Some(timeline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn a_replay_file_is_read_without_its_network_stream() {
        let text = |b: &mut Vec<u8>, s: &str| {
            b.extend((s.len() as i32 + 1).to_le_bytes());
            b.extend(s.as_bytes());
            b.push(0);
        };
        let mut f = Vec::new();
        for n in [0x43f4_efddu32, 2, 9000, 1, 2] {
            f.extend(n.to_le_bytes());
        }
        text(&mut f, "id");
        f.extend([0u8; 8]);
        let head = f.len();
        // The stream: larger than what is read at first, and full of bytes that look like chunks.
        f.extend(1u32.to_le_bytes());
        f.extend(200_000u32.to_le_bytes());
        f.extend(vec![3u8; 200_000]);
        let mut e = Vec::new();
        text(&mut e, "m");
        text(&mut e, "spikeExploded");
        text(&mut e, "");
        for n in [77u32, 77, 0] {
            e.extend(n.to_le_bytes());
        }
        f.extend(3u32.to_le_bytes());
        f.extend((e.len() as u32).to_le_bytes());
        f.extend(&e);
        let d = TempDir::new("vrf");
        let id = "11111111-2222-3333-4444-555555555555";
        let path = d.path().join(format!("{id}.VRF"));
        std::fs::write(&path, &f).unwrap();
        std::fs::write(d.path().join("notes.vrf"), "x").unwrap();
        let slim = plain_part(&path).unwrap();
        assert_eq!(slim.len(), head + 8 + e.len());
        assert_eq!(vrf::parse(&slim), vrf::parse(&f));
        assert_eq!(vrf::parse(&slim).unwrap().events[0].t, 77);
        assert_eq!(local_files(d.path()).keys().collect::<Vec<_>>(), [id]);
        assert!(plain_part(&d.path().join("notes.vrf")).is_ok_and(|b| vrf::parse(&b).is_none()));
    }
}
