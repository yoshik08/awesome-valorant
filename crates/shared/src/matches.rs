//! A finished match as it is kept on disk (`matches/<id>.json`): `TrimmedDetails` of `shared/last5.ts` with the round
//! records of `shared/rounds.ts`, in SexyVal's own format.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0)
}
fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn whole<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(0.0) as i64)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoundKill {
    /// Milliseconds since the round started.
    pub t: f64,
    pub killer: String,
    pub victim: String,
    pub assists: Vec<String>,
    /// "Weapon", "Ability", "Bomb", "Melee", "Fall".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoundPlayer {
    pub p: String,
    /// Damage dealt, by who took it.
    pub to: BTreeMap<String, f64>,
    pub head: f64,
    pub body: f64,
    pub legs: f64,
    pub loadout: f64,
    pub spent: f64,
    pub remaining: f64,
    pub score: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoundRecord {
    #[serde(deserialize_with = "whole")]
    pub n: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ceremony: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plant_t: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defuser: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defuse_t: Option<f64>,
    pub kills: Vec<RoundKill>,
    pub players: Vec<RoundPlayer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Casts {
    pub grenade: f64,
    pub a1: f64,
    pub a2: f64,
    pub ult: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Behavior {
    pub afk: f64,
    pub spawn: f64,
    pub ff_out: f64,
    pub ff_in: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extras {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub casts: Option<BTreeMap<String, Casts>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behavior: Option<BTreeMap<String, Behavior>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Player {
    pub subject: String,
    pub team_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_id: Option<String>,
    pub score: f64,
    #[serde(deserialize_with = "whole")]
    pub rounds_played: i64,
    #[serde(deserialize_with = "whole")]
    pub kills: i64,
    #[serde(deserialize_with = "whole")]
    pub deaths: i64,
    #[serde(deserialize_with = "whole")]
    pub assists: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party_id: Option<String>,
    /// From the rounds; null when Riot sent none.
    pub adr: Option<f64>,
    pub hs_pct: Option<f64>,
    pub first_bloods: Option<f64>,
    pub first_deaths: Option<f64>,
    pub avg_loadout: Option<f64>,
    pub avg_spent: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Team {
    pub team_id: String,
    pub won: bool,
    #[serde(deserialize_with = "whole")]
    pub rounds_won: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoundResult {
    #[serde(deserialize_with = "whole")]
    pub round_num: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winning_team: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bomb_planter: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Details {
    pub match_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_mode: Option<String>,
    #[serde(deserialize_with = "whole")]
    pub start_time: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_ms: Option<f64>,
    pub players: Vec<Player>,
    pub teams: Vec<Team>,
    pub round_results: Vec<RoundResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party_data: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounds: Option<Vec<RoundRecord>>,
    pub extras: Extras,
}

#[derive(Clone, Copy, Default)]
struct Adv {
    dmg: f64,
    head: f64,
    shots: f64,
    fb: f64,
    fd: f64,
    loadout: f64,
    spent: f64,
    econ: f64,
}

fn advanced(rounds: &[Value]) -> HashMap<&str, Adv> {
    let mut out: HashMap<&str, Adv> = HashMap::new();
    for r in rounds {
        let mut first: Option<(f64, &str, Option<&str>)> = None;
        for p in list(&r["playerStats"]) {
            let Some(who) = p["subject"].as_str() else { continue };
            let a = out.entry(who).or_default();
            for d in list(&p["damage"]) {
                a.dmg += num(&d["damage"]);
                a.head += num(&d["headshots"]);
                a.shots += num(&d["headshots"]) + num(&d["bodyshots"]) + num(&d["legshots"]);
            }
            if p["economy"].is_object() {
                a.loadout += num(&p["economy"]["loadoutValue"]);
                a.spent += num(&p["economy"]["spent"]);
                a.econ += 1.0;
            }
            for k in list(&p["kills"]) {
                let t = num(&k["roundTime"]);
                if let Some(killer) = k["killer"].as_str().filter(|_| first.is_none_or(|f| t < f.0)) {
                    first = Some((t, killer, k["victim"].as_str()));
                }
            }
        }
        if let Some((_, killer, victim)) = first {
            out.entry(killer).or_default().fb += 1.0;
            if let Some(v) = victim {
                out.entry(v).or_default().fd += 1.0;
            }
        }
    }
    out
}

/// Both of Riot's kill layouts: in each round, and one list for the match.
fn trim_rounds(raw: &Value) -> Vec<RoundRecord> {
    let one = |r: &Value| {
        let n = num(&r["roundNum"]);
        let mut kills: Vec<RoundKill> = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |k: &Value| {
            let (Some(killer), Some(victim)) = (text(&k["killer"]), text(&k["victim"])) else { return };
            let t = num(if k["roundTime"].is_null() { &k["timeSinceRoundStartMillis"] } else { &k["roundTime"] });
            if seen.insert(format!("{killer}>{victim}@{}", crate::rounds::round(t / 100.0))) {
                let f = &k["finishingDamage"];
                kills.push(RoundKill {
                    t,
                    killer,
                    victim,
                    assists: list(&k["assistants"]).iter().filter_map(|a| a.as_str().map(str::to_owned)).collect(),
                    how: text(&f["damageType"]),
                    weapon: text(&f["damageItem"]),
                });
            }
        };
        let mut players = Vec::new();
        for s in list(&r["playerStats"]) {
            let Some(p) = text(&s["subject"]) else { continue };
            let e = &s["economy"];
            let mut x = RoundPlayer { p, loadout: num(&e["loadoutValue"]), spent: num(&e["spent"]), remaining: num(&e["remaining"]), score: num(&s["score"]), ..Default::default() };
            for d in list(&s["damage"]) {
                if let Some(to) = text(&d["receiver"]) {
                    *x.to.entry(to).or_default() += num(&d["damage"]);
                }
                x.head += num(&d["headshots"]);
                x.body += num(&d["bodyshots"]);
                x.legs += num(&d["legshots"]);
            }
            players.push(x);
            list(&s["kills"]).iter().for_each(&mut add);
        }
        list(&raw["kills"]).iter().filter(|k| num(&k["round"]) == n).for_each(&mut add);
        kills.sort_by(|a, b| a.t.total_cmp(&b.t));
        let (planter, defuser) = (text(&r["bombPlanter"]), text(&r["bombDefuser"]));
        RoundRecord {
            n: n as i64,
            winner: text(&r["winningTeam"]),
            code: text(&r["roundResultCode"]).or_else(|| text(&r["roundResult"])),
            ceremony: text(&r["roundCeremony"]),
            plant_t: planter.as_ref().map(|_| num(&r["plantRoundTime"])),
            planter,
            site: text(&r["plantSite"]),
            defuse_t: defuser.as_ref().map(|_| num(&r["defuseRoundTime"])),
            defuser,
            kills,
            players,
        }
    };
    list(&raw["roundResults"]).iter().map(one).collect()
}

impl Details {
    /// Riot's answer, which is about ten times larger.
    pub fn trim(raw: &Value, id: &str) -> Self {
        let info = &raw["matchInfo"];
        let results = list(&raw["roundResults"]);
        let adv = advanced(results);
        let has = results.iter().any(|r| !list(&r["playerStats"]).is_empty());
        let some = |v: &Value| (!v.is_null()).then(|| num(v));
        let player = |p: &Value| {
            let s = &p["stats"];
            let rp = num(&s["roundsPlayed"]);
            let subject = p["subject"].as_str().unwrap_or_default();
            let a = adv.get(subject).copied();
            let per = |x: f64, by: f64| (by > 0.0).then(|| crate::rounds::round(x / by));
            Player {
                subject: subject.into(),
                team_id: p["teamId"].as_str().unwrap_or_default().into(),
                character_id: p["characterId"].as_str().map(str::to_owned),
                score: num(&s["score"]),
                rounds_played: rp as i64,
                kills: num(&s["kills"]) as i64,
                deaths: num(&s["deaths"]) as i64,
                assists: num(&s["assists"]) as i64,
                game_name: p["gameName"].as_str().map(str::to_owned),
                tag_line: p["tagLine"].as_str().map(str::to_owned),
                tier: some(&p["competitiveTier"]),
                card_id: p["playerCard"].as_str().map(str::to_owned),
                title_id: p["playerTitle"].as_str().map(str::to_owned),
                level: some(&p["accountLevel"]),
                party_id: text(&p["partyId"]),
                adr: a.and_then(|a| per(a.dmg, rp)),
                hs_pct: a.filter(|a| a.shots > 0.0).map(|a| crate::rounds::round(a.head / a.shots * 100.0)),
                first_bloods: has.then(|| a.map_or(0.0, |a| a.fb)),
                first_deaths: has.then(|| a.map_or(0.0, |a| a.fd)),
                avg_loadout: a.and_then(|a| per(a.loadout, a.econ)),
                avg_spent: a.and_then(|a| per(a.spent, a.econ)),
            }
        };
        let players = list(&raw["players"]);
        let per_player = |key: &dyn Fn(&Value) -> Value| -> Vec<(String, Value)> { players.iter().filter_map(|p| Some((text(&p["subject"])?, key(p)))).filter(|x| x.1.is_object()).collect() };
        let casts: BTreeMap<_, _> = per_player(&|p| p["stats"]["abilityCasts"].clone())
            .into_iter()
            .map(|(id, c)| (id, Casts { grenade: num(&c["grenadeCasts"]), a1: num(&c["ability1Casts"]), a2: num(&c["ability2Casts"]), ult: num(&c["ultimateCasts"]) }))
            .collect();
        let behavior: BTreeMap<_, _> = per_player(&|p| p["behaviorFactors"].clone())
            .into_iter()
            .map(|(id, b)| (id, Behavior { afk: num(&b["afkRounds"]), spawn: num(&b["stayedInSpawnRounds"]), ff_out: num(&b["friendlyFireOutgoing"]), ff_in: num(&b["friendlyFireIncoming"]) }))
            .collect();
        Self {
            match_id: text(&info["matchId"]).unwrap_or_else(|| id.into()),
            map_id: info["mapId"].as_str().map(str::to_owned),
            queue_id: info["queueID"].as_str().or(info["queueId"].as_str()).map(str::to_owned),
            game_mode: info["gameMode"].as_str().map(str::to_owned),
            start_time: num(&info["gameStartMillis"]) as i64,
            length_ms: some(&info["gameLengthMillis"]),
            players: players.iter().filter(|p| p["subject"].is_string()).map(player).collect(),
            teams: list(&raw["teams"])
                .iter()
                .filter(|t| !t["teamId"].is_null())
                .map(|t| Team { team_id: t["teamId"].as_str().unwrap_or_default().into(), won: t["won"] == true, rounds_won: num(&t["roundsWon"]) as i64 })
                .collect(),
            round_results: results
                .iter()
                .map(|r| RoundResult { round_num: num(&r["roundNum"]) as i64, winning_team: r["winningTeam"].as_str().map(str::to_owned), bomb_planter: r["bombPlanter"].as_str().map(str::to_owned) })
                .collect(),
            party_data: Some(players.iter().any(|p| text(&p["partyId"]).is_some())),
            rounds: has.then(|| trim_rounds(raw)),
            extras: if has { Extras { casts: (!casts.is_empty()).then_some(casts), behavior: (!behavior.is_empty()).then_some(behavior) } } else { Extras::default() },
        }
    }

    /// Kept by an older version without its rounds: worth asking Riot for once more.
    pub fn lacks_rounds(&self) -> bool {
        self.rounds.is_none() && self.round_results.len() >= 3
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    #[serde(rename = "W")]
    Won,
    #[serde(rename = "L")]
    Lost,
    #[serde(rename = "D")]
    Draw,
    /// No teams (deathmatch).
    #[default]
    #[serde(rename = "-")]
    None,
}

/// One player's line in one match (`summarizeMatch`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Summary {
    pub match_id: String,
    pub start_time: i64,
    pub result: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_id: Option<String>,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    /// 0 where a match counts as one round (deathmatch).
    pub acs: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<String>,
    pub score: String,
    pub rounds: i64,
    pub adr: Option<f64>,
    pub hs_pct: Option<f64>,
    pub first_bloods: Option<f64>,
    /// ≈ Tracker Score, rating and swing, with round data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swing: Option<f64>,
}

impl Details {
    /// Everyone's line. The rounds are replayed once for all of them.
    pub fn summaries(&self) -> Vec<(String, Summary)> {
        let lines = crate::rounds::analyze_match(self, &crate::rounds::PRIOR).map(|a| a.players);
        self.players
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let sides = matches!(p.team_id.as_str(), "Red" | "Blue");
                let mine = self.teams.iter().find(|t| sides && t.team_id == p.team_id);
                let other = self.teams.iter().find(|t| sides && t.team_id != p.team_id);
                let by_round = p.rounds_played >= 3;
                let line = lines.as_ref().filter(|_| by_round).map(|l| &l[i]);
                let s = Summary {
                    match_id: self.match_id.clone(),
                    start_time: self.start_time,
                    result: match (mine, other) {
                        (None, _) => Outcome::None,
                        (Some(m), _) if m.won => Outcome::Won,
                        (Some(m), Some(o)) if !o.won && m.rounds_won == o.rounds_won => Outcome::Draw,
                        _ => Outcome::Lost,
                    },
                    character_id: p.character_id.clone(),
                    kills: p.kills,
                    deaths: p.deaths,
                    assists: p.assists,
                    acs: if by_round { crate::rounds::round(p.score / p.rounds_played as f64) as i64 } else { 0 },
                    map_id: self.map_id.clone(),
                    queue_id: self.queue_id.clone(),
                    score: mine.zip(other).map_or("-".into(), |(a, b)| format!("{}-{}", a.rounds_won, b.rounds_won)),
                    rounds: if by_round { p.rounds_played } else { 0 },
                    adr: p.adr,
                    hs_pct: p.hs_pct,
                    first_bloods: p.first_bloods,
                    trs: line.map(|l| l.trs),
                    rating: line.map(|l| crate::rounds::round(l.rating * 100.0) / 100.0),
                    swing: line.map(|l| l.swing),
                };
                (p.subject.clone(), s)
            })
            .collect()
    }

    pub fn summary(&self, who: &str) -> Option<Summary> {
        self.summaries().into_iter().find(|s| s.0 == who).map(|s| s.1)
    }
}
