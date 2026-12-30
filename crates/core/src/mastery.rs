//! Agent Mastery of each account (`core/services/mastery.ts`). Read-only: nothing here equips or buys. Every answer names
//! its account and is kept under that account only.

use crate::career::{CareerService, plain};
use crate::catalog::CatalogService;
use crate::files::{self, Saved};
use crate::players::Players;
use crate::riot::Session;
use crate::time::Time;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use sv_shared::mastery::*;
use sv_shared::types::Catalog;

/// An answer older than this is asked for again when the screen opens.
const FRESH_MS: i64 = 5 * 60_000;
const STATS_MS: i64 = 10 * 60_000;
const QUEUES_MS: i64 = 86_400_000;

#[derive(Clone, Debug, Default)]
pub struct MasteryView {
    pub who: String,
    pub agents: Vec<AgentView>,
    pub act: Option<(String, i64)>,
    /// The Act this copy is from, when a new one started since.
    pub old_act: Option<String>,
    pub synced_at: Option<i64>,
    /// Riot answered since the app started.
    pub live: bool,
    pub queues: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct AgentDetail {
    pub who: String,
    pub agent: String,
    /// (Act, last level seen), newest first.
    pub history: Vec<(String, i64)>,
    pub rewards: Vec<Reward>,
    /// Items without a place on the track, and whether you have them.
    pub others: Vec<(Item, Option<bool>)>,
    pub stats: Vec<StatSlot>,
    pub stats_at: Option<i64>,
    pub stats_error: Option<String>,
    pub since_launch: Own,
    pub this_act: Option<Own>,
    pub matches: usize,
    pub queues: Vec<String>,
}

#[derive(Default)]
struct State {
    files: HashMap<String, MasteryFile>,
    live: HashSet<String>,
    /// There but unreadable now: not written over.
    unread: HashSet<String>,
}

pub struct MasteryService {
    session: Arc<Session>,
    catalogs: Arc<CatalogService>,
    players: Arc<Players>,
    career: Arc<CareerService>,
    time: Arc<dyn Time>,
    dir: PathBuf,
    state: Mutex<State>,
    asking: tokio::sync::Mutex<()>,
}

impl MasteryService {
    pub fn new(session: Arc<Session>, catalogs: Arc<CatalogService>, players: Arc<Players>, career: Arc<CareerService>, time: Arc<dyn Time>, dir: PathBuf) -> Arc<Self> {
        Arc::new(Self { session, catalogs, players, career, time, dir, state: Mutex::default(), asking: tokio::sync::Mutex::default() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn path(&self, who: &str) -> PathBuf {
        self.dir.join(format!("{who}.json"))
    }

    fn file(&self, who: &str) -> MasteryFile {
        let mut s = self.state();
        if let Some(f) = s.files.get(who) {
            return f.clone();
        }
        let path = self.path(who);
        let f = match files::read_json::<MasteryFile>(&path) {
            Saved::Ok(f) if f.is_for(who) => f,
            Saved::Missing => MasteryFile::new(who),
            // Damaged, or from a newer version: kept beside.
            bad => {
                if matches!(files::read_bytes(&path), Saved::Unreadable(_)) || std::fs::rename(&path, path.with_extension(format!("unread-{}.json", self.time.wall_ms()))).is_err() {
                    s.unread.insert(who.into());
                }
                if let Saved::Unreadable(e) = bad {
                    log::warn!("saved mastery: {e}");
                }
                MasteryFile::new(who)
            }
        };
        s.files.insert(who.into(), f.clone());
        f
    }

    fn keep(&self, who: &str, change: impl FnOnce(&mut MasteryFile)) {
        let mut f = self.file(who);
        change(&mut f);
        let mut s = self.state();
        if !s.unread.contains(who)
            && let Err(e) = files::write_json(&self.path(who), &f)
        {
            log::warn!("mastery not saved: {e}");
        }
        s.files.insert(who.into(), f);
    }

    async fn browse(&self) -> Value {
        let c = self.catalogs.clone();
        tokio::task::spawn_blocking(move || c.browse()).await.unwrap_or_default()
    }

    fn act(&self) -> Option<(ActName, i64, i64)> {
        let content = self.players.content();
        let (id, start, end) = content.act_span(self.time.wall_ms())?;
        Some((ActName { id: id.into(), label: content.act_label(id)? }, start, end))
    }

    /// What is known now, without asking.
    pub async fn view(&self, who: &str) -> MasteryView {
        let agents: Vec<Agent> = serde_json::from_value(self.browse().await["agents"].take()).unwrap_or_default();
        let (f, act) = (self.file(who), self.act());
        let (agents, old_act) = view(&f, &agents, act.as_ref().map(|a| &a.0));
        MasteryView {
            who: who.into(),
            agents,
            act: act.map(|a| (a.0.label, a.2)),
            old_act,
            synced_at: f.current.map(|c| c.at),
            live: self.state().live.contains(who),
            queues: f.queues.map(|q| q.processed).unwrap_or_default(),
        }
    }

    pub fn is_fresh(&self, who: &str) -> bool {
        self.state().live.contains(who) && self.file(who).current.is_some_and(|c| crate::time::age(self.time.wall_ms(), c.at) < FRESH_MS)
    }

    /// Asks Riot now.
    pub async fn refresh(&self, who: &str) -> Result<(), String> {
        let _one = self.asking.lock().await;
        let path = format!("/bloomline/v0/players/{who}");
        let j = self.session.pd_find(who, &path, 0.0).await.map_err(|e| plain(&e))?.ok_or("Riot has no mastery data for this account (404)")?;
        let (agents, dropped) = read_player(&j, who)?;
        if dropped > 0 {
            log::warn!("mastery: {dropped} malformed records left out");
        }
        let now = self.time.wall_ms();
        let act = self.act().map(|a| a.0);
        self.keep(who, |f| f.record(Snapshot { at: now, act, agents }));
        self.state().live.insert(who.into());
        if self.file(who).queues.is_none_or(|q| crate::time::age(now, q.at) > QUEUES_MS)
            && let Some(processed) = self.session.pd_find(who, "/bloomline/v0/config/valid-queues", 0.0).await.ok().flatten().as_ref().and_then(read_queues)
        {
            self.keep(who, |f| f.queues = Some(QueuesSeen { at: now, processed }));
        }
        Ok(())
    }

    /// Everything about one agent. `owned`: every item id you have; none when that couldn't be read.
    pub async fn detail(&self, who: &str, agent: &str, catalog: &Catalog, owned: Option<&HashSet<String>>) -> AgentDetail {
        let now = self.time.wall_ms();
        let mut stats_error = None;
        let online = self.session.snapshot().puuid.as_deref() == Some(who);
        if online && self.file(who).stats.get(agent).is_none_or(|s| crate::time::age(now, s.at) > STATS_MS) {
            let got = match self.session.pd_find(who, &format!("/bloomline/v0/players/{who}/bonsai/{agent}"), 0.0).await {
                Ok(Some(j)) => read_stats(&j, who, agent),
                Ok(None) => Err("No Agent ID data for this agent yet".into()),
                Err(e) => Err(plain(&e)),
            };
            match got {
                Ok(slots) => self.keep(who, |f| _ = f.stats.insert(agent.into(), StatsSeen { at: now, slots })),
                Err(e) => stats_error = Some(e),
            }
        }
        let (browse, (rows, _)) = tokio::join!(self.browse(), self.career.history_rows(who));
        let f = self.file(who);
        let find = |of: &str, test: &dyn Fn(&Value) -> bool| browse[of].as_array().into_iter().flatten().find(|v| test(v)).cloned().unwrap_or_default();
        let content = self.players.content();
        let name = |id: &str| content.agent(&json!(id)).map(|a| a.0);
        // The old Agent Gear contract, carried over into the track.
        let gear: Vec<Item> = find("contracts", &|c| c["relationType"] == "Agent" && c["relationId"] == agent)["levels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| Some(reward_item(catalog, l["rewardType"].as_str()?, &norm_id(&l["rewardId"])?, &name)))
            .filter(|i| !i.kind.is_empty())
            .collect();
        let dev = find("agents", &|a| a["id"] == agent)["developerName"].as_str().unwrap_or_default().to_lowercase();
        let card = browse["masteryCards"][&dev].as_str().map(|id| {
            let i = reward_item(catalog, "PlayerCard", id, &name);
            if i.icon.is_some() { i } else { Item { name: "Mastery card".into(), ..i } }
        });
        let act = self.act();
        let lifetime = f.current.as_ref().map(|c| c.agents.iter().find(|a| a.agent_id == agent).map_or(0, |a| a.lifetime_level));
        let rewards = rewards(lifetime, card.as_ref(), owned, &gear);
        let placed: HashSet<&str> = rewards.iter().filter_map(|r| r.item.as_ref()).map(|i| i.id.as_str()).collect();
        let others = gear.iter().filter(|g| !placed.contains(g.id.as_str())).map(|g| (g.clone(), owned.map(|o| o.contains(&g.id)))).collect();
        let queues = f.queues.as_ref().map(|q| q.processed.clone()).filter(|q| !q.is_empty()).unwrap_or_else(|| QUEUES.map(str::to_owned).into());
        let mut acts: Vec<&ActSeen> = f.acts.iter().filter(|a| act.as_ref().is_none_or(|n| n.0.id != a.id) && a.levels.contains_key(agent)).collect();
        acts.sort_by_key(|a| std::cmp::Reverse(a.last_seen_at));
        let stats = f.stats.get(agent);
        AgentDetail {
            who: who.into(),
            agent: agent.into(),
            history: acts.into_iter().map(|a| (a.label.clone(), a.levels[agent])).collect(),
            others,
            stats: stats.map(|s| s.slots.clone()).unwrap_or_default(),
            stats_at: stats.map(|s| s.at),
            stats_error,
            since_launch: own_stats(&rows, agent, LAUNCH, i64::MAX, &queues),
            this_act: act.map(|(_, start, end)| own_stats(&rows, agent, start.max(LAUNCH), end, &queues)),
            matches: rows.iter().filter(|r| r.t >= LAUNCH && queues.contains(&r.queue)).count(),
            queues,
            rewards,
        }
    }
}
