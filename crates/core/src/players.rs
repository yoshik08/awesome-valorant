//! What several screens ask Riot about players and matches, read once and shared (`RiotApi.shared`, `NameService`,
//! `MmrService`, `HistoryService.getDetails`): names, ranks, match lists, and finished matches, which are kept on disk
//! for good.

use crate::disk_cache::DiskCache;
use crate::files;
use crate::player_cache::{LastFive, PlayerCache};
use crate::riot::{RiotError, Session};
use crate::time::Time;
use futures::future::{BoxFuture, FutureExt, Shared, WeakShared};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;
use sv_shared::live::{Names, Ranks, Standing};
use sv_shared::matches::{Details, Summary};

/// Who goes first at Riot (`PRIORITY` of `core/riot/api.ts`): the live game, then the profile on screen, then the rest.
/// Below zero nobody is waiting.
pub mod priority {
    pub const LIVE_RANK: f64 = 6.0;
    pub const LIVE_LIST: f64 = 5.0;
    pub const LIVE: f64 = 4.0;
    pub const RANK: f64 = 3.0;
    pub const LIST: f64 = 2.0;
    pub const OPEN: f64 = 1.5;
    pub const FIRST: f64 = 1.2;
    pub const ROW: f64 = 0.15;
    pub const PAGE: f64 = 0.1;
    pub const VIEW: f64 = 0.05;
    pub const MMR: f64 = -0.5;
    pub const DETAIL: f64 = -1.0;
}

const SHARED_FOR: i64 = 45_000;
const RANK_FRESH: i64 = 10 * 60_000;
const RETRY: i64 = 30_000;
const GONE_FOR: i64 = 5 * 60_000;

type Read = Shared<BoxFuture<'static, Result<Arc<Value>, RiotError>>>;
type Found = Result<Option<Arc<Details>>, RiotError>;
pub type Lines = Arc<Vec<(String, Summary)>>;

#[derive(Default)]
struct State {
    /// Whose sign-in the answers came through. Names and ranks start again under another.
    generation: u64,
    names: HashMap<String, (String, String)>,
    no_name: HashSet<String>,
    /// When to ask again, and how often it failed.
    name_after: HashMap<String, (i64, u32)>,
    ranks: HashMap<String, (Ranks, i64)>,
    ranking: HashSet<String>,
    reads: HashMap<String, (i64, Read)>,
    details: HashMap<String, WeakShared<BoxFuture<'static, Found>>>,
    /// The last few whole matches, and many more players' lines.
    held: VecDeque<Arc<Details>>,
    lines: HashMap<String, Lines>,
    line_order: VecDeque<String>,
    gone: HashMap<String, i64>,
    /// Read again for their rounds already.
    refetched: HashSet<String>,
}

pub struct Players {
    me: Weak<Self>,
    pub session: Arc<Session>,
    time: Arc<dyn Time>,
    dir: PathBuf,
    content: Mutex<Arc<Names>>,
    s: Mutex<State>,
    changed: Box<dyn Fn() + Send + Sync>,
    saved: OnceLock<(PlayerCache<Standing>, PlayerCache<LastFive>)>,
}

impl Players {
    /// `dir`: `matches`. `changed`: a name or rank arrived.
    pub fn new(session: Arc<Session>, time: Arc<dyn Time>, dir: PathBuf, changed: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new_cyclic(|me| Self { me: me.clone(), session, time, dir, content: Mutex::default(), s: Mutex::default(), changed: Box::new(changed), saved: OnceLock::new() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        let mut s = self.s.lock().unwrap_or_else(|e| e.into_inner());
        let g = self.session.generation();
        if s.generation != g {
            s.generation = g;
            s.names.clear();
            s.no_name.clear();
            s.name_after.clear();
            s.ranks.clear();
            s.ranking.clear();
            s.reads.clear();
        }
        s
    }

    fn spawn(&self, f: impl FnOnce(Arc<Self>) -> BoxFuture<'static, ()>) {
        if let Some(me) = self.me.upgrade() {
            tokio::spawn(f(me));
        }
    }

    /// What ids mean: agents, maps, ranks, acts.
    pub fn content(&self) -> Arc<Names> {
        self.content.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_content(&self, n: Names) {
        *self.content.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(n);
        // Ranks read before their names and icons were known are read again.
        self.state().ranks.values_mut().for_each(|r| r.1 = 0);
        (self.changed)();
    }

    fn owner(&self) -> Result<String, RiotError> {
        self.session.snapshot().puuid.ok_or_else(|| RiotError::Waiting("Not signed in: start the Riot Client or sign in (Settings > Accounts)".into()))
    }

    // ---------- shared reads ----------

    /// One request per address at a time, and its answer reused for 45 s.
    pub async fn read(&self, path: String, priority: f64) -> Result<Arc<Value>, RiotError> {
        let owner = self.owner()?;
        let now = self.time.wall_ms();
        let read = {
            let mut s = self.state();
            if let Some((_, r)) = s.reads.get(&path).filter(|(at, _)| crate::time::age(now, *at) < SHARED_FOR) {
                let r = r.clone();
                drop(s);
                self.session.raise(&path, priority);
                r
            } else {
                s.reads.retain(|_, (at, _)| crate::time::age(now, *at) < SHARED_FOR);
                let (session, p) = (self.session.clone(), path.clone());
                let r = async move { session.pd_get(&owner, &p, priority).await.map(Arc::new) }.boxed().shared();
                s.reads.insert(path.clone(), (now, r.clone()));
                r
            }
        };
        let out = read.await;
        if out.is_err() {
            // Not kept: the next one asks again.
            self.state().reads.remove(&path);
        }
        out
    }

    /// A player's match ended, or a reload was asked for: what was read about them is old.
    pub fn forget(&self, who: &str) {
        let mut s = self.state();
        s.reads.retain(|p, _| !p.contains(who));
        if let Some(r) = s.ranks.get_mut(who) {
            r.1 = 0;
        }
    }

    pub async fn mmr(&self, who: &str, priority: f64) -> Result<Arc<Value>, RiotError> {
        self.read(format!("/mmr/v1/players/{who}"), priority).await
    }

    pub async fn history(&self, who: &str, start: usize, count: usize, queue: &str, priority: f64) -> Result<Arc<Value>, RiotError> {
        let q = if queue.is_empty() { String::new() } else { format!("&queue={queue}") };
        self.read(format!("/match-history/v1/history/{who}?startIndex={start}&endIndex={}{q}", start + count), priority).await
    }

    pub async fn updates(&self, who: &str, start: usize, count: usize, priority: f64) -> Result<Arc<Value>, RiotError> {
        self.read(format!("/mmr/v1/players/{who}/competitiveupdates?startIndex={start}&endIndex={}&queue=competitive", start + count), priority).await
    }

    // ---------- names ----------

    pub fn name(&self, who: &str) -> Option<(String, String)> {
        self.state().names.get(who).cloned()
    }

    pub fn known_names(&self) -> Vec<(String, (String, String))> {
        self.state().names.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    /// Riot was asked and gave none.
    pub fn has_no_name(&self, who: &str) -> bool {
        self.state().no_name.contains(who)
    }

    pub fn want_names<'a>(&self, who: impl IntoIterator<Item = &'a str>) {
        let now = self.time.wall_ms();
        let ask: Vec<String> = {
            let mut s = self.state();
            let l: Vec<String> = who.into_iter().filter(|p| !p.is_empty() && !s.names.contains_key(*p) && s.name_after.get(*p).is_none_or(|a| now >= a.0)).map(str::to_owned).collect();
            for p in &l {
                // Not asked twice while the answer is on its way.
                s.name_after.entry(p.clone()).or_default().0 = now + RETRY;
            }
            l
        };
        if !ask.is_empty() {
            self.spawn(|me| async move { me.read_names(ask).await }.boxed());
        }
    }

    async fn read_names(&self, who: Vec<String>) {
        let Ok(owner) = self.owner() else { return };
        let generation = self.session.generation();
        let got = self.session.names(&owner, &who).await;
        let now = self.time.wall_ms();
        {
            let mut s = self.state();
            if s.generation != generation {
                return;
            }
            let refused = matches!(&got, Err(RiotError::Http(400..500)));
            for n in got.iter().flat_map(|j| j.as_array().into_iter().flatten()) {
                let field = |a: &str, b: &str| n[a].as_str().or(n[b].as_str()).unwrap_or_default().trim().to_owned();
                let (id, name) = (field("Subject", "subject"), field("GameName", "gameName"));
                if who.contains(&id) && !name.is_empty() {
                    s.names.insert(id, (name, field("TagLine", "tagLine")));
                }
            }
            for id in who {
                if s.names.contains_key(&id) {
                    s.no_name.remove(&id);
                    s.name_after.remove(&id);
                    continue;
                }
                let e = s.name_after.entry(id.clone()).or_default();
                e.1 += 1;
                e.0 = now
                    + match e.1 {
                        _ if refused => 30_000,
                        1 => 2000,
                        2 => 8000,
                        _ => 30_000,
                    };
                s.no_name.insert(id);
            }
        }
        (self.changed)();
    }

    /// Asks for these names and waits until they are here, or known to be missing.
    pub async fn wait_names(&self, who: &[String], at_most: Duration) {
        self.want_names(who.iter().map(String::as_str));
        let until = tokio::time::Instant::now() + at_most;
        while tokio::time::Instant::now() < until
            && !{
                let s = self.state();
                who.iter().all(|p| p.is_empty() || s.names.contains_key(p) || s.no_name.contains(p))
            }
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    // ---------- ranks ----------

    /// Keeps ranks and everyone's newest matches from one start to the next. `data`: the data folder. Blocking.
    pub fn keep_known(&self, data: &Path, index: Arc<DiskCache>) {
        _ = self.saved.set((PlayerCache::load(data.join("rank-cache.json"), index.clone()), PlayerCache::load(data.join("last5-index.json"), index)));
    }

    /// Writes what waits to be written. Blocking.
    pub fn save_known(&self) {
        if let Some((ranks, fives)) = self.saved.get() {
            ranks.save();
            fives.save();
        }
    }

    /// The cache was cleared.
    pub fn clear_known(&self) {
        if let Some((ranks, fives)) = self.saved.get() {
            ranks.clear();
            fives.clear();
        }
    }

    /// A few seconds from now, with whatever else has come in by then.
    fn save_soon(&self) {
        self.spawn(|me| {
            async move {
                tokio::time::sleep(Duration::from_secs(2)).await;
                _ = tokio::task::spawn_blocking(move || me.save_known()).await;
            }
            .boxed()
        });
    }

    /// The newest matches this player had when last seen.
    pub fn last_five(&self, who: &str) -> Option<Vec<String>> {
        self.saved.get()?.1.get(who).map(|f| f.ids)
    }

    pub fn keep_five(&self, who: &str, ids: &[String]) {
        let Some((_, fives)) = self.saved.get().filter(|_| !ids.is_empty()) else { return };
        if fives.set(who, LastFive { at: self.time.wall_ms(), ids: ids.to_vec() }) {
            self.save_soon();
        }
    }

    /// Until this run has read one, the last known rank. It never counts as fresh: `want_rank` still asks.
    pub fn rank(&self, who: &str) -> Option<Ranks> {
        let now = self.state().ranks.get(who).map(|r| r.0.clone());
        if matches!(now, Some(Ranks::Done { .. })) {
            return now;
        }
        self.saved.get().and_then(|c| c.0.get(who)).map(|s| self.content().show(&s)).or(now)
    }

    /// Reads a rank that is missing or older than ten minutes, beside whatever goes on.
    pub fn want_rank(&self, who: &str, priority: f64) {
        let now = self.time.wall_ms();
        {
            let mut s = self.state();
            if who.is_empty() || s.ranks.get(who).is_some_and(|r| now < r.1) || !s.ranking.insert(who.into()) {
                return;
            }
        }
        let who = who.to_owned();
        self.spawn(move |me| async move { _ = me.fetch_rank(&who, priority).await }.boxed());
    }

    pub async fn fetch_rank(&self, who: &str, priority: f64) -> Result<Ranks, RiotError> {
        let generation = self.session.generation();
        let got = self.mmr(who, priority).await;
        let (now, content) = (self.time.wall_ms(), self.content());
        let mut fresh = None;
        let out = {
            let mut s = self.state();
            if s.generation != generation {
                return Err(RiotError::AccountChanged);
            }
            s.ranking.remove(who);
            match got {
                Ok(j) if j.as_object().is_some_and(|o| !o.is_empty()) => {
                    let standing = content.standing(&j, now);
                    let r = content.show(&standing);
                    fresh = Some(standing);
                    s.ranks.insert(who.into(), (r.clone(), now + RANK_FRESH));
                    Ok(r)
                }
                other => {
                    // A good answer from before stays.
                    let e = s.ranks.entry(who.into()).or_insert((Ranks::Error, 0));
                    e.1 = now + RETRY;
                    Err(other.err().unwrap_or(RiotError::Http(204)))
                }
            }
        };
        if let Some((c, v)) = self.saved.get().zip(fresh)
            && c.0.set(who, v)
        {
            self.save_soon();
        }
        (self.changed)();
        out
    }

    // ---------- finished matches ----------

    fn file(&self, id: &str) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        self.dir.join(safe + ".v2.json")
    }

    /// A match this PC already has. Never asks Riot.
    pub async fn saved_details(&self, id: &str) -> Option<Arc<Details>> {
        if let Some(d) = self.state().held.iter().find(|d| d.match_id == id) {
            return Some(d.clone());
        }
        let (file, id) = (self.file(id), id.to_owned());
        tokio::task::spawn_blocking(move || files::read_json::<Details>(&file).ok()).await.ok().flatten().filter(|d| d.match_id == id && !d.players.is_empty()).map(Arc::new)
    }

    /// A whole match: memory, disk, then Riot. `None`: Riot doesn't have it. Whoever asks for the same one shares it.
    pub async fn details(&self, id: &str, priority: f64) -> Found {
        let now = self.time.wall_ms();
        let job = {
            let mut s = self.state();
            if let Some(d) = s.held.iter().find(|d| d.match_id == id) {
                return Ok(Some(d.clone()));
            }
            if s.gone.get(id).is_some_and(|t| crate::time::age(now, *t) < GONE_FOR) {
                return Ok(None);
            }
            match s.details.get(id).and_then(WeakShared::upgrade) {
                Some(j) => {
                    self.session.raise(&format!("/match-details/v1/matches/{id}"), priority);
                    j
                }
                None => {
                    let Some(me) = self.me.upgrade() else { return Ok(None) };
                    let key = id.to_owned();
                    let j = async move { me.load(key, priority).await }.boxed().shared();
                    s.details.retain(|_, w| w.upgrade().is_some());
                    if let Some(w) = j.downgrade() {
                        s.details.insert(id.into(), w);
                    }
                    j
                }
            }
        };
        job.await
    }

    async fn load(self: Arc<Self>, id: String, priority: f64) -> Found {
        let file = self.file(&id);
        let saved = tokio::task::spawn_blocking(move || files::read_json::<Details>(&file).ok()).await.ok().flatten().filter(|d| d.match_id == id && !d.players.is_empty());
        let old = match saved {
            // Kept by an older version without its rounds: Riot is asked once more.
            Some(d) if d.lacks_rounds() && !self.state().refetched.contains(&id) => Some(d),
            Some(d) => return Ok(Some(self.hold(d))),
            None => None,
        };
        let owner = self.owner()?;
        let raw = match self.session.match_details(&owner, &id, priority).await {
            Ok(Some(j)) => j,
            Ok(None) => {
                if old.is_none() {
                    self.state().gone.insert(id, self.time.wall_ms());
                }
                return Ok(old.map(|d| self.hold(d)));
            }
            Err(e) => return old.map(|d| Ok(Some(self.hold(d)))).unwrap_or(Err(e)),
        };
        self.state().refetched.insert(id.clone());
        let me = self.clone();
        let d = tokio::task::spawn_blocking(move || {
            let d = Details::trim(&raw, &id);
            drop(raw);
            if d.players.is_empty() || old.as_ref().is_some_and(|o| d.players.len() < o.players.len()) {
                return old;
            }
            if let Err(e) = files::write_json(&me.file(&id), &d) {
                log::warn!("match not saved: {e}");
            }
            Some(d)
        })
        .await
        .ok()
        .flatten();
        Ok(d.map(|d| self.hold(d)))
    }

    /// A match is about 200 KB in memory: only the last few stay.
    fn hold(&self, d: Details) -> Arc<Details> {
        let d = Arc::new(d);
        let mut s = self.state();
        if s.held.len() >= 6 {
            s.held.pop_front();
        }
        s.held.push_back(d.clone());
        d
    }

    /// Everyone's line in a match, with its rounds replayed once.
    pub async fn lines(&self, id: &str, priority: f64) -> Result<Option<Lines>, RiotError> {
        if let Some(l) = self.state().lines.get(id) {
            return Ok(Some(l.clone()));
        }
        let Some(d) = self.details(id, priority).await? else { return Ok(None) };
        Ok(self.lines_of(id, d).await)
    }

    /// The same without asking Riot.
    pub async fn saved_lines(&self, id: &str) -> Option<Lines> {
        if let Some(l) = self.state().lines.get(id) {
            return Some(l.clone());
        }
        let d = self.saved_details(id).await?;
        self.lines_of(id, d).await
    }

    async fn lines_of(&self, id: &str, d: Arc<Details>) -> Option<Lines> {
        let l = tokio::task::spawn_blocking(move || Arc::new(d.summaries())).await.ok()?;
        let mut s = self.state();
        if s.lines.insert(id.into(), l.clone()).is_none() {
            s.line_order.push_back(id.into());
            if s.line_order.len() > 200
                && let Some(old) = s.line_order.pop_front()
            {
                s.lines.remove(&old);
            }
        }
        Some(l)
    }
}
