//! Estimated MMR (`shared/mmr.ts`). Riot publishes neither MMR nor its RR formula. What is known: an MMR above your rank
//! makes wins give more than losses take, and below it the other way round. This reads that asymmetry back out of your
//! matches and blends it with the average rank of your lobbies. Everything here is an estimate. Pure.

use crate::career::{Update, tier_name};
use crate::matches::Details;
use crate::rounds::{PlayerMatch, round};
use crate::team::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const RR_PER_DIVISION: f64 = 5.0;
const W_LOBBY: f64 = 0.6;
const W_SPLIT: f64 = 0.4;
const MIN_REGRESSION: usize = 6;
const SPREAD_HIGH: f64 = 1.5;
const START_OF_ACT_MS: i64 = 3 * 24 * 3_600_000;
const FULL_SIDE: f64 = 3.0;
const FULL_SAMPLE: f64 = 3.0;
const MIN_RANKED_LOBBY: usize = 3;
/// A match this many games ago counts half (`Input::recent`).
const HALF_LIFE: f64 = 12.0;
/// The formula itself is a guess: no range is narrower than this many divisions to either side.
const LEAST_SPREAD: f64 = 0.5;
/// Fair coins before your own results are believed.
const PRIOR_GAMES: f64 = 10.0;
const CHANCE_GAMES: usize = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub result: char,
    pub round_diff: f64,
    pub total_rounds: i64,
    pub acs: f64,
    pub other_tiers: Vec<f64>,
    pub party: usize,
    pub score: Option<String>,
    pub map: Option<String>,
    pub character: Option<String>,
}

pub fn facts(d: &Details, who: &str) -> Option<Facts> {
    let me = d.players.iter().find(|p| p.subject == who)?;
    let pair = d.teams.iter().find(|t| t.team_id == me.team_id).zip(d.teams.iter().find(|t| t.team_id != me.team_id));
    Some(Facts {
        result: match pair {
            None => '-',
            Some((m, _)) if m.won => 'W',
            Some((m, o)) if !o.won && m.rounds_won == o.rounds_won => 'D',
            _ => 'L',
        },
        round_diff: pair.map_or(0.0, |(a, b)| (a.rounds_won - b.rounds_won) as f64),
        total_rounds: pair.map_or(0, |(a, b)| a.rounds_won + b.rounds_won),
        acs: if me.rounds_played > 0 { me.score / me.rounds_played as f64 } else { 0.0 },
        other_tiers: d.players.iter().filter(|p| p.subject != who).map(|p| p.tier.unwrap_or(0.0)).collect(),
        party: me.party_id.as_ref().map_or(0, |id| d.players.iter().filter(|p| p.party_id.as_ref() == Some(id)).count()),
        score: pair.map(|(a, b)| format!("{}-{}", a.rounds_won, b.rounds_won)),
        map: d.map_id.clone(),
        character: me.character_id.clone(),
    })
}

/// Everything the estimate is made from.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub updates: Vec<Update>,
    pub facts: HashMap<String, Facts>,
    pub tier: i64,
    pub rr: i64,
    /// The act now: its id and start.
    pub act: Option<(String, i64)>,
    pub now: i64,
    /// Who you queued with, by match. With it the lobby term is corrected for your premades.
    pub team: Option<HashMap<String, TeamFacts>>,
    pub premades: HashMap<String, PremadeInfo>,
    /// Your party's RR penalty right now, 0 to 1.
    pub penalty: Option<f64>,
    /// Each match is held against the rank it was played at, and newer ones count more. SexyVal adds the act's average
    /// gap to today's rank, so whoever climbed three divisions has a gap from down there counted from up here.
    pub recent: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confidence {
    #[default]
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchRow {
    pub match_id: String,
    pub start_time: i64,
    pub result: String,
    pub score: Option<String>,
    pub map_id: Option<String>,
    pub character_id: Option<String>,
    pub rr_earned: i64,
    pub tier_after: i64,
    pub rr_after: i64,
    pub lobby_avg: Option<f64>,
    pub excluded: Option<String>,
    /// Why the RR was what it was.
    pub tag: String,
    /// The estimate after this match.
    pub est_after: Option<f64>,
    pub stack: Stack,
    pub premades: Vec<String>,
    pub team_avg_tier: Option<f64>,
    pub enemy_avg_tier: Option<f64>,
    pub team_after: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enemy_stacks: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Forecast {
    pub wins_to_next: Option<i64>,
    pub next_tier: Option<i64>,
    pub loss_cost: Option<f64>,
    pub skip_possible: bool,
    /// What your party leaves of each win and loss, already counted in.
    pub rr_factor: Option<f64>,
    /// The share of wins that holds your rank, in percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub break_even: Option<f64>,
    /// How often you win, drawn towards a half while there are few games.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub win_chance: Option<f64>,
    /// RR for an average game at that rate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_game: Option<f64>,
    /// The chance of the next rank within ten games, in percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chance: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamSummary {
    pub window: usize,
    pub team_signal: Option<f64>,
    pub team_signal_se: Option<f64>,
    pub w_split_used: f64,
    pub w_team_used: f64,
    pub lobby_avg_solo: Option<f64>,
    pub lobby_avg_stacked: Option<f64>,
    /// What a 5-stack keeps of its RR.
    pub five: Option<f64>,
    pub stacks: Vec<StackRow>,
    pub squad: Vec<SquadRow>,
    pub randoms: Randoms,
    pub no_party_data: usize,
}

/// What your round-by-round impact does to the estimate.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Performance {
    pub matches: usize,
    pub swing: f64,
    pub trs: f64,
    pub offset: f64,
    pub base_tier_decimal: f64,
    pub base_rank_gap: Option<f64>,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Estimate {
    pub est_tier: i64,
    pub est_tier_decimal: f64,
    pub my_tier: i64,
    #[serde(rename = "myRR")]
    pub my_rr: i64,
    /// The truth is likely within this many divisions of the estimate, as far as the matches can tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread: Option<f64>,
    /// How far the RR split alone leans from your rank. It explains the estimate; it is not the estimate.
    pub gap_divisions: f64,
    pub rank_gap: Option<f64>,
    pub label: Option<String>,
    pub confidence: Confidence,
    #[serde(rename = "Gw")]
    pub win: f64,
    #[serde(rename = "Gl")]
    pub loss: f64,
    #[serde(rename = "GwRaw")]
    pub win_raw: f64,
    #[serde(rename = "GlRaw")]
    pub loss_raw: f64,
    pub lobby_avg: Option<f64>,
    pub win_rate10: Option<f64>,
    pub win_rate20: Option<f64>,
    pub forecast: Forecast,
    pub usable: usize,
    /// "regression" or "average".
    pub method: String,
    pub matches: Vec<MatchRow>,
    pub team: Option<TeamSummary>,
    pub performance: Option<Performance>,
}

fn gap_label(gap: f64) -> &'static str {
    match gap {
        1.5.. => "well above rank",
        0.5.. => "above rank",
        g if g > -0.5 => "at rank",
        g if g > -1.5 => "below rank",
        _ => "well below rank",
    }
}

/// The estimate against the rank, both in whole divisions as shown.
pub fn rank_label(est: f64, tier: i64) -> Option<String> {
    (est >= 3.0 && tier >= 3).then(|| gap_label(round(est) - tier as f64).into())
}

impl Estimate {
    /// Every number that follows from the estimate, rounded once, so two places can't disagree.
    fn set(&mut self, est: f64) {
        self.est_tier_decimal = if est == 0.0 { 0.0 } else { r1(est.clamp(3.0, 27.0)) };
        self.est_tier = round(self.est_tier_decimal) as i64;
        self.rank_gap = (self.est_tier_decimal != 0.0 && self.my_tier >= 3).then(|| r1(self.est_tier_decimal - self.my_tier as f64));
        self.label = rank_label(self.est_tier_decimal, self.my_tier);
    }
}

fn lobby_average(tiers: &[f64]) -> Option<f64> {
    some_mean(&tiers.iter().copied().filter(|t| *t >= 3.0).collect::<Vec<_>>())
}

struct Row<'a> {
    u: &'a Update,
    f: Option<&'a Facts>,
    out: Option<&'static str>,
    /// A 5-stack kept in the split: its RR is divided by this.
    scale: Option<f64>,
}

impl Row<'_> {
    fn rr(&self) -> f64 {
        self.u.rr_earned as f64 / self.scale.unwrap_or(1.0)
    }
    fn result(&self) -> char {
        match self.f.map(|f| f.result) {
            Some(r) if r != '-' => r,
            _ => match self.u.rr_earned {
                1.. => 'W',
                0 => 'D',
                _ => 'L',
            },
        }
    }
}

fn exclude(u: &Update, f: Option<&Facts>, act: Option<&str>) -> Option<&'static str> {
    if act.is_some_and(|a| !u.season_id.is_empty() && !u.season_id.eq_ignore_ascii_case(a)) {
        return Some("other act");
    }
    match f {
        _ if u.tier_before < 3 => Some("placement"),
        _ if u.afk_penalty != 0 => Some("afk"),
        Some(f) if f.result == 'D' => Some("draw"),
        Some(f) if f.total_rounds > 0 && f.total_rounds < 5 && u.rr_earned == 0 => Some("remake"),
        Some(f) if f.party >= 5 => Some("5-stack"),
        // Without details, no RR is a draw or a remake.
        None if u.rr_earned == 0 => Some("draw"),
        _ => None,
    }
}

/// y = b0 + b1·x1 + b2·x2 by least squares; `None` when it can't be told.
fn fit3(rows: &[(f64, f64, f64)]) -> Option<[f64; 3]> {
    if rows.len() < 3 {
        return None;
    }
    let sum = |f: fn(&(f64, f64, f64)) -> f64| rows.iter().map(f).sum::<f64>();
    let n = rows.len() as f64;
    let (x1, x2) = (sum(|r| r.1), sum(|r| r.2));
    let x12 = sum(|r| r.1 * r.2);
    let a = [[n, x1, x2], [x1, sum(|r| r.1 * r.1), x12], [x2, x12, sum(|r| r.2 * r.2)]];
    let b = [sum(|r| r.0), sum(|r| r.1 * r.0), sum(|r| r.2 * r.0)];
    let det = |m: &[[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = det(&a);
    if !d.is_finite() || d.abs() < 1e-9 * n.powi(3).max(1.0) {
        return None;
    }
    Some(std::array::from_fn(|i| {
        let mut m = a;
        for (r, row) in m.iter_mut().enumerate() {
            row[i] = b[r];
        }
        det(&m) / d
    }))
}

/// Average RR of the wins, or of the losses.
#[derive(Default)]
struct Side {
    /// With round margin and performance taken out.
    g: f64,
    raw: f64,
    coef: Option<[f64; 3]>,
}

/// How a match `age` games ago counts against the last one.
fn weight(age: usize) -> f64 {
    0.5f64.powf(age as f64 / HALF_LIFE)
}

fn weighted(x: impl Iterator<Item = (f64, f64)>) -> f64 {
    let (sum, all) = x.fold((0.0, 0.0), |a, (v, w)| (a.0 + v * w, a.1 + w));
    if all > 0.0 { sum / all } else { 0.0 }
}

/// Where a rank and its RR stand on the scale of tiers: the middle of a division is its whole number.
fn position(tier: i64, rr: i64) -> f64 {
    tier as f64 + (rr.clamp(0, 100) - 50) as f64 / 100.0
}

/// Mean and its standard error, for matches that count differently.
fn certainty(x: &[(f64, f64)]) -> Option<(f64, f64)> {
    let all: f64 = x.iter().map(|v| v.1).sum();
    let enough = all.powi(2) / x.iter().map(|v| v.1.powi(2)).sum::<f64>();
    let m = weighted(x.iter().copied());
    (x.len() >= 3).then(|| (m, (weighted(x.iter().map(|v| ((v.0 - m).powi(2), v.1))) / (enough - 1.0).max(1.0)).sqrt()))
}

/// The chance to reach 100 RR within so many games. A loss stops at 0: Riot shields the first one there.
fn reach(rr: i64, win: f64, loss: f64, p: f64, games: usize) -> f64 {
    let mut at = [0.0f64; 100];
    at[rr.clamp(0, 99) as usize] = 1.0;
    let mut there = 0.0;
    for _ in 0..games {
        let mut next = [0.0f64; 100];
        for (i, q) in at.iter().enumerate().filter(|x| *x.1 > 0.0) {
            match i + round(win).max(1.0) as usize {
                100.. => there += q * p,
                n => next[n] += q * p,
            }
            next[i.saturating_sub(round(loss).max(0.0) as usize)] += q * (1.0 - p);
        }
        at = next;
    }
    there
}

/// `weights`: only with `Input::recent`, how much each row counts.
fn side(rows: &[&Row], weights: Option<&[f64]>) -> Side {
    let raw = mean(&rows.iter().map(|r| r.rr().abs()).collect::<Vec<_>>());
    // One odd match (a rank shield, a double-RR event) shouldn't set the average.
    let mut rr: Vec<f64> = rows.iter().map(|r| r.rr()).collect();
    if rr.len() >= 4 {
        let mid = |x: Vec<f64>| {
            let mut x = x;
            x.sort_by(f64::total_cmp);
            x[x.len() / 2]
        };
        let m = mid(rr.clone());
        let reach = (4.0 * 1.4826 * mid(rr.iter().map(|v| (v - m).abs()).collect())).max(10.0);
        for v in &mut rr {
            *v = v.clamp(m - reach, m + reach);
        }
    }
    let with: Vec<(f64, f64, f64)> = rows.iter().zip(&rr).filter_map(|(r, y)| r.f.map(|f| (*y, f.round_diff, (f.acs - 200.0) / 100.0))).collect();
    if with.len() >= MIN_REGRESSION
        && let Some(c) = fit3(&with)
    {
        // What margin and performance gave is taken out of every match; what is left is averaged, newer ones first.
        let g = weights.map_or(c[0].abs(), |w| {
            let rest = rows.iter().zip(&rr).zip(w).map(|((r, y), w)| (r.f.map_or(*y, |f| y - c[1] * f.round_diff - c[2] * (f.acs - 200.0) / 100.0), *w));
            weighted(rest).abs()
        });
        return Side { g, raw, coef: Some(c) };
    }
    let plain: Vec<f64> = rows.iter().zip(&rr).map(|(r, y)| (y - r.u.perf_bonus.unwrap_or(0) as f64 / r.scale.unwrap_or(1.0)).abs()).collect();
    let g = weights.map_or_else(|| mean(&plain), |w| weighted(plain.iter().copied().zip(w.iter().copied())));
    Side { g, raw, coef: None }
}

fn plus(n: f64) -> String {
    format!("{}{n}", if n > 0.0 { "+" } else { "" })
}

fn tag(r: &Row, w: &Side, l: &Side) -> String {
    if let Some(s) = r.scale {
        return if s < 1.0 { format!("5-stack · RR ×{s:.2} (penalty)") } else { "5-stack · no penalty seen".into() };
    }
    if let Some(out) = r.out {
        return format!("excluded: {out}");
    }
    let rr = r.u.rr_earned as f64;
    if let Some(b) = r.u.perf_bonus.filter(|b| *b != 0) {
        return format!("performance bonus {}", plus(b as f64));
    }
    if let (Some(c), Some(f)) = ((if rr > 0.0 { w } else { l }).coef, r.f) {
        let margin = round(c[1] * f.round_diff);
        let perf = round(c[2] * (f.acs - 200.0) / 100.0);
        if margin.abs() >= 1.0 && margin.abs() >= perf.abs() {
            return format!("{} from round margin", plus(margin));
        }
        if perf.abs() >= 1.0 {
            return format!("{} from performance", plus(perf));
        }
    }
    let d = round(rr - if rr > 0.0 { w.raw } else { -l.raw });
    if d.abs() >= 2.0 {
        return format!("{} vs your average {}", plus(d), if rr > 0.0 { "win" } else { "loss" });
    }
    if rr > 0.0 {
        "a normal win"
    } else if rr < 0.0 {
        "a normal loss"
    } else {
        "no RR change"
    }
    .into()
}

pub fn estimate(input: &Input) -> Estimate {
    let mut updates = input.updates.clone();
    updates.sort_by_key(|u| u.start_time);
    core(input, &updates, (input.tier, input.rr), true)
}

fn core(input: &Input, updates: &[Update], (tier, rr): (i64, i64), full: bool) -> Estimate {
    let act = input.act.as_ref().map(|a| a.0.as_str());
    let mut rows: Vec<Row> = updates
        .iter()
        .map(|u| {
            let f = input.facts.get(&u.match_id);
            Row { u, f, out: exclude(u, f, act), scale: None }
        })
        .collect();
    let team_of = |r: &Row| input.team.as_ref().and_then(|t| t.get(&r.u.match_id));
    let stack_of = |r: &Row| team_of(r).map_or_else(|| r.f.and_then(|f| (1..=5).contains(&f.party).then_some(f.party as u8)), |t| t.stack);

    // 5-stacks are rescaled instead of left out when what they lose can be measured.
    let mut five = None;
    if input.team.is_some() {
        let seen: Vec<(f64, Stack)> = rows.iter().filter(|r| r.out.is_none_or(|o| o == "5-stack") && r.u.rr_earned != 0).map(|r| (r.u.rr_earned as f64, stack_of(r))).collect();
        if let (Some(w), Some(l)) = measure_five(&seen) {
            five = Some(f64::midpoint(w, l));
            for r in rows.iter_mut().filter(|r| r.out == Some("5-stack")) {
                let f = if r.u.rr_earned > 0 { w } else { l };
                r.out = None;
                r.scale = Some(if f < FIVE_PENALTY_BELOW { f } else { 1.0 });
            }
        } else {
            // Almost only 5-stacks. Wins of a normal size mean this one isn't cut, so its games count as they are.
            let mut wins: Vec<f64> = rows.iter().filter(|r| r.out == Some("5-stack") && r.u.rr_earned > 0).map(|r| r.u.rr_earned as f64).collect();
            wins.sort_by(f64::total_cmp);
            if wins.len() >= 3 && wins[wins.len() / 2] >= FIVE_FACE_VALUE_WIN {
                rows.iter_mut().filter(|r| r.out == Some("5-stack")).for_each(|r| r.out = None);
            }
        }
    }

    let usable: Vec<&Row> = rows.iter().filter(|r| r.out.is_none() && r.u.rr_earned != 0).collect();
    let (wins, losses): (Vec<&Row>, Vec<&Row>) = usable.iter().copied().partition(|r| r.u.rr_earned > 0);
    let counts: Vec<f64> = (0..usable.len()).rev().map(|age| if input.recent { weight(age) } else { 1.0 }).collect();
    let of = |won: bool| usable.iter().zip(&counts).filter(|(r, _)| (r.u.rr_earned > 0) == won).map(|(_, c)| *c).collect::<Vec<_>>();
    let (w, l) = if input.recent { (side(&wins, Some(&of(true))), side(&losses, Some(&of(false)))) } else { (side(&wins, None), side(&losses, None)) };
    let split = !wins.is_empty() && !losses.is_empty();
    let gap = if split { (w.g - l.g) / RR_PER_DIVISION } else { 0.0 };

    // A lobby where hardly anyone has a rank says little: those count only when there is nothing better.
    let all: Vec<(f64, usize, f64)> =
        usable.iter().zip(&counts).filter_map(|(r, c)| Some((r.f?, *c))).filter_map(|(f, c)| Some((lobby_average(&f.other_tiers)?, f.other_tiers.iter().filter(|t| **t >= 3.0).count(), c))).collect();
    let good: Vec<(f64, f64)> = all.iter().filter(|x| x.1 >= MIN_RANKED_LOBBY).map(|x| (x.0, x.2)).collect();
    let lobbies: Vec<(f64, f64)> = if good.is_empty() { all.iter().map(|x| (x.0, x.2)).collect() } else { good };
    let lobby = if input.recent { (!lobbies.is_empty()).then(|| weighted(lobbies.iter().copied())) } else { some_mean(&lobbies.iter().map(|x| x.0).collect::<Vec<_>>()) };
    let in_act = |u: &&Update| act.is_none_or(|a| u.season_id.is_empty() || u.season_id.eq_ignore_ascii_case(a));
    let my_tier = if tier >= 3 { tier } else { updates.iter().rfind(in_act).map_or(0, |u| u.tier_after) };

    let per: Vec<f64> = if split { usable.iter().map(|r| if r.u.rr_earned > 0 { r.rr().abs() - l.g } else { w.g - r.rr().abs() } / RR_PER_DIVISION).collect() } else { Vec::new() };
    let m = mean(&per);
    let spread = if per.len() > 1 { (per.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (per.len() - 1) as f64).sqrt() } else { 0.0 };

    let premade_mmr: HashMap<String, f64> = input.premades.iter().filter(|p| p.1.status == PremadeStatus::Ready).filter_map(|(p, i)| Some((p.clone(), i.est_mmr?))).collect();
    let signal: Vec<(&str, f64, Stack)> = if input.team.is_some() {
        usable
            .iter()
            .filter_map(|r| Some((r.u.match_id.as_str(), team_lobby_value(team_of(r), r.f.and_then(|f| lobby_average(&f.other_tiers)), &premade_mmr)?, team_of(r).and_then(|t| t.stack))))
            .collect()
    } else {
        Vec::new()
    };
    let team_signal = (signal.len() >= MIN_TEAM_SIGNAL).then(|| huber_mean(&signal.iter().map(|s| s.1).collect::<Vec<_>>())).flatten();
    let stacked = if signal.is_empty() { 0.0 } else { signal.iter().filter(|s| s.2.is_some_and(|n| n >= 2)).count() as f64 / signal.len() as f64 };

    // A split seen from one win and twenty losses is mostly that one win.
    // The rank the RR of these matches was given at.
    let from = if input.recent && !usable.is_empty() { weighted(usable.iter().zip(&counts).map(|(r, c)| (position(r.u.tier_before, r.u.rr_before), *c))) } else { my_tier as f64 };
    let from_split = (my_tier >= 3).then(|| from + gap * (wins.len().min(losses.len()) as f64 / FULL_SIDE).min(1.0));
    let (mut est, w_team) = match (team_signal, from_split, lobby) {
        (Some((t, se)), Some(s), _) => {
            // A solo-only window has nothing to correct for; the weights by certainty come in with stacked games.
            let w = stacked * team_weight(spread, usable.len(), se) + (1.0 - stacked) * W_LOBBY;
            (w * t + (1.0 - w) * s, w)
        }
        (Some((t, _)), None, _) => (t, 1.0),
        (None, Some(s), Some(l)) => (W_LOBBY * l + W_SPLIT * s, W_LOBBY),
        (None, None, Some(l)) => (l, 1.0),
        (None, s, None) => (s.unwrap_or(0.0), 0.0),
    };
    if usable.is_empty() {
        est = 0.0;
    } else if my_tier >= 3 {
        // The first games of an act start from the rank Riot just gave.
        est = my_tier as f64 + (est - my_tier as f64) * (usable.len() as f64 / FULL_SAMPLE).min(1.0);
    }
    let mut e = Estimate { my_tier, my_rr: rr, usable: usable.len(), ..Default::default() };
    e.set(est);
    if input.recent && split && my_tier >= 3 && usable.len() >= 5 {
        // How far the matches scatter around their own mean, for each of the two signals, by what it weighs.
        let part = |won: bool, g: f64| {
            let x: Vec<(f64, f64)> = usable.iter().zip(&counts).filter(|(r, _)| (r.u.rr_earned > 0) == won).map(|(r, c)| (r.rr().abs() - g, *c)).collect();
            certainty(&x).map_or(RR_PER_DIVISION, |c| c.1)
        };
        let by_split = part(true, w.g).hypot(part(false, l.g)) / RR_PER_DIVISION;
        let by_lobby = team_signal.map(|t| t.1).filter(|s| s.is_finite()).or_else(|| certainty(&lobbies).map(|c| c.1)).unwrap_or(1.0);
        // Four times out of five.
        let off = 1.28 * (w_team * by_lobby).hypot((1.0 - w_team) * by_split);
        e.spread = Some(r1(off.hypot(LEAST_SPREAD).min(4.0)));
    }
    if !full {
        return e;
    }

    let acting = updates.iter().filter(in_act).count();
    let excluded = if acting > 0 { rows.iter().filter(|r| r.out.is_some_and(|o| o != "other act")).count() as f64 / acting as f64 } else { 0.0 };
    let young = input.act.as_ref().is_some_and(|a| input.now - a.1 < START_OF_ACT_MS);
    e.confidence = if usable.len() < 5 || young || excluded > 0.4 {
        Confidence::Low
    } else if usable.len() > 10 && spread <= SPREAD_HIGH {
        Confidence::High
    } else {
        Confidence::Medium
    };
    let factor = input.penalty.filter(|p| *p > 0.0 && input.team.is_some()).map(|p| 1.0 - p);
    let (win_rr, loss_rr) = (w.raw * factor.unwrap_or(1.0), l.raw * factor.unwrap_or(1.0));
    let climbing = (3..27).contains(&my_tier);
    e.forecast = Forecast {
        wins_to_next: (win_rr > 0.0 && climbing).then(|| (((100 - rr.min(99)) as f64 / win_rr).ceil() as i64).max(1)),
        loss_cost: (loss_rr > 0.0).then(|| round(loss_rr)),
        next_tier: climbing.then_some(my_tier + 1),
        skip_possible: gap >= 2.0 && e.est_tier > my_tier,
        rr_factor: factor.map(r2),
        ..Default::default()
    };
    let decided: Vec<char> = rows.iter().rev().filter(|r| r.out != Some("other act")).map(Row::result).collect();
    let win_rate = |n: usize| {
        let l: Vec<&char> = decided.iter().take(n).filter(|r| matches!(r, 'W' | 'L')).collect();
        (!l.is_empty()).then(|| round(l.iter().filter(|r| ***r == 'W').count() as f64 / l.len() as f64 * 100.0))
    };
    (e.win_rate10, e.win_rate20) = (win_rate(10), win_rate(20));
    if input.recent && win_rr > 0.0 && loss_rr > 0.0 {
        let last: Vec<&char> = decided.iter().take(20).filter(|r| matches!(r, 'W' | 'L')).collect();
        let p = (last.iter().filter(|r| ***r == 'W').count() as f64 + PRIOR_GAMES / 2.0) / (last.len() as f64 + PRIOR_GAMES);
        let f = &mut e.forecast;
        (f.break_even, f.win_chance, f.per_game) = (Some(round(loss_rr / (win_rr + loss_rr) * 100.0)), Some(round(p * 100.0)), Some(r1(p * win_rr - (1.0 - p) * loss_rr)));
        // Above that a rank has no fixed hundred RR.
        f.chance = (3..24).contains(&my_tier).then(|| round(reach(rr, win_rr, loss_rr, p, CHANCE_GAMES) * 100.0));
    }
    e.gap_divisions = r1(gap);
    (e.win, e.loss, e.win_raw, e.loss_raw) = (r1(w.g), r1(l.g), r1(w.raw), r1(l.raw));
    e.lobby_avg = lobby.map(r1);
    e.method = if w.coef.is_some() && l.coef.is_some() { "regression" } else { "average" }.into();

    let at: HashMap<&str, usize> = rows.iter().enumerate().map(|(i, r)| (r.u.match_id.as_str(), i)).collect();
    e.matches = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let t = team_of(r);
            let so_far: Vec<f64> = signal.iter().filter(|s| at[s.0] <= i).map(|s| s.1).collect();
            let running = core(input, &updates[..=i], (r.u.tier_after, r.u.rr_after), false);
            MatchRow {
                match_id: r.u.match_id.clone(),
                start_time: r.u.start_time,
                result: r.result().to_string(),
                score: r.f.and_then(|f| f.score.clone()),
                map_id: r.f.and_then(|f| f.map.clone()),
                character_id: r.f.and_then(|f| f.character.clone()),
                rr_earned: r.u.rr_earned,
                tier_after: r.u.tier_after,
                rr_after: r.u.rr_after,
                lobby_avg: r.f.and_then(|f| lobby_average(&f.other_tiers)),
                excluded: r.out.map(str::to_owned),
                tag: tag(r, &w, &l),
                est_after: (running.usable > 0).then_some(running.est_tier_decimal),
                stack: input.team.as_ref().and_then(|_| stack_of(r)),
                premades: t.map(|t| t.premades.iter().map(|p| p.puuid.clone()).collect()).unwrap_or_default(),
                team_avg_tier: t.and_then(|t| t.team_tier).map(r1),
                enemy_avg_tier: t.and_then(|t| t.enemy_tier).map(r1),
                team_after: (so_far.len() >= MIN_TEAM_SIGNAL).then(|| huber_mean(&so_far)).flatten().map(|h| r1(h.0)),
                enemy_stacks: t.and_then(|t| enemy_stacks(&t.enemies)),
            }
        })
        .collect();

    if input.team.is_some() {
        let window: Vec<WindowMatch> = rows
            .iter()
            .filter(|r| r.out.is_none_or(|o| matches!(o, "draw" | "5-stack")))
            .map(|r| WindowMatch {
                id: r.u.match_id.clone(),
                start: r.u.start_time,
                rr: r.u.rr_earned as f64,
                result: r.result(),
                stack: stack_of(r),
                team: team_of(r).cloned(),
                map: r.f.and_then(|f| f.map.clone()),
                score: r.f.and_then(|f| f.score.clone()),
            })
            .collect();
        let lobbies = |f: fn(Stack) -> bool| some_mean(&usable.iter().filter(|r| f(stack_of(r))).filter_map(|r| lobby_average(&r.f?.other_tiers)).collect::<Vec<_>>()).map(r1);
        let (squad, randoms) = build_squad(&window, my_tier as f64, Some(e.est_tier_decimal).filter(|e| *e != 0.0), &input.premades);
        e.team = Some(TeamSummary {
            window: window.len(),
            team_signal: team_signal.map(|t| r1(t.0)),
            team_signal_se: team_signal.map(|t| t.1).filter(|s| s.is_finite()).map(r1),
            w_split_used: r2(1.0 - w_team),
            w_team_used: r2(w_team),
            lobby_avg_solo: lobbies(|s| s == Some(1)),
            lobby_avg_stacked: lobbies(|s| s.is_some_and(|n| n >= 2)),
            five: five.map(r2),
            stacks: stack_breakdown(&window),
            squad,
            randoms,
            no_party_data: window.iter().filter(|m| m.stack.is_none()).count(),
        });
    }
    e
}

/// Riot weighs how you play into RR and MMR, and an estimate from RR alone lags behind that. This moves it by your round
/// swing: less with few matches, capped, and much less from Immortal up.
pub fn with_performance(mut e: Estimate, lines: &[PlayerMatch]) -> Estimate {
    if e.usable == 0 || lines.len() < 3 {
        return e;
    }
    let rounds = lines.iter().map(|l| l.rounds).sum::<f64>().max(1.0);
    let swing = lines.iter().map(|l| l.swing * l.rounds).sum::<f64>() / rounds;
    let high = e.my_tier >= 24;
    let offset = r1((swing * (0.5 / 0.03)).clamp(-1.5, 1.5) * (lines.len() as f64 / 15.0).min(1.0) * if high { 0.35 } else { 1.0 });
    let note = if offset.abs() < 0.1 {
        "Your round impact matches your lobbies: no change.".into()
    } else {
        let s = swing * 100.0;
        format!(
            "{} ({}{s:.1}% per round over {} matches): {} division{}{}.",
            if offset > 0.0 { "You win more rounds than your seat would" } else { "You win fewer rounds than your seat would" },
            if swing > 0.0 { "+" } else { "" },
            lines.len(),
            plus(offset),
            if offset.abs() == 1.0 { "" } else { "s" },
            if high { " (counts less at Immortal and up)" } else { "" }
        )
    };
    let performance = Performance {
        matches: lines.len(),
        swing,
        trs: round(lines.iter().map(|l| l.trs).sum::<f64>() / lines.len() as f64),
        offset,
        base_tier_decimal: e.est_tier_decimal,
        base_rank_gap: e.rank_gap,
        note,
    };
    e.set(e.est_tier_decimal + offset);
    e.performance = Some(performance);
    e
}

/// What the estimate means for climbing.
pub fn climb_sentence(e: &Estimate) -> &'static str {
    if e.usable == 0 {
        return "Play a few competitive matches this act to get an estimate.";
    }
    let g = e.gap_divisions;
    match e.label.as_deref() {
        Some("well above rank") if g >= 0.5 => "You gain a lot more than you lose, so you should climb fast, and may skip a division, until your rank catches up.",
        Some("well above rank") => "Your lobbies are well above your rank, though your RR doesn’t show it yet. Wins should start to give more.",
        Some("above rank") if g >= 0.5 => "You gain more than you lose, so you’ll keep climbing faster than usual until your rank catches up.",
        Some("above rank") => "Your lobbies are above your rank, though your RR doesn’t show it yet. Climbing still takes more wins than losses.",
        Some("at rank") if g >= 0.5 => "Your estimate matches your rank, and wins give a little more than losses take, so an even record still climbs slowly.",
        Some("at rank") if g <= -0.5 => "Your estimate matches your rank, but losses take a little more than wins give, so climbing needs clearly more wins than losses.",
        Some("at rank") => "Wins and losses are about even: your rank is where your MMR is, so climbing needs a win rate above 50%.",
        Some("below rank") if g <= -0.5 => "Losses cost more than wins give, so your rank drifts down towards your MMR unless you win more than you lose.",
        Some("below rank") => "Your lobbies are below your rank, though your RR doesn’t show it yet. Losses may start to cost more.",
        Some("well below rank") if g <= -0.5 => "Losses cost a lot more than wins give: your rank is ahead of your MMR and will keep sliding until they meet.",
        Some("well below rank") => "Your lobbies are well below your rank, though your RR doesn’t show it yet. Losses may start to cost more.",
        _ => "Finish your placements to see how this compares with your rank.",
    }
}

/// "Gold 3" for a decimal tier.
pub fn name(t: f64) -> String {
    tier_name(t, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// The same dice every time.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as f64 / (1u64 << 31) as f64
        }
        /// About normal, one wide.
        fn bell(&mut self) -> f64 {
            (0..12).map(|_| self.roll()).sum::<f64>() - 6.0
        }
    }

    /// A made-up player whose MMR is known: their RR leans towards it by what the community believes, plus noise.
    fn career(seed: u64, mmr: f64, start: i64, games: usize) -> Input {
        let mut d = Dice(seed);
        let mut rr = start * 100 + 50;
        let mut input = Input { now: 1_000, act: None, ..Default::default() };
        for i in 0..games {
            let gap = mmr - (rr as f64 / 100.0 - 0.5);
            let won = d.roll() < 0.5 + (0.06 * gap).clamp(-0.3, 0.3);
            let earned = round(if won { 20.0 + 2.5 * gap + 2.0 * d.bell() } else { -20.0 + 2.5 * gap + 2.0 * d.bell() }) as i64;
            let earned = if won { earned.max(5) } else { earned.min(-5) };
            let before = rr;
            rr = (rr + earned).max(300);
            let id = format!("m{i}");
            input.updates.push(Update {
                match_id: id.clone(),
                start_time: i as i64,
                tier_before: before / 100,
                rr_before: before % 100,
                tier_after: rr / 100,
                rr_after: rr % 100,
                rr_earned: earned,
                ..Default::default()
            });
            let facts = Facts { result: if won { 'W' } else { 'L' }, total_rounds: 20, acs: 200.0, other_tiers: (0..9).map(|_| round(mmr + d.bell())).collect(), party: 1, ..Default::default() };
            input.facts.insert(id, facts);
        }
        (input.tier, input.rr) = (rr / 100, rr % 100);
        input
    }

    /// Root mean square error in divisions over many careers, and how often the truth was inside the range.
    fn error(mmr: f64, start: i64, recent: bool) -> (f64, f64) {
        let (mut sum, mut inside) = (0.0, 0);
        for seed in 1..=200 {
            let e = estimate(&Input { recent, ..career(seed, mmr, start, 25) });
            sum += (e.est_tier_decimal - mmr).powi(2);
            inside += usize::from(e.spread.is_some_and(|s| (e.est_tier_decimal - mmr).abs() <= s + 0.05));
        }
        ((sum / 200.0).sqrt(), inside as f64 / 200.0)
    }

    /// 0.52 to 0.10 divisions off for who climbed, 0.50 to 0.09 for who fell, 0.23 to 0.09 for who stayed.
    #[test]
    fn who_climbed_or_fell_is_no_longer_thrown_off_by_their_old_rank() {
        for (what, mmr, start, better) in [("climbed", 21.0, 17, 0.7), ("fell", 15.0, 19, 0.7), ("stayed", 18.0, 18, 1.15)] {
            let ((old, _), (new, inside)) = (error(mmr, start, false), error(mmr, start, true));
            assert!(new <= old * better, "{what}: {old} -> {new}");
            assert!(inside >= 0.75, "{what}: inside the range {inside}");
        }
    }

    #[test]
    fn climbing_is_plain_arithmetic() {
        assert_eq!((reach(99, 20.0, 20.0, 1.0, 1), reach(0, 20.0, 20.0, 1.0, 4), reach(0, 20.0, 20.0, 1.0, 5)), (1.0, 0.0, 1.0));
        // From 80: win, or lose and win twice.
        assert!((reach(80, 20.0, 20.0, 0.5, 3) - 0.625).abs() < 1e-9);
        assert_eq!(reach(0, 20.0, 20.0, 0.0, 10), 0.0);
        let f = estimate(&Input { recent: true, ..career(7, 20.0, 19, 25) }).forecast;
        let (even, p, each) = (f.break_even.unwrap(), f.win_chance.unwrap(), f.per_game.unwrap());
        assert!((30.0..60.0).contains(&even) && (each > 0.0) == (p > even), "{even} {p} {each}");
        assert_eq!(position(21, 50), 21.0);
    }

    #[test]
    fn as_in_sexyval_nothing_new_is_said_and_one_match_has_no_range() {
        let e = estimate(&career(3, 20.0, 19, 25));
        assert_eq!((e.spread, e.forecast.break_even, e.forecast.chance), (None, None, None));
        assert_eq!(estimate(&Input { recent: true, ..career(3, 20.0, 19, 1) }).spread, None);
    }
}
