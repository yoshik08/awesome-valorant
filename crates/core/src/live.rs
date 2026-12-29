//! `core/loop.ts` with the parts of `mmr.ts` and `NameService` it needs: which match you are in, who is in it, and
//! everyone's rank and name as soon as Riot gives the roster. Reads only: nothing here picks, locks or presses anything.

use crate::riot::{RiotError, Session};
use crate::time::Time;
use base64::Engine;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use sv_shared::live::{Known, Live, Names, Phase, Ranks, Raw, party_of, view};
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
    asking: HashSet<String>,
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
    changed: Box<dyn Fn() + Send + Sync>,
}

impl LiveService {
    /// `changed`: a rank or name arrived between two looks.
    pub fn new(session: Arc<Session>, time: Arc<dyn Time>, changed: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { session, time, names: Mutex::default(), state: Mutex::default(), slots: Semaphore::new(4), changed: Box::new(changed) })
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

    /// Your own Riot ID, once Riot has said it.
    pub fn my_name(&self) -> Option<String> {
        let me = self.session.snapshot().puuid?;
        let s = self.state();
        let (name, tag) = s.known.names.get(&me).filter(|_| s.generation == self.session.generation())?;
        Some(if tag.is_empty() { name.clone() } else { format!("{name}#{tag}") })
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
        let (ranks, names) = {
            let mut s = self.state();
            if now < s.paused_until {
                return;
            }
            let ranks: Vec<String> = players.iter().filter(|p| s.rank_after.get(*p).is_none_or(|t| now >= *t) && !s.asking.contains(*p)).cloned().collect();
            s.asking.extend(ranks.iter().cloned());
            let names: Vec<String> = players.into_iter().filter(|p| !s.known.names.contains_key(p) && s.name_after.get(p).is_none_or(|a| now >= a.0)).collect();
            for n in &names {
                // Not asked twice while the answer is on its way.
                s.name_after.entry(n.clone()).or_default().0 = now + RANK_RETRY;
            }
            (ranks, names)
        };
        if !names.is_empty() {
            tokio::spawn(self.clone().read_names(me.to_owned(), names));
        }
        for p in ranks {
            tokio::spawn(self.clone().read_rank(me.to_owned(), p));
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
