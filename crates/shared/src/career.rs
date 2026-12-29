//! What Career lists (`shared/{career,session,stats,lifetime,matchArchive}.ts`): rows from a player's match history and
//! competitive updates, how they are put together, and the numbers above and beside them. Pure.

use crate::live::{Names, Rank, queue_tag};
use crate::matches::{Outcome, Summary};
use crate::rounds::round;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn num(v: &Value) -> i64 {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0) as i64
}

/// The queues Career offers. Riot has no list of them.
pub const QUEUES: [&str; 8] = ["competitive", "unrated", "swiftplay", "spikerush", "deathmatch", "hurm", "ggteam", "premier"];

/// The queue Career opens on: Competitive, unless another was picked in Settings ("all": every queue, for Riot "").
pub fn career_queue(setting: Option<&str>) -> String {
    match setting {
        Some("all") => "",
        Some(q) if !q.is_empty() => q,
        _ => "competitive",
    }
    .into()
}

/// One entry of Riot's competitive updates.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Update {
    pub match_id: String,
    pub map_id: Option<String>,
    pub start_time: i64,
    pub season_id: String,
    pub tier_before: i64,
    pub tier_after: i64,
    pub rr_before: i64,
    pub rr_after: i64,
    pub rr_earned: i64,
    pub perf_bonus: Option<i64>,
    pub afk_penalty: i64,
}

pub fn parse_updates(j: &Value) -> Vec<Update> {
    list(&j["Matches"])
        .iter()
        .filter_map(|u| {
            Some(Update {
                match_id: u["MatchID"].as_str()?.into(),
                map_id: u["MapID"].as_str().filter(|m| !m.trim().is_empty()).map(str::to_owned),
                start_time: num(&u["MatchStartTime"]),
                season_id: u["SeasonID"].as_str().unwrap_or_default().to_lowercase(),
                tier_before: num(&u["TierBeforeUpdate"]),
                tier_after: num(&u["TierAfterUpdate"]),
                rr_before: num(&u["RankedRatingBeforeUpdate"]),
                rr_after: num(&u["RankedRatingAfterUpdate"]),
                rr_earned: num(&u["RankedRatingEarned"]),
                perf_bonus: u["RankedRatingPerformanceBonus"].as_f64().map(|n| n as i64),
                afk_penalty: num(&u["AFKPenalty"]),
            })
        })
        .collect()
}

const GROUPS: [(&str, &str); 8] =
    [("Iron", "Iron"), ("Bronze", "Bronze"), ("Silver", "Silver"), ("Gold", "Gold"), ("Platinum", "Plat"), ("Diamond", "Diamond"), ("Ascendant", "Asc"), ("Immortal", "Imm")];

/// "Diamond 3", or "Plat 2" when short.
pub fn tier_name(t: f64, short: bool) -> String {
    let n = round(t) as i64;
    match n {
        ..3 => "Unrated".into(),
        27.. => "Radiant".into(),
        _ => {
            let g = GROUPS[((n - 3) / 3) as usize];
            format!("{} {}", if short { g.1 } else { g.0 }, (n - 3) % 3 + 1)
        }
    }
}

/// One line of a match list. A ranked match shows from the updates alone until its details are in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CareerRow {
    pub id: String,
    pub start: i64,
    pub queue: String,
    pub map_id: String,
    pub map: String,
    pub agent: Option<(String, Option<String>)>,
    pub line: Option<Summary>,
    pub rr: Option<Update>,
}

impl CareerRow {
    pub fn new(line: Option<&Summary>, rr: Option<&Update>, names: &Names) -> Option<Self> {
        let map_id = line.and_then(|l| l.map_id.clone()).or_else(|| rr?.map_id.clone()).unwrap_or_default();
        Some(Self {
            id: line.map(|l| &l.match_id).or(rr.map(|r| &r.match_id))?.clone(),
            start: line.map_or_else(|| rr.map_or(0, |r| r.start_time), |l| l.start_time),
            queue: line.map_or_else(|| "competitive".into(), |l| l.queue_id.clone().unwrap_or_default()),
            map: if map_id.is_empty() { "Unknown".into() } else { names.map(&map_id).map_or("Unknown".into(), |m| m.name) },
            agent: line.and_then(|l| l.character_id.as_ref()).and_then(|c| names.agent(&Value::String(c.clone()))),
            map_id,
            line: line.cloned(),
            rr: rr.cloned(),
        })
    }

    pub fn tag(&self) -> String {
        queue_tag(Some(&self.queue))
    }

    pub fn result(&self) -> Option<Outcome> {
        self.line.as_ref().map(|l| l.result)
    }

    fn agent_id(&self) -> &str {
        self.line.as_ref().and_then(|l| l.character_id.as_deref()).unwrap_or_default()
    }

    /// Two rows of the same match as one: whatever one of them knows stays known.
    fn join(&mut self, other: &Self) {
        if self.line.is_none() && other.line.is_some() {
            let rr = self.rr.take();
            *self = other.clone();
            self.rr = rr.or_else(|| other.rr.clone());
        } else if self.rr.is_none() {
            self.rr = other.rr.clone();
        }
    }
}

/// Adds a page to what is listed: a match keeps its one row. Newest first.
pub fn merge_rows(shown: &mut Vec<CareerRow>, page: &[CareerRow]) {
    for m in page {
        match shown.iter_mut().find(|r| r.id == m.id) {
            Some(r) => r.join(m),
            None => shown.push(m.clone()),
        }
    }
    shown.sort_by_key(|r| std::cmp::Reverse(r.start));
}

/// Riot's list for one page: (match, start), where the next one starts, and whether there is nothing older.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub ids: Vec<(String, i64)>,
    pub next: usize,
    pub done: bool,
}

pub fn history_page(j: &Value, start: usize, size: usize) -> Page {
    let l = list(&j["History"]);
    let mut ids: Vec<(String, i64)> = Vec::new();
    for h in l {
        if let Some(id) = h["MatchID"].as_str().filter(|id| !ids.iter().any(|x| x.0 == *id)) {
            ids.push((id.into(), num(&h["GameStartTime"])));
        }
    }
    ids.sort_by_key(|x| std::cmp::Reverse(x.1));
    ids.truncate(size);
    let next = start + l.len();
    Page { ids, next, done: l.len() < size || j["Total"].as_f64().is_some_and(|t| t >= 0.0 && next as f64 >= t) }
}

/// Riot's two lists as one: history says which matches belong to the page; a ranked match it left out keeps its place by
/// time. Older ranked ones wait for their own page, unless none will come.
pub fn merge_sources(page: Option<&Page>, ranked: &[Update]) -> Vec<String> {
    let mut extra: Vec<(String, i64)> = ranked.iter().filter(|r| r.start_time > 0).map(|r| (r.match_id.clone(), r.start_time)).collect();
    extra.sort_by_key(|x| std::cmp::Reverse(x.1));
    let Some(page) = page else { return extra.into_iter().map(|x| x.0).collect() };
    let on: HashSet<&str> = page.ids.iter().map(|p| p.0.as_str()).collect();
    let end = if page.done { 0 } else { page.ids.iter().map(|p| p.1).filter(|t| *t > 0).min().unwrap_or(i64::MAX) };
    extra.retain(|x| !on.contains(x.0.as_str()) && x.1 > end);
    let mut out = Vec::new();
    let mut extra = extra.into_iter().peekable();
    for (id, t) in &page.ids {
        while let Some(e) = extra.next_if(|e| e.1 > *t) {
            out.push(e.0);
        }
        out.push(id.clone());
    }
    out.extend(extra.map(|e| e.0));
    out
}

/// Before retrying a failed page: 4, 8, 16, then 30 s.
pub fn page_retry_ms(failures: u32) -> u64 {
    (4000 << failures.saturating_sub(1).min(4)).min(30_000)
}

// ---------- filters and analysis ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub agent: Option<String>,
    pub map: Option<String>,
    pub result: Option<Outcome>,
    /// Played since.
    pub from: Option<i64>,
}

impl Filter {
    /// A match still waiting for its details never passes an agent or result filter: neither is known yet.
    pub fn passes(&self, r: &CareerRow, queue: &str) -> bool {
        (queue.is_empty() || r.queue == queue)
            && self.agent.as_ref().is_none_or(|a| r.agent_id() == a)
            && self.map.as_ref().is_none_or(|m| r.map_id == *m)
            && self.result.is_none_or(|o| r.result() == Some(o))
            && self.from.is_none_or(|t| r.start >= t)
    }
}

/// The agents in these rows, or the maps: (id, name), by name.
pub fn choices(rows: &[CareerRow], maps: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for r in rows {
        let (id, name) = if maps { (r.map_id.as_str(), r.map.as_str()) } else { (r.agent_id(), r.agent.as_ref().map_or("?", |a| a.0.as_str())) };
        if !id.is_empty() && !out.iter().any(|x| x.0 == id) {
            out.push((id.into(), name.into()));
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub icon: Option<String>,
    pub games: usize,
    pub wins: usize,
    pub win_rate: Option<i64>,
    pub kd: f64,
    pub acs: i64,
}

fn rate(won: usize, lost: usize) -> Option<i64> {
    (won + lost > 0).then(|| round(won as f64 / (won + lost) as f64 * 100.0) as i64)
}
fn ratio(k: i64, d: i64) -> f64 {
    if d > 0 { round(k as f64 / d as f64 * 100.0) / 100.0 } else { k as f64 }
}

/// Won, lost, K/D and ACS. `by_round`: a long match counts more in ACS than a short one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FormStats {
    pub n: usize,
    pub won: usize,
    pub lost: usize,
    pub win_rate: Option<i64>,
    pub kd: f64,
    pub acs: i64,
}

pub fn form_of(rows: &[&Summary], by_round: bool) -> FormStats {
    let count = |o| rows.iter().filter(|r| r.result == o).count();
    let (won, lost) = (count(Outcome::Won), count(Outcome::Lost));
    let rounds: i64 = rows.iter().map(|r| r.rounds).sum();
    let with: Vec<f64> = rows.iter().filter(|r| r.acs > 0).map(|r| r.acs as f64).collect();
    let acs = if by_round && rounds > 0 {
        rows.iter().map(|r| (r.acs * r.rounds) as f64).sum::<f64>() / rounds as f64
    } else if with.is_empty() {
        0.0
    } else {
        with.iter().sum::<f64>() / with.len() as f64
    };
    FormStats { n: rows.len(), won, lost, win_rate: rate(won, lost), kd: ratio(rows.iter().map(|r| r.kills).sum(), rows.iter().map(|r| r.deaths).sum()), acs: round(acs) as i64 }
}

/// Per agent or per map, most played first.
pub fn groups(rows: &[CareerRow], maps: bool, by_round: bool) -> Vec<Group> {
    let mut by: Vec<(&str, &CareerRow, Vec<&Summary>)> = Vec::new();
    for r in rows {
        let Some(l) = &r.line else { continue };
        let key = if maps { r.map_id.as_str() } else { r.agent_id() };
        match by.iter_mut().find(|g| g.0 == key) {
            _ if key.is_empty() => {}
            Some(g) => g.2.push(l),
            None => by.push((key, r, vec![l])),
        }
    }
    let mut out: Vec<Group> = by
        .into_iter()
        .map(|(_, r, l)| {
            let f = form_of(&l, by_round);
            let (name, icon) = if maps { (r.map.clone(), None) } else { r.agent.clone().unwrap_or(("Unknown".into(), None)) };
            Group { name, icon, games: f.n, wins: f.won, win_rate: f.win_rate, kd: f.kd, acs: f.acs }
        })
        .collect();
    out.sort_by(|a, b| b.games.cmp(&a.games).then(b.win_rate.unwrap_or(0).cmp(&a.win_rate.unwrap_or(0))));
    out
}

// ---------- today and the climb ----------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Session {
    pub games: usize,
    pub net: i64,
    pub won: usize,
    pub lost: usize,
    /// RR to the next rank. `None` from Immortal up.
    pub to_next: Option<i64>,
    pub wins_needed: Option<i64>,
    /// At the recent win rate; `None` when that isn't climbing.
    pub games_needed: Option<i64>,
    pub avg_win: f64,
    pub avg_loss: f64,
    pub win_rate: Option<f64>,
}

/// Ranked games since `midnight`, and the way to the next rank. Updates don't say who won: wins count only matches whose
/// details are in.
pub fn session(updates: &[Update], rows: &[CareerRow], tier: i64, rr: i64, midnight: i64, now: i64) -> Session {
    let results: HashMap<&str, Outcome> = rows.iter().filter_map(|r| Some((r.id.as_str(), r.result().filter(|o| *o != Outcome::None)?))).collect();
    let count = |l: &[&Update], o| l.iter().filter(|u| results.get(u.match_id.as_str()) == Some(&o)).count();
    let all: Vec<&Update> = updates.iter().collect();
    let today: Vec<&Update> = updates.iter().filter(|u| u.start_time >= midnight && u.start_time <= now).collect();
    let mean = |l: Vec<i64>| if l.is_empty() { 0.0 } else { l.iter().sum::<i64>() as f64 / l.len() as f64 };
    let avg_win = mean(updates.iter().map(|u| u.rr_earned).filter(|d| *d > 0).collect());
    let avg_loss = mean(updates.iter().map(|u| -u.rr_earned).filter(|d| *d > 0).collect());
    let to_next = (3..24).contains(&tier).then(|| (100 - rr).max(0));
    let (won, lost) = (count(&all, Outcome::Won) as f64, count(&all, Outcome::Lost) as f64);
    let p = if won + lost > 0.0 { won / (won + lost) } else { 0.0 };
    let per_game = p * avg_win - (1.0 - p) * avg_loss;
    Session {
        games: today.len(),
        net: today.iter().map(|u| u.rr_earned).sum(),
        won: count(&today, Outcome::Won),
        lost: count(&today, Outcome::Lost),
        to_next,
        wins_needed: to_next.filter(|_| avg_win > 0.0).map(|n| ((n as f64 / avg_win).ceil() as i64).max(i64::from(n > 0))),
        games_needed: to_next.filter(|_| per_game > 0.5).map(|n| (n as f64 / per_game).ceil() as i64),
        avg_win,
        avg_loss,
        win_rate: (won + lost > 0.0).then_some(p),
    }
}

// ---------- profile ----------

/// A player as Career shows them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub puuid: String,
    pub is_me: bool,
    pub name: Option<(String, String)>,
    pub level: Option<i64>,
    pub title: Option<String>,
    /// The wide player card behind the header.
    pub card: Option<String>,
    /// `None`: Riot hasn't said. A tier below 3 is unranked.
    pub rank: Option<Rank>,
    pub rr: i64,
    pub peak: Option<Rank>,
    pub leaderboard: Option<i64>,
    /// Newest first.
    pub updates: Vec<Update>,
    pub rows: Vec<CareerRow>,
    /// Where the next older page starts; `None` until Riot's list is in.
    pub next: Option<usize>,
    /// Nothing older, here or at Riot.
    pub done: bool,
    /// Riot's own history has ended: older pages come from what this PC kept.
    pub archived: bool,
    /// How many competitive updates were read.
    pub updates_read: usize,
    /// Listed matches whose details are on their way.
    #[serde(skip)]
    pub waiting: usize,
    /// Matches Riot didn't answer for.
    pub missing: usize,
    pub saved_at: i64,
}

/// This act's rank as Riot counts it, with the leaderboard place.
pub fn season_rank(mmr: &Value, act: Option<&str>) -> (i64, i64, Option<i64>) {
    let empty = serde_json::Map::new();
    let seasons = mmr["QueueSkills"]["competitive"]["SeasonalInfoBySeasonID"].as_object().unwrap_or(&empty);
    let of = act.and_then(|a| seasons.iter().find(|(k, s)| s["SeasonID"].as_str().unwrap_or(k).eq_ignore_ascii_case(a)));
    if let Some((_, s)) = of {
        return (num(&s["CompetitiveTier"]), num(&s["RankedRating"]), Some(num(&s["LeaderboardRank"])).filter(|n| *n > 0));
    }
    let l = &mmr["LatestCompetitiveUpdate"];
    match (act, l["SeasonID"].as_str()) {
        (Some(a), Some(s)) if !s.is_empty() && !s.eq_ignore_ascii_case(a) => (0, 0, None),
        _ => (num(&l["TierAfterUpdate"]), num(&l["RankedRatingAfterUpdate"]), None),
    }
}

// ---------- the archive ----------

/// A match id SexyVal has seen in a player's history, kept past Riot's own window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub id: String,
    pub t: i64,
    pub q: String,
}

const KEPT_MAX: usize = 5000;

/// Adds the matches of one history answer. Says whether anything was new.
pub fn keep_history(kept: &mut Vec<Kept>, j: &Value) -> bool {
    let mut changed = false;
    for h in list(&j["History"]) {
        let Some(id) = h["MatchID"].as_str().filter(|i| !i.is_empty()) else { continue };
        let (t, q) = (num(&h["GameStartTime"]), h["QueueID"].as_str().unwrap_or_default());
        match kept.iter_mut().find(|k| k.id == id) {
            Some(k) if k.t == t && k.q == q => {}
            Some(k) => {
                changed = true;
                k.t = if t > 0 { t } else { k.t };
                if !q.is_empty() {
                    k.q = q.into();
                }
            }
            None => {
                changed = true;
                kept.push(Kept { id: id.into(), t, q: q.into() });
            }
        }
    }
    if changed {
        kept.sort_by_key(|k| std::cmp::Reverse(k.t));
        kept.truncate(KEPT_MAX);
    }
    changed
}

/// Kept matches older than `before`, newest first.
pub fn older_kept(kept: &[Kept], before: i64, queue: &str, size: usize) -> Vec<String> {
    kept.iter().filter(|k| k.t > 0 && k.t < before && (queue.is_empty() || k.q.eq_ignore_ascii_case(queue))).take(size).map(|k| k.id.clone()).collect()
}

// ---------- lifetime ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    pub form: FormStats,
    pub adr: Option<i64>,
    pub hs: Option<i64>,
    pub first_bloods: i64,
}

/// Everything Riot still has of a player.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lifetime {
    pub totals: Totals,
    /// Won and lost in every act, by RR.
    pub ranked: (usize, usize, usize),
    pub last10: FormStats,
    pub last20: FormStats,
    pub agents: Vec<Group>,
    pub maps: Vec<Group>,
    /// Oldest first.
    pub updates: Vec<Update>,
    /// Where an act starts in `updates`, and its name.
    pub acts: Vec<(usize, String)>,
    pub rows: Vec<CareerRow>,
    pub matches: usize,
    pub loaded: usize,
}

impl Lifetime {
    pub fn win_rate(&self) -> Option<i64> {
        rate(self.ranked.1, self.ranked.2)
    }
}

/// Best and worst by win rate among those with three games or more.
pub fn extremes(rows: &[Group]) -> (Option<&Group>, Option<&Group>) {
    let mut l: Vec<&Group> = rows.iter().filter(|g| g.games >= 3 && g.win_rate.is_some()).collect();
    if l.len() < 2 {
        return (l.first().copied(), None);
    }
    l.sort_by(|a, b| b.win_rate.cmp(&a.win_rate).then(b.games.cmp(&a.games)));
    (l.first().copied(), l.last().copied())
}

pub fn lifetime(mut rows: Vec<CareerRow>, updates: &[Update], matches: usize, loaded: usize, names: &Names, now: i64) -> Lifetime {
    let mut seen = HashSet::new();
    rows.retain(|r| r.line.is_some() && seen.insert(r.id.clone()));
    rows.sort_by_key(|r| std::cmp::Reverse(r.start));
    let mut seen = HashSet::new();
    let mut updates: Vec<Update> = updates.iter().filter(|u| seen.insert(u.match_id.clone())).cloned().collect();
    updates.sort_by_key(|u| u.start_time);
    let lines: Vec<&Summary> = rows.iter().filter_map(|r| r.line.as_ref()).collect();
    let adr: Vec<(f64, f64)> = lines.iter().filter(|l| l.rounds > 0).filter_map(|l| Some((l.adr?, l.rounds as f64))).collect();
    let hs: Vec<f64> = lines.iter().filter_map(|l| l.hs_pct).collect();
    let act: Vec<&Summary> = names.act(now).map_or(Vec::new(), |(_, start)| lines.iter().copied().filter(|l| l.queue_id.as_deref() == Some("competitive") && l.start_time >= start).collect());
    let won = updates.iter().filter(|u| u.rr_earned > 0).count();
    let lost = updates.iter().filter(|u| u.rr_earned < 0).count();
    let ranked = (updates.len(), won, lost);
    updates.retain(|u| u.tier_after > 0 || u.rr_after > 0);
    let acts = (0..updates.len()).filter(|i| *i == 0 || updates[*i].season_id != updates[i - 1].season_id).map(|i| (i, names.act_label(&updates[i].season_id).unwrap_or_default())).collect();
    Lifetime {
        totals: Totals {
            form: form_of(&lines, true),
            adr: (!adr.is_empty()).then(|| round(adr.iter().map(|a| a.0 * a.1).sum::<f64>() / adr.iter().map(|a| a.1).sum::<f64>()) as i64),
            hs: (!hs.is_empty()).then(|| round(hs.iter().sum::<f64>() / hs.len() as f64) as i64),
            first_bloods: lines.iter().filter_map(|l| l.first_bloods).sum::<f64>() as i64,
        },
        ranked,
        last10: form_of(&act[..act.len().min(10)], true),
        last20: form_of(&act[..act.len().min(20)], true),
        agents: groups(&rows, false, true),
        maps: groups(&rows, true, true),
        updates,
        acts,
        matches,
        loaded,
        rows,
    }
}

// ---------- met before ----------

/// Someone you have played with (`core/services/encounters.ts`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Encounter {
    pub puuid: String,
    pub with: usize,
    pub against: usize,
    pub wins_with: usize,
    pub wins_against: usize,
    pub last_at: i64,
    pub last_match_id: String,
    pub last_agent: Option<String>,
    pub last_map: Option<String>,
}

pub fn add_encounters(all: &mut HashMap<String, Encounter>, d: &crate::matches::Details, me: &str) {
    let Some(mine) = d.players.iter().find(|p| p.subject == me) else { return };
    let won = d.teams.iter().any(|t| t.team_id == mine.team_id && t.won);
    let sides = matches!(mine.team_id.as_str(), "Red" | "Blue");
    for p in d.players.iter().filter(|p| p.subject != me) {
        let e = all.entry(p.subject.clone()).or_insert_with(|| Encounter { puuid: p.subject.clone(), ..Default::default() });
        let (n, w) = if sides && p.team_id == mine.team_id { (&mut e.with, &mut e.wins_with) } else { (&mut e.against, &mut e.wins_against) };
        *n += 1;
        *w += usize::from(won);
        if d.start_time > e.last_at {
            (e.last_at, e.last_match_id, e.last_agent, e.last_map) = (d.start_time, d.match_id.clone(), p.character_id.clone(), d.map_id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn up(id: &str, t: i64, earned: i64) -> Update {
        Update { match_id: id.into(), start_time: t, rr_earned: earned, tier_after: 20, season_id: "s".into(), ..Default::default() }
    }
    fn row(id: &str, t: i64, result: Outcome) -> CareerRow {
        let l = Summary {
            match_id: id.into(),
            start_time: t,
            result,
            queue_id: Some("competitive".into()),
            map_id: Some("m".into()),
            character_id: Some("a".into()),
            kills: 10,
            deaths: 5,
            acs: 200,
            rounds: 20,
            ..Default::default()
        };
        CareerRow::new(Some(&l), None, &Names::default()).unwrap()
    }

    #[test]
    fn tiers_have_long_and_short_names() {
        assert_eq!([2.0, 3.0, 13.0, 21.0, 27.0].map(|t| tier_name(t, false)), ["Unrated", "Iron 1", "Gold 2", "Ascendant 1", "Radiant"]);
        assert_eq!([15.0, 21.0, 24.0].map(|t| tier_name(t, true)), ["Plat 1", "Asc 1", "Imm 1"]);
    }

    #[test]
    fn ranked_matches_the_history_left_out_keep_their_place() {
        let page = |done| Page { ids: vec![("a".into(), 100), ("b".into(), 50)], next: 2, done };
        let r = [up("new", 120, 1), up("mid", 70, 1), up("a", 100, 1), up("old", 10, 1)];
        assert_eq!(merge_sources(Some(&page(false)), &r), ["new", "a", "mid", "b"]);
        assert_eq!(merge_sources(Some(&page(true)), &r), ["new", "a", "mid", "b", "old"]);
        assert_eq!(merge_sources(None, &r), ["new", "a", "mid", "old"]);
    }

    #[test]
    fn a_short_page_or_the_total_ends_the_history() {
        let h = |n: usize, total: Value| json!({ "Total": total, "History": (0..n).map(|i| json!({ "MatchID": i.to_string(), "GameStartTime": i })).collect::<Vec<_>>() });
        assert!(!history_page(&h(20, json!(50)), 0, 20).done);
        assert!(history_page(&h(20, json!(40)), 20, 20).done && history_page(&h(3, Value::Null), 0, 20).done && history_page(&Value::Null, 0, 20).done);
        assert_eq!(history_page(&h(20, Value::Null), 20, 20).next, 40);
        assert_eq!([0, 1, 2, 9].map(page_retry_ms), [4000, 4000, 8000, 30_000]);
    }

    #[test]
    fn a_complete_row_never_goes_back_and_gains_its_rr() {
        let names = Names::default();
        let u = up("x", 5, 20);
        let mut l = vec![CareerRow::new(None, Some(&u), &names).unwrap()];
        merge_rows(&mut l, &[row("x", 5, Outcome::Won), row("y", 9, Outcome::Lost)]);
        assert_eq!((l[0].id.as_str(), l[1].result(), l[1].rr.as_ref().map(|r| r.rr_earned)), ("y", Some(Outcome::Won), Some(20)));
        merge_rows(&mut l, &[CareerRow::new(None, Some(&u), &names).unwrap()]);
        assert_eq!((l.len(), l[1].result()), (2, Some(Outcome::Won)));
    }

    #[test]
    fn filters_and_groups() {
        let rows = [row("1", 1, Outcome::Won), row("2", 2, Outcome::Lost), CareerRow::new(None, Some(&up("3", 3, 1)), &Names::default()).unwrap()];
        let n = |f: Filter, q: &str| rows.iter().filter(|r| f.passes(r, q)).count();
        assert_eq!(
            [
                n(Filter::default(), "competitive"),
                n(Filter::default(), "unrated"),
                n(Filter { agent: Some("a".into()), ..Default::default() }, ""),
                n(Filter { result: Some(Outcome::Won), from: Some(2), ..Default::default() }, "")
            ],
            [3, 0, 2, 0]
        );
        let g = &groups(&rows, false, false)[0];
        assert_eq!((g.games, g.wins, g.win_rate, g.kd, g.acs), (2, 1, Some(50), 2.0, 200));
        assert_eq!(career_queue(None), "competitive");
        assert_eq!(career_queue(Some("all")), "");
    }

    #[test]
    fn today_and_the_way_up() {
        let u = [up("1", 100, 20), up("2", 200, -10), up("3", 300, 20)];
        let rows = [row("1", 100, Outcome::Won), row("2", 200, Outcome::Lost)];
        let s = session(&u, &rows, 20, 70, 150, 400);
        assert_eq!((s.games, s.net, s.won, s.lost), (2, 10, 0, 1));
        assert_eq!((s.to_next, s.wins_needed, s.games_needed, s.win_rate), (Some(30), Some(2), Some(6), Some(0.5)));
        assert_eq!(session(&u, &rows, 25, 70, 150, 400).to_next, None);
    }

    #[test]
    fn matches_past_riots_window_are_kept() {
        let mut k = vec![Kept { id: "old".into(), t: 5, q: "competitive".into() }];
        let j = json!({ "History": [{ "MatchID": "new", "GameStartTime": 9, "QueueID": "unrated" }, { "MatchID": "old", "GameStartTime": 5, "QueueID": "competitive" }] });
        assert!(keep_history(&mut k, &j) && !keep_history(&mut k, &j));
        assert_eq!((older_kept(&k, 9, "", 5), older_kept(&k, 10, "unrated", 5)), (vec!["old".to_owned()], vec!["new".to_owned()]));
    }
}
