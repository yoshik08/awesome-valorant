//! Agent Mastery (`shared/mastery.ts`): Riot's answers checked and read, levels, the reward track and what of it you own.
//!
//! Riot doesn't document this service ("Bloomline" inside): what the fields mean comes from community research and is
//! checked here, never trusted. Values keep where they come from: Riot, your entitlements, the public catalog, the
//! VALORANT Wiki (points per level, the track and its prices), a saved copy, or our own count of cached matches.

use crate::insights::HistoryRow;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Patch 13.06, 22 September 2026: play before it never counted.
pub const LAUNCH: i64 = 1_790_035_200_000;
pub const WIKI_CHECKED: &str = "2026-11-16";
pub const WIKI_URL: &str = "https://wiki.playvalorant.com/en-us/Agent_Mastery";
pub const GUIDE_URL: &str = "https://support.riotgames.com/en-us/valorant/gameplay/agent-mastery-guide";
/// Anything beyond this is a broken answer, not progress.
const MAX_LEVEL: i64 = 10_000;
const MAX_POINTS: i64 = 2_000_000_000;

/// Riot writes ids with dashes and without. Both become the dashed form; the empty id is none.
pub fn norm_id(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim().to_lowercase();
    let s = if s.len() == 32 && s.is_ascii() { format!("{}-{}-{}-{}-{}", &s[..8], &s[8..12], &s[12..16], &s[16..20], &s[20..]) } else { s };
    let good = s.len() == 36 && s.bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() });
    (good && s != "00000000-0000-0000-0000-000000000000").then_some(s)
}

/// Riot leaves zeros out, so a missing number is 0. One that isn't sane makes the record a broken one.
fn count(v: &Value, max: i64) -> Option<i64> {
    if v.is_null() { Some(0) } else { v.as_f64().filter(|n| n.fract() == 0.0 && (0.0..=max as f64).contains(n)).map(|n| n as i64) }
}

/// What is on the Agent ID. No public list says what the ids are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slots {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub track_id: String,
    pub level: i64,
}

/// One agent as Riot answered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    pub agent_id: String,
    /// This Act.
    pub act_level: i64,
    /// Reached last Act: portrait upgrades stay for one more.
    pub previous_act_level: i64,
    /// Never resets.
    pub lifetime_level: i64,
    pub points: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_version: Option<i64>,
    pub slots: Slots,
    pub tracks: Vec<Track>,
}

impl Record {
    fn read(b: &Value) -> Option<Self> {
        let f = &b["Flourish"];
        if !f.is_object() && !f.is_null() {
            return None;
        }
        let level = |k: &str| count(&f[k], MAX_LEVEL);
        let r = Self {
            agent_id: norm_id(&b["BonsaiID"])?,
            act_level: level("ShortLevel")?,
            previous_act_level: level("PreviousShortLevel")?,
            lifetime_level: level("LongLevel")?,
            points: count(&f["Points"], MAX_POINTS)?,
            points_version: count(&f["PointsVersion"], 1_000_000).filter(|v| *v > 0),
            slots: Slots { hype: norm_id(&b["HypeID"]), background: norm_id(&b["BackgroundID"]), clip: norm_id(&b["ClipID"]), border: norm_id(&b["BorderID"]) },
            tracks: b["TrackProgressList"].as_array().into_iter().flatten().filter_map(|t| Some(Track { track_id: norm_id(&t["TrackID"])?, level: count(&t["TrackLevel"], MAX_LEVEL)? })).collect(),
        };
        // Every Act Level raises the Lifetime Level too, so it can't be ahead of it.
        (r.act_level <= r.lifetime_level).then_some(r)
    }
    fn is_empty(&self) -> bool {
        self.points == 0 && self.lifetime_level == 0 && self.act_level == 0 && self.previous_act_level == 0 && self.slots == Slots::default()
    }
}

fn check_subject(j: &Value, who: &str) -> Result<bool, String> {
    match norm_id(&j["Subject"]) {
        Some(s) if s != who.to_lowercase() => Err("Mastery answer was for a different account".into()),
        s => Ok(s.is_some()),
    }
}

/// All agents of an account, and how many records were broken. Refuses what isn't clearly this account's mastery.
pub fn read_player(j: &Value, who: &str) -> Result<(Vec<Record>, usize), String> {
    if !j.is_object() {
        return Err("Riot sent no mastery data".into());
    }
    let named = check_subject(j, who)?;
    let Some(list) = j["Bonsais"].as_array() else {
        // Empty lists are left out as well.
        return if named && j["Bonsais"].is_null() { Ok((Vec::new(), 0)) } else { Err("Unrecognised mastery response from Riot".into()) };
    };
    let (mut out, mut dropped) = (Vec::<Record>::new(), 0);
    for b in list {
        match Record::read(b).filter(|r| !out.iter().any(|o| o.agent_id == r.agent_id)) {
            Some(r) => out.push(r),
            None => dropped += 1,
        }
    }
    if !list.is_empty() && out.is_empty() {
        return Err("Riot’s mastery data could not be read (every agent record was malformed)".into());
    }
    Ok((out, dropped))
}

/// A number on the Agent ID.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StatSlot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot_id: Option<String>,
    /// Which number it is; none: an empty slot. No public source names these ids, and a guess would put the wrong word on
    /// Riot's number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stat_id: Option<String>,
    pub value: f64,
}

/// The one-agent answer: seen by itself and wrapped in a list.
pub fn read_stats(j: &Value, who: &str, agent: &str) -> Result<Vec<StatSlot>, String> {
    if !j.is_object() {
        return Err("Riot sent no mastery data".into());
    }
    check_subject(j, who)?;
    let raw = match j["Bonsais"].as_array() {
        Some(l) => {
            let one = l.iter().find(|b| norm_id(&b["BonsaiID"]).as_deref() == Some(agent));
            if one.is_none() && !l.is_empty() {
                return Err("Mastery answer was for a different agent".into());
            }
            one
        }
        None => Some(j).filter(|j| j["BonsaiID"].is_string()),
    };
    let Some(raw) = raw else { return Ok(Vec::new()) };
    if Record::read(raw).is_none() {
        return Err("Riot’s mastery record for this agent was malformed".into());
    }
    let one = |m: &Value| Some(StatSlot { slot_id: norm_id(&m["ModuleID"]), stat_id: norm_id(&m["NumberID"]), value: m["Value"].as_f64().filter(|v| v.is_finite() && *v >= 0.0)? });
    Ok(raw["NumberModules"].as_array().into_iter().flatten().filter_map(one).take(3).collect())
}

/// The queues that earn points.
pub fn read_queues(j: &Value) -> Option<Vec<String>> {
    let ok = |s: &&str| (1..=40).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
    Some(j["ProcessedQueues"].as_array()?.iter().filter_map(Value::as_str).filter(ok).map(str::to_owned).collect())
}

/// Riot's guide, until its own list answers.
pub const QUEUES: [&str; 6] = ["competitive", "unrated", "swiftplay", "spikerush", "hurm", "premier"];

// ---------- levels ----------

/// Points for each Act Level (the wiki's; Riot hasn't published them). Nothing is known past 30.
fn level_points(level: usize) -> i64 {
    const FIRST: [i64; 15] = [0, 2000, 8500, 9300, 10500, 12000, 13800, 15800, 17900, 20100, 22500, 35000, 78000, 205_000, 418_000];
    FIRST.get(level).copied().unwrap_or(715_000)
}
const TABLE: usize = 31;
/// All points up to the start of a level.
pub fn level_total(level: usize) -> i64 {
    (0..=level).map(level_points).sum()
}
/// The main ones of an Act; you can go on past them.
pub const MAIN_LEVELS: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub into: i64,
    pub need: i64,
    pub next_level: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoProgress {
    BeyondTable,
    Mismatch,
}

/// The way to the next level, only while Riot's points fall into the current level's band of the wiki's table. When they
/// don't, one of the two is wrong for this agent, and a bar would be made up.
pub fn progress(level: i64, points: i64) -> Result<Progress, NoProgress> {
    let l = level as usize;
    if l + 1 >= TABLE {
        return Err(NoProgress::BeyondTable);
    }
    let (start, end) = (level_total(l), level_total(l + 1));
    if (start..end).contains(&points) { Ok(Progress { into: points - start, need: end - start, next_level: level + 1 }) } else { Err(NoProgress::Mismatch) }
}

pub const PORTRAIT_STEPS: [(i64, &str); 4] = [(1, "Level indicator"), (4, "Indicator upgrade"), (7, "Background upgrade"), (10, "Animated background")];
/// How many of the portrait's steps are reached: the better of this Act and the last.
pub fn portrait_tier(act: i64, previous: i64) -> usize {
    PORTRAIT_STEPS.iter().filter(|s| act.max(previous) >= s.0).count()
}

// ---------- the reward track ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Spray,
    Title,
    Card,
    Stat,
    Quote,
    Frame,
    Background,
    Skin,
    Buddy,
    Pose,
}

/// Lifetime Level, kind, name, Kingdom Credits. The same for every agent (the wiki's).
pub const REWARDS: [(i64, Category, &str, i64); 28] = {
    use Category::*;
    [
        (5, Spray, "Spray", 4000),
        (5, Title, "Player title", 2500),
        (5, Card, "Player card", 4500),
        (5, Stat, "KD stat", 2500),
        (5, Quote, "Quote", 5000),
        (10, Stat, "MVPs stat", 2500),
        (10, Frame, "Level II frame", 2500),
        (10, Stat, "Headshots stat", 2500),
        (10, Background, "Agent Role background", 6000),
        (10, Card, "Player card", 4500),
        (15, Skin, "Sidearm skin", 8000),
        (15, Quote, "Quote", 5000),
        (15, Spray, "Spray", 4000),
        (15, Stat, "First Bloods stat", 2500),
        (20, Buddy, "Gun buddy", 5500),
        (20, Stat, "Win Rate stat", 2500),
        (20, Title, "Player title", 2500),
        (20, Background, "VALORANT background", 6000),
        (20, Frame, "Level III frame", 5000),
        (25, Spray, "Spray", 4000),
        (25, Stat, "Clutches stat", 2500),
        (25, Background, "Agent Lore background", 6000),
        (25, Pose, "Mastery I pose", 7500),
        (30, Title, "Player title", 2500),
        (30, Quote, "Quote", 5000),
        (30, Stat, "Aces stat", 2500),
        (30, Card, "Mastery player card (animated)", 7500),
        (30, Frame, "Level IV frame", 7500),
    ]
};
pub const TRACK_LEVELS: [i64; 6] = [5, 10, 15, 20, 25, 30];

/// The numbers an Agent ID can show, and the Lifetime Level that lets you buy them (none: everyone has it).
pub fn stats() -> impl Iterator<Item = (&'static str, Option<i64>)> {
    ["Assists", "Act Level 10s", "Hours played", "Games won", "Damage", "Kills"]
        .into_iter()
        .map(|n| (n, None))
        .chain(REWARDS.iter().filter(|r| r.1 == Category::Stat).map(|r| (r.2.trim_end_matches(" stat"), Some(r.0))))
}

/// A real item: a spray, card, title, buddy or skin.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Item {
    /// spray, card, title, buddy, skin
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Taller or bigger art.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    /// A title's words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Have {
    Owned,
    /// Unlocked, and your entitlements say you didn't buy it.
    Available,
    Locked,
    /// Unlocked, but nothing says whether you bought it.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reward {
    pub level: i64,
    pub category: Category,
    pub name: &'static str,
    pub kc: i64,
    pub state: Have,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<Item>,
}

/// The old Agent Gear items on the new track, in their contract's order. A kind is only matched when the counts agree
/// exactly; otherwise its places stay without a name rather than with a wrong one.
fn place_gear(gear: &[Item]) -> HashMap<usize, Item> {
    use Category::*;
    let mut out = HashMap::new();
    for (category, kind) in [(Spray, "spray"), (Card, "card"), (Title, "title"), (Buddy, "buddy"), (Skin, "skin")] {
        let items: Vec<&Item> = gear.iter().filter(|g| g.kind == kind).collect();
        // The card at 30 is the mastery card. The title at 30 is the old third one for the first agents, a new one for others.
        let mut slots: Vec<usize> = REWARDS.iter().enumerate().filter(|(_, r)| r.1 == category && !(category == Card && r.0 == 30)).map(|(i, _)| i).collect();
        if category == Title && items.len() + 1 == slots.len() {
            slots.retain(|i| REWARDS[*i].0 != 30);
        }
        if items.len() == slots.len() {
            out.extend(slots.into_iter().zip(items.into_iter().cloned()));
        }
    }
    out
}

/// `lifetime`: none without data. `owned`: ids you have; none when they couldn't be read.
pub fn rewards(lifetime: Option<i64>, card: Option<&Item>, owned: Option<&HashSet<String>>, gear: &[Item]) -> Vec<Reward> {
    let mut placed = place_gear(gear);
    REWARDS
        .iter()
        .enumerate()
        .map(|(i, (level, category, name, kc))| {
            let item = if *category == Category::Card && *level == 30 { card.cloned() } else { placed.remove(&i) };
            let state = match (item.as_ref().zip(owned).map(|(i, o)| o.contains(&i.id)), lifetime) {
                (Some(true), _) => Have::Owned,
                (_, None) => Have::Unknown,
                (_, Some(l)) if l < *level => Have::Locked,
                (Some(false), _) => Have::Available,
                _ => Have::Unknown,
            };
            Reward { level: *level, category: *category, name, kc: *kc, state, item }
        })
        .collect()
}

// ---------- what is kept ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActName {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub act: Option<ActName>,
    pub agents: Vec<Record>,
}

/// The last Act Level seen for each agent in an Act. Only what was really seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActSeen {
    pub id: String,
    pub label: String,
    pub last_seen_at: i64,
    pub levels: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsSeen {
    pub at: i64,
    pub slots: Vec<StatSlot>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueuesSeen {
    pub at: i64,
    pub processed: Vec<String>,
}

/// `mastery/<account>.json`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MasteryFile {
    pub schema: i64,
    pub puuid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<Snapshot>,
    pub acts: Vec<ActSeen>,
    pub stats: BTreeMap<String, StatsSeen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queues: Option<QueuesSeen>,
}

pub const SCHEMA: i64 = 1;

impl MasteryFile {
    pub fn new(who: &str) -> Self {
        Self { schema: SCHEMA, puuid: who.into(), ..Default::default() }
    }
    pub fn is_for(&self, who: &str) -> bool {
        self.schema == SCHEMA && self.puuid == who
    }
    /// A fresh answer. Two years of Acts are kept.
    pub fn record(&mut self, snap: Snapshot) {
        if let Some(a) = &snap.act {
            let i = self.acts.iter().position(|x| x.id == a.id).unwrap_or_else(|| {
                self.acts.push(ActSeen { id: a.id.clone(), ..Default::default() });
                self.acts.len() - 1
            });
            let seen = &mut self.acts[i];
            (seen.label, seen.last_seen_at) = (a.label.clone(), snap.at);
            seen.levels.extend(snap.agents.iter().filter(|r| r.act_level > 0).map(|r| (r.agent_id.clone(), r.act_level)));
        }
        let extra = self.acts.len().saturating_sub(24);
        self.acts.drain(..extra);
        self.current = Some(snap);
    }
}

// ---------- what the screen shows ----------

/// An agent from the public catalog.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Agent {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Riot has a record.
    Progress,
    /// Riot answered and has none: not played since 13.06.
    None,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    #[serde(flatten)]
    pub agent: Agent,
    pub state: State,
    /// None when the copy is from an earlier Act: levels were reset since.
    pub act_level: Option<i64>,
    pub previous_act_level: Option<i64>,
    pub lifetime_level: Option<i64>,
    pub points: Option<i64>,
    pub progress: Option<Progress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_note: Option<NoProgress>,
    pub portrait_tier: usize,
    /// Reward tiers reached.
    pub milestones: usize,
    pub slots: Slots,
}

/// Every agent, with or without data. `act`: the one now.
pub fn view(file: &MasteryFile, agents: &[Agent], act: Option<&ActName>) -> (Vec<AgentView>, Option<String>) {
    let Some(snap) = &file.current else { return (agents.iter().map(|a| AgentView { agent: a.clone(), ..Default::default() }).collect(), None) };
    // Every Act Level was reset since this was saved: they are history now.
    let old = snap.act.as_ref().filter(|s| act.is_some_and(|a| a.id != s.id));
    let one = |a: &Agent| {
        let now = |v: i64| old.is_none().then_some(v);
        let base = AgentView { agent: a.clone(), state: State::None, act_level: now(0), previous_act_level: now(0), lifetime_level: Some(0), points: now(0), ..Default::default() };
        let Some(r) = snap.agents.iter().find(|r| r.agent_id == a.id && !r.is_empty()) else { return base };
        let p = old.is_none().then(|| progress(r.act_level, r.points));
        AgentView {
            state: State::Progress,
            act_level: now(r.act_level),
            previous_act_level: Some(if old.is_some() { r.act_level } else { r.previous_act_level }),
            lifetime_level: Some(r.lifetime_level),
            points: now(r.points),
            progress: p.and_then(Result::ok),
            progress_note: p.and_then(Result::err),
            portrait_tier: if old.is_some() { portrait_tier(0, r.act_level) } else { portrait_tier(r.act_level, r.previous_act_level) },
            milestones: TRACK_LEVELS.iter().filter(|l| r.lifetime_level >= **l).count(),
            slots: r.slots.clone(),
            ..base
        }
    };
    (agents.iter().map(one).collect(), old.map(|a| a.label.clone()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    Act,
    #[default]
    Lifetime,
    Name,
}

/// Agents without data come after those with some.
pub fn sort(list: &mut [AgentView], by: Sort) {
    let lv = |v: Option<i64>| std::cmp::Reverse(v.unwrap_or(-1));
    list.sort_by(|a, b| {
        let name = crate::format::locale_compare(&a.agent.name, &b.agent.name);
        let key = |v: &AgentView| match by {
            Sort::Name => (lv(None), lv(None), lv(None)),
            Sort::Act => (lv(v.act_level), lv(v.points), lv(v.lifetime_level)),
            Sort::Lifetime => (lv(v.lifetime_level), lv(v.act_level), lv(None)),
        };
        key(a).cmp(&key(b)).then(name)
    });
}

/// Our own count from the matches this PC knows: a lower bound, never Riot's mastery numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Own {
    pub matches: usize,
    pub wins: usize,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub hours: f64,
    pub kd: Option<f64>,
    pub win_rate: Option<f64>,
    pub hs_pct: Option<f64>,
    pub first_bloods: Option<f64>,
    pub damage: Option<i64>,
}

pub fn own_stats(rows: &[HistoryRow], agent: &str, since: i64, until: i64, queues: &[String]) -> Own {
    let mine: Vec<&HistoryRow> = rows.iter().filter(|r| r.agent.as_deref() == Some(agent) && r.t >= since && r.t < until && queues.contains(&r.queue)).collect();
    let n = |f: fn(&HistoryRow) -> i64| mine.iter().map(|r| f(r)).sum::<i64>();
    let won = |w: &str| mine.iter().filter(|r| r.result == w).count();
    let (wins, decided) = (won("W"), won("W") + won("L"));
    let (kills, deaths) = (n(|r| r.k), n(|r| r.d));
    let some = |f: fn(&HistoryRow) -> Option<f64>| {
        let l: Vec<f64> = mine.iter().filter_map(|r| f(r)).collect();
        (!l.is_empty()).then(|| (l.iter().sum::<f64>(), l.len() as f64))
    };
    Own {
        matches: mine.len(),
        wins,
        kills,
        deaths,
        assists: n(|r| r.a),
        hours: mine.iter().filter_map(|r| r.length_ms).sum::<f64>() / 3_600_000.0,
        kd: (!mine.is_empty()).then_some(if deaths > 0 { kills as f64 / deaths as f64 } else { kills as f64 }),
        win_rate: (decided > 0).then_some(wins as f64 / decided as f64),
        hs_pct: some(|r| r.hs).map(|(s, n)| s / n),
        first_bloods: some(|r| r.fk).map(|x| x.0),
        damage: some(|r| r.adr.filter(|_| r.rounds > 0).map(|a| a * r.rounds as f64)).map(|x| (x.0 + 0.5).floor() as i64),
    }
}

/// What a reward is, by Riot's type and id.
pub fn reward_item(c: &crate::types::Catalog, kind: &str, id: &str, agent: &dyn Fn(&str) -> Option<String>) -> Item {
    let short = match kind {
        "Spray" => "spray",
        "PlayerCard" => "card",
        "Title" => "title",
        "EquippableCharmLevel" => "buddy",
        "EquippableSkinLevel" => "skin",
        _ => "",
    };
    let named = |name: String| Item { kind: short, id: id.into(), name, ..Default::default() };
    if kind.contains("Skin")
        && let Some(s) = c.skins.iter().find(|s| s.id == id || s.levels.iter().any(|l| l.id == id))
    {
        return Item { icon: s.icon.clone(), ..named(s.name.clone()) };
    }
    if let Some(x) = [&c.buddies, &c.sprays, &c.cards, &c.titles].into_iter().flatten().find(|x| x.own_ids.iter().any(|o| o == id)) {
        return Item { icon: x.icon.clone(), art: x.large.clone().or_else(|| x.icon.clone()), text: x.text.clone(), ..named(x.name.clone()) };
    }
    named(match kind {
        "Currency" => "Radianite / currency".into(),
        "Character" => agent(id).unwrap_or("Agent".into()),
        "" => "Reward".into(),
        k => k.into(),
    })
}
