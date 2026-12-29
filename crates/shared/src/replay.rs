//! A match drawn again on the minimap (`shared/replay.ts`) from what Riot records: where everyone stood at each kill,
//! plant and defuse. Pure.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A spot on the minimap, 0 to 1 both ways, and where the player looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<f64>,
}
pub type Spots = HashMap<String, Spot>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Casts {
    pub grenade: i64,
    pub a1: i64,
    pub a2: i64,
    pub ult: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReplayPlayer {
    pub puuid: String,
    pub team_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    /// Over the whole match; Riot sends none per round.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub casts: Option<Casts>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kill {
    /// Milliseconds into the round, like every time here.
    pub t: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub killer: Option<String>,
    pub victim: String,
    pub assistants: Vec<String>,
    /// A weapon's id, or an ability's place ("ability1", "ultimate").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub victim_at: Option<Spot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub killer_at: Option<Spot>,
    pub positions: Spots,
    /// It avenged a teammate killed by the victim a moment ago.
    pub trade: bool,
    /// Which of the killer's kills this round it was.
    pub streak: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spike {
    pub t: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Spot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub positions: Spots,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReplayRound {
    pub n: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winning_team: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    pub kills: Vec<Kill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plant: Option<Spike>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defuse: Option<Spike>,
    pub length: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attackers: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReplayTeam {
    pub team_id: String,
    pub won: bool,
    pub rounds_won: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Replay {
    pub match_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<String>,
    pub start_time: i64,
    pub players: Vec<ReplayPlayer>,
    pub teams: Vec<ReplayTeam>,
    pub rounds: Vec<ReplayRound>,
    /// Deathmatch and very old matches have none.
    pub has_positions: bool,
}

/// Game units to the minimap (valorant-api.com's numbers; the axes swap).
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Transform {
    xm: f64,
    ym: f64,
    xa: f64,
    ya: f64,
}

const TRADE_WINDOW: i64 = 5000;
const TAIL: i64 = 4000;

fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0)
}
fn int(v: &Value) -> i64 {
    num(v) as i64
}
fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn place(at: &Value, tf: Option<&Transform>) -> Option<Spot> {
    let (tf, x, y) = (tf?, at["x"].as_f64()?, at["y"].as_f64()?);
    Some(Spot { x: y * tf.xm + tf.xa, y: x * tf.ym + tf.ya, view: None })
}

fn spots(l: &Value, tf: Option<&Transform>) -> Spots {
    list(l).iter().filter_map(|p| Some((p["subject"].as_str()?.to_owned(), Spot { view: p["viewRadians"].as_f64(), ..place(&p["location"], tf)? }))).collect()
}

fn kill(k: &Value, tf: Option<&Transform>) -> Option<Kill> {
    let victim = k["victim"].as_str()?.to_owned();
    let mut positions = spots(&k["playerLocations"], tf);
    let victim_at = place(&k["victimLocation"], tf);
    if let Some(at) = victim_at {
        positions.entry(victim.clone()).or_insert(at);
    }
    let killer = text(&k["killer"]);
    let damage = &k["finishingDamage"];
    Some(Kill {
        t: int(if k["roundTime"].is_null() { &k["timeSinceRoundStartMillis"] } else { &k["roundTime"] }),
        killer_at: killer.as_ref().and_then(|p| positions.get(p)).copied(),
        killer,
        victim,
        assistants: list(&k["assistants"]).iter().filter_map(|a| a.as_str().map(str::to_owned)).collect(),
        weapon: text(&damage["damageItem"]).map(|w| w.to_lowercase()),
        damage_type: damage["damageType"].as_str().map(str::to_owned),
        victim_at,
        positions,
        ..Default::default()
    })
}

/// Riot's match details as a replay.
pub fn build(raw: &Value, tf: Option<&Transform>) -> Replay {
    let info = &raw["matchInfo"];
    let people: Vec<&Value> = list(&raw["players"]).iter().filter(|p| p["subject"].is_string()).collect();
    let team: HashMap<&str, String> = people.iter().map(|p| (p["subject"].as_str().unwrap_or_default(), p["teamId"].as_str().unwrap_or_default().to_owned())).collect();
    let all = list(&raw["kills"]);
    let mut has_positions = false;
    let mut rounds: Vec<ReplayRound> = list(&raw["roundResults"])
        .iter()
        .map(|r| {
            let n = int(&r["roundNum"]);
            // The match's own list when there is one, else each player's in the round: they are the same kills.
            let of_round: Vec<&Value> = if all.is_empty() { list(&r["playerStats"]).iter().flat_map(|p| list(&p["kills"])).collect() } else { all.iter().filter(|k| int(&k["round"]) == n).collect() };
            let mut kills: Vec<Kill> = of_round.into_iter().filter_map(|k| kill(k, tf)).collect();
            kills.sort_by_key(|k| k.t);
            let mut streak: HashMap<String, usize> = HashMap::new();
            for i in 0..kills.len() {
                has_positions |= !kills[i].positions.is_empty();
                let Some(killer) = kills[i].killer.clone() else { continue };
                let s = streak.entry(killer.clone()).or_default();
                *s += 1;
                let (victim, t) = (kills[i].victim.clone(), kills[i].t);
                let side = |p: &str| team.get(p);
                let trade = kills[..i].iter().any(|d| d.killer.as_ref() == Some(&victim) && side(&d.victim) == side(&killer) && d.victim != killer && t - d.t <= TRADE_WINDOW);
                (kills[i].streak, kills[i].trade) = (*s, trade);
            }
            let spike = |time: &str, who: &str, at: &str, site: &str, everyone: &str| {
                let (t, player) = (int(&r[time]), text(&r[who]));
                (t != 0 || player.is_some()).then(|| Spike { t, player, at: place(&r[at], tf), site: text(&r[site]), positions: spots(&r[everyone], tf) })
            };
            let plant = spike("plantRoundTime", "bombPlanter", "plantLocation", "plantSite", "plantPlayerLocations");
            let defuse = spike("defuseRoundTime", "bombDefuser", "defuseLocation", "", "defusePlayerLocations");
            let last = kills.last().map_or(0, |k| k.t).max(plant.as_ref().map_or(0, |p| p.t)).max(defuse.as_ref().map_or(0, |p| p.t)).max(0);
            ReplayRound {
                n,
                winning_team: r["winningTeam"].as_str().map(str::to_owned),
                result: r["roundResult"].as_str().map(str::to_owned),
                attackers: plant.as_ref().and_then(|p| team.get(p.player.as_deref()?).cloned()),
                kills,
                plant,
                defuse,
                length: last + TAIL,
            }
        })
        .collect();
    // A round without a plant: the same side attacks as in another one of its half.
    let half = |n: i64| match n {
        ..12 => 0,
        12..24 => 1,
        _ => 2 + n % 2,
    };
    for i in 0..rounds.len() {
        if rounds[i].attackers.is_none() {
            rounds[i].attackers = rounds.iter().find(|x| x.attackers.is_some() && half(x.n) == half(rounds[i].n)).and_then(|x| x.attackers.clone());
        }
    }
    let player = |p: &&Value| {
        let (s, c) = (&p["stats"], &p["stats"]["abilityCasts"]);
        ReplayPlayer {
            puuid: text(&p["subject"]).unwrap_or_default(),
            team_id: p["teamId"].as_str().unwrap_or_default().into(),
            name: text(&p["gameName"]),
            tag: text(&p["tagLine"]),
            agent_id: text(&p["characterId"]).map(|a| a.to_lowercase()),
            kills: int(&s["kills"]),
            deaths: int(&s["deaths"]),
            assists: int(&s["assists"]),
            casts: c.is_object().then(|| Casts { grenade: int(&c["grenadeCasts"]), a1: int(&c["ability1Casts"]), a2: int(&c["ability2Casts"]), ult: int(&c["ultimateCasts"]) }),
        }
    };
    Replay {
        match_id: info["matchId"].as_str().unwrap_or_default().into(),
        map_id: info["mapId"].as_str().map(str::to_owned),
        queue_id: [&info["queueID"], &info["queueId"]].into_iter().find_map(|v| v.as_str().map(str::to_owned)),
        start_time: int(&info["gameStartMillis"]),
        players: people.iter().map(player).collect(),
        teams: list(&raw["teams"]).iter().map(|t| ReplayTeam { team_id: t["teamId"].as_str().unwrap_or_default().into(), won: t["won"] == true, rounds_won: int(&t["roundsWon"]) }).collect(),
        rounds,
        has_positions,
    }
}

// ---------- utility ----------

pub const SLOTS: [&str; 4] = ["Grenade", "Ability1", "Ability2", "Ultimate"];

/// Which ability a kill was made with, as a place in `SLOTS`; none: a gun.
pub fn util_slot(k: &Kill) -> Option<usize> {
    match k.weapon.as_deref()? {
        "grenadeability" | "grenade" => Some(0),
        "ability1" => Some(1),
        "ability2" => Some(2),
        "ultimate" => Some(3),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Utility {
    pub puuid: String,
    pub casts: Option<Casts>,
    pub per_round: Option<f64>,
    pub kills: [usize; 4],
}

pub fn utility(d: &Replay) -> Vec<Utility> {
    let rounds = d.rounds.len().max(1) as f64;
    d.players
        .iter()
        .map(|p| {
            let mut kills = [0; 4];
            for k in d.rounds.iter().flat_map(|r| &r.kills).filter(|k| k.killer.as_ref() == Some(&p.puuid)) {
                if let Some(s) = util_slot(k) {
                    kills[s] += 1;
                }
            }
            let total = p.casts.map(|c| (c.grenade + c.a1 + c.a2 + c.ult) as f64);
            Utility { puuid: p.puuid.clone(), casts: p.casts, per_round: total.map(|t| (t / rounds * 10.0).round() / 10.0), kills }
        })
        .collect()
}

// ---------- playback ----------

/// In "exact", a newly recorded spot is reached in this short glide instead of a jump.
const GLIDE: i64 = 280;

/// People speed up and slow down; they don't move like a ruler.
fn ease(k: f64) -> f64 {
    k * k * (3.0 - 2.0 * k)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<f64>,
    pub alive: bool,
    /// Nothing recorded before or after to move from or to: the nearest known spot.
    pub estimated: bool,
    /// In "exact": how long ago this spot was recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age: Option<i64>,
}

/// Every moment of a round with recorded positions, in order.
pub fn snapshots(r: &ReplayRound) -> Vec<(i64, &Spots)> {
    let spikes = [&r.plant, &r.defuse].into_iter().flatten().filter(|s| !s.positions.is_empty()).map(|s| (s.t, &s.positions));
    let mut out: Vec<(i64, &Spots)> = r.kills.iter().map(|k| (k.t, &k.positions)).chain(spikes).collect();
    out.sort_by_key(|s| s.0);
    out
}

/// Where a player is at `t`; none when nothing is known. `exact` never puts anybody where Riot didn't record them: they
/// stay on their last spot, and aren't there before their first one. Otherwise they slide between the spots, a guess.
pub fn frame_at(r: &ReplayRound, snaps: &[(i64, &Spots)], who: &str, t: i64, exact: bool) -> Option<Frame> {
    let death = r.kills.iter().find(|k| k.victim == who);
    let fell = death.and_then(|d| d.victim_at.or_else(|| d.positions.get(who).copied()));
    if death.is_some_and(|d| t >= d.t) {
        return fell.map(|s| Frame { x: s.x, y: s.y, view: s.view, alive: false, estimated: false, age: None });
    }
    let (mut prev, mut before, mut after) = (None::<Spot>, None::<(i64, Spot)>, None::<(i64, Spot)>);
    for (at, spots) in snaps {
        let Some(s) = spots.get(who) else { continue };
        if *at > t {
            after = Some((*at, *s));
            break;
        }
        prev = before.map(|b| b.1);
        before = Some((*at, *s));
    }
    let between = |a: Spot, b: Spot, k: f64| (a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k);
    let here = |(x, y): (f64, f64), view, estimated, age| Some(Frame { x, y, view, alive: true, estimated, age });
    if exact {
        let (at, a) = before?;
        let age = t - at;
        let from = prev.filter(|_| age < GLIDE);
        return here(from.map_or((a.x, a.y), |p| between(p, a, ease(age as f64 / GLIDE as f64))), a.view, false, Some(age));
    }
    if let (Some(d), Some(s)) = (death, fell)
        && d.t > t
        && after.is_none_or(|a| d.t < a.0)
    {
        after = Some((d.t, s));
    }
    match (before, after) {
        (Some((ta, a)), Some((tb, b))) if tb > ta => here(between(a, b, ease((t - ta) as f64 / (tb - ta) as f64)), b.view.or(a.view), false, None),
        (a, b) => {
            let (_, s) = a.or(b)?;
            here((s.x, s.y), s.view, a.is_none() || b.is_none(), None)
        }
    }
}

// ---------- what to skip to ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Kill,
    Death,
    Assist,
    Trade,
    Multikill,
    Ace,
    Plant,
    Defuse,
    Clutch,
    /// These two are only in a local replay file.
    Ult,
    Explode,
    Util,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    pub round: i64,
    pub t: i64,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    pub label: String,
}

/// With `focus` that player's moments; without it every kill and what decided rounds.
pub fn events(d: &Replay, focus: Option<&str>, name: &dyn Fn(Option<&str>) -> String) -> Vec<Event> {
    let mut out = Vec::new();
    for r in &d.rounds {
        let mut say = |t: i64, kind: Kind, player: Option<&str>, label: String| out.push(Event { round: r.n, t, kind, player: player.map(str::to_owned), label });
        for k in &r.kills {
            let (killer, victim) = (k.killer.as_deref(), Some(k.victim.as_str()));
            if killer.is_some() && focus.is_none_or(|f| killer == Some(f)) {
                let (who, whom) = (name(killer), name(victim));
                say(k.t, Kind::Kill, killer, format!("{who} killed {whom}"));
                if let Some(s) = util_slot(k) {
                    say(k.t, Kind::Util, killer, format!("{who} killed {whom} with {}", if s == 3 { "their ult" } else { "utility" }));
                }
                if k.trade {
                    say(k.t, Kind::Trade, killer, format!("{who} traded {whom}"));
                }
                let total = r.kills.iter().filter(|x| x.killer == k.killer).count();
                if k.streak >= 3 && k.streak == total {
                    let ace = k.streak >= 5;
                    say(k.t, if ace { Kind::Ace } else { Kind::Multikill }, killer, format!("{who} {}", if ace { "ace".into() } else { format!("{}K", k.streak) }));
                }
            }
            if let Some(f) = focus {
                if k.victim == f {
                    say(k.t, Kind::Death, focus, format!("{} died to {}", name(focus), name(killer)));
                }
                if k.assistants.iter().any(|a| a == f) {
                    say(k.t, Kind::Assist, focus, format!("{} assisted on {}", name(focus), name(victim)));
                }
            }
        }
        let mine = |s: &&Spike| focus.is_none_or(|f| s.player.as_deref() == Some(f));
        if let Some(p) = r.plant.as_ref().filter(mine) {
            say(p.t, Kind::Plant, p.player.as_deref(), format!("Plant{}", p.site.as_ref().map_or(String::new(), |s| format!(" on {s}"))));
        }
        if let Some(p) = r.defuse.as_ref().filter(mine) {
            say(p.t, Kind::Defuse, p.player.as_deref(), "Defuse".into());
        }
        if let Some((who, t, against)) = clutch(r, &d.players).filter(|c| focus.is_none_or(|f| c.0 == f)) {
            say(t, Kind::Clutch, Some(who), format!("{} 1v{against}", name(Some(who))));
        }
    }
    out.sort_by_key(|e| (e.round, e.t));
    out
}

/// The winners' last player alive, from when they stood against two or more: (who, when, against how many).
fn clutch<'a>(r: &ReplayRound, players: &'a [ReplayPlayer]) -> Option<(&'a str, i64, usize)> {
    let winner = r.winning_team.as_ref()?;
    let mut dead = HashSet::new();
    r.kills.iter().find_map(|k| {
        dead.insert(&k.victim);
        let (mine, theirs): (Vec<&ReplayPlayer>, Vec<&ReplayPlayer>) = players.iter().filter(|p| !dead.contains(&p.puuid)).partition(|p| p.team_id == *winner);
        (mine.len() == 1 && theirs.len() >= 2).then(|| (mine[0].puuid.as_str(), k.t, theirs.len()))
    })
}
