//! What the Live screen is made of, from Riot's raw answers: `shared/{phase,side,queues,party,pregameRoster}.ts`, the
//! rank parsing of `shared/stats.ts`, and the view building of `core/loop.ts`. Pure. Missing fields fall back.

use crate::dates::parse_time;
use crate::matches::{Outcome, Summary};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite())
}
fn whole(v: &Value) -> i64 {
    number(v).unwrap_or(0.0) as i64
}

// ---------- queues and sides ----------

pub fn queue_name(id: &str) -> String {
    match id.to_lowercase().as_str() {
        "competitive" => "Competitive",
        "unrated" => "Unrated",
        "swiftplay" => "Swiftplay",
        "spikerush" => "Spike Rush",
        "deathmatch" => "Deathmatch",
        "hurm" => "Team Deathmatch",
        "ggteam" => "Escalation",
        "onefa" => "Replication",
        "premier" => "Premier",
        "newmap" => "New Map",
        "snowball" => "Snowball Fight",
        "" => "Custom",
        _ => return readable(id),
    }
    .into()
}

/// "skirmish2v2" -> "Skirmish 2v2".
fn readable(id: &str) -> String {
    let c: Vec<char> = id.replace(['_', '-'], " ").chars().collect();
    let mut out = String::new();
    for (i, x) in c.iter().enumerate() {
        let before = i.checked_sub(1).map(|p| c[p]);
        let versus = x.is_ascii_digit() && c[i..].iter().skip_while(|d| d.is_ascii_digit()).take(1).eq(&['v']);
        if before.is_some_and(|b| (b.is_ascii_lowercase() && x.is_ascii_uppercase()) || (b.is_ascii_alphabetic() && b != 'v' && versus)) {
            out.push(' ');
        }
        out.push(if i == 0 { x.to_ascii_uppercase() } else { *x });
    }
    out.trim().into()
}

pub fn queue_tag(id: Option<&str>) -> String {
    let Some(id) = id else { return "—".into() };
    let q = id.to_lowercase();
    match q.as_str() {
        "competitive" => "COMP",
        "unrated" => "UNR",
        "swiftplay" => "SWIFT",
        "spikerush" => "SPIKE",
        "deathmatch" => "DM",
        "hurm" => "TDM",
        "ggteam" => "ESC",
        "onefa" => "REPL",
        "snowball" => "SNOW",
        "premier" => "PREM",
        "newmap" => "NEW",
        "skirmish2v2" | "skirmish" => "SKRM",
        "" => "CUSTOM",
        _ => return q.chars().take(6).collect::<String>().to_uppercase(),
    }
    .into()
}

/// "/Game/GameModes/Bomb/BombGameMode.BombGameMode_C" -> "Standard".
pub fn mode_name(mode: &str) -> String {
    if mode.is_empty() {
        return "Unknown".into();
    }
    let raw = mode.split_once("GameModes/").and_then(|(_, r)| r.split_once('/')).map_or(mode, |(m, _)| m);
    match raw {
        "Bomb" => "Standard",
        "QuickBomb" => "Spike Rush",
        "GunGame" => "Escalation",
        "OneForAll" => "Replication",
        "HURM" => "Team Deathmatch",
        "SnowballFight" => "Snowball Fight",
        "NewPlayerExperience" => "Tutorial",
        m => m,
    }
    .into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartSide {
    Attack,
    Defense,
}

/// Red attacks first, Blue defends first. `None` for modes without a spike, custom games and unknown teams.
pub fn start_side(team: &str, queue: &str, mode: &str) -> Option<StartSide> {
    let mode = mode.to_lowercase();
    let spike = matches!(queue.trim().to_lowercase().as_str(), "competitive" | "unrated" | "premier" | "swiftplay" | "spikerush");
    let other = ["deathmatch", "hurm", "gungame", "oneforall", "snowballfight", "newplayerexperience", "shootingrange"].iter().any(|m| mode.contains(m));
    match team.trim().to_lowercase().as_str() {
        _ if !spike || other => None,
        "red" => Some(StartSide::Attack),
        "blue" => Some(StartSide::Defense),
        _ => None,
    }
}

/// Only competitive was checked against real matches.
pub fn is_side_verified(queue: &str) -> bool {
    queue.trim().eq_ignore_ascii_case("competitive")
}

// ---------- phase ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Closed,
    Menus,
    Queue,
    AgentSelect,
    InGame,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Closed => "Valorant closed",
            Self::Menus => "In menus",
            Self::Queue => "In queue",
            Self::AgentSelect => "Agent select",
            Self::InGame => "In game",
        }
    }

    /// Before the next look. Queue and agent select have their own second, whatever the setting is.
    pub fn delay_ms(self, poll: u64) -> u64 {
        match self {
            Self::Closed => poll.max(3000),
            Self::Queue | Self::AgentSelect => 1000,
            _ => poll,
        }
    }
}

/// Riot's answers of one look. At most one is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    pub pregame: Option<Value>,
    pub game: Option<Value>,
    pub party: Option<Value>,
    pub at: i64,
}

impl Raw {
    pub fn phase(&self) -> Phase {
        if self.pregame.is_some() {
            Phase::AgentSelect
        } else if self.game.is_some() {
            Phase::InGame
        } else if self.party.as_ref().is_some_and(|p| p["State"] == "MATCHMAKING") {
            Phase::Queue
        } else {
            Phase::Menus
        }
    }

    /// Everyone whose rank and name to look up as soon as they are known.
    pub fn players(&self, me: &str) -> Vec<String> {
        let ids: Vec<String> = match (&self.pregame, &self.game, &self.party) {
            (Some(j), ..) => {
                let ally = ally_team(j, me);
                let (_, enemies) = opponents(j, &ally, me);
                ally.1.iter().chain(&enemies).map(|p| text(&p["Subject"]).to_owned()).collect()
            }
            (_, Some(j), _) => list(&j["Players"]).iter().map(|p| text(&p["Subject"]).to_owned()).collect(),
            (.., Some(j)) if self.phase() == Phase::Queue => list(&j["Members"]).iter().map(|p| text(&p["Subject"]).to_owned()).collect(),
            _ => Vec::new(),
        };
        std::iter::once(me.to_owned()).chain(ids.into_iter().filter(|i| i != me)).filter(|i| !i.is_empty()).collect()
    }
}

// ---------- players ----------

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rank {
    pub tier: i64,
    pub name: String,
    pub icon: Option<String>,
}

/// One entry of `rank-cache.json`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    pub at: i64,
    pub current_tier: i64,
    pub rr: i64,
    pub peak_tier: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_season_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Ranks {
    #[default]
    Loading,
    Error,
    Done {
        current: Option<Rank>,
        rr: i64,
        peak: Option<Rank>,
        act: Option<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub puuid: String,
    pub name: Option<(String, String)>,
    /// Asked for, and Riot gave none.
    pub no_name: bool,
    pub number: usize,
    pub is_me: bool,
    pub team: String,
    pub agent: Option<(String, Option<String>)>,
    /// "", "selected", "locked"; `None` in a match.
    pub picking: Option<String>,
    /// The rank in the roster, until the full one is there.
    pub tier: Option<Rank>,
    pub level: Option<i64>,
    pub ranks: Ranks,
    /// Which party of its team (0 = A), and how many are in it.
    pub party: Option<(usize, usize)>,
    /// Newest first; more may be on their way until `past_done`.
    pub past: Vec<Past>,
    pub past_done: bool,
}

impl Row {
    /// The act's rank, or the lobby's until it arrives. Never a peak in its place.
    pub fn rank(&self) -> Option<&Rank> {
        match &self.ranks {
            Ranks::Done { current, .. } => current.as_ref(),
            _ => self.tier.as_ref().filter(|r| r.tier > 2),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapInfo {
    pub name: String,
    pub splash: Option<String>,
    /// The wide little picture of map lists.
    pub list_icon: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentSelect {
    pub id: String,
    pub map: Option<MapInfo>,
    pub mode: String,
    pub queue: String,
    pub ends_at: Option<i64>,
    pub team: String,
    pub allies: Vec<Row>,
    pub enemies: Vec<Row>,
    pub enemy_size: usize,
    pub enemy_locked: usize,
    pub side: Option<StartSide>,
    pub side_verified: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Game {
    pub id: String,
    pub map: Option<MapInfo>,
    pub mode: String,
    pub queue: String,
    /// Everyone for themselves: no sides to split.
    pub ffa: bool,
    pub mine: Vec<Row>,
    pub theirs: Vec<Row>,
    /// Still on the loading screen, if your presence says.
    pub loading: Option<bool>,
    /// Rounds on the scoreboard, from your presence.
    pub rounds: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    pub name: String,
    pub since: Option<i64>,
    /// 0 to 1: how much less RR this party earns and loses.
    pub penalty: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Live {
    #[default]
    Closed,
    Menus,
    Queue(Queue),
    AgentSelect(Box<AgentSelect>),
    InGame(Box<Game>),
}

impl Live {
    pub fn phase(&self) -> Phase {
        match self {
            Self::Closed => Phase::Closed,
            Self::Menus => Phase::Menus,
            Self::Queue(_) => Phase::Queue,
            Self::AgentSelect(_) => Phase::AgentSelect,
            Self::InGame(_) => Phase::InGame,
        }
    }
}

/// What the ids mean, from `browse.json`.
#[derive(Clone, Debug, Default)]
pub struct Names {
    agents: HashMap<String, (String, Option<String>)>,
    maps: HashMap<String, MapInfo>,
    ranks: HashMap<i64, Rank>,
    seasons: Vec<Season>,
}

#[derive(Clone, Debug)]
struct Season {
    id: String,
    name: String,
    parent: String,
    /// Acts only.
    span: Option<(i64, i64)>,
}

impl Names {
    pub fn read(browse: &Value) -> Self {
        let own = |v: &Value| v.as_str().map(str::to_owned);
        Self {
            agents: list(&browse["agents"]).iter().map(|a| (text(&a["id"]).into(), (text(&a["name"]).into(), own(&a["icon"])))).collect(),
            maps: list(&browse["maps"])
                .iter()
                .map(|m| {
                    (
                        text(&m["id"]).into(),
                        MapInfo {
                            name: text(&m["name"]).into(),
                            splash: own(&m["splash"]),
                            list_icon: m["uuid"].as_str().map(|u| format!("https://media.valorant-api.com/maps/{u}/listviewicon.png")),
                        },
                    )
                })
                .collect(),
            ranks: list(&browse["ranks"]).iter().map(|r| (whole(&r["tier"]), Rank { tier: whole(&r["tier"]), name: text(&r["name"]).into(), icon: own(&r["icon"]) })).collect(),
            seasons: list(&browse["seasons"])
                .iter()
                .map(|s| Season {
                    id: text(&s["id"]).into(),
                    name: text(&s["name"]).into(),
                    parent: text(&s["parentId"]).into(),
                    span: (s["type"] == "Act").then(|| parse_time(text(&s["start"])).zip(parse_time(text(&s["end"])))).flatten(),
                })
                .collect(),
        }
    }

    pub fn agent(&self, id: &Value) -> Option<(String, Option<String>)> {
        let id = id.as_str().filter(|s| !s.is_empty())?;
        Some(self.agents.get(&id.to_lowercase()).cloned().unwrap_or(("Unknown".into(), None)))
    }

    /// The picture of the agent with this name.
    pub fn agent_called(&self, name: &str) -> Option<String> {
        self.agents.values().find(|a| a.0 == name).and_then(|a| a.1.clone())
    }

    pub fn map(&self, url: &str) -> Option<MapInfo> {
        // Riot moves maps between folders: the last part of the address is the map's own. One newer than the list is
        // called by that, "Skirmish_D" as "Skirmish D".
        let own = |u: &str| u.rsplit('/').find(|p| !p.is_empty()).map(str::to_lowercase);
        let moved = || own(url).and_then(|n| self.maps.iter().find(|m| own(m.0).as_ref() == Some(&n)).map(|m| m.1.clone()));
        let last = || url.rsplit('/').find(|p| !p.is_empty()).map(|n| MapInfo { name: n.replace('_', " "), ..Default::default() });
        self.maps.get(url).cloned().or_else(moved).or_else(last)
    }

    pub fn rank(&self, tier: i64) -> Option<Rank> {
        self.ranks.get(&tier).cloned().or_else(|| (tier > 0).then(|| Rank { tier, name: format!("Tier {tier}"), icon: None }))
    }

    pub fn act(&self, now: i64) -> Option<(&str, i64)> {
        self.seasons.iter().find_map(|s| s.span.filter(|(a, b)| *a <= now && now < *b).map(|x| (s.id.as_str(), x.0)))
    }

    /// The act now: its id, start and end.
    pub fn act_span(&self, now: i64) -> Option<(&str, i64, i64)> {
        self.seasons.iter().find_map(|s| s.span.filter(|(a, b)| *a <= now && now < *b).map(|(a, b)| (s.id.as_str(), a, b)))
    }

    /// "Episode 9 Act III".
    pub fn act_label(&self, id: &str) -> Option<String> {
        let act = self.seasons.iter().find(|s| s.id == id && !s.name.is_empty())?;
        let parent = self.seasons.iter().find(|s| s.id == act.parent).map_or("", |p| p.name.as_str());
        let raw = format!("{parent} {}", act.name).replace("//", " ").replace(':', " ").to_lowercase();
        let mut out: Vec<String> = Vec::new();
        for w in raw.split_whitespace() {
            let roman = out.last().is_some_and(|b| b == "Act") && w.chars().all(|c| "ivx".contains(c));
            let first = w.chars().next().map_or(0, char::len_utf8);
            out.push(if roman { w.to_uppercase() } else { w[..first].to_uppercase() + &w[first..] });
        }
        Some(out.join(" "))
    }

    /// Riot's MMR answer: this act's rank, and the best of any act (its final tier, or one games were won at).
    pub fn ranks(&self, mmr: &Value, now: i64) -> Ranks {
        self.show(&self.standing(mmr, now))
    }

    /// The same as numbers and ids, which is what is saved.
    pub fn standing(&self, mmr: &Value, now: i64) -> Standing {
        let (act, empty) = (self.act(now).map(|a| a.0), serde_json::Map::new());
        let seasons = mmr["QueueSkills"]["competitive"]["SeasonalInfoBySeasonID"].as_object().unwrap_or(&empty);
        let id_of = |k: &str, s: &Value| s["SeasonID"].as_str().unwrap_or(k).to_lowercase();
        let (mut peak, mut peak_act) = (0, None);
        for (k, s) in seasons {
            let won = s["WinsByTier"].as_object().into_iter().flatten().filter(|(_, n)| whole(n) > 0).filter_map(|(t, _)| t.parse().ok()).max().unwrap_or(0);
            let t = whole(&s["CompetitiveTier"]).max(won);
            if t > peak {
                (peak, peak_act) = (t, Some(id_of(k, s)));
            }
        }
        let latest = &mmr["LatestCompetitiveUpdate"];
        let this = act.and_then(|a| seasons.iter().find(|(k, s)| id_of(k, s) == a)).map(|x| x.1);
        let (mut tier, mut rr) = match this {
            Some(s) => (whole(&s["CompetitiveTier"]), whole(&s["RankedRating"])),
            None if act.is_none_or(|a| text(&latest["SeasonID"]).eq_ignore_ascii_case(a)) => (whole(&latest["TierAfterUpdate"]), whole(&latest["RankedRatingAfterUpdate"])),
            None => (0, 0),
        };
        if tier <= 2 {
            (tier, rr) = (0, 0);
        }
        // Some answers hold only the latest match.
        let last = whole(&latest["TierAfterUpdate"]);
        if last > peak {
            (peak, peak_act) = (last, latest["SeasonID"].as_str().map(str::to_lowercase));
        }
        Standing { at: now, current_tier: tier, rr, peak_tier: peak, peak_season_id: peak_act }
    }

    /// A standing with the names and icons known now.
    pub fn show(&self, s: &Standing) -> Ranks {
        let known = |t: i64| if t > 2 { self.rank(t) } else { None };
        let act = s.peak_season_id.as_deref().filter(|_| s.peak_tier > 2).and_then(|a| self.act_label(a));
        Ranks::Done { current: known(s.current_tier), rr: s.rr, peak: known(s.peak_tier), act }
    }
}

// ---------- rosters ----------

type Team = (String, Vec<Value>);

/// Two copies of one player: the first wins, but a tier or a privacy flag only one of them has is kept.
fn add(to: &mut Vec<Value>, p: &Value) {
    let Some(old) = to.iter_mut().find(|x| x["Subject"] == p["Subject"]) else { return to.push(p.clone()) };
    let tier = if whole(&old["CompetitiveTier"]) > 2 { old["CompetitiveTier"].clone() } else { p["CompetitiveTier"].clone() };
    if let (Some(o), Some(new)) = (old.as_object_mut(), p.as_object()) {
        for (k, v) in new {
            o.entry(k.clone()).or_insert_with(|| v.clone());
        }
        o.insert("CompetitiveTier".into(), tier);
        if let (Some(i), Some(n)) = (o.get_mut("PlayerIdentity").and_then(Value::as_object_mut), new.get("PlayerIdentity").and_then(Value::as_object)) {
            for (k, v) in n {
                i.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
}

fn has_id(p: &&Value) -> bool {
    !text(&p["Subject"]).trim().is_empty()
}

/// Your team in agent select: Riot lists it in `AllyTeam`, in `Teams`, or in both, each sometimes partly.
fn ally_team(j: &Value, me: &str) -> Team {
    let direct = &j["AllyTeam"];
    let teams = list(&j["Teams"]);
    let mine = teams
        .iter()
        .find(|t| list(&t["Players"]).iter().any(|p| p["Subject"] == me))
        .or_else(|| teams.iter().find(|t| !text(&direct["TeamID"]).is_empty() && t["TeamID"] == direct["TeamID"]))
        .unwrap_or(&Value::Null);
    let (a, b) = (text(&mine["TeamID"]), text(&direct["TeamID"]));
    let mut players = Vec::new();
    for t in [(a.is_empty() || b.is_empty() || a == b).then_some(direct), Some(mine)].into_iter().flatten() {
        list(&t["Players"]).iter().filter(has_id).for_each(|p| add(&mut players, p));
    }
    (if a.is_empty() { b } else { a }.into(), players)
}

/// Only from this answer: opponents are never carried over from another lobby.
fn opponents(j: &Value, ally: &Team, me: &str) -> Team {
    let direct = &j["EnemyTeam"];
    let side = ally.0.as_str();
    let id = match side {
        "Red" => "Blue",
        "Blue" => "Red",
        _ => Some(text(&direct["TeamID"])).filter(|t| *t != side).unwrap_or_default(),
    };
    let teams = list(&j["Teams"]);
    let ours: HashSet<&str> = std::iter::once(me)
        .chain(ally.1.iter().map(|p| text(&p["Subject"])))
        .chain(teams.iter().filter(|t| !side.is_empty() && t["TeamID"] == side).flat_map(|t| list(&t["Players"])).map(|p| text(&p["Subject"])))
        .collect();
    let mut players = Vec::new();
    for t in std::iter::once(direct).chain(teams.iter().filter(|t| !id.is_empty() && t["TeamID"] == id)) {
        let other = text(&t["TeamID"]);
        if other.is_empty() || other == id {
            list(&t["Players"]).iter().filter(has_id).filter(|p| !ours.contains(text(&p["Subject"]))).for_each(|p| add(&mut players, p));
        }
    }
    (id.into(), players)
}

/// A Valorant chat presence's party id: (player, party).
pub fn party_of(presence: &Value, decode: impl Fn(&str) -> Option<Vec<u8>>) -> Option<(String, String)> {
    let who = presence["puuid"].as_str().filter(|_| presence["product"] == "valorant")?;
    let v: Value = serde_json::from_slice(&decode(presence["private"].as_str()?)?).ok()?;
    let id = v["partyId"].as_str().or(v["partyPresenceData"]["partyId"].as_str()).filter(|p| !p.is_empty())?;
    Some((who.into(), id.into()))
}

/// Your own presence during a match: still loading (if it says), and rounds played.
pub fn progress_of(presence: &Value, decode: impl Fn(&str) -> Option<Vec<u8>>) -> Option<(Option<bool>, i64)> {
    let v: Value = serde_json::from_slice(&decode(presence["private"].as_str()?)?).ok()?;
    let score = |k: &str| number(&v["partyPresenceData"][k]).or_else(|| number(&v[k])).unwrap_or(0.0) as i64;
    Some((crate::overlay::presence_loading(&v), score("partyOwnerMatchScoreAllyTeam") + score("partyOwnerMatchScoreEnemyTeam")))
}

/// Parties of two or more on one team, lettered per team in row order.
fn mark_parties(rows: &mut [Row], parties: &HashMap<String, String>) {
    let mut groups: Vec<(String, &String, Vec<usize>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let Some(p) = parties.get(&r.puuid) else { continue };
        match groups.iter_mut().find(|g| g.0 == r.team && g.1 == p) {
            Some(g) => g.2.push(i),
            None => groups.push((r.team.clone(), p, vec![i])),
        }
    }
    let mut letters: HashMap<String, usize> = HashMap::new();
    for (team, _, who) in groups.into_iter().filter(|g| g.2.len() > 1) {
        let n = letters.entry(team).or_default();
        for i in &who {
            rows[*i].party = Some((*n, who.len()));
        }
        *n += 1;
    }
}

// ---------- matches played ----------

/// One player's line in a match that is over, with what its ids mean.
#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    pub line: Summary,
    pub agent: Option<(String, Option<String>)>,
    pub map: String,
    pub queue: String,
}

impl Past {
    pub fn of(line: &Summary, names: &Names) -> Self {
        Self {
            agent: line.character_id.as_ref().and_then(|c| names.agent(&Value::String(c.clone()))),
            map: line.map_id.as_deref().and_then(|m| names.map(m)).map_or("Unknown".into(), |m| m.name),
            queue: queue_tag(line.queue_id.as_deref()),
            line: line.clone(),
        }
    }
}

/// SV Score (`shared/score.ts`): SexyVal's own 0 to 1000, not Tracker's. Each stat is placed between an ordinary low and
/// a high, then weighed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    pub score: i64,
    pub matches: usize,
    pub acs: f64,
    pub kd: f64,
    pub adr: f64,
    pub hs: f64,
    pub first_kills: f64,
    pub won: usize,
    pub lost: usize,
}

/// `None` with fewer than three matches that have round data.
pub fn sv_score<'a>(past: impl IntoIterator<Item = &'a Summary>) -> Option<Score> {
    let used: Vec<&Summary> = past.into_iter().filter(|m| m.rounds > 0 && m.adr.is_some() && m.first_bloods.is_some()).collect();
    if used.len() < 3 {
        return None;
    }
    let n = |m: &Summary| m.rounds as f64;
    let rounds: f64 = used.iter().map(|m| n(m)).sum();
    let (kills, deaths) = used.iter().fold((0, 0), |a, m| (a.0 + m.kills, a.1 + m.deaths));
    let count = |o| used.iter().filter(|m| m.result == o).count();
    let (won, lost) = (count(Outcome::Won), count(Outcome::Lost));
    let hits = used.iter().filter_map(|m| Some((n(m), m.hs_pct?))).fold((0.0, 0.0), |a, h| (a.0 + h.0, a.1 + h.0 * h.1));
    let acs = used.iter().map(|m| m.acs as f64 * n(m)).sum::<f64>() / rounds;
    let kd = if deaths > 0 { kills as f64 / deaths as f64 } else { kills as f64 };
    let adr = used.iter().map(|m| m.adr.unwrap_or(0.0) * n(m)).sum::<f64>() / rounds;
    let hs = if hits.0 > 0.0 { hits.1 / hits.0 } else { 0.0 };
    let first_kills = used.iter().filter_map(|m| m.first_bloods).sum::<f64>() / rounds;
    let win_rate = if won + lost > 0 { won as f64 / (won + lost) as f64 } else { 0.5 };
    let part = |v: f64, lo: f64, hi: f64| ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    let blend =
        0.3 * part(acs, 130.0, 300.0) + 0.2 * part(kd, 0.6, 1.6) + 0.15 * part(adr, 90.0, 180.0) + 0.1 * part(hs, 10.0, 35.0) + 0.1 * part(first_kills, 0.04, 0.2) + 0.15 * part(win_rate, 0.3, 0.7);
    Some(Score { score: (blend * 1000.0).round() as i64, matches: used.len(), acs, kd, adr, hs, first_kills, won, lost })
}

/// The mean ≈ Tracker Score, over the matches that have one.
pub fn tracker_estimate<'a>(past: impl IntoIterator<Item = &'a Summary>) -> Option<i64> {
    let l: Vec<f64> = past.into_iter().filter_map(|m| m.trs).collect();
    (!l.is_empty()).then(|| (l.iter().sum::<f64>() / l.len() as f64).round() as i64)
}

/// The tracker.gg page of a Riot ID. Only ever opened in the browser.
pub fn tracker_url(name: &str, tag: &str) -> Option<String> {
    let (n, t) = (name.trim(), tag.trim());
    if n.is_empty() || t.is_empty() || n.chars().count() > 32 || t.chars().count() > 16 || n.contains('#') || t.contains('#') {
        return None;
    }
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b);
    let id: String = format!("{n}#{t}").bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Some(format!("https://tracker.gg/valorant/profile/riot/{id}/overview"))
}

/// The newest matches in a history answer.
pub fn newest(history: &Value, n: usize) -> Vec<String> {
    let mut l: Vec<_> = list(&history["History"]).iter().filter_map(|h| Some((whole(&h["GameStartTime"]), h["MatchID"].as_str()?))).collect();
    l.sort_by_key(|h| std::cmp::Reverse(h.0));
    let mut out: Vec<String> = Vec::new();
    for (_, id) in l {
        if out.len() < n && !out.iter().any(|x| x == id) {
            out.push(id.into());
        }
    }
    out
}

/// Won, lost, K/D and ACS over these matches.
pub fn form(past: &[Past]) -> (usize, usize, f64, i64) {
    let n = |o| past.iter().filter(|p| p.line.result == o).count();
    let (kills, deaths) = past.iter().fold((0, 0), |a, p| (a.0 + p.line.kills, a.1 + p.line.deaths));
    let acs: Vec<i64> = past.iter().map(|p| p.line.acs).filter(|a| *a > 0).collect();
    (
        n(Outcome::Won),
        n(Outcome::Lost),
        if deaths > 0 { kills as f64 / deaths as f64 } else { kills as f64 },
        if acs.is_empty() { 0 } else { (acs.iter().sum::<i64>() as f64 / acs.len() as f64).round() as i64 },
    )
}

/// The most-played agents in these matches, up to three, with how many games.
pub fn mains(past: &[Past]) -> Vec<(String, Option<String>, usize)> {
    let mut out: Vec<(String, Option<String>, usize)> = Vec::new();
    for (name, icon) in past.iter().filter_map(|p| p.agent.clone()) {
        match out.iter_mut().find(|m| m.0 == name) {
            Some(m) => m.2 += 1,
            None => out.push((name, icon, 1)),
        }
    }
    out.sort_by_key(|m| std::cmp::Reverse(m.2));
    out.truncate(3);
    out
}

/// What was looked up about the players so far.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub names: HashMap<String, (String, String)>,
    pub no_name: HashSet<String>,
    pub ranks: HashMap<String, Ranks>,
    pub parties: HashMap<String, String>,
    /// Your own presence: on the loading screen, and rounds played.
    pub loading: Option<bool>,
    pub rounds: i64,
    /// Everyone's newest match ids; empty: Riot has none, or didn't say.
    pub history: HashMap<String, Vec<String>>,
    /// `None`: Riot no longer has it.
    pub matches: HashMap<String, Option<Arc<Vec<(String, Summary)>>>>,
}

/// The people of about three lobbies.
const REMEMBERED: usize = 30;

impl Known {
    /// Once many people are remembered, only these stay, with their matches. The rest is on the disk, should they come
    /// back: ten strangers' last fifty matches are several hundred KB, and an evening has many lobbies.
    pub fn tidy(&mut self, stay: &[String]) {
        if self.history.len() <= REMEMBERED {
            return;
        }
        self.history.retain(|p, _| stay.contains(p));
        let used: HashSet<String> = self.history.values().flatten().cloned().collect();
        self.matches.retain(|id, _| used.contains(id));
    }

    fn fill(&self, r: &mut Row, names: &Names) {
        r.name = self.names.get(&r.puuid).cloned();
        r.no_name = self.no_name.contains(&r.puuid);
        r.ranks = self.ranks.get(&r.puuid).cloned().unwrap_or_default();
        let ids = self.history.get(&r.puuid);
        r.past = ids.into_iter().flatten().filter_map(|i| self.matches.get(i)?.as_ref()?.iter().find(|s| s.0 == r.puuid)).map(|s| Past::of(&s.1, names)).collect();
        r.past_done = ids.is_some_and(|l| l.iter().all(|i| self.matches.contains_key(i)));
    }

    /// You, in the menus.
    pub fn me(&self, me: &str, names: &Names) -> Row {
        let mut r = Row { puuid: me.into(), is_me: true, ..Default::default() };
        self.fill(&mut r, names);
        r
    }
}

pub fn view(raw: &Raw, me: &str, names: &Names, known: &Known) -> Live {
    let row = |p: &Value, i: usize, team: &str, tier: &Value, picking: bool| {
        let id = text(&p["Subject"]).to_owned();
        let mut r = Row {
            number: i + 1,
            is_me: id == me,
            team: team.into(),
            agent: names.agent(&p["CharacterID"]),
            picking: picking.then(|| text(&p["CharacterSelectionState"]).to_owned()),
            tier: names.rank(whole(tier)),
            level: number(&p["PlayerIdentity"]["AccountLevel"]).map(|n| n as i64).filter(|n| *n > 0),
            puuid: id,
            ..Default::default()
        };
        known.fill(&mut r, names);
        r
    };
    if let Some(j) = &raw.pregame {
        let ally = ally_team(j, me);
        let enemy = opponents(j, &ally, me);
        let rows = |t: &Team| {
            let mut r: Vec<Row> = t.1.iter().enumerate().map(|(i, p)| row(p, i, &t.0, &p["CompetitiveTier"], true)).collect();
            mark_parties(&mut r, &known.parties);
            r
        };
        let (queue, mode) = (text(&j["QueueID"]), text(&j["Mode"]));
        let size = number(&j["EnemyTeamSize"]).map_or(if enemy.1.is_empty() { 5 } else { enemy.1.len() }, |n| n as usize);
        return Live::AgentSelect(Box::new(AgentSelect {
            id: text(&j["ID"]).into(),
            map: names.map(text(&j["MapID"])),
            mode: mode_name(mode),
            queue: queue_tag(j["QueueID"].as_str()),
            ends_at: number(&j["PhaseTimeRemainingNS"]).map(|ns| raw.at + (ns / 1e6) as i64),
            side: start_side(&ally.0, queue, mode),
            side_verified: is_side_verified(queue),
            allies: rows(&ally),
            enemy_size: size.max(enemy.1.len()),
            enemy_locked: whole(&j["EnemyTeamLockCount"]).max(0) as usize,
            enemies: rows(&enemy),
            team: ally.0,
        }));
    }
    if let Some(j) = &raw.game {
        let mut rows: Vec<Row> = list(&j["Players"]).iter().enumerate().map(|(i, p)| row(p, i, text(&p["TeamID"]), &p["SeasonalBadgeInfo"]["Rank"], false)).collect();
        mark_parties(&mut rows, &known.parties);
        let team = rows.iter().find(|r| r.is_me).map(|r| r.team.clone()).unwrap_or_default();
        let mode = text(&j["ModeID"]);
        let one_team = rows.iter().map(|r| &r.team).collect::<HashSet<_>>().len() == 1;
        let queue = j["MatchmakingData"]["QueueID"].as_str().or(j["QueueID"].as_str());
        // "HURM" is team deathmatch; its path holds no "Deathmatch".
        let ffa = mode.to_lowercase().contains("deathmatch") || (rows.len() > 10 && one_team);
        let (mine, theirs) = rows.into_iter().partition(|r| r.team == team);
        return Live::InGame(Box::new(Game {
            id: text(&j["MatchID"]).into(),
            map: names.map(text(&j["MapID"])),
            mode: mode_name(mode),
            queue: queue_tag(queue),
            ffa,
            mine,
            theirs,
            loading: known.loading,
            rounds: known.rounds,
        }));
    }
    match &raw.party {
        Some(p) if raw.phase() == Phase::Queue => {
            let m = &p["MatchmakingData"];
            Live::Queue(Queue {
                name: queue_name(text(&m["QueueID"])),
                // Year 1 stands for "not queued".
                since: parse_time(text(&p["QueueEntryTime"])).filter(|t| *t > 1_262_304_000_000),
                penalty: number(&m["SkillDisparityRRPenalty"]).map(|v| if v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0)).filter(|v| *v > 0.0),
            })
        }
        _ => Live::Menus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_acts_name_may_hold_any_letter() {
        let n = Names::read(&json!({ "seasons": [{ "id": "a", "name": "ACT – été III", "type": "Act" }] }));
        assert_eq!(n.act_label("a").unwrap(), "Act – Été Iii");
    }

    #[test]
    fn a_map_in_another_folder_is_still_that_map() {
        let known = MapInfo { name: "Skirmish D".into(), splash: Some("d.png".into()), list_icon: None };
        let n = Names { maps: HashMap::from([("/Game/Maps/Duel/Duel_Platform/Skirmish_D".to_owned(), known.clone())]), ..Default::default() };
        assert_eq!(n.map("/Game/Maps/Skirmish/Skirmish_D"), Some(known));
        assert_eq!((n.map("/Game/Maps/New/New_Map").unwrap().name, n.map("")), ("New Map".into(), None));
    }

    #[test]
    fn an_evening_of_lobbies_does_not_pile_up() {
        let mut k = Known::default();
        for lobby in 0..40 {
            let people: Vec<String> = std::iter::once("me".to_owned()).chain((0..9).map(|i| format!("p{lobby}-{i}"))).collect();
            k.tidy(&people);
            for p in &people {
                let ids: Vec<String> = (0..5).map(|m| format!("{p}-{}", m + if p == "me" { lobby } else { 0 })).collect();
                ids.iter().for_each(|i| _ = k.matches.insert(i.clone(), None));
                k.history.insert(p.clone(), ids);
            }
            assert!(people.iter().all(|p| k.history[p].iter().all(|i| k.matches.contains_key(i))));
            assert!(k.history.len() <= 50 && k.matches.len() <= 260, "{} {}", k.history.len(), k.matches.len());
        }
        assert!(k.history.contains_key("me"));
    }

    fn names() -> Names {
        Names::read(&json!({
            "agents": [{ "id": "jett", "name": "Jett", "icon": "j.png" }],
            "maps": [{ "id": "/Game/Maps/Bonsai/Bonsai", "name": "Split", "splash": "s.png" }],
            "ranks": [{ "tier": 18, "name": "DIAMOND 1", "icon": "d.png" }, { "tier": 21, "name": "ASCENDANT 1" }],
            "seasons": [{ "id": "e9", "name": "EPISODE 9", "type": "" }, { "id": "a1", "name": "ACT III", "type": "Act", "parentId": "e9", "start": "2026-01-01T00:00:00Z", "end": "2026-03-01T00:00:00Z" },
                        { "id": "old", "name": "ACT I", "type": "Act", "parentId": "e9", "start": "2025-01-01T00:00:00Z", "end": "2025-03-01T00:00:00Z" }]
        }))
    }
    fn player(id: &str, tier: i64) -> Value {
        json!({ "Subject": id, "CharacterID": "JETT", "CharacterSelectionState": "locked", "CompetitiveTier": tier, "PlayerIdentity": { "AccountLevel": 9 } })
    }
    fn select(j: Value) -> AgentSelect {
        match view(&Raw { pregame: Some(j), at: 1000, ..Default::default() }, "me", &names(), &Known::default()) {
            Live::AgentSelect(a) => *a,
            v => panic!("{v:?}"),
        }
    }

    #[test]
    fn queues_and_modes_read_like_the_game() {
        assert_eq!(["competitive", "", "skirmish2v2", "someNewMode"].map(queue_name), ["Competitive", "Custom", "Skirmish 2v2", "Some New Mode"]);
        assert_eq!([Some("hurm"), Some(""), Some("something"), None].map(queue_tag), ["TDM", "CUSTOM", "SOMETH", "—"]);
        assert_eq!(["/Game/GameModes/Bomb/BombGameMode.BombGameMode_C", "/Game/GameModes/New/x", ""].map(mode_name), ["Standard", "New", "Unknown"]);
    }

    #[test]
    fn red_attacks_first_and_only_where_there_is_a_spike() {
        assert_eq!(start_side("Red", "competitive", "/Bomb/"), Some(StartSide::Attack));
        assert_eq!(start_side("blue", "Swiftplay", ""), Some(StartSide::Defense));
        assert_eq!([start_side("Red", "hurm", ""), start_side("Red", "", ""), start_side("Neutral", "unrated", ""), start_side("Red", "unrated", "HURM")], [None; 4]);
        assert!(is_side_verified("competitive") && !is_side_verified("unrated"));
    }

    #[test]
    fn agent_select_shows_your_side_and_waits_for_the_opponents() {
        let v = select(json!({ "ID": "m", "MapID": "/Game/Maps/Bonsai/Bonsai", "Mode": "/Game/GameModes/Bomb/x", "QueueID": "competitive", "PhaseTimeRemainingNS": 5_000_000_000_i64,
            "AllyTeam": { "TeamID": "Blue", "Players": [player("me", 18), player("b", 0)] }, "EnemyTeamSize": 5, "EnemyTeamLockCount": 2, "EnemyTeam": null }));
        assert_eq!((v.map.unwrap().name.as_str(), v.mode.as_str(), v.queue.as_str(), v.ends_at), ("Split", "Standard", "COMP", Some(6000)));
        assert_eq!((v.side, v.enemies.len(), v.enemy_size, v.enemy_locked), (Some(StartSide::Defense), 0, 5, 2));
        assert_eq!((v.allies[0].is_me, v.allies[0].rank().unwrap().name.as_str(), v.allies[1].rank()), (true, "DIAMOND 1", None));
        assert_eq!(v.allies[0].agent.as_ref().unwrap().0, "Jett");
    }

    #[test]
    fn partial_copies_of_a_team_are_joined_and_allies_are_never_opponents() {
        let v = select(json!({ "AllyTeam": { "TeamID": "Red", "Players": [player("me", 0)] },
            "Teams": [{ "TeamID": "Red", "Players": [player("me", 18), player("late", 0)] }, { "TeamID": "Blue", "Players": [player("x", 21), player("late", 0)] }],
            "EnemyTeam": { "TeamID": "Blue", "Players": [{ "Subject": "x", "PlayerIdentity": { "Incognito": true } }, { "Subject": "" }] } }));
        assert_eq!(v.allies.iter().map(|r| r.puuid.as_str()).collect::<Vec<_>>(), ["me", "late"]);
        assert_eq!(v.allies[0].tier.as_ref().unwrap().tier, 18);
        assert_eq!((v.enemies.len(), v.enemies[0].tier.as_ref().unwrap().tier, v.enemies[0].level), (1, 21, Some(9)));
    }

    #[test]
    fn a_match_is_split_by_team_with_its_parties() {
        let p = |id: &str, t: &str| json!({ "Subject": id, "TeamID": t });
        let j =
            json!({ "MatchID": "m", "MapID": "/Game/Maps/New/Newer", "ModeID": "/Game/GameModes/Bomb/x", "Players": [p("me", "Red"), p("b", "Red"), p("c", "Red"), p("x", "Blue"), p("y", "Blue")] });
        let parties = [("me", "1"), ("c", "1"), ("b", "2"), ("x", "3"), ("y", "3")].map(|(a, b)| (a.to_owned(), b.to_owned())).into();
        let raw = Raw { game: Some(j), ..Default::default() };
        let Live::InGame(g) = view(&raw, "me", &names(), &Known { parties, ..Default::default() }) else { panic!() };
        assert_eq!((g.map.unwrap().name.as_str(), g.ffa, g.mine.len(), g.theirs.len(), g.queue.as_str()), ("Newer", false, 3, 2, "—"));
        assert_eq!(g.mine.iter().map(|r| r.party).collect::<Vec<_>>(), [Some((0, 2)), None, Some((0, 2))]);
        assert_eq!((g.theirs[0].party, raw.players("me")[0].as_str(), raw.players("me").len()), (Some((0, 2)), "me", 5));
    }

    fn line(id: &str, result: Outcome, acs: i64, kills: i64, deaths: i64, adr: f64, hs: f64, fk: f64) -> Summary {
        Summary {
            match_id: id.into(),
            result,
            acs,
            kills,
            deaths,
            adr: Some(adr),
            hs_pct: Some(hs),
            first_bloods: Some(fk),
            rounds: 20,
            character_id: Some("JETT".into()),
            map_id: Some("/Game/Maps/Bonsai/Bonsai".into()),
            queue_id: Some("competitive".into()),
            trs: Some(500.0),
            ..Default::default()
        }
    }

    #[test]
    fn matches_become_lines_form_and_mains() {
        let one = |id: &str, r| Some(Arc::new(vec![("me".to_owned(), line(id, r, 200, 20, 10, 130.0, 20.0, 2.0))]));
        let known = Known {
            history: [("me".to_owned(), ["w", "gone", "l", "d"].map(str::to_owned).to_vec())].into(),
            matches: [("w", one("w", Outcome::Won)), ("gone", None), ("l", one("l", Outcome::Lost)), ("d", one("d", Outcome::Draw))].into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
            ..Default::default()
        };
        let me = known.me("me", &names());
        assert_eq!(me.past.iter().map(|p| p.line.result).collect::<Vec<_>>(), [Outcome::Won, Outcome::Lost, Outcome::Draw]);
        assert_eq!((me.past_done, me.past[0].map.as_str(), me.past[0].queue.as_str()), (true, "Split", "COMP"));
        assert_eq!((form(&me.past), mains(&me.past)), ((1, 1, 2.0, 200), vec![("Jett".into(), Some("j.png".into()), 3)]));
        assert_eq!(tracker_estimate(me.past.iter().map(|p| &p.line)), Some(500));
        assert!(!Known::default().me("me", &names()).past_done);
        let h = json!({ "History": [{ "MatchID": "old", "GameStartTime": 1 }, { "MatchID": "new", "GameStartTime": 9 }, { "MatchID": "new", "GameStartTime": 9 }] });
        assert_eq!(newest(&h, 5), ["new", "old"]);
    }

    #[test]
    fn sv_score_ranks_players_and_needs_three_matches() {
        let (w, l) = (Outcome::Won, Outcome::Lost);
        let strong = [
            line("", w, 300, 26, 14, 182.0, 34.0, 5.0),
            line("", w, 285, 24, 15, 170.0, 30.0, 4.0),
            line("", l, 310, 27, 13, 190.0, 36.0, 5.0),
            line("", w, 290, 25, 16, 175.0, 31.0, 4.0),
            line("", w, 295, 24, 14, 178.0, 33.0, 4.0),
        ];
        let average = [
            line("", w, 200, 15, 15, 135.0, 20.0, 2.0),
            line("", l, 200, 15, 15, 135.0, 20.0, 2.0),
            line("", w, 210, 16, 15, 135.0, 20.0, 2.0),
            line("", l, 190, 14, 16, 135.0, 20.0, 2.0),
            line("", w, 205, 15, 15, 135.0, 20.0, 2.0),
        ];
        let a = sv_score(&average).unwrap();
        assert!(sv_score(&strong).unwrap().score > 850 && (350..650).contains(&a.score));
        assert_eq!((a.matches, a.won, a.lost, a.acs.round(), a.adr, a.hs), (5, 3, 2, 201.0, 135.0, 20.0));
        let no_rounds = Summary { adr: None, ..average[0].clone() };
        assert!(sv_score(&[average[0].clone(), average[1].clone(), no_rounds]).is_none());
    }

    #[test]
    fn only_a_plausible_riot_id_gets_a_tracker_page() {
        assert_eq!(tracker_url("Ab c", "É1").as_deref(), Some("https://tracker.gg/valorant/profile/riot/Ab%20c%23%C3%891/overview"));
        assert_eq!([tracker_url("", "1"), tracker_url("a#b", "1"), tracker_url("a", "")], [None, None, None]);
    }

    #[test]
    fn queueing_shows_since_when_and_a_penalty() {
        let j = |t: &str| json!({ "State": "MATCHMAKING", "QueueEntryTime": t, "MatchmakingData": { "QueueID": "competitive", "SkillDisparityRRPenalty": 25 } });
        let q = |t: &str| view(&Raw { party: Some(j(t)), ..Default::default() }, "me", &names(), &Known::default());
        assert_eq!(q("2026-01-01T00:00:01.5Z"), Live::Queue(Queue { name: "Competitive".into(), since: Some(1_767_225_601_500), penalty: Some(0.25) }));
        assert!(matches!(q("0001-01-01T00:00:00Z"), Live::Queue(Queue { since: None, .. })));
        assert_eq!(Raw { party: Some(json!({ "State": "DEFAULT" })), ..Default::default() }.phase(), Phase::Menus);
        assert_eq!((Phase::Queue.delay_ms(5000), Phase::InGame.delay_ms(5000), Phase::Closed.delay_ms(2000)), (1000, 5000, 3000));
    }

    #[test]
    fn rank_and_peak_come_from_the_right_acts() {
        let now = parse_time("2026-02-01T00:00:00Z").unwrap();
        let mmr = json!({ "QueueSkills": { "competitive": { "SeasonalInfoBySeasonID": {
            "a1": { "CompetitiveTier": 18, "RankedRating": 40 }, "old": { "SeasonID": "OLD", "CompetitiveTier": 5, "WinsByTier": { "21": 2, "24": 0 } } } } } });
        let Ranks::Done { current, rr, peak, act } = names().ranks(&mmr, now) else { panic!() };
        assert_eq!((current.unwrap().tier, rr, peak.unwrap().tier, act.as_deref()), (18, 40, 21, Some("Episode 9 Act I")));
        // Nothing this act: unrated, never last act's rank.
        let last = json!({ "LatestCompetitiveUpdate": { "SeasonID": "old", "TierAfterUpdate": 18, "RankedRatingAfterUpdate": 7 } });
        let Ranks::Done { current, peak, rr, .. } = names().ranks(&last, now) else { panic!() };
        assert_eq!((current, rr, peak.unwrap().tier), (None, 0, 18));
    }
}
