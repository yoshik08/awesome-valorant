//! Who you queue with (`shared/team.ts`): how that moves your lobbies and your RR, and a report on everyone you play with.
//!
//! Matchmaking balances teams, not players: a lobby reflects your party's MMR, not yours. RR stays personal, but wins and
//! losses are shared. Every number here is our own estimate. Pure.

use crate::matches::{Details, Player};
use crate::rounds::round;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const HUBER_DELTA: f64 = 1.5;
const SPLIT_FLOOR: f64 = 0.6;
const TEAM_FLOOR: f64 = 0.8;
pub const MIN_TEAM_SIGNAL: usize = 3;
pub const FIVE_PENALTY_BELOW: f64 = 0.85;
pub const FIVE_FACE_VALUE_WIN: f64 = 15.0;
const MIN_FIVE_SAMPLES: usize = 3;
const K_SHRINK: f64 = 5.0;
const RIDGE_LAMBDA: f64 = 3.0;
const BOOTSTRAP_N: usize = 1000;
/// Premades with fewer shared games are listed, never ranked.
const MIN_RANKED_GAMES: usize = 3;
const MIN_BASELINE_GAMES: usize = 3;
const Z_SD_FLOOR: f64 = 25.0;

/// 1 to 5, or unknown without party data.
pub type Stack = Option<u8>;

pub(crate) fn mean(x: &[f64]) -> f64 {
    if x.is_empty() { 0.0 } else { x.iter().sum::<f64>() / x.len() as f64 }
}
pub(crate) fn some_mean(x: &[f64]) -> Option<f64> {
    (!x.is_empty()).then(|| mean(x))
}
pub(crate) fn r1(n: f64) -> f64 {
    round(n * 10.0) / 10.0
}
pub(crate) fn r2(n: f64) -> f64 {
    round(n * 100.0) / 100.0
}
fn sd(x: &[f64]) -> f64 {
    if x.len() < 2 {
        return 0.0;
    }
    let m = mean(x);
    (x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (x.len() - 1) as f64).sqrt()
}
fn median(x: &[f64]) -> f64 {
    let mut s = x.to_vec();
    s.sort_by(f64::total_cmp);
    let h = s.len() / 2;
    match s.len() {
        0 => 0.0,
        n if n % 2 == 1 => s[h],
        _ => f64::midpoint(s[h - 1], s[h]),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mate {
    pub puuid: String,
    pub tier: f64,
    pub premade: bool,
    pub party: Option<String>,
    pub acs: f64,
    pub character: Option<String>,
    pub name: Option<(String, String)>,
    pub card: Option<String>,
}

/// One match as your team saw it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamFacts {
    pub stack: Stack,
    pub me: Mate,
    pub premades: Vec<Mate>,
    pub randoms: Vec<Mate>,
    pub enemies: Vec<Mate>,
    pub team_tier: Option<f64>,
    pub enemy_tier: Option<f64>,
    pub place: usize,
    /// Everyone on your team by ACS, 1 is the top.
    pub places: HashMap<String, usize>,
    /// How far each ACS lies from the lobby's.
    pub z: HashMap<String, f64>,
}

fn acs_of(p: &Player) -> f64 {
    if p.rounds_played > 0 { p.score / p.rounds_played as f64 } else { 0.0 }
}

pub fn team_facts(d: &Details, who: &str) -> Option<TeamFacts> {
    let me = d.players.iter().find(|p| p.subject == who)?;
    if !d.teams.iter().any(|t| t.team_id == me.team_id) || !d.teams.iter().any(|t| t.team_id != me.team_id) {
        return None;
    }
    let team: Vec<&Player> = d.players.iter().filter(|p| p.team_id == me.team_id).collect();
    let party = me.party_id.as_ref().map_or(0, |id| team.iter().filter(|p| p.party_id.as_ref() == Some(id)).count());
    let stack = (1..=5).contains(&party).then_some(party as u8);
    let mate = |p: &Player| Mate {
        puuid: p.subject.clone(),
        tier: p.tier.unwrap_or(0.0),
        premade: stack.is_some() && p.subject != who && p.party_id == me.party_id,
        party: p.party_id.clone(),
        acs: acs_of(p),
        character: p.character_id.clone(),
        name: p.game_name.clone().filter(|n| !n.is_empty()).map(|n| (n, p.tag_line.clone().unwrap_or_default())),
        card: p.card_id.clone(),
    };
    let (premades, randoms) = team.iter().filter(|p| p.subject != who).map(|p| mate(p)).partition(|m: &Mate| m.premade);
    let all: Vec<&Player> = d.players.iter().filter(|p| p.rounds_played > 0).collect();
    let acs: Vec<f64> = all.iter().map(|p| acs_of(p)).collect();
    let m = mean(&acs);
    let spread = (acs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / acs.len().max(1) as f64).sqrt().max(Z_SD_FLOOR);
    let mut order = team.clone();
    order.sort_by(|a, b| acs_of(b).total_cmp(&acs_of(a)));
    let places: HashMap<String, usize> = order.iter().enumerate().map(|(i, p)| (p.subject.clone(), i + 1)).collect();
    let enemies: Vec<Mate> = d.players.iter().filter(|p| p.team_id != me.team_id).map(mate).collect();
    let ranked = |l: &[f64]| some_mean(&l.iter().copied().filter(|t| *t >= 3.0).collect::<Vec<_>>());
    Some(TeamFacts {
        stack,
        me: mate(me),
        premades,
        randoms,
        team_tier: ranked(&team.iter().map(|p| p.tier.unwrap_or(0.0)).collect::<Vec<_>>()),
        enemy_tier: ranked(&enemies.iter().map(|m| m.tier).collect::<Vec<_>>()),
        enemies,
        place: places.get(who).copied().unwrap_or(1),
        z: all.iter().map(|p| (p.subject.clone(), (acs_of(p) - m) / spread)).collect(),
        places,
    })
}

/// The other side's party sizes: "2+3", "solo"; `None` without party data.
pub fn enemy_stacks(enemies: &[Mate]) -> Option<String> {
    if enemies.is_empty() || enemies.iter().any(|e| e.party.as_ref().is_none_or(String::is_empty)) {
        return None;
    }
    let mut n: HashMap<&str, usize> = HashMap::new();
    for p in enemies.iter().filter_map(|e| e.party.as_deref()) {
        *n.entry(p).or_default() += 1;
    }
    let mut sizes: Vec<usize> = n.into_values().filter(|s| *s >= 2).collect();
    sizes.sort_unstable();
    Some(if sizes.is_empty() { "solo".into() } else { sizes.iter().map(ToString::to_string).collect::<Vec<_>>().join("+") })
}

/// What stands in for a teammate's MMR: a premade's estimate when known, else their rank.
fn proxy(m: &Mate, known: &HashMap<String, f64>) -> Option<f64> {
    known.get(&m.puuid).filter(|_| m.premade).copied().or((m.tier >= 3.0).then_some(m.tier))
}

/// Your MMR as the balance of the two teams implies it. `None` with too few ranked players.
pub fn implied_me(t: &TeamFacts, known: &HashMap<String, f64>) -> Option<f64> {
    let enemy: Vec<f64> = t.enemies.iter().map(|m| m.tier).filter(|t| *t >= 3.0).collect();
    let premades: Vec<f64> = t.premades.iter().filter_map(|m| proxy(m, known)).collect();
    let randoms: Vec<f64> = t.randoms.iter().filter_map(|m| proxy(m, known)).collect();
    if enemy.len() < 4 || premades.len() + randoms.len() < 3 {
        return None;
    }
    let k = 1.0 + premades.len() as f64;
    let party = ((k + randoms.len() as f64) * mean(&enemy) - randoms.iter().sum::<f64>()) / k;
    Some(k * party - premades.iter().sum::<f64>())
}

/// Stacked games are corrected for premades; solo ones are the plain lobby average, with a quarter of the noise.
pub fn team_lobby_value(t: Option<&TeamFacts>, lobby: Option<f64>, known: &HashMap<String, f64>) -> Option<f64> {
    match t {
        Some(t) if t.stack.is_some_and(|s| s > 1) => implied_me(t, known),
        _ => lobby,
    }
}

/// A mean that odd values can't pull far, and its standard error.
pub fn huber_mean(x: &[f64]) -> Option<(f64, f64)> {
    if x.is_empty() {
        return None;
    }
    let mut mu = median(x);
    for _ in 0..100 {
        let (mut sw, mut swx) = (0.0, 0.0);
        for v in x {
            let d = (v - mu).abs();
            let w = if d <= HUBER_DELTA { 1.0 } else { HUBER_DELTA / d };
            sw += w;
            swx += w * v;
        }
        let next = swx / sw;
        let close = (next - mu).abs() < 1e-9;
        mu = next;
        if close {
            break;
        }
    }
    Some((mu, if x.len() > 1 { sd(x) / (x.len() as f64).sqrt() } else { f64::INFINITY }))
}

/// How much the team signal counts against the RR split, by how sure each is.
pub fn team_weight(spread: f64, n: usize, se: f64) -> f64 {
    let vs = if n > 0 { spread * spread / n as f64 } else { f64::INFINITY } + SPLIT_FLOOR * SPLIT_FLOOR;
    let vt = if se.is_finite() { se * se } else { f64::INFINITY } + TEAM_FLOOR * TEAM_FLOOR;
    let (a, b) = (1.0 / vs, if vt.is_finite() { 1.0 / vt } else { 0.0 });
    if a + b > 0.0 { b / (a + b) } else { 0.0 }
}

/// How much of its RR a 5-stack keeps, for wins and losses, against solo, duo and trio games.
pub fn measure_five(rows: &[(f64, Stack)]) -> (Option<f64>, Option<f64>) {
    let side = |sign: f64| {
        let of = |f: fn(Stack) -> bool| rows.iter().filter(|r| f(r.1) && r.0 * sign > 0.0).map(|r| r.0.abs()).collect::<Vec<_>>();
        let (five, small) = (of(|s| s == Some(5)), of(|s| matches!(s, Some(1..=3))));
        (five.len() >= MIN_FIVE_SAMPLES && small.len() >= MIN_FIVE_SAMPLES).then(|| median(&small)).filter(|b| *b > 0.0).map(|b| median(&five) / b)
    };
    (side(1.0), side(-1.0))
}

/// A 5-stack of these tiers lies outside the usual rank window (as players report it), or has an Immortal in it.
fn five_stack_risk(tiers: &[f64]) -> bool {
    let ranked: Vec<f64> = tiers.iter().copied().filter(|t| *t >= 3.0).collect();
    let top = ranked.iter().copied().fold(0.0, f64::max);
    let low = ranked.iter().copied().fold(f64::MAX, f64::min);
    top >= 24.0 || (ranked.len() > 1 && top - low > if top <= 14.0 { 6.0 } else { 3.0 })
}

/// Least squares with a penalty on some of the coefficients.
fn ridge(rows: &[(f64, Vec<f64>)], penalised: &[bool]) -> Option<Vec<f64>> {
    let k = penalised.len();
    if rows.is_empty() || k == 0 {
        return None;
    }
    let mut a = vec![vec![0.0; k]; k];
    let mut b = vec![0.0; k];
    for (y, x) in rows {
        for i in 0..k {
            b[i] += x[i] * y;
            for j in 0..k {
                a[i][j] += x[i] * x[j];
            }
        }
    }
    for i in (0..k).filter(|i| penalised[*i]) {
        a[i][i] += RIDGE_LAMBDA;
    }
    let scale = (0..k).map(|i| a[i][i].abs()).fold(1.0, f64::max);
    for c in 0..k {
        let mut pivot = c;
        for r in c + 1..k {
            if a[r][c].abs() > a[pivot][c].abs() {
                pivot = r;
            }
        }
        if a[pivot][c].abs() < 1e-9 * scale {
            return None;
        }
        a.swap(c, pivot);
        b.swap(c, pivot);
        for r in c + 1..k {
            let f = a[r][c] / a[c][c];
            for j in c..k {
                a[r][j] -= f * a[c][j];
            }
            b[r] -= f * b[c];
        }
    }
    let mut beta = vec![0.0; k];
    for i in (0..k).rev() {
        beta[i] = (b[i] - (i + 1..k).map(|j| a[i][j] * beta[j]).sum::<f64>()) / a[i][i];
    }
    beta.iter().all(|x| x.is_finite()).then_some(beta)
}

/// One match of the window: this act, no placements, no AFK, no remakes.
#[derive(Clone, Debug, Default)]
pub struct WindowMatch {
    pub id: String,
    pub start: i64,
    pub rr: f64,
    /// 'W', 'L' or 'D'.
    pub result: char,
    pub stack: Stack,
    pub team: Option<TeamFacts>,
    pub map: Option<String>,
    pub score: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StackRow {
    pub stack: Stack,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
    pub draws: usize,
    pub win_rate: Option<f64>,
    #[serde(rename = "avgWinRR")]
    pub avg_win: Option<f64>,
    #[serde(rename = "avgLossRR")]
    pub avg_loss: Option<f64>,
    pub rr_per_game: Option<f64>,
}

pub fn stack_breakdown(rows: &[WindowMatch]) -> Vec<StackRow> {
    let mut keys: Vec<Stack> = vec![Some(1), Some(2), Some(3), Some(5), None];
    if rows.iter().any(|r| r.stack == Some(4)) {
        keys.insert(3, Some(4));
    }
    keys.into_iter()
        .map(|stack| {
            let g: Vec<&WindowMatch> = rows.iter().filter(|r| r.stack == stack).collect();
            let of = |c: char| g.iter().filter(|r| r.result == c).map(|r| r.rr).collect::<Vec<_>>();
            let (w, l) = (of('W'), of('L'));
            let decided = w.len() + l.len();
            StackRow {
                stack,
                games: g.len(),
                wins: w.len(),
                losses: l.len(),
                draws: g.len() - decided,
                win_rate: (decided > 0).then(|| r1(w.len() as f64 / decided as f64 * 100.0)),
                avg_win: some_mean(&w).map(r1),
                avg_loss: some_mean(&l).map(r1),
                rr_per_game: some_mean(&g.iter().map(|r| r.rr).collect::<Vec<_>>()).map(r1),
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PremadeStatus {
    Loading,
    Ready,
    Unavailable,
    /// Not looked up: too few games together, or not among the six you play with most.
    #[default]
    Skipped,
}

/// What a premade's own data says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PremadeInfo {
    pub status: PremadeStatus,
    pub tier: Option<f64>,
    pub est_mmr: Option<f64>,
    pub gap_label: Option<String>,
    pub rr_by_match: HashMap<String, f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SharedGame {
    pub match_id: String,
    pub start_time: i64,
    pub map_id: Option<String>,
    pub result: String,
    pub score: Option<String>,
    #[serde(rename = "yourRR")]
    pub your_rr: f64,
    #[serde(rename = "theirRR")]
    pub their_rr: Option<f64>,
    pub your_acs: f64,
    pub their_acs: f64,
    pub your_place: usize,
    pub their_place: usize,
    pub bottom_frag: Option<String>,
    pub their_agent: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SquadRow {
    pub puuid: String,
    pub status: PremadeStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<(String, String)>,
    pub card_id: Option<String>,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
    pub draws: usize,
    pub without_games: usize,
    /// Your RR a game with them minus without, pulled towards zero for few games, with its 80 % interval.
    pub shrunk_delta: Option<f64>,
    pub interval: Option<(f64, f64)>,
    /// RR a game that is down to them, with other premades and the lobby's difficulty held fixed.
    pub beta: Option<f64>,
    pub mean_z_losses: Option<f64>,
    pub bottom_frag_losses: Option<f64>,
    pub their_tier: Option<f64>,
    pub their_est_mmr: Option<f64>,
    pub their_gap_label: Option<String>,
    /// Your estimate minus theirs: positive means they pull your lobby down.
    pub mmr_gap_vs_you: Option<f64>,
    pub penalty_risk: bool,
    /// -100 to 100: positive costs you.
    pub drain: f64,
    pub rr_cost_estimate: Option<f64>,
    pub verdict: String,
    pub eligible: bool,
    pub thin_baseline: bool,
    pub shared: Vec<SharedGame>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Randoms {
    pub games: usize,
    pub appearances: usize,
    pub mean_tier: Option<f64>,
    pub your_tier: f64,
    pub mean_z: Option<f64>,
    pub bottom_frag_losses: Option<f64>,
    #[serde(rename = "soloRRPerGame")]
    pub solo_rr: Option<f64>,
}

/// A small random generator seeded from a text, so an interval is the same every time.
struct Rng(u32);
impl Rng {
    fn new(seed: &str) -> Self {
        Self(seed.encode_utf16().fold(2_166_136_261u32, |h, c| (h ^ u32::from(c)).wrapping_mul(16_777_619)))
    }
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

fn bootstrap(values: &[f64], baseline: f64, seed: &str) -> (f64, f64) {
    let mut rng = Rng::new(seed);
    let n = values.len();
    let mut out: Vec<f64> = (0..BOOTSTRAP_N).map(|_| (0..n).map(|_| values[(rng.next() * n as f64) as usize]).sum::<f64>() / n as f64 - baseline).collect();
    out.sort_by(f64::total_cmp);
    let last = (BOOTSTRAP_N - 1) as f64;
    (out[(0.1 * last).floor() as usize], out[(0.9 * last).ceil() as usize])
}

fn part(x: Option<f64>, scale: f64) -> f64 {
    x.filter(|x| x.is_finite()).map_or(0.0, |x| (x / scale).clamp(-1.0, 1.0))
}

/// Everyone you queued with, most costly first, and the randoms as one line.
pub fn build_squad(matches: &[WindowMatch], my_tier: f64, my_est: Option<f64>, premades: &HashMap<String, PremadeInfo>) -> (Vec<SquadRow>, Randoms) {
    let known: Vec<(&WindowMatch, &TeamFacts)> = matches.iter().filter(|m| m.stack.is_some()).filter_map(|m| Some((m, m.team.as_ref()?))).collect();
    let mut ids: Vec<&str> = Vec::new();
    let mut seen = HashSet::new();
    for p in known.iter().flat_map(|k| &k.1.premades) {
        if seen.insert(p.puuid.as_str()) {
            ids.push(&p.puuid);
        }
    }
    let has = |t: &TeamFacts, id: &str| t.premades.iter().any(|p| p.puuid == id);

    // How hard each lobby was, with premades counted at their estimate: by rank alone this would soak up the very effect
    // that is to be put down to them.
    let est: HashMap<String, f64> = premades.iter().filter(|p| p.1.status == PremadeStatus::Ready).filter_map(|(p, i)| Some((p.clone(), i.est_mmr?))).collect();
    let harder: Vec<Option<f64>> = known
        .iter()
        .map(|(_, t)| {
            let l: Vec<f64> = (t.me.tier >= 3.0).then_some(t.me.tier).into_iter().chain(t.premades.iter().chain(&t.randoms).filter_map(|m| proxy(m, &est))).collect();
            Some(t.enemy_tier? - some_mean(&l)?)
        })
        .collect();
    let average = mean(&harder.iter().flatten().copied().collect::<Vec<_>>());
    let harder: Vec<f64> = harder.into_iter().map(|h| h.map_or(0.0, |h| h - average)).collect();
    let fives = known.iter().filter(|k| k.0.stack == Some(5)).count();
    let use_five = fives > 0 && fives < known.len();
    let use_lobby = harder.iter().any(|h| h.abs() > 1e-9);
    let design: Vec<Vec<f64>> = known
        .iter()
        .zip(&harder)
        .map(|((m, t), h)| {
            let mut x = vec![1.0];
            x.extend(ids.iter().map(|id| f64::from(u8::from(has(t, id)))));
            x.extend(use_five.then(|| f64::from(u8::from(m.stack == Some(5)))));
            x.extend(use_lobby.then_some(*h));
            x
        })
        .collect();
    let mut penalised = vec![false];
    penalised.extend(ids.iter().map(|_| true));
    penalised.extend(use_five.then_some(false));
    penalised.extend(use_lobby.then_some(false));
    let rows: Vec<(f64, Vec<f64>)> = known.iter().zip(&design).map(|(k, x)| (k.0.rr, x.clone())).collect();
    let model = (known.len() >= 3).then(|| ridge(&rows, &penalised)).flatten();
    // What the model expects without any premade: from a 5-stack's penalty and the lobby alone.
    let plain = |i: usize| model.as_ref().map_or(0.0, |b| b[0] + (1 + ids.len()..b.len()).map(|c| b[c] * design[i][c]).sum::<f64>());

    let mut out: Vec<SquadRow> = ids
        .iter()
        .enumerate()
        .map(|(j, id)| {
            let info = premades.get(*id);
            let with: Vec<(usize, &WindowMatch, &TeamFacts)> = known.iter().enumerate().filter(|(_, k)| has(k.1, id)).map(|(i, k)| (i, k.0, k.1)).collect();
            let without: Vec<f64> = known.iter().filter(|k| !has(k.1, id)).map(|k| k.0.rr).collect();
            let rr: Vec<f64> = with.iter().map(|w| w.1.rr).collect();
            let n = with.len();
            let base = some_mean(&without);
            let delta = base.map(|b| mean(&rr) - b);
            let shrink = n as f64 / (n as f64 + K_SHRINK);
            let interval = base.zip(delta).map(|(b, d)| {
                let (lo, hi) = if n >= 8 {
                    let h = 1.2816 * sd(&rr) / (n as f64).sqrt();
                    (d - h, d + h)
                } else {
                    let l: Vec<&str> = with.iter().map(|w| w.1.id.as_str()).collect();
                    bootstrap(&rr, b, &format!("squad:{id}:{}", l.join(",")))
                };
                (r1(lo * shrink), r1(hi * shrink))
            });
            let mut newest = with.clone();
            newest.sort_by_key(|w| std::cmp::Reverse(w.1.start));
            let line = |t: &TeamFacts| t.premades.iter().find(|p| p.puuid == **id).cloned().unwrap_or_default();
            let latest = line(newest[0].2);
            let lost: Vec<&TeamFacts> = with.iter().filter(|w| w.1.result == 'L').map(|w| w.2).collect();
            let z = some_mean(&lost.iter().filter_map(|t| t.z.get(*id).copied()).collect::<Vec<_>>());
            let bottom = (!lost.is_empty()).then(|| lost.iter().filter(|t| t.places.get(*id) == Some(&t.places.len())).count() as f64 / lost.len() as f64);
            let gap = my_est.zip(info.and_then(|i| i.est_mmr)).map(|(a, b)| a - b);
            let beta = model.as_ref().map(|b| b[1 + j]);
            let shrunk = delta.map(|d| d * shrink);
            let thin = without.len() < MIN_BASELINE_GAMES;
            let drain = 100.0 * (0.45 * part(beta.map(|b| -b), 8.0) + 0.25 * if thin { 0.0 } else { part(shrunk.map(|s| -s), 8.0) } + 0.2 * part(z.map(|z| -z), 1.0) + 0.1 * part(gap, 2.0));
            let count = |c| with.iter().filter(|w| w.1.result == c).count();
            let (wins, losses) = (count('W'), count('L'));
            SquadRow {
                puuid: (*id).into(),
                status: info.map_or(PremadeStatus::Skipped, |i| i.status),
                name: latest.name.clone(),
                card_id: latest.card.clone(),
                games: n,
                wins,
                losses,
                draws: n - wins - losses,
                without_games: without.len(),
                shrunk_delta: shrunk.map(r1),
                interval,
                beta: beta.map(r1),
                mean_z_losses: z,
                bottom_frag_losses: bottom,
                their_tier: info.and_then(|i| i.tier),
                their_est_mmr: info.and_then(|i| i.est_mmr).map(r1),
                their_gap_label: info.and_then(|i| i.gap_label.clone()),
                mmr_gap_vs_you: gap.map(r1),
                penalty_risk: five_stack_risk(&[my_tier, info.and_then(|i| i.tier).unwrap_or(latest.tier)]),
                drain: round(drain),
                rr_cost_estimate: model.as_ref().map(|_| round(with.iter().map(|w| w.1.rr - plain(w.0)).sum())),
                eligible: n >= MIN_RANKED_GAMES,
                verdict: "not enough games".into(),
                thin_baseline: thin,
                shared: newest
                    .iter()
                    .map(|(_, m, t)| {
                        let them = line(t);
                        SharedGame {
                            match_id: m.id.clone(),
                            start_time: m.start,
                            map_id: m.map.clone(),
                            result: m.result.to_string(),
                            score: m.score.clone(),
                            your_rr: m.rr,
                            their_rr: info.and_then(|i| i.rr_by_match.get(&m.id).copied()),
                            your_acs: round(t.me.acs),
                            their_acs: round(them.acs),
                            your_place: t.place,
                            their_place: t.places.get(*id).copied().unwrap_or(0),
                            bottom_frag: t.places.iter().find(|p| *p.1 == t.places.len()).map(|p| p.0.clone()),
                            their_agent: them.character,
                        }
                    })
                    .collect(),
            }
        })
        .collect();

    out.sort_by(|a, b| b.eligible.cmp(&a.eligible).then(if a.eligible && b.eligible { b.drain.total_cmp(&a.drain) } else { std::cmp::Ordering::Equal }).then(b.games.cmp(&a.games)));
    let ranked = out.iter().filter(|r| r.eligible).count();
    for r in &mut out[..ranked] {
        r.verdict = if r.drain >= 10.0 {
            "costs you RR"
        } else if r.drain <= -10.0 {
            "helps you"
        } else {
            "neutral"
        }
        .into();
    }
    if let Some(r) = out[..ranked].first_mut().filter(|r| r.drain >= 25.0 && r.games >= 5) {
        r.verdict = "biggest drain".into();
    }
    if ranked > 1
        && let Some(r) = out[..ranked].last_mut().filter(|r| r.drain <= -25.0 && r.games >= 5)
    {
        r.verdict = "best partner".into();
    }

    let met: Vec<(&WindowMatch, &TeamFacts, &Mate)> = known.iter().flat_map(|(m, t)| t.randoms.iter().map(move |r| (*m, *t, r))).collect();
    let lost: Vec<_> = met.iter().filter(|x| x.0.result == 'L').collect();
    let randoms = Randoms {
        games: known.iter().filter(|k| !k.1.randoms.is_empty()).count(),
        appearances: met.len(),
        mean_tier: some_mean(&met.iter().map(|x| x.2.tier).filter(|t| *t >= 3.0).collect::<Vec<_>>()).map(r1),
        your_tier: my_tier,
        mean_z: some_mean(&met.iter().filter_map(|x| x.1.z.get(&x.2.puuid).copied()).collect::<Vec<_>>()).map(r2),
        bottom_frag_losses: (!lost.is_empty()).then(|| r2(lost.iter().filter(|x| x.1.places.get(&x.2.puuid) == Some(&x.1.places.len())).count() as f64 / lost.len() as f64)),
        solo_rr: some_mean(&known.iter().filter(|k| k.0.stack == Some(1)).map(|k| k.0.rr).collect::<Vec<_>>()).map(r1),
    };
    (out, randoms)
}
