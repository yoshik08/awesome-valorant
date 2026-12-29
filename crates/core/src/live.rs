//! `core/loop.ts` with the parts of `mmr.ts` and `NameService` it needs: which match you are in, who is in it, and
//! everyone's rank and name as soon as Riot gives the roster. Reads only: nothing here picks, locks or presses anything.

use crate::riot::{RiotError, Session};
use crate::saved::SavedViews;
use crate::time::Time;
use base64::Engine;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use sv_shared::live::{Known, Live, Match, Names, Phase, Ranks, Raw, Row, newest, party_of, view};
use tokio::sync::Semaphore;

const RANK_FRESH: i64 = 10 * 60_000;
const RANK_RETRY: i64 = 30_000;
const PRESENCE_EVERY: i64 = 5000;
/// After Riot says "too many": nothing new is asked for this long.
const PAUSE: i64 = 10_000;

#[derive(Default)]
struct State {
    /// Whose answers these are. Another account starts from nothing.
    generation: u64,
    open: bool,
    raw: Raw,
    known: Known,
    /// Nobody's rank and name is asked for again before this.
    rank_after: HashMap<String, i64>,
    name_after: HashMap<String, (i64, u32)>,
    history_after: HashMap<String, i64>,
    asking: HashSet<String>,
    /// Matches on their way.
    reading: HashSet<String>,
    party: Option<String>,
    presence_at: i64,
    paused_until: i64,
}

pub struct LiveService {
    session: Arc<Session>,
    time: Arc<dyn Time>,
    names: Mutex<Arc<Names>>,
    state: Mutex<State>,
    /// Rank reads at once.
    slots: Semaphore,
    /// Match reads at once: large, and less urgent than ranks.
    matches: Semaphore,
    saved: SavedViews,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl LiveService {
    /// `changed`: a rank or name arrived between two looks.
    pub fn new(session: Arc<Session>, time: Arc<dyn Time>, saved: SavedViews, changed: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { session, time, names: Mutex::default(), state: Mutex::default(), slots: Semaphore::new(4), matches: Semaphore::new(2), saved, changed: Box::new(changed) })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_names(&self, n: Names) {
        *self.names.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(n);
        // Ranks read before their names and icons were known are read again.
        self.state().rank_after.clear();
        (self.changed)();
    }

    pub fn view(&self) -> Live {
        let names = self.names.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let s = self.state();
        match self.session.snapshot().puuid {
            Some(me) if s.open && s.generation == self.session.generation() => view(&s.raw, &me, &names, &s.known),
            _ => Live::Closed,
        }
    }

    /// What is known about you.
    pub fn me(&self) -> Option<Row> {
        let me = self.session.snapshot().puuid?;
        let names = self.names.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let s = self.state();
        (s.generation == self.session.generation()).then(|| s.known.me(&me, &names))
    }

    /// One look at the game. Whoever is new in it gets looked up beside this.
    pub async fn look(self: &Arc<Self>) -> Result<Phase, RiotError> {
        let now = self.session.snapshot();
        let before = {
            let mut s = self.state();
            if s.generation != now.generation {
                *s = State { generation: now.generation, ..Default::default() };
            }
            s.open = now.valorant_running && now.puuid.is_some();
            if !s.open {
                s.raw = Raw::default();
                s.party = None;
                return Ok(Phase::Closed);
            }
            s.raw.phase()
        };
        let me = now.puuid.unwrap_or_default();
        let mut raw = Raw::default();
        // Where you were last is asked first; membership is always checked.
        for game in [before == Phase::InGame, before != Phase::InGame] {
            let kind = if game { "core-game" } else { "pregame" };
            let Some(p) = self.session.glz(&me, format!("/{kind}/v1/players/{me}")).await? else { continue };
            let Some(id) = p["MatchID"].as_str().filter(|i| !i.is_empty()) else { continue };
            let Some(m) = self.session.glz(&me, format!("/{kind}/v1/matches/{id}")).await? else { continue };
            *(if game { &mut raw.game } else { &mut raw.pregame }) = Some(m);
            break;
        }
        if raw.game.is_none() && raw.pregame.is_none() {
            raw.party = self.party(&me).await?;
        }
        raw.at = self.time.wall_ms();
        let phase = raw.phase();
        let in_match = matches!(phase, Phase::AgentSelect | Phase::InGame);
        if in_match {
            self.presences().await;
        }
        let players = raw.players(&me);
        {
            let mut s = self.state();
            if s.generation != self.session.generation() {
                return Err(RiotError::AccountChanged);
            }
            if phase != before {
                log::info!("live: {} -> {}", before.label(), phase.label());
                if before == Phase::InGame {
                    // Your match just ended: your rank may have changed.
                    s.rank_after.remove(&me);
                    s.history_after.remove(&me);
                }
            }
            if !in_match {
                s.known.parties.clear();
                s.presence_at = 0;
            }
            s.raw = raw;
        }
        self.look_up(&me, players);
        Ok(phase)
    }

    /// The party, by an id that is only asked for again when it no longer exists.
    async fn party(&self, me: &str) -> Result<Option<Value>, RiotError> {
        let known = self.state().party.clone();
        for id in [known, None] {
            let id = match id {
                Some(i) => i,
                None => {
                    let p = self.session.glz(me, format!("/parties/v1/players/{me}")).await?;
                    let Some(i) = p.as_ref().and_then(|p| p["CurrentPartyID"].as_str()).filter(|i| !i.is_empty()) else { return Ok(None) };
                    i.to_owned()
                }
            };
            let p = self.session.glz(me, format!("/parties/v1/parties/{id}")).await?;
            self.state().party = p.is_some().then_some(id);
            if p.is_some() {
                return Ok(p);
            }
        }
        Ok(None)
    }

    /// Who plays together, from the Riot Client's friends list. A failure keeps what was known.
    async fn presences(&self) {
        let (now, generation) = (self.time.wall_ms(), self.session.generation());
        {
            let mut s = self.state();
            if now - s.presence_at < PRESENCE_EVERY {
                return;
            }
            s.presence_at = now;
        }
        let Some(j) = self.session.presences().await else { return };
        let decode = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).ok();
        let parties = j["presences"].as_array().into_iter().flatten().filter_map(|p| party_of(p, decode)).collect();
        let mut s = self.state();
        if s.generation == generation {
            s.known.parties = parties;
        }
    }

    fn look_up(self: &Arc<Self>, me: &str, players: Vec<String>) {
        let now = self.time.wall_ms();
        let (ranks, names, histories) = {
            let mut s = self.state();
            if now < s.paused_until {
                return;
            }
            let ranks: Vec<String> = players.iter().filter(|p| s.rank_after.get(*p).is_none_or(|t| now >= *t) && !s.asking.contains(*p)).cloned().collect();
            s.asking.extend(ranks.iter().cloned());
            let names: Vec<String> = players.iter().filter(|p| !s.known.names.contains_key(*p) && s.name_after.get(*p).is_none_or(|a| now >= a.0)).cloned().collect();
            for n in &names {
                // Not asked twice while the answer is on its way.
                s.name_after.entry(n.clone()).or_default().0 = now + RANK_RETRY;
            }
            let histories: Vec<String> = players.iter().filter(|p| s.history_after.get(*p).is_none_or(|t| now >= *t)).cloned().collect();
            for p in &histories {
                s.history_after.insert(p.clone(), now + RANK_FRESH);
            }
            (ranks, names, histories)
        };
        if !names.is_empty() {
            tokio::spawn(self.clone().read_names(me.to_owned(), names));
        }
        for p in ranks {
            tokio::spawn(self.clone().read_rank(me.to_owned(), p));
        }
        for p in histories {
            tokio::spawn(self.clone().read_history(me.to_owned(), p));
        }
    }

    async fn read_rank(self: Arc<Self>, me: String, who: String) {
        let generation = self.session.generation();
        let got = {
            let _slot = self.slots.acquire().await;
            if self.time.wall_ms() < self.state().paused_until { Err(RiotError::Http(429)) } else { self.session.mmr(&me, &who).await }
        };
        let now = self.time.wall_ms();
        let names = self.names.lock().unwrap_or_else(|e| e.into_inner()).clone();
        {
            let mut s = self.state();
            if s.generation != generation || generation != self.session.generation() {
                return;
            }
            s.asking.remove(&who);
            match got {
                Ok(j) if j.as_object().is_some_and(|o| !o.is_empty()) => {
                    s.known.ranks.insert(who.clone(), names.ranks(&j, now));
                    s.rank_after.insert(who, now + RANK_FRESH);
                }
                other => {
                    if matches!(other, Err(RiotError::Http(429))) {
                        s.paused_until = s.paused_until.max(now + PAUSE);
                    }
                    // A good answer from before stays on screen.
                    let r = s.known.ranks.entry(who.clone()).or_default();
                    if *r == Ranks::Loading {
                        *r = Ranks::Error;
                    }
                    s.rank_after.insert(who, now + RANK_RETRY);
                }
            }
        }
        (self.changed)();
    }

    /// The five newest matches of one player, newest first. Whoever shares a match shares its answer.
    async fn read_history(self: Arc<Self>, me: String, who: String) {
        let generation = self.session.generation();
        let got = {
            let _slot = self.slots.acquire().await;
            self.session.history(&me, &who).await
        };
        let ids = match got {
            Ok(j) => newest(&j, 5),
            Err(e) => {
                self.trouble(&e, &who, generation);
                return;
            }
        };
        {
            let mut s = self.state();
            if s.generation != generation || generation != self.session.generation() {
                return;
            }
            s.known.history.insert(who.clone(), ids.clone());
            if s.known.matches.len() > 300 {
                let used: HashSet<String> = s.known.history.values().flatten().cloned().collect();
                s.known.matches.retain(|id, _| used.contains(id));
            }
        }
        (self.changed)();
        for id in ids.clone() {
            let mine = {
                let mut s = self.state();
                s.generation == generation && self.time.wall_ms() >= s.paused_until && !s.known.matches.contains_key(&id) && s.reading.insert(id.clone())
            };
            if !mine {
                continue;
            }
            let got = self.read_match(&me, &id).await;
            let mut s = self.state();
            if s.generation != generation || generation != self.session.generation() {
                return;
            }
            s.reading.remove(&id);
            match got {
                Ok(m) => _ = s.known.matches.insert(id, m.map(Arc::new)),
                Err(e) => {
                    drop(s);
                    return self.trouble(&e, &who, generation);
                }
            }
            drop(s);
            (self.changed)();
        }
        // Skipped during a pause, or read for another player who shared it: looked at again soon.
        let mut s = self.state();
        if s.generation == generation && ids.iter().any(|i| !s.known.matches.contains_key(i)) {
            s.history_after.insert(who, self.time.wall_ms() + PAUSE);
        }
    }

    /// A match never changes once it is over: from disk when it was read before.
    async fn read_match(self: &Arc<Self>, me: &str, id: &str) -> Result<Option<Match>, RiotError> {
        // The number changes when more is kept of a match: older copies are read again.
        let name = format!("2:{id}");
        let (s, key) = (self.clone(), name.clone());
        if let Ok(Some(m)) = tokio::task::spawn_blocking(move || s.saved.get::<Match>("Matches", &key)).await {
            return Ok(Some(m));
        }
        let _slot = self.matches.acquire().await;
        let Some(j) = self.session.match_details(me, id).await? else { return Ok(None) };
        let m = Match::trim(&j);
        drop(j);
        let (s, key, copy) = (self.clone(), name, m.clone());
        tokio::task::spawn_blocking(move || s.saved.keep("Matches", &key, &copy));
        Ok(Some(m))
    }

    /// Asked again in half a minute, as long as the player is still around.
    fn trouble(&self, e: &RiotError, who: &str, generation: u64) {
        let now = self.time.wall_ms();
        log::warn!("live: matches not read: {e}");
        let mut s = self.state();
        if s.generation == generation {
            if *e == RiotError::Http(429) {
                s.paused_until = s.paused_until.max(now + PAUSE);
            }
            s.history_after.insert(who.into(), now + PAUSE);
        }
    }

    async fn read_names(self: Arc<Self>, me: String, who: Vec<String>) {
        let generation = self.session.generation();
        let got = self.session.names(&me, &who).await;
        let now = self.time.wall_ms();
        {
            let mut s = self.state();
            if s.generation != generation || generation != self.session.generation() {
                return;
            }
            let refused = matches!(&got, Err(RiotError::Http(400..500)));
            for n in got.iter().flat_map(|j| j.as_array().into_iter().flatten()) {
                let field = |a: &str, b: &str| n[a].as_str().or(n[b].as_str()).unwrap_or_default().trim().to_owned();
                let (id, name) = (field("Subject", "subject"), field("GameName", "gameName"));
                if who.contains(&id) && !name.is_empty() {
                    s.known.names.insert(id, (name, field("TagLine", "tagLine")));
                }
            }
            for id in who {
                if s.known.names.contains_key(&id) {
                    s.known.no_name.remove(&id);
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
                s.known.no_name.insert(id);
            }
        }
        (self.changed)();
    }
}
