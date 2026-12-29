//! Missions, passes and agent contracts (`core/services/progression.ts`): Riot's contracts answer joined with the public
//! lists. Pure.

use crate::dates::parse_time;
use crate::format::locale_compare;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

const DAY: i64 = 86_400_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mission {
    pub id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub xp: i64,
    pub progress: i64,
    pub target: i64,
    pub complete: bool,
    /// When it unlocks and runs out.
    pub activation: Option<i64>,
    pub expiration: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Contract {
    pub id: String,
    pub name: String,
    /// Season, Event, Agent
    pub kind: String,
    pub relation_id: Option<String>,
    pub level: i64,
    pub max_level: i64,
    pub xp_into_level: i64,
    /// 0: complete.
    pub xp_for_next: i64,
    /// (type, id)
    pub next: Option<(String, String)>,
    pub active: bool,
}

/// The day's four checkpoints, each filled in four steps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyTicket {
    pub milestones: Vec<i64>,
    /// None once all are done: Riot sends no time then.
    pub refills_at: Option<i64>,
}
pub const CHECKPOINT: i64 = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Progression {
    pub account_level: Option<i64>,
    pub account_xp: Option<i64>,
    pub dailies: Vec<Mission>,
    pub daily_ticket: Option<DailyTicket>,
    pub weeklies: Vec<Mission>,
    pub queued_weeklies: Vec<Mission>,
    pub weekly_refill: Option<i64>,
    pub battlepass: Option<Contract>,
    pub eventpass: Option<Contract>,
    pub agent_contracts: Vec<Contract>,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}
fn int(v: &Value) -> i64 {
    v.as_f64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0.0) as i64
}
fn time(v: &Value) -> Option<i64> {
    parse_time(v.as_str()?)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn listed(m: &Value) -> Mission {
    Mission {
        id: text(&m["id"]),
        title: text(&m["title"]),
        kind: "Weekly".into(),
        xp: int(&m["xp"]),
        target: int(&m["target"]),
        activation: time(&m["activation"]),
        expiration: time(&m["expiration"]),
        ..Default::default()
    }
}

/// The weeklies that unlock in the week of `at`. Every weekly stays valid until the Act ends, so its week is the one
/// that starts with it.
pub fn weeklies_of(browse: &Value, at: i64) -> Vec<Mission> {
    let its_week = |m: &Mission| m.activation.zip(m.expiration).is_some_and(|(a, e)| a <= at && at < (a + 7 * DAY).min(e));
    list(&browse["missions"]).iter().filter(|m| m["type"] == "Weekly").map(listed).filter(its_week).collect()
}

pub fn daily_ticket(j: &Value, now: i64) -> Option<DailyTicket> {
    let d = &j["DailyRewards"];
    let milestones: Vec<i64> = list(&d["Milestones"]).iter().map(|m| int(&m["Progress"]).max(0)).collect();
    let left = d["RemainingLifetimeSeconds"].as_f64().filter(|s| *s > 0.0);
    (!milestones.is_empty()).then(|| DailyTicket { milestones, refills_at: left.map(|s| now + (s * 1000.0) as i64) })
}

/// `agent`: an agent's name by its id.
pub fn read(contracts: &Value, xp: Option<&Value>, ticket: Option<&Value>, browse: &Value, now: i64, agent: &dyn Fn(&str) -> Option<String>) -> Progression {
    let def = |of: &str, id: &str| list(&browse[of]).iter().find(|m| m["id"] == id).unwrap_or(&Value::Null);
    let missions: Vec<Mission> = list(&contracts["Missions"])
        .iter()
        .map(|m| {
            let d = def("missions", &text(&m["ID"]).to_lowercase());
            let first = |v: &Value, other: &Value| if v.is_null() { int(other) } else { int(v) };
            Mission {
                id: text(&m["ID"]),
                title: d["title"].as_str().unwrap_or("Unknown mission").into(),
                kind: d["type"].as_str().unwrap_or("Unknown").into(),
                xp: int(&d["xp"]),
                progress: m["Objectives"].as_object().into_iter().flatten().map(|(_, v)| int(v)).sum(),
                target: first(&d["target"], &d["objectives"][0]["value"]),
                complete: m["Complete"] == true,
                activation: time(&d["activation"]),
                expiration: time(&m["ExpirationTime"]),
            }
        })
        .collect();
    let of = |kind: &str| missions.iter().filter(|m| m.kind == kind).cloned().collect::<Vec<_>>();
    let weeklies = of("Weekly");
    let have: HashSet<&str> = weeklies.iter().map(|m| m.id.as_str()).collect();
    let last = weeklies.iter().filter_map(|m| m.expiration).max();
    let mut queued: Vec<Mission> = list(&browse["missions"])
        .iter()
        .filter(|m| m["type"] == "Weekly" && !have.contains(m["id"].as_str().unwrap_or_default()))
        .map(listed)
        .filter(|m| m.activation.is_some_and(|a| a > now && last.is_none_or(|l| a <= l + 7 * DAY)))
        .collect();
    queued.sort_by_key(|m| m.activation);
    queued.truncate(12);

    let special = text(&contracts["ActiveSpecialContract"]).to_lowercase();
    let all: Vec<Contract> = list(&contracts["Contracts"])
        .iter()
        .map(|c| {
            let id = text(&c["ContractDefinitionID"]).to_lowercase();
            let d = def("contracts", &id);
            let levels = list(&d["levels"]);
            let level = int(&c["ProgressionLevelReached"]);
            let next = levels.get(level.max(0) as usize);
            Contract {
                name: d["name"].as_str().unwrap_or("Contract").into(),
                kind: d["relationType"].as_str().unwrap_or("Unknown").into(),
                relation_id: d["relationId"].as_str().map(str::to_owned),
                level,
                max_level: levels.len() as i64,
                xp_into_level: int(&c["ProgressionTowardsNextLevel"]),
                xp_for_next: next.map_or(0, |n| int(&n["xp"])),
                next: next.map(|n| (text(&n["rewardType"]), text(&n["rewardId"]))),
                active: id == special,
                id,
            }
        })
        .collect();
    // The pass whose season is now, else the last one listed.
    let running = |c: &Contract| {
        let s = def("seasons", c.relation_id.as_deref().unwrap_or_default());
        time(&s["start"]).zip(time(&s["end"])).is_some_and(|(a, b)| a <= now && now < b)
    };
    let pass = |kind: &str| {
        let l: Vec<&Contract> = all.iter().filter(|c| c.kind == kind).collect();
        l.iter().find(|c| running(c)).or(l.last()).map(|c| (*c).clone())
    };
    let name = |c: &Contract| c.relation_id.as_deref().and_then(agent).unwrap_or_default();
    let mut agents: Vec<Contract> = all.iter().filter(|c| c.kind == "Agent").cloned().collect();
    agents.sort_by(|a, b| b.level.cmp(&a.level).then_with(|| locale_compare(&name(a), &name(b))));
    let xp = xp.map(|x| &x["Progress"]);
    let some = |k: &str| xp.map(|x| int(&x[k])).filter(|n| *n > 0);
    Progression {
        account_level: some("Level"),
        account_xp: some("XP"),
        dailies: of("Daily"),
        daily_ticket: ticket.and_then(|t| daily_ticket(t, now)),
        queued_weeklies: queued,
        weekly_refill: time(&contracts["MissionMetadata"]["WeeklyRefillTime"]),
        battlepass: pass("Season"),
        eventpass: pass("Event"),
        agent_contracts: agents,
        weeklies,
    }
}
