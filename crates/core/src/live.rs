//! `core/loop.ts` with the parts of `mmr.ts` and `NameService` it needs: which match you are in, who is in it, and
//! everyone's rank and name as soon as Riot gives the roster. Reads only: nothing here picks, locks or presses anything.

use crate::players::{Players, priority};
use crate::riot::{RiotError, Session};
use crate::time::Time;
use base64::Engine;
use futures::future::join_all;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use sv_shared::live::{Known, Live, Phase, Raw, Row, newest, party_of, progress_of, view};

const LIST_FRESH: i64 = 10 * 60_000;
const LIST_RETRY: i64 = 10_000;
const PRESENCE_EVERY: i64 = 5000;

#[derive(Default)]
struct State {
    /// Whose answers these are. Another account starts from nothing.
    generation: u64,
    open: bool,
    raw: Raw,
    /// Parties, match lists and matches. Names and ranks come from `Players`.
    known: Known,
    /// Nobody's match list is asked for again before this.
    history_after: HashMap<String, i64>,
    party: Option<String>,
    presence_at: i64,
}

pub struct LiveService {
    players: Arc<Players>,
    session: Arc<Session>,
    time: Arc<dyn Time>,
    state: Mutex<State>,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl LiveService {
    /// `changed`: a match arrived between two looks.
    pub fn new(players: Arc<Players>, time: Arc<dyn Time>, changed: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { session: players.session.clone(), players, time, state: Mutex::default(), changed: Box::new(changed) })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// With the names and ranks there are by now.
    fn known(&self, who: &[String]) -> Known {
        let mut k = self.state().known.clone();
        for p in who {
            if let Some(n) = self.players.name(p) {
                k.names.insert(p.clone(), n);
            } else if self.players.has_no_name(p) {
                k.no_name.insert(p.clone());
            }
            if let Some(r) = self.players.rank(p) {
                k.ranks.insert(p.clone(), r);
            }
        }
        k
    }

    pub fn view(&self) -> Live {
        let me = self.session.snapshot().puuid;
        let (raw, me) = match (self.state(), me) {
            (s, Some(me)) if s.open && s.generation == self.session.generation() => (s.raw.clone(), me),
            _ => return Live::Closed,
        };
        view(&raw, &me, &self.players.content(), &self.known(&raw.players(&me)))
    }

    /// How much less RR your party earns and loses right now, 0 to 1.
    pub fn penalty(&self) -> Option<f64> {
        let s = self.state();
        let raw = &s.raw.party.as_ref()?["MatchmakingData"]["SkillDisparityRRPenalty"];
        raw.as_f64().map(|v| if v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0)).filter(|v| *v > 0.0)
    }

    /// What is known about you.
    pub fn me(&self) -> Option<Row> {
        let me = self.session.snapshot().puuid?;
        let current = self.state().generation == self.session.generation();
        current.then(|| self.known(std::slice::from_ref(&me)).me(&me, &self.players.content()))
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
                    s.history_after.remove(&me);
                    self.players.forget(&me);
                }
            }
            if phase != Phase::InGame {
                (s.known.loading, s.known.rounds) = (None, 0);
            }
            if !in_match {
                s.known.parties.clear();
                s.presence_at = 0;
            }
            s.raw = raw;
            s.known.tidy(&players);
            let now = self.time.wall_ms();
            s.history_after.retain(|p, t| *t > now || players.contains(p));
            // Forgotten above: read again should they come back.
            let State { history_after, known, .. } = &mut *s;
            history_after.retain(|p, _| known.history.contains_key(p) || players.contains(p));
        }
        self.look_up(&players);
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
            if crate::time::age(now, s.presence_at) < PRESENCE_EVERY {
                return;
            }
            s.presence_at = now;
        }
        let Some(j) = self.session.presences().await else { return };
        let decode = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).ok();
        let parties = j["presences"].as_array().into_iter().flatten().filter_map(|p| party_of(p, decode)).collect();
        let me = self.session.snapshot().puuid;
        let mine = j["presences"].as_array().into_iter().flatten().find(|p| p["product"] == "valorant" && me.is_some() && p["puuid"].as_str() == me.as_deref()).and_then(|p| progress_of(p, decode));
        let mut s = self.state();
        if s.generation == generation {
            s.known.parties = parties;
            if let Some((loading, rounds)) = mine {
                (s.known.loading, s.known.rounds) = (loading, rounds);
            }
        }
    }

    fn look_up(self: &Arc<Self>, players: &[String]) {
        let now = self.time.wall_ms();
        self.players.want_names(players.iter().map(String::as_str));
        for p in players {
            self.players.want_rank(p, priority::LIVE_RANK);
        }
        let lists: Vec<String> = {
            let mut s = self.state();
            let l: Vec<String> = players.iter().filter(|p| s.history_after.get(*p).is_none_or(|t| now >= *t)).cloned().collect();
            for p in &l {
                s.history_after.insert(p.clone(), now + LIST_FRESH);
            }
            l
        };
        for p in lists {
            tokio::spawn(self.clone().read_history(p));
        }
    }

    /// Somebody seen before: their last five of then, from the saved matches, until Riot's list is here.
    async fn seen_before(&self, who: &str, generation: u64) {
        let Some(ids) = self.players.last_five(who).filter(|_| !self.state().known.history.contains_key(who)) else { return };
        let mut found = Vec::new();
        for id in ids {
            if let Some(l) = self.players.saved_lines(&id).await {
                found.push((id, l));
            }
        }
        {
            let mut s = self.state();
            if found.is_empty() || s.generation != generation || s.known.history.contains_key(who) {
                return;
            }
            s.known.history.insert(who.into(), found.iter().map(|f| f.0.clone()).collect());
            for (id, l) in found {
                s.known.matches.entry(id).or_insert(Some(l));
            }
        }
        (self.changed)();
    }

    /// The five newest matches of one player, the newest of everyone first.
    async fn read_history(self: Arc<Self>, who: String) {
        let generation = self.session.generation();
        let again = |why: Option<RiotError>| {
            if let Some(e) = why {
                log::warn!("live: matches not read: {e}");
            }
            let mut s = self.state();
            if s.generation == generation {
                s.history_after.insert(who.clone(), self.time.wall_ms() + LIST_RETRY);
            }
        };
        let (list, ()) = tokio::join!(self.players.history(&who, 0, 5, "", priority::LIVE_LIST), self.seen_before(&who, generation));
        let ids = match list {
            Ok(j) => newest(&j, 5),
            Err(e) => return again(Some(e)),
        };
        {
            let mut s = self.state();
            if s.generation != generation || generation != self.session.generation() {
                return;
            }
            s.known.history.insert(who.clone(), ids.clone());
            self.players.keep_five(&who, &ids);
        }
        (self.changed)();
        let missing: Vec<(usize, String)> = {
            let s = self.state();
            ids.into_iter().enumerate().filter(|(_, i)| !s.known.matches.contains_key(i)).collect()
        };
        let me = &self;
        let failed = join_all(missing.into_iter().map(|(i, id)| async move {
            let got = me.players.lines(&id, priority::LIVE - i as f64 / 5.0).await;
            let mut s = me.state();
            if s.generation != generation || generation != me.session.generation() {
                return None;
            }
            let e = match got {
                Ok(l) => {
                    s.known.matches.insert(id, l);
                    None
                }
                Err(e) => Some(e),
            };
            drop(s);
            (me.changed)();
            e
        }))
        .await;
        if let Some(e) = failed.into_iter().flatten().next() {
            again(Some(e));
        }
    }
}
