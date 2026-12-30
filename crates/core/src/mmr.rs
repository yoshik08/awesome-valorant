//! Estimated MMR and your own history (`core/services/{mmrEstimate,squad,warehouse}.ts`), on top of `CareerService`.

use crate::career::{CareerService, plain};
use crate::files;
use crate::players::priority;
use crate::riot::RiotError;
use futures::future::join_all;
use futures::stream::{FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use sv_shared::career::{Update, parse_updates, season_rank};
use sv_shared::insights::*;
use sv_shared::matches::Details;
use sv_shared::mmr::{Estimate, Input, estimate, facts, rank_label, with_performance};
use sv_shared::rounds::{PRIOR, PlayerMatch, analyze_match};
use sv_shared::team::{PremadeInfo, PremadeStatus, team_facts};

/// Matches an estimate is made from.
const WINDOW: usize = 25;
/// Premades looked up: with two games or more together, and the six you play with most.
const LOOKUPS: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MmrView {
    pub puuid: String,
    pub is_me: bool,
    pub name: Option<(String, String)>,
    pub solo: Estimate,
    pub team: Estimate,
    pub names: HashMap<String, (String, String)>,
    /// Small player cards, by card id.
    pub cards: HashMap<String, String>,
    pub penalty: Option<f64>,
    /// Premades looked up, of how many.
    pub lookups: (usize, usize),
    pub at: i64,
}

/// Your stored matches, summed up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryView {
    pub matches: usize,
    pub first: i64,
    pub last: i64,
    pub gaps: Option<(usize, i64, i64)>,
    /// Oldest first.
    pub updates: Vec<Update>,
    pub maps: Vec<HistoryGroup>,
    pub agents: Vec<HistoryGroup>,
    pub acts: Vec<HistoryGroup>,
    pub months: Vec<HistoryGroup>,
    pub insights: Vec<Insight>,
    pub notes: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Warehouse {
    version: i64,
    puuid: String,
    rows: Vec<HistoryRow>,
    /// Looked at, and not one of yours.
    checked: HashSet<String>,
    updated_at: i64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredUpdates {
    v: i64,
    updates: Vec<Update>,
}

fn safe(who: &str) -> String {
    who.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

/// Every update ever seen is kept: Riot's own list is short.
fn keep_updates(dir: &Path, who: &str, new: &[Update]) {
    let f = dir.join(safe(who) + ".json");
    let mut all = files::read_json::<StoredUpdates>(&f).ok().unwrap_or_default().updates;
    let before = all.len();
    for u in new {
        match all.iter_mut().find(|x| x.match_id == u.match_id) {
            Some(x) => *x = u.clone(),
            None => all.push(u.clone()),
        }
    }
    if all.len() != before {
        all.sort_by_key(|u| std::cmp::Reverse(u.start_time));
        _ = files::write_json(&f, &StoredUpdates { v: 1, updates: all }).inspect_err(|e| log::warn!("RR changes not kept: {e}"));
    }
}

fn line_of(d: &Details, who: &str) -> Option<PlayerMatch> {
    let i = d.players.iter().position(|p| p.subject == who)?;
    analyze_match(d, &PRIOR)?.players.into_iter().nth(i).filter(|l| l.rounds >= 8.0)
}

/// What one match gives: the facts, the teams, and how you played it.
type Read = (String, Option<(sv_shared::mmr::Facts, Option<sv_shared::team::TeamFacts>, Option<PlayerMatch>)>);

impl CareerService {
    async fn source(&self, who: &str, priority: f64) -> Result<(i64, i64, Vec<Update>), RiotError> {
        let rank = async {
            let j = self.players.mmr(who, priority).await?;
            let content = self.players.content();
            let (tier, rr, _) = season_rank(&j, content.act(self.time.wall_ms()).map(|a| a.0));
            Ok::<_, RiotError>((tier, rr))
        };
        let updates = async {
            let mut l = parse_updates(&*self.players.updates(who, 0, 20, priority).await?);
            if l.len() >= 20 {
                l.extend(parse_updates(&*self.players.updates(who, 20, WINDOW - 20, priority).await?));
            }
            let mut seen = HashSet::new();
            l.retain(|u| seen.insert(u.match_id.clone()));
            Ok::<_, RiotError>(l)
        };
        let ((tier, rr), updates) = tokio::try_join!(rank, updates)?;
        let (dir, id, copy) = (self.data.join("mmr-updates"), who.to_owned(), updates.clone());
        tokio::task::spawn_blocking(move || keep_updates(&dir, &id, &copy));
        Ok((tier, rr, updates))
    }

    fn input(&self, tier: i64, rr: i64, updates: &[Update]) -> Input {
        let now = self.time.wall_ms();
        Input { updates: updates.to_vec(), tier, rr, act: self.players.content().act(now).map(|a| (a.0.to_owned(), a.1)), now, recent: true, ..Default::default() }
    }

    async fn read_matches(&self, who: &str, ids: Vec<String>, priority: f64) -> Vec<Read> {
        join_all(ids.into_iter().map(|id| async move {
            let Ok(Some(d)) = self.players.details(&id, priority).await else { return (id, None) };
            let who = who.to_owned();
            let got = tokio::task::spawn_blocking(move || Some((facts(&d, &who)?, team_facts(&d, &who), line_of(&d, &who)))).await.ok().flatten();
            (id, got)
        }))
        .await
    }

    /// The estimate for anyone, shown first without what is known about their premades, then again with each one.
    /// `quiet`: a chip beside something else; it waits behind everything on screen and looks nobody else up.
    pub async fn estimate(self: &Arc<Self>, who: &str, penalty: Option<f64>, quiet: bool, show: impl Fn(MmrView) + Send + Sync) -> Result<(), String> {
        let is_me = self.me().as_deref() == Some(who);
        let key = format!("mmr|{who}");
        if let Some(v) = self.saved::<MmrView>("Players", key.clone()).await {
            let fresh = crate::time::age(self.time.wall_ms(), v.at) < 5 * 60_000;
            show(v);
            if quiet && fresh {
                return Ok(());
            }
        }
        let generation = self.players.session.generation();
        let p = if quiet { priority::MMR } else { priority::VIEW };
        let (tier, rr, updates) = self.source(who, if quiet { priority::MMR } else { priority::LIST }).await.map_err(|e| plain(&e))?;
        let ids: Vec<String> = updates.iter().map(|u| u.match_id.clone()).collect();
        let mut input = self.input(tier, rr, &updates);
        let mut teams = HashMap::new();
        let mut lines = HashMap::new();
        for (id, got) in self.read_matches(who, ids, p).await {
            if let Some((f, t, l)) = got {
                input.facts.insert(id.clone(), f);
                if let Some(t) = t {
                    teams.insert(id.clone(), t);
                }
                if let Some(l) = l {
                    lines.insert(id, l);
                }
            }
        }
        // Not last act's, placements, or games someone left.
        let first = estimate(&input);
        let left: HashSet<&str> = first.matches.iter().filter(|m| m.excluded.as_deref().is_some_and(|x| !matches!(x, "draw" | "5-stack"))).map(|m| m.match_id.as_str()).collect();
        let lines: Vec<PlayerMatch> = updates.iter().filter(|u| !left.contains(u.match_id.as_str())).filter_map(|u| lines.get(&u.match_id).cloned()).collect();
        let solo = with_performance(first, &lines);

        let act = input.act.clone();
        let mut seen: Vec<(String, usize)> = Vec::new();
        for u in updates.iter().filter(|u| act.as_ref().is_none_or(|a| u.season_id.is_empty() || u.season_id.eq_ignore_ascii_case(&a.0))) {
            for m in teams.get(&u.match_id).into_iter().flat_map(|t| &t.premades) {
                match seen.iter_mut().find(|x| x.0 == m.puuid) {
                    Some(x) => x.1 += 1,
                    None => seen.push((m.puuid.clone(), 1)),
                }
            }
        }
        seen.sort_by_key(|x| std::cmp::Reverse(x.1));
        let queue: Vec<String> = seen.iter().filter(|x| x.1 >= 2 && !quiet).take(LOOKUPS).map(|x| x.0.clone()).collect();
        let mut everyone: Vec<String> = seen.into_iter().map(|x| x.0).collect();
        everyone.push(who.into());
        self.players.wait_names(&everyone, Duration::from_millis(1500)).await;
        for q in &queue {
            input.premades.insert(q.clone(), PremadeInfo { status: PremadeStatus::Loading, ..Default::default() });
        }
        input.team = Some(teams);
        input.penalty = penalty.filter(|_| is_me);

        let view = |input: &Input, done: usize| {
            let team = with_performance(estimate(input), &lines);
            let (squad, catalog) = (team.team.as_ref().map_or(&[][..], |t| &t.squad), self.catalog());
            MmrView {
                puuid: who.into(),
                is_me,
                name: self.players.name(who),
                names: everyone.iter().filter_map(|p| Some((p.clone(), self.players.name(p)?))).collect(),
                cards: squad.iter().filter_map(|r| r.card_id.clone()).filter_map(|id| Some((id.clone(), catalog.cards.iter().find(|c| c.id.eq_ignore_ascii_case(&id))?.icon.clone()?))).collect(),
                solo: solo.clone(),
                team,
                penalty: input.penalty,
                lookups: (done, queue.len()),
                at: self.time.wall_ms(),
            }
        };
        let ok = || self.players.session.generation() == generation;
        if !ok() {
            return Err(plain(&RiotError::AccountChanged));
        }
        let mut last = view(&input, 0);
        show(last.clone());
        let mut jobs: FuturesUnordered<_> = queue.iter().map(|q| async move { (q.clone(), self.premade(q).await) }).collect();
        let mut done = 0;
        while let Some((q, info)) = jobs.next().await {
            done += 1;
            input.premades.insert(q, info);
            if !ok() {
                return Err(plain(&RiotError::AccountChanged));
            }
            last = view(&input, done);
            show(last.clone());
        }
        if !quiet {
            self.keep("Players", key, last);
        }
        Ok(())
    }

    /// A premade's rank and estimate, from their own ranked matches.
    async fn premade(&self, who: &str) -> PremadeInfo {
        let Ok((tier, rr, updates)) = self.source(who, priority::VIEW).await else { return PremadeInfo { status: PremadeStatus::Unavailable, ..Default::default() } };
        let mut input = self.input(tier, rr, &updates);
        // Their games without you: only the newest are worth a request.
        let ids = updates.iter().take(15).map(|u| u.match_id.clone()).collect();
        for (id, got) in self.read_matches(who, ids, priority::VIEW).await {
            if let Some((f, ..)) = got {
                input.facts.insert(id, f);
            }
        }
        let e = estimate(&input);
        PremadeInfo {
            status: PremadeStatus::Ready,
            tier: (tier >= 3).then_some(tier as f64),
            est_mmr: (e.usable > 0).then_some(e.est_tier_decimal),
            gap_label: if e.usable > 0 { rank_label(e.est_tier_decimal, tier) } else { None },
            rr_by_match: updates.iter().map(|u| (u.match_id.clone(), u.rr_earned as f64)).collect(),
        }
    }

    // ---------- your history ----------

    pub(crate) async fn history_rows(&self, who: &str) -> (Vec<HistoryRow>, Vec<Update>) {
        let (matches, updates, file) = (self.data.join("matches"), self.data.join("mmr-updates"), self.data.join("warehouse").join(safe(who) + ".json"));
        let (who, now) = (who.to_owned(), self.time.wall_ms());
        tokio::task::spawn_blocking(move || {
            let updates = files::read_json::<StoredUpdates>(&updates.join(safe(&who) + ".json")).ok().unwrap_or_default().updates;
            let mut w = files::read_json::<Warehouse>(&file).ok().filter(|w| w.version == 1 && w.puuid == who).unwrap_or_default();
            let known: HashSet<&str> = w.rows.iter().map(|r| r.match_id.as_str()).chain(w.checked.iter().map(String::as_str)).collect();
            let new: Vec<String> = std::fs::read_dir(&matches)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|f| f.file_name().to_string_lossy().strip_suffix(".v2.json").map(str::to_owned))
                .filter(|id| !known.contains(id.as_str()))
                .collect();
            let changed = !new.is_empty();
            for id in new {
                // An unreadable file is tried again next time.
                if let Some(d) = files::read_json::<Details>(&matches.join(format!("{id}.v2.json"))).ok() {
                    match history_row(&d, &who) {
                        Some(r) => w.rows.push(r),
                        None => _ = w.checked.insert(id),
                    }
                }
            }
            join_updates(&mut w.rows, &updates);
            w.rows.sort_by_key(|r| std::cmp::Reverse(r.t));
            if changed {
                (w.version, w.puuid, w.updated_at) = (1, who, now);
                _ = files::write_json(&file, &w).inspect_err(|e| log::warn!("history not saved: {e}"));
            }
            (w.rows, updates)
        })
        .await
        .unwrap_or_default()
    }

    /// Takes matches seen since the last time into your history file.
    pub async fn store_matches(&self) {
        if let Some(me) = self.me() {
            self.history_rows(&me).await;
        }
    }

    /// What this PC knows about your matches, in one queue or all ("").
    pub async fn my_history(&self, queue: &str) -> Option<HistoryView> {
        let me = self.me()?;
        let (rows, mut updates) = self.history_rows(&me).await;
        let content = self.players.content();
        let map = |m: &str| content.map(m).map(|m| m.name);
        let agent = |a: &str| content.agent(&serde_json::Value::String(a.into())).map(|a| a.0);
        let picked: Vec<&HistoryRow> = rows.iter().filter(|r| queue.is_empty() || r.queue == queue).collect();
        let named = |mut l: Vec<HistoryGroup>, f: &dyn Fn(&str) -> Option<String>| {
            l.iter_mut().for_each(|g| g.label = f(&g.key).unwrap_or("Unknown".into()));
            l
        };
        let mut months = group_by(&picked, |r| Some(sv_shared::dates::utc_date(r.t)[..7].to_owned()));
        months.sort_by(|a, b| a.key.cmp(&b.key));
        let newest = |act: &str| picked.iter().filter(|r| r.act.as_deref() == Some(act)).map(|r| r.t).max();
        let mut acts = named(group_by(&picked, |r| r.act.clone()), &|a| content.act_label(a));
        acts.sort_by_key(|g| std::cmp::Reverse(newest(&g.key)));
        let gaps = gaps(&rows, &updates);
        updates.retain(|u| u.tier_after > 0);
        updates.sort_by_key(|u| u.start_time);
        let (insights, notes) = insights(&picked, map, agent);
        Some(HistoryView {
            matches: picked.len(),
            first: picked.last().map_or(0, |r| r.t),
            last: picked.first().map_or(0, |r| r.t),
            gaps,
            updates,
            maps: named(group_by(&picked, |r| r.map.clone()), &map),
            agents: named(group_by(&picked, |r| r.agent.clone()), &agent),
            acts,
            months,
            insights,
            notes,
        })
    }

    /// The whole history as a file's text.
    pub async fn export_history(&self, csv: bool) -> Result<String, String> {
        let me = self.me().ok_or("Sign in first.")?;
        let (rows, _) = self.history_rows(&me).await;
        let content = self.players.content();
        if csv {
            return Ok(to_csv(&rows, |m| content.map(m).map(|m| m.name), |a| content.agent(&serde_json::Value::String(a.into())).map(|a| a.0)));
        }
        serde_json::to_string_pretty(&serde_json::json!({ "app": "Awesome Valorant", "kind": "lifetime-history", "exportedAt": self.time.wall_ms(), "puuid": me, "rows": rows }))
            .map_err(|e| e.to_string())
    }
}
