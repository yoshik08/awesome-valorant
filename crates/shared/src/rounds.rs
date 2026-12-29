//! Round-by-round performance (`shared/rounds.ts`): who won and lost each round, and why.
//!
//! Every round is replayed in time order: kills, the plant, the defuse. Before and after each event the model asks what a
//! team's chances to win the round are now; the change is shared out. A kill goes to everyone who hurt the victim (the
//! killer at least half), a death costs the victim (half when traded within 5 s), a plant or defuse goes to who did it,
//! and what is left at the end to those still alive.
//!
//! The Tracker-style score is an estimate from the four inputs tracker.gg names. Its formula is private, so it is marked
//! "≈" everywhere.

use crate::matches::{Details, RoundKill, RoundRecord};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// `Math.round`.
pub fn round(x: f64) -> f64 {
    (x + 0.5).floor() + 0.0
}

/// The round from the attackers' side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundState {
    pub att: usize,
    pub def: usize,
    pub planted: bool,
    /// ln(attackers' loadout / defenders'), 0 when unknown.
    pub econ: f64,
}

/// logit P(attackers win) = w0 + w1·(A−D) + w2·ln((A+.5)/(D+.5)) + w3·planted + w4·econ
pub type WinModel = [f64; 5];

/// From 145 million published rounds: 5v4 after first blood ≈ 68 %, full buy against eco ≈ 85 %.
pub const PRIOR: WinModel = [-0.12, 0.45, 1.9, 1.0, 1.3];

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn features(s: &RoundState) -> [f64; 5] {
    let (a, d) = (s.att as f64, s.def as f64);
    [1.0, a - d, ((a + 0.5) / (d + 0.5)).ln(), f64::from(u8::from(s.planted)), s.econ]
}

fn dot(a: &[f64; 5], b: &[f64; 5]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The attackers' chance. With nobody left on a side the round is over.
pub fn win_prob(s: &RoundState, m: &WinModel) -> f64 {
    match (s.att, s.def) {
        (_, 0) => 1.0,
        (0, d) if s.planted => sigmoid(m[0] + m[3] - 1.6 + 0.35 * (1.0 - d as f64)),
        (0, _) => 0.0,
        _ => sigmoid(dot(&features(s), m)),
    }
}

/// Refits the model on what really happened, pulled towards the start so a few matches can't make nonsense.
pub fn fit_win_model(rows: &[(RoundState, bool)], prior: &WinModel, lambda: f64) -> WinModel {
    let live: Vec<_> = rows.iter().filter(|r| r.0.att > 0 && r.0.def > 0).map(|r| (features(&r.0), f64::from(u8::from(r.1)))).collect();
    if live.len() < 60 {
        return *prior;
    }
    let mut w = *prior;
    for _ in 0..12 {
        let mut g: [f64; 5] = std::array::from_fn(|i| -lambda * (w[i] - prior[i]));
        let mut h = [[0.0; 6]; 5];
        for (i, row) in h.iter_mut().enumerate() {
            row[i] = lambda;
        }
        for (x, y) in &live {
            let p = sigmoid(dot(x, &w));
            for i in 0..5 {
                g[i] += (y - p) * x[i];
                for j in 0..5 {
                    h[i][j] += p * (1.0 - p) * x[i] * x[j];
                }
            }
        }
        for i in 0..5 {
            h[i][5] = g[i];
        }
        let Some(step) = solve(h) else { break };
        for i in 0..5 {
            w[i] += step[i];
        }
        if step.iter().all(|s| s.abs() < 1e-6) {
            break;
        }
    }
    if w.iter().all(|x| x.is_finite()) { w } else { *prior }
}

fn solve(mut m: [[f64; 6]; 5]) -> Option<[f64; 5]> {
    for c in 0..5 {
        let pivot = (c..5).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs()))?;
        if m[pivot][c].abs() < 1e-12 {
            return None;
        }
        m.swap(c, pivot);
        for r in (0..5).filter(|r| *r != c) {
            let f = m[r][c] / m[c][c];
            for k in c..6 {
                m[r][k] -= f * m[c][k];
            }
        }
    }
    Some(std::array::from_fn(|i| m[i][5] / m[i][i]))
}

fn side_seq(n: usize, half: usize, first: &str, second: &str) -> Vec<String> {
    let at = |i: usize| if i < half || (i >= 2 * half && (i - 2 * half).is_multiple_of(2)) { first } else { second };
    (0..n).map(|i| at(i).to_owned()).collect()
}

/// Who attacks in each round: a plant proves it for its round; the half length and first attackers are the pair the plants
/// agree with best. Overtime swaps every round.
fn attackers_by_round(rounds: &[RoundRecord], team_of: impl Fn(&str) -> Option<String>, teams: &[String]) -> (Vec<String>, usize) {
    let (a, b) = if teams.len() >= 2 { (teams[0].as_str(), teams[1].as_str()) } else { ("Red", "Blue") };
    let evidence: Vec<_> = rounds.iter().map(|r| r.planter.as_deref().and_then(&team_of)).collect();
    let mut best = (-1.0, 12, a);
    for half in [12, 4, 3] {
        for first in [a, b] {
            let sides = side_seq(rounds.len(), half, first, if first == a { b } else { a });
            let agree: f64 = evidence.iter().zip(&sides).filter_map(|(e, s)| e.as_ref().map(|e| if e == s { 1.0 } else { -1.0 })).sum();
            let score = agree + if half == 12 { 0.5 } else { 0.0 };
            if score > best.0 {
                best = (score, half, first);
            }
        }
    }
    (side_seq(rounds.len(), best.1, best.2, if best.2 == a { b } else { a }), best.1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Tag {
    #[serde(rename = "opening kill")]
    OpeningKill,
    #[serde(rename = "opening death")]
    OpeningDeath,
    #[serde(rename = "traded")]
    Traded,
    #[serde(rename = "trade kill")]
    TradeKill,
    #[serde(rename = "untraded death")]
    UntradedDeath,
    #[serde(rename = "clutch won")]
    ClutchWon,
    #[serde(rename = "clutch lost")]
    ClutchLost,
    #[serde(rename = "multi-kill")]
    MultiKill,
    #[serde(rename = "ace")]
    Ace,
    #[serde(rename = "exit frag")]
    ExitFrag,
    #[serde(rename = "util kill")]
    UtilKill,
    #[serde(rename = "planted")]
    Planted,
    #[serde(rename = "defused")]
    Defused,
    #[serde(rename = "saved")]
    Saved,
    #[serde(rename = "eco hero")]
    EcoHero,
    #[serde(rename = "wasted buy")]
    WastedBuy,
    #[serde(rename = "no impact")]
    NoImpact,
}

impl Tag {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpeningKill => "opening kill",
            Self::OpeningDeath => "opening death",
            Self::Traded => "traded",
            Self::TradeKill => "trade kill",
            Self::UntradedDeath => "untraded death",
            Self::ClutchWon => "clutch won",
            Self::ClutchLost => "clutch lost",
            Self::MultiKill => "multi-kill",
            Self::Ace => "ace",
            Self::ExitFrag => "exit frag",
            Self::UtilKill => "util kill",
            Self::Planted => "planted",
            Self::Defused => "defused",
            Self::Saved => "saved",
            Self::EcoHero => "eco hero",
            Self::WastedBuy => "wasted buy",
            Self::NoImpact => "no impact",
        }
    }
}

/// Players are their place in the match's list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlayerRound {
    pub p: usize,
    pub team: String,
    pub attacking: bool,
    /// Win-probability points added or cost this round.
    pub swing: f64,
    pub kills: usize,
    pub deaths: usize,
    pub assists: usize,
    pub damage: f64,
    pub taken: f64,
    pub survived: bool,
    /// Kill, assist, survived or traded.
    pub kast: bool,
    pub loadout: f64,
    pub tags: Vec<Tag>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Kill,
    Plant,
    Defuse,
    End,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoundEvent {
    pub t: f64,
    pub kind: EventKind,
    /// The attackers' chance after it.
    pub wp: f64,
    pub actor: Option<usize>,
    pub victim: Option<usize>,
    pub delta: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Buy {
    Pistol,
    Eco,
    Force,
    Full,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundAnalysis {
    pub n: i64,
    pub winner: Option<String>,
    pub attackers: String,
    pub wp_start: f64,
    pub events: Vec<RoundEvent>,
    pub players: Vec<PlayerRound>,
    /// The biggest positive swing.
    pub mvp: Option<usize>,
    pub buys: BTreeMap<String, Buy>,
}

const TRADE_MS: f64 = 5000.0;

/// Who is in the match.
struct Roster<'a> {
    at: HashMap<&'a str, usize>,
    team: Vec<&'a str>,
}

impl Roster<'_> {
    fn of(&self, p: &str) -> Option<usize> {
        self.at.get(p).copied()
    }
    fn team_of(&self, p: Option<usize>) -> Option<&str> {
        p.map(|p| self.team[p])
    }
}

enum Step<'a> {
    Kill(&'a RoundKill),
    Plant,
    Defuse,
}

/// By time. At the same moment a kill counts before what is already there.
fn insert<'a>(steps: &mut Vec<(f64, Step<'a>)>, t: f64, s: Step<'a>) {
    let kill = matches!(s, Step::Kill(_));
    let at = steps.iter().position(|x| x.0 > t || (kill && x.0 == t)).unwrap_or(steps.len());
    steps.insert(at, (t, s));
}

/// Replays one round and shares out every swing. The samples are what `fit_win_model` learns from.
fn analyze_round(r: &RoundRecord, idx: usize, attackers: &str, ros: &Roster, model: &WinModel, half: usize) -> (RoundAnalysis, Vec<(RoundState, bool)>) {
    let n = ros.team.len();
    let mut alive = vec![true; n];
    let defenders = ros.team.iter().find(|t| !t.is_empty() && **t != attackers).copied().unwrap_or_default();
    let mut pr: Vec<PlayerRound> = (0..n)
        .map(|p| PlayerRound {
            p,
            team: ros.team[p].into(),
            attacking: ros.team[p] == attackers,
            swing: 0.0,
            kills: 0,
            deaths: 0,
            assists: 0,
            damage: 0.0,
            taken: 0.0,
            survived: true,
            kast: false,
            loadout: 0.0,
            tags: Vec::new(),
        })
        .collect();
    for rp in r.players.iter().rev() {
        if let Some(p) = ros.of(&rp.p) {
            pr[p].damage = rp.to.values().sum();
            pr[p].loadout = rp.loadout;
        }
    }
    for (v, d) in r.players.iter().flat_map(|rp| &rp.to) {
        if let Some(v) = ros.of(v) {
            pr[v].taken += d;
        }
    }
    let loadouts = |t: &str| -> Vec<f64> { r.players.iter().filter(|x| ros.team_of(ros.of(&x.p)) == Some(t)).map(|x| x.loadout).collect() };
    let (la, ld): (f64, f64) = (loadouts(attackers).iter().sum(), loadouts(defenders).iter().sum());
    let econ = if la > 0.0 && ld > 0.0 { (la / ld).ln() } else { 0.0 };
    let state = |alive: &[bool], planted: bool| {
        let count = |t: &str| (0..n).filter(|p| alive[*p] && ros.team[*p] == t).count();
        RoundState { att: count(attackers), def: count(defenders), planted, econ }
    };
    let won = r.winner.as_deref() == Some(attackers);
    let mut planted = false;
    let first = state(&alive, false);
    let wp_start = win_prob(&first, model);
    let mut samples = vec![(first, won)];
    let mut wp = wp_start;
    let mut events: Vec<RoundEvent> = Vec::new();
    // A change seen by a player's team.
    let for_team = |p: Option<usize>, d: f64| if ros.team_of(p) == Some(attackers) { d } else { -d };

    let mut steps: Vec<(f64, Step)> = Vec::new();
    for k in &r.kills {
        insert(&mut steps, k.t, Step::Kill(k));
    }
    if let (Some(_), Some(t)) = (&r.planter, r.plant_t) {
        insert(&mut steps, t, Step::Plant);
    }
    if let (Some(_), Some(t)) = (&r.defuser, r.defuse_t) {
        insert(&mut steps, t, Step::Defuse);
    }

    let mut deaths: Vec<(usize, f64, Option<usize>)> = Vec::new();
    let mut first_kill = true;
    let mut decided = false;
    let last = steps.iter().map(|s| s.0).fold(0.0, f64::max);
    for (t, step) in steps {
        match step {
            Step::Kill(k) => {
                let Some(victim) = ros.of(&k.victim).filter(|v| alive[*v]) else { continue };
                let killer = ros.of(&k.killer);
                let before = wp;
                alive[victim] = false;
                let now = state(&alive, planted);
                let after = win_prob(&now, model);
                let d = after - before;
                let gain = for_team(killer, d);
                let hurt: Vec<(&str, f64)> =
                    r.players.iter().filter_map(|rp| Some((rp.p.as_str(), *rp.to.get(&k.victim).filter(|v| **v != 0.0)?))).filter(|(p, _)| ros.team_of(ros.of(p)) != Some(ros.team[victim])).collect();
                let total: f64 = hurt.iter().map(|h| h.1).sum();
                if total > 0.0 && gain > 0.0 {
                    let own = hurt.iter().find(|h| h.0 == k.killer).map_or(0.0, |h| h.1);
                    let share = (own / total).max(0.5);
                    if let Some(p) = killer {
                        pr[p].swing += gain * share;
                    }
                    let rest = total - own;
                    for (p, v) in hurt.iter().filter(|h| h.0 != k.killer && rest > 0.0) {
                        if let Some(p) = ros.of(p) {
                            pr[p].swing += gain * (1.0 - share) * (v / rest);
                        }
                    }
                } else if let Some(p) = killer {
                    pr[p].swing += gain;
                }
                pr[victim].swing += for_team(Some(victim), d);
                deaths.push((victim, k.t, killer));
                if let Some(p) = killer {
                    pr[p].kills += 1;
                    if k.how.as_deref() == Some("Ability") {
                        pr[p].tags.push(Tag::UtilKill);
                    }
                    if decided {
                        pr[p].tags.push(Tag::ExitFrag);
                    }
                    // The victim had just killed a teammate of the killer.
                    if let Some((mate, ..)) = deaths.iter().find(|(dead, at, by)| *by == Some(victim) && ros.team[*dead] == ros.team[p] && k.t - at <= TRADE_MS) {
                        pr[p].tags.push(Tag::TradeKill);
                        if !pr[*mate].tags.contains(&Tag::Traded) {
                            pr[*mate].tags.push(Tag::Traded);
                        }
                    }
                }
                pr[victim].deaths += 1;
                pr[victim].survived = false;
                for a in k.assists.iter().filter_map(|a| ros.of(a)) {
                    pr[a].assists += 1;
                }
                if std::mem::take(&mut first_kill) {
                    if let Some(p) = killer {
                        pr[p].tags.push(Tag::OpeningKill);
                    }
                    pr[victim].tags.push(Tag::OpeningDeath);
                }
                wp = after;
                events.push(RoundEvent { t, kind: EventKind::Kill, wp, actor: killer, victim: Some(victim), delta: d });
                samples.push((now, won));
                decided |= !(0.03..=0.97).contains(&wp);
            }
            Step::Plant => {
                if std::mem::replace(&mut planted, true) {
                    continue;
                }
                let before = wp;
                let now = state(&alive, true);
                wp = win_prob(&now, model);
                let who = r.planter.as_deref().and_then(|p| ros.of(p));
                if let Some(p) = who {
                    pr[p].swing += wp - before;
                    pr[p].tags.push(Tag::Planted);
                }
                events.push(RoundEvent { t, kind: EventKind::Plant, wp, actor: who, victim: None, delta: wp - before });
                samples.push((now, won));
            }
            Step::Defuse => {
                let before = std::mem::take(&mut wp);
                let who = r.defuser.as_deref().and_then(|p| ros.of(p));
                if let Some(p) = who {
                    pr[p].swing += before;
                    pr[p].tags.push(Tag::Defused);
                }
                events.push(RoundEvent { t, kind: EventKind::Defuse, wp, actor: who, victim: None, delta: -before });
            }
        }
    }
    // Time ran out, the spike went off, a retake failed: that goes to who is still alive.
    let y = f64::from(u8::from(won));
    let rest = y - wp;
    if rest.abs() > 1e-6 {
        for t in [attackers, defenders] {
            let left: Vec<usize> = (0..n).filter(|p| alive[*p] && ros.team[*p] == t).collect();
            for p in &left {
                pr[*p].swing += if t == attackers { rest } else { -rest } / left.len() as f64;
            }
        }
        events.push(RoundEvent { t: last + 1.0, kind: EventKind::End, wp: y, actor: None, victim: None, delta: rest });
    }
    for x in pr.iter_mut().filter(|x| x.tags.contains(&Tag::Traded)) {
        if let Some(e) = events.iter().find(|e| e.kind == EventKind::Kill && e.victim == Some(x.p)) {
            x.swing += e.delta.abs() / 2.0;
        }
    }

    // The last one alive on a side, with an enemy left.
    for t in [attackers, defenders] {
        let mates: Vec<usize> = (0..n).filter(|p| ros.team[*p] == t).collect();
        if mates.len() < 2 {
            continue;
        }
        let mut dead = vec![false; n];
        for k in &r.kills {
            let v = ros.of(&k.victim);
            if let Some(v) = v {
                dead[v] = true;
            }
            let left: Vec<usize> = mates.iter().copied().filter(|p| !dead[*p]).collect();
            let enemy = (0..n).any(|p| ros.team[p] != t && !dead[p]);
            if left.len() == 1 && enemy && ros.team_of(v) == Some(t) {
                pr[left[0]].tags.push(if r.winner.as_deref() == Some(t) { Tag::ClutchWon } else { Tag::ClutchLost });
                break;
            }
        }
    }
    let average = |t: &str| {
        let l = loadouts(t);
        if l.is_empty() { 0.0 } else { l.iter().sum::<f64>() / l.len() as f64 }
    };
    let (aa, ad) = (average(attackers), average(defenders));
    let buy = |a: f64| match a {
        _ if idx == 0 || idx == half => Buy::Pistol,
        ..1800.0 => Buy::Eco,
        ..3700.0 => Buy::Force,
        _ => Buy::Full,
    };
    for x in &mut pr {
        if x.kills >= 5 {
            x.tags.push(Tag::Ace);
        } else if x.kills >= 3 {
            x.tags.push(Tag::MultiKill);
        }
        if !x.survived && !x.tags.contains(&Tag::Traded) && !x.tags.contains(&Tag::OpeningDeath) {
            x.tags.push(Tag::UntradedDeath);
        }
        if x.survived && r.winner.as_ref().is_some_and(|w| *w != x.team) && x.loadout >= 2500.0 {
            x.tags.push(Tag::Saved);
        }
        let enemy = if x.team == attackers { ad } else { aa };
        if x.kills >= 2 && x.loadout > 0.0 && x.loadout <= 1500.0 && enemy >= 3000.0 {
            x.tags.push(Tag::EcoHero);
        }
        if x.loadout >= 3900.0 && x.damage < 50.0 && !x.survived {
            x.tags.push(Tag::WastedBuy);
        }
        x.kast = x.kills > 0 || x.assists > 0 || x.survived || x.tags.contains(&Tag::Traded);
        if !x.kast && x.damage < 50.0 {
            x.tags.push(Tag::NoImpact);
        }
    }
    let mut mvp: Option<&PlayerRound> = None;
    for x in &pr {
        if mvp.is_none_or(|b| x.swing > b.swing) {
            mvp = Some(x);
        }
    }
    let mvp = mvp.filter(|m| m.swing > 0.0).map(|m| m.p);
    let buys = [(attackers.to_owned(), buy(aa)), (defenders.to_owned(), buy(ad))].into();
    (RoundAnalysis { n: r.n, winner: r.winner.clone(), attackers: attackers.into(), wp_start, events, players: pr, mvp, buys }, samples)
}

/// A plain reason with its numbers. Positive is praise, negative blame; the size orders them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    pub weight: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMatch {
    pub p: usize,
    pub team: String,
    pub rounds: f64,
    /// Win-probability points added per round.
    pub swing: f64,
    /// 1.00 is an even contribution.
    pub rating: f64,
    pub kast: f64,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub adr: f64,
    /// Damage dealt minus taken, per round.
    pub ddelta: f64,
    pub acs: f64,
    pub opening_wins: usize,
    pub opening_losses: usize,
    pub trades: usize,
    pub traded_deaths: usize,
    pub untraded_deaths: usize,
    pub clutches_won: usize,
    pub clutches_lost: usize,
    pub multi_kills: usize,
    pub exit_frags: usize,
    pub util_kills: usize,
    pub plants: usize,
    pub defuses: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub casts_per_round: Option<f64>,
    /// Damage per 1,000 credits of loadout.
    pub dmg_per_k: f64,
    pub wasted_buys: usize,
    pub eco_hero: usize,
    /// ≈ Tracker Score, 0 to 1000.
    pub trs: f64,
    pub praise: Vec<Reason>,
    pub blame: Vec<Reason>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MatchAnalysis {
    pub rounds: Vec<RoundAnalysis>,
    pub players: Vec<PlayerMatch>,
    /// Why each team won or lost.
    pub story: BTreeMap<String, Vec<Reason>>,
}

/// ≈ Tracker Score: win, KAST, ACS and damage delta, each 0 to 250 against typical ranked values.
fn tracker_style_score(won: bool, round_share: f64, kast: f64, acs: f64, ddelta: f64) -> f64 {
    let phi = |z: f64| 1.0 / (1.0 + (-1.702 * z).exp());
    let win = 250.0 * (0.6 * f64::from(u8::from(won)) + 0.4 * round_share);
    round((win + 250.0 * phi((kast - 0.7) / 0.09) + 250.0 * phi((acs - 205.0) / 60.0) + 250.0 * phi(ddelta / 32.0)).clamp(0.0, 1000.0))
}

fn replay(d: &Details, model: &WinModel) -> (Vec<RoundAnalysis>, Vec<(RoundState, bool)>) {
    let ros = Roster { at: d.players.iter().enumerate().rev().map(|(i, p)| (p.subject.as_str(), i)).collect(), team: d.players.iter().map(|p| p.team_id.as_str()).collect() };
    let mut teams: Vec<String> = ros.team.iter().map(|t| (*t).to_owned()).collect();
    teams.sort();
    teams.dedup();
    let rounds = d.rounds.as_deref().unwrap_or_default();
    let (sides, half) = attackers_by_round(rounds, |p| ros.team_of(ros.of(p)).map(str::to_owned), &teams);
    let mut samples = Vec::new();
    let out = rounds
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let (a, s) = analyze_round(r, i, &sides[i], &ros, model, half);
            samples.extend(s);
            a
        })
        .collect();
    (out, samples)
}

/// Everything a match teaches the win model.
pub fn match_samples(d: &Details, model: &WinModel) -> Vec<(RoundState, bool)> {
    replay(d, model).1
}

/// `None` without round data, or for modes that count the match as one round.
pub fn analyze_match(d: &Details, model: &WinModel) -> Option<MatchAnalysis> {
    if d.rounds.as_ref().is_none_or(|r| r.is_empty()) || !d.players.iter().any(|p| p.rounds_played >= 3) {
        return None;
    }
    let rounds = replay(d, model).0;
    let total = d.teams.iter().map(|t| t.rounds_won).sum::<i64>();
    let total = if total > 0 { total as f64 } else { rounds.len().max(1) as f64 };
    let mut players: Vec<PlayerMatch> = d
        .players
        .iter()
        .enumerate()
        .map(|(i, pl)| {
            let rs: Vec<&PlayerRound> = rounds.iter().map(|r| &r.players[i]).collect();
            let played = if pl.rounds_played > 0 { pl.rounds_played } else { rs.len() as i64 }.max(1) as f64;
            let sum = |f: fn(&PlayerRound) -> f64| rs.iter().map(|x| f(x)).sum::<f64>();
            let has = |t: Tag| rs.iter().filter(|x| x.tags.contains(&t)).count();
            let every = |t: Tag| rs.iter().flat_map(|x| &x.tags).filter(|x| **x == t).count();
            let swing = sum(|x| x.swing) / played;
            let (damage, taken, loadout) = (sum(|x| x.damage), sum(|x| x.taken), sum(|x| x.loadout));
            let kast = rs.iter().filter(|x| x.kast).count() as f64 / played;
            let acs = round(pl.score / played);
            let team = d.teams.iter().rev().find(|t| t.team_id == pl.team_id);
            PlayerMatch {
                p: i,
                team: pl.team_id.clone(),
                rounds: played,
                swing,
                rating: (1.0 + swing * 5.0).clamp(0.0, 3.0),
                kast,
                kills: pl.kills,
                deaths: pl.deaths,
                assists: pl.assists,
                adr: round(damage / played),
                ddelta: round((damage - taken) / played),
                acs,
                opening_wins: has(Tag::OpeningKill),
                opening_losses: has(Tag::OpeningDeath),
                trades: has(Tag::TradeKill),
                traded_deaths: has(Tag::Traded),
                untraded_deaths: has(Tag::UntradedDeath) + rs.iter().filter(|x| x.tags.contains(&Tag::OpeningDeath) && !x.tags.contains(&Tag::Traded)).count(),
                clutches_won: has(Tag::ClutchWon),
                clutches_lost: has(Tag::ClutchLost),
                multi_kills: has(Tag::MultiKill) + has(Tag::Ace),
                exit_frags: every(Tag::ExitFrag),
                util_kills: every(Tag::UtilKill),
                plants: has(Tag::Planted),
                defuses: has(Tag::Defused),
                casts_per_round: d.extras.casts.as_ref().and_then(|c| c.get(&pl.subject)).map(|c| (c.grenade + c.a1 + c.a2 + c.ult) / played),
                dmg_per_k: if loadout > 0.0 { round(damage / loadout * 1000.0) } else { 0.0 },
                wasted_buys: has(Tag::WastedBuy),
                eco_hero: has(Tag::EcoHero),
                trs: tracker_style_score(team.is_some_and(|t| t.won), team.map_or(0.0, |t| t.rounds_won as f64) / total, kast, acs, (damage - taken) / played),
                praise: Vec::new(),
                blame: Vec::new(),
            }
        })
        .collect();
    explain(&mut players, &rounds, d);
    let story = d.teams.iter().map(|t| (t.team_id.clone(), story(&rounds, &t.team_id))).collect();
    Some(MatchAnalysis { rounds, players, story })
}

pub fn fmt_swing(x: f64) -> String {
    let v = round(x * 1000.0) / 10.0 + 0.0;
    format!("{}{v:.1}%", if v > 0.0 { "+" } else { "" })
}

fn s(n: usize) -> &'static str {
    if n > 1 { "s" } else { "" }
}

/// What each player did well and badly, by how much it swung rounds.
fn explain(players: &mut [PlayerMatch], rounds: &[RoundAnalysis], d: &Details) {
    let all = players.to_vec();
    for x in players {
        let mates: Vec<&PlayerMatch> = all.iter().filter(|m| m.team == x.team).collect();
        let own = |r: &RoundAnalysis| r.players[x.p].tags.clone();
        let after_first_death = rounds.iter().filter(|r| own(r).contains(&Tag::OpeningDeath) && r.winner.as_ref() == Some(&x.team)).count();
        let (mut p, mut b) = (Vec::new(), Vec::new());
        let mut praise = |weight: f64, text: String| p.push(Reason { weight, text });
        let mut blame = |weight: f64, text: String| b.push(Reason { weight, text });
        let best = mates.iter().all(|m| m.swing <= x.swing);
        let worst = mates.iter().all(|m| m.swing >= x.swing);
        if best && x.swing > 0.02 {
            praise(x.swing * 40.0, format!("Most round impact on the team: {} per round", fmt_swing(x.swing)));
        }
        if worst && x.swing < -0.02 {
            blame(x.swing * 40.0, format!("Least round impact on the team: {} per round", fmt_swing(x.swing)));
        }
        let (ow, ol) = (x.opening_wins, x.opening_losses);
        if ow + ol >= 3 && ow >= ol + 2 {
            praise((ow - ol) as f64 * 0.6, format!("Won {ow} of {} opening duels", ow + ol));
        }
        if ol >= 3 && ol >= ow + 2 {
            blame(-((ol - ow) as f64) * 0.6, format!("Died first in {ol} rounds (team won {after_first_death} of them), won only {ow} opening duels"));
        }
        // Most deaths in ranked go untraded: only dying alone more than your team does counts.
        let share = |m: &PlayerMatch| if m.deaths > 0 { m.untraded_deaths as f64 / m.deaths as f64 } else { 0.0 };
        let others: Vec<f64> = mates.iter().filter(|m| m.p != x.p && m.deaths >= 5).map(|m| share(m)).collect();
        let team = if others.is_empty() { 0.75 } else { others.iter().sum::<f64>() / others.len() as f64 };
        let mine = share(x);
        if x.deaths >= 8 && x.untraded_deaths >= 6 && mine >= team + 0.12 {
            blame(-(mine - team) * 8.0, format!("{} of {} deaths untraded vs {}% for the team: dying away from teammates", x.untraded_deaths, x.deaths, round(team * 100.0)));
        }
        if x.deaths >= 8 && mine <= team - 0.15 {
            praise((team - mine) * 6.0, format!("{} of {} deaths traded: plays close to the team", x.deaths - x.untraded_deaths as i64, x.deaths));
        }
        let kast = round(x.kast * 100.0);
        if x.kast < 0.62 && x.rounds >= 10.0 {
            blame(-(0.72 - x.kast) * 12.0, format!("KAST {kast}%: no kill, assist, survival or trade in {} of {} rounds", round((1.0 - x.kast) * x.rounds), x.rounds));
        }
        if x.kast >= 0.8 && x.rounds >= 10.0 {
            praise((x.kast - 0.72) * 12.0, format!("KAST {kast}%: involved in almost every round"));
        }
        if x.clutches_won > 0 {
            praise(x.clutches_won as f64 * 1.4, format!("Won {} clutch{} as the last one alive", x.clutches_won, if x.clutches_won > 1 { "es" } else { "" }));
        }
        if x.clutches_lost >= 3 && x.clutches_won == 0 {
            blame(-(x.clutches_lost as f64) * 0.4, format!("Lost all {} clutch chances", x.clutches_lost));
        }
        if x.multi_kills >= 2 {
            praise(x.multi_kills as f64 * 0.5, format!("{} rounds with 3+ kills", x.multi_kills));
        }
        if x.trades >= 4 {
            praise(x.trades as f64 * 0.3, format!("Traded teammates {} times", x.trades));
        }
        if x.exit_frags >= 3 && x.exit_frags as f64 >= x.kills as f64 * 0.25 {
            blame(-(x.exit_frags as f64) * 0.3, format!("{} of {} kills came after the round was already decided (exit frags pad the scoreboard)", x.exit_frags, x.kills));
        }
        if x.util_kills >= 2 {
            praise(x.util_kills as f64 * 0.3, format!("{} kills with abilities", x.util_kills));
        }
        if x.eco_hero > 0 {
            praise(x.eco_hero as f64 * 0.8, format!("Got 2+ kills on an eco against full buys {} time{}", x.eco_hero, s(x.eco_hero)));
        }
        if x.wasted_buys >= 3 {
            blame(-(x.wasted_buys as f64) * 0.5, format!("{} full-buy rounds dead with under 50 damage", x.wasted_buys));
        }
        if x.ddelta <= -30.0 {
            blame((x.ddelta / 25.0).max(-2.5), format!("Took {} more damage than dealt per round", -x.ddelta));
        }
        if x.ddelta >= 35.0 {
            praise((x.ddelta / 25.0).min(2.5), format!("Dealt {} more damage than taken per round", x.ddelta));
        }
        if x.plants >= 4 {
            praise(x.plants as f64 * 0.2, format!("Planted {} times", x.plants));
        }
        if x.defuses >= 2 {
            praise(x.defuses as f64 * 0.5, format!("Defused {} times", x.defuses));
        }
        if let Some(c) = x.casts_per_round {
            let l: Vec<f64> = mates.iter().filter_map(|m| m.casts_per_round).collect();
            let team = l.iter().sum::<f64>() / l.len().max(1) as f64;
            if team > 0.0 && c < team * 0.6 {
                blame(-1.0, format!("Used {c:.1} abilities per round vs the team's {team:.1}: utility left unused"));
            }
            if team > 0.0 && c > team * 1.3 && c >= 3.0 {
                praise(0.6, format!("Used {c:.1} abilities per round, the most utility on the team"));
            }
        }
        if let Some(f) = d.extras.behavior.as_ref().and_then(|b| b.get(&d.players[x.p].subject)) {
            if f.afk != 0.0 {
                blame(-f.afk * 2.0, format!("AFK for {} round{}", f.afk, if f.afk > 1.0 { "s" } else { "" }));
            }
            if f.spawn >= 2.0 {
                blame(-f.spawn, format!("Stayed in spawn {} rounds", f.spawn));
            }
            if f.ff_out >= 50.0 {
                blame(-f.ff_out / 60.0, format!("{} damage to teammates", round(f.ff_out)));
            }
        }
        let saves = rounds.iter().filter(|r| own(r).contains(&Tag::Saved)).count();
        if saves >= 3 {
            praise(saves as f64 * 0.15, format!("Saved the gun in {saves} lost rounds"));
        }
        p.sort_by(|a, c| c.weight.total_cmp(&a.weight));
        b.sort_by(|a, c| a.weight.total_cmp(&c.weight));
        (x.praise, x.blame) = (p, b);
    }
}

/// Why a team won or lost.
fn story(rounds: &[RoundAnalysis], t: &str) -> Vec<Reason> {
    let mut out = Vec::new();
    let mut say = |weight: f64, text: String| out.push(Reason { weight, text });
    let mine = |r: &&RoundAnalysis| r.winner.as_deref() == Some(t);
    let count = |l: &[&RoundAnalysis]| l.iter().filter(|r| mine(r)).count();
    let pick = |f: &dyn Fn(&RoundAnalysis) -> bool| -> Vec<&RoundAnalysis> { rounds.iter().filter(|r| f(r)).collect() };
    let opening = pick(&|r| r.events.first().is_some_and(|e| e.kind == EventKind::Kill));
    let (won, lost): (Vec<_>, Vec<_>) = opening.iter().copied().partition(|r| r.events[0].actor.is_some_and(|a| r.players[a].team == t));
    if opening.len() >= 8 {
        say((won.len() as f64 - opening.len() as f64 / 2.0) * 0.5, format!("Took the first kill in {} of {} rounds and converted {}", won.len(), opening.len(), count(&won)));
        if !lost.is_empty() {
            say((count(&lost) as f64 - lost.len() as f64 * 0.31) * 0.6, format!("Won {} of {} rounds after losing the first duel", count(&lost), lost.len()));
        }
    }
    let buy = |r: &RoundAnalysis| r.buys.get(t).copied();
    let weak = |b: Buy| matches!(b, Buy::Eco | Buy::Force);
    let pistols = pick(&|r| buy(r) == Some(Buy::Pistol));
    if !pistols.is_empty() {
        say((count(&pistols) as f64 - pistols.len() as f64 / 2.0) * 1.2, format!("Pistol rounds: {}/{}", count(&pistols), pistols.len()));
    }
    let ecos = pick(&|r| buy(r).is_some_and(weak));
    if ecos.len() >= 2 {
        say(count(&ecos) as f64 * 0.7 - ecos.len() as f64 * 0.2, format!("Eco and force rounds won: {}/{}", count(&ecos), ecos.len()));
    }
    let favoured = pick(&|r| buy(r) == Some(Buy::Full) && r.buys.iter().any(|(k, v)| k != t && weak(*v)));
    let thrown = favoured.len() - count(&favoured);
    if thrown >= 2 {
        say(-(thrown as f64) * 0.8, format!("Lost {thrown} rounds on a full buy against an eco or force"));
    }
    let planted = |r: &RoundAnalysis| r.events.iter().any(|e| e.kind == EventKind::Plant);
    let post = pick(&|r| r.attackers == t && planted(r));
    if post.len() >= 3 {
        say((count(&post) as f64 - post.len() as f64 * 0.65) * 0.6, format!("Post-plants won: {}/{}", count(&post), post.len()));
    }
    let retakes = pick(&|r| r.attackers != t && planted(r));
    if retakes.len() >= 3 {
        say((count(&retakes) as f64 - retakes.len() as f64 * 0.35) * 0.6, format!("Retakes won: {}/{}", count(&retakes), retakes.len()));
    }
    let chance = |r: &RoundAnalysis, e: &RoundEvent| if r.attackers == t { e.wp } else { 1.0 - e.wp };
    let gone = pick(&|r| !mine(&r) && r.events.iter().any(|e| chance(r, e) >= 0.8)).len();
    if gone >= 2 {
        say(-(gone as f64) * 0.9, format!("Lost {gone} rounds after being 80%+ to win them"));
    }
    let stolen = pick(&|r| mine(&r) && r.events.iter().any(|e| chance(r, e) <= 0.2)).len();
    if stolen >= 2 {
        say(stolen as f64 * 0.9, format!("Won {stolen} rounds from 20% or worse"));
    }
    out.sort_by(|a, b| b.weight.abs().total_cmp(&a.weight.abs()));
    out
}

/// One player's matches folded into strengths and weaknesses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    pub matches: usize,
    pub rounds: f64,
    pub swing: f64,
    pub rating: f64,
    pub kast: f64,
    pub adr: f64,
    pub ddelta: f64,
    pub trs: f64,
    pub opening_rate: f64,
    pub trade_rate: f64,
    pub clutches: (usize, usize),
    pub casts_per_round: Option<f64>,
    pub strengths: Vec<Reason>,
    pub weaknesses: Vec<Reason>,
}

/// The numbers of a text (`\d[\d,.]*`), as (start, end).
fn numbers(t: &str) -> Vec<(usize, usize)> {
    let b = t.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let from = i;
            while i < b.len() && (b[i].is_ascii_digit() || matches!(b[i], b',' | b'.')) {
                i += 1;
            }
            out.push((from, i));
        } else {
            i += 1;
        }
    }
    out
}

/// The same reason whatever its numbers are.
fn shape(t: &str) -> String {
    let mut out = String::new();
    for c in t.chars() {
        if c.is_ascii_digit() || matches!(c, '.' | ',' | '+' | '−' | '-') {
            if !out.ends_with('#') {
                out.push('#');
            }
        } else {
            out.push(c);
        }
    }
    out.chars().take(40).collect()
}

/// Reasons that come back in several matches, with their numbers averaged.
fn tally<'a>(lines: impl Iterator<Item = &'a [Reason]>, matches: usize) -> Vec<Reason> {
    struct Group<'a> {
        shape: String,
        n: usize,
        weight: f64,
        head: &'a str,
        nums: Vec<Vec<f64>>,
    }
    let mut groups: Vec<Group> = Vec::new();
    for r in lines.flatten() {
        let key = shape(&r.text);
        let head = r.text.split(':').next().unwrap_or_default();
        let nums = numbers(head).into_iter().map(|(a, b)| head[a..b].replace(',', "").parse().unwrap_or(f64::NAN)).collect();
        match groups.iter_mut().find(|g| g.shape == key) {
            Some(g) => {
                g.n += 1;
                g.weight += r.weight;
                g.nums.push(nums);
            }
            None => groups.push(Group { shape: key, n: 1, weight: r.weight, head, nums: vec![nums] }),
        }
    }
    let enough = round(matches as f64 * 0.25).max(2.0) as usize;
    let mut out: Vec<Reason> = groups
        .into_iter()
        .filter(|g| g.n >= enough)
        .map(|g| {
            let slots = g.nums.iter().map(Vec::len).min().unwrap_or(0);
            let (mut text, mut from) = (String::new(), 0);
            for (k, (a, b)) in numbers(g.head).into_iter().take(slots).enumerate() {
                text += &g.head[from..a];
                text += &round(g.nums.iter().map(|n| n[k]).sum::<f64>() / g.nums.len() as f64).to_string();
                from = b;
            }
            text += &g.head[from..];
            Reason { weight: g.weight, text: format!("{text}{} (in {} of {matches} matches)", if slots > 0 { " on average" } else { "" }, g.n) }
        })
        .collect();
    out.sort_by(|a, b| b.weight.abs().total_cmp(&a.weight.abs()));
    out
}

pub fn summarize_form(lines: &[PlayerMatch]) -> Option<Form> {
    if lines.is_empty() {
        return None;
    }
    let rounds: f64 = lines.iter().map(|l| l.rounds).sum();
    let mean = |f: fn(&PlayerMatch) -> f64| lines.iter().map(|l| f(l) * l.rounds).sum::<f64>() / rounds.max(1.0);
    let sum = |f: fn(&PlayerMatch) -> usize| lines.iter().map(f).sum::<usize>();
    let casts: Vec<f64> = lines.iter().filter_map(|l| l.casts_per_round).collect();
    let duels = sum(|l| l.opening_wins + l.opening_losses);
    let deaths = lines.iter().map(|l| l.deaths).sum::<i64>();
    let mut f = Form {
        matches: lines.len(),
        rounds,
        swing: mean(|l| l.swing),
        rating: mean(|l| l.rating),
        kast: mean(|l| l.kast),
        adr: round(mean(|l| l.adr)),
        ddelta: round(mean(|l| l.ddelta)),
        trs: round(lines.iter().map(|l| l.trs).sum::<f64>() / lines.len() as f64),
        opening_rate: if duels > 0 { sum(|l| l.opening_wins) as f64 / duels as f64 } else { 0.5 },
        trade_rate: if deaths > 0 { sum(|l| l.traded_deaths) as f64 / deaths as f64 } else { 0.0 },
        clutches: (sum(|l| l.clutches_won), sum(|l| l.clutches_lost)),
        casts_per_round: (!casts.is_empty()).then(|| casts.iter().sum::<f64>() / casts.len() as f64),
        strengths: tally(lines.iter().map(|l| l.praise.as_slice()), lines.len()),
        weaknesses: tally(lines.iter().map(|l| l.blame.as_slice()), lines.len()),
    };
    let opening = format!("Opening duels: wins {}% ({duels} taken)", round(f.opening_rate * 100.0));
    if f.opening_rate < 0.42 && duels >= 15 {
        f.weaknesses.insert(0, Reason { weight: -2.0, text: opening });
    } else if f.opening_rate > 0.58 && duels >= 15 {
        f.strengths.insert(0, Reason { weight: 2.0, text: opening });
    }
    if f.trade_rate < 0.15 && deaths >= 40 {
        f.weaknesses.push(Reason { weight: -1.0, text: format!("Only {}% of deaths traded: positioning away from teammates", round(f.trade_rate * 100.0)) });
    }
    Some(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(att: usize, def: usize) -> RoundState {
        RoundState { att, def, planted: false, econ: 0.0 }
    }

    #[test]
    fn the_model_starts_from_published_rounds() {
        let p = |s: RoundState| win_prob(&s, &PRIOR);
        assert!((0.44..0.5).contains(&p(at(5, 5))));
        assert!((p(at(5, 4)) - 0.686).abs() < 0.05 && (1.0 - p(at(4, 5)) - 0.686).abs() < 0.05);
        assert!((p(RoundState { econ: (19500.0f64 / 5000.0).ln(), ..at(5, 5) }) - 0.85).abs() < 0.05);
        assert_eq!((p(at(3, 0)), p(at(0, 2))), (1.0, 0.0));
        assert!(p(RoundState { planted: true, ..at(5, 5) }) > 0.65);
    }

    #[test]
    fn a_few_rounds_dont_move_the_model_and_many_do() {
        assert_eq!(fit_win_model(&[(at(5, 5), true); 59], &PRIOR, 25.0), PRIOR);
        let fitted = fit_win_model(&[(at(5, 5), true); 400], &PRIOR, 25.0);
        assert!(win_prob(&at(5, 5), &fitted) > 0.8);
    }
}
