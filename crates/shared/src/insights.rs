//! Your own history as compact rows (`shared/warehouse.ts`), and what stands out in it (`shared/insights.ts`). An insight
//! is only made when a test says the difference is unlikely to be chance, and it says which test. Pure.

use crate::career::Update;
use crate::matches::Details;
use crate::rounds::round;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryRow {
    pub match_id: String,
    pub t: i64,
    pub queue: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub result: String,
    pub rw: i64,
    pub rl: i64,
    pub rounds: i64,
    pub k: i64,
    pub d: i64,
    pub a: i64,
    pub acs: i64,
    pub adr: Option<f64>,
    pub hs: Option<f64>,
    pub fk: Option<f64>,
    pub fd: Option<f64>,
    /// Rounds won and played on each side, when the sides are known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atk: Option<(i64, i64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub def: Option<(i64, i64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rr: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier_after: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rr_after: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
}

/// Halves of 12 rounds, Red attacks first, overtime swaps every round.
fn attacks(team: &str, n: i64) -> bool {
    let red = match n {
        ..12 => true,
        12..24 => false,
        _ => (n - 24) % 2 == 0,
    };
    (team == "Red") == red
}

pub fn history_row(d: &Details, who: &str) -> Option<HistoryRow> {
    let p = d.players.iter().find(|p| p.subject == who).filter(|_| !d.match_id.is_empty())?;
    let sides = matches!(p.team_id.as_str(), "Red" | "Blue");
    let mine = d.teams.iter().find(|t| sides && t.team_id == p.team_id);
    let other = d.teams.iter().find(|t| sides && t.team_id != p.team_id);
    let by_round = p.rounds_played >= 3;
    let queue = d.queue_id.as_deref().unwrap_or_default().to_lowercase();
    let mut r = HistoryRow {
        match_id: d.match_id.clone(),
        t: d.start_time,
        map: d.map_id.clone(),
        agent: p.character_id.clone(),
        result: match mine.zip(other) {
            None => "-",
            Some((m, _)) if m.won => "W",
            Some((m, o)) if !o.won && m.rounds_won == o.rounds_won => "D",
            _ => "L",
        }
        .into(),
        rw: mine.map_or(0, |t| t.rounds_won),
        rl: other.map_or(0, |t| t.rounds_won),
        rounds: if by_round { p.rounds_played } else { 0 },
        k: p.kills,
        d: p.deaths,
        a: p.assists,
        acs: if by_round { round(p.score / p.rounds_played as f64) as i64 } else { 0 },
        adr: p.adr,
        hs: p.hs_pct,
        fk: p.first_bloods,
        fd: p.first_deaths,
        length_ms: d.length_ms,
        tier: p.tier,
        ..Default::default()
    };
    if sides && matches!(queue.as_str(), "competitive" | "unrated" | "premier") {
        let (mut atk, mut def) = ((0, 0), (0, 0));
        for x in &d.round_results {
            let Some(w) = &x.winning_team else { continue };
            let s = if attacks(&p.team_id, x.round_num) { &mut atk } else { &mut def };
            s.0 += i64::from(*w == p.team_id);
            s.1 += 1;
        }
        if atk.1 + def.1 > 0 {
            (r.atk, r.def) = (Some(atk), Some(def));
        }
    }
    r.queue = queue;
    Some(r)
}

/// RR, rank and act, from the competitive updates.
pub fn join_updates(rows: &mut [HistoryRow], updates: &[Update]) {
    for r in rows {
        if let Some(u) = updates.iter().rfind(|u| u.match_id == r.match_id) {
            (r.rr, r.tier_after, r.rr_after) = (Some(u.rr_earned), Some(u.tier_after), Some(u.rr_after));
            if !u.season_id.is_empty() {
                r.act = Some(u.season_id.clone());
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryGroup {
    pub key: String,
    pub label: String,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
    pub kd: f64,
    pub acs: f64,
    pub rr: i64,
    pub atk: (i64, i64),
    pub def: (i64, i64),
}

pub fn group_by(rows: &[&HistoryRow], key: impl Fn(&HistoryRow) -> Option<String>) -> Vec<HistoryGroup> {
    let mut by: Vec<(String, Vec<&HistoryRow>)> = Vec::new();
    for r in rows {
        let Some(k) = key(r).filter(|k| !k.is_empty()) else { continue };
        match by.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(r),
            None => by.push((k, vec![r])),
        }
    }
    let mut out: Vec<HistoryGroup> = by
        .into_iter()
        .map(|(key, l)| {
            let (k, d) = (l.iter().map(|r| r.k).sum::<i64>() as f64, l.iter().map(|r| r.d).sum::<i64>() as f64);
            let acs: Vec<f64> = l.iter().filter(|r| r.acs > 0).map(|r| r.acs as f64).collect();
            let side = |f: fn(&HistoryRow) -> Option<(i64, i64)>| l.iter().filter_map(|r| f(r)).fold((0, 0), |a, s| (a.0 + s.0, a.1 + s.1));
            HistoryGroup {
                key,
                label: String::new(),
                games: l.len(),
                wins: l.iter().filter(|r| r.result == "W").count(),
                losses: l.iter().filter(|r| r.result == "L").count(),
                kd: if d > 0.0 { round(k / d * 100.0) / 100.0 } else { k },
                acs: if acs.is_empty() { 0.0 } else { round(acs.iter().sum::<f64>() / acs.len() as f64) },
                rr: l.iter().filter_map(|r| r.rr).sum(),
                atk: side(|r| r.atk),
                def: side(|r| r.def),
            }
        })
        .collect();
    out.sort_by_key(|g| std::cmp::Reverse(g.games));
    out
}

/// Ranked matches with RR but without stored details: how many, and between when.
pub fn gaps(rows: &[HistoryRow], updates: &[Update]) -> Option<(usize, i64, i64)> {
    let have: HashSet<&str> = rows.iter().map(|r| r.match_id.as_str()).collect();
    let t: Vec<i64> = updates.iter().filter(|u| !have.contains(u.match_id.as_str())).map(|u| u.start_time).collect();
    Some((t.len(), *t.iter().min()?, *t.iter().max()?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    TrendDown,
    Weakness,
    TrendUp,
    Strength,
    Info,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Insight {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub n: i64,
    pub unit: String,
    pub confidence: String,
    pub method: String,
}

const Z95: f64 = 1.96;

/// Where a share really lies, 95 times out of 100.
fn wilson(k: f64, n: f64) -> (f64, f64) {
    if n <= 0.0 {
        return (0.0, 1.0);
    }
    let (p, z2) = (k / n, Z95 * Z95);
    let d = 1.0 + z2 / n;
    let c = p + z2 / (2.0 * n);
    let m = Z95 * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    ((c - m) / d, (c + m) / d)
}

fn two_shares(a: (i64, i64), b: (i64, i64)) -> f64 {
    let (k1, n1, k2, n2) = (a.0 as f64, a.1 as f64, b.0 as f64, b.1 as f64);
    if n1 <= 0.0 || n2 <= 0.0 {
        return 0.0;
    }
    let p = (k1 + k2) / (n1 + n2);
    let se = (p * (1.0 - p) * (1.0 / n1 + 1.0 / n2)).sqrt();
    if se > 0.0 { (k1 / n1 - k2 / n2) / se } else { 0.0 }
}

fn mean(a: &[f64]) -> f64 {
    a.iter().sum::<f64>() / a.len() as f64
}

/// Welch's t when the two means really differ.
fn differs(a: &[f64], b: &[f64]) -> Option<f64> {
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    let var = |a: &[f64]| {
        let m = mean(a);
        a.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (a.len() - 1) as f64 / a.len() as f64
    };
    let (va, vb) = (var(a), var(b));
    let se = (va + vb).sqrt();
    if se <= 0.0 {
        return None;
    }
    let t = (mean(a) - mean(b)) / se;
    let df = (va + vb).powi(2) / (va * va / (a.len() - 1) as f64 + vb * vb / (b.len() - 1) as f64);
    let critical = [(5.0, 2.571), (10.0, 2.228), (15.0, 2.131), (20.0, 2.086), (30.0, 2.042), (60.0, 2.0), (120.0, 1.98)].iter().find(|x| df <= x.0).map_or(Z95, |x| x.1);
    (t.abs() > critical).then_some(t)
}

fn pct(x: f64) -> String {
    format!("{}%", round(x * 100.0))
}

/// What stands out, and why there isn't more.
pub fn insights(all: &[&HistoryRow], map_name: impl Fn(&str) -> Option<String>, agent_name: impl Fn(&str) -> Option<String>) -> (Vec<Insight>, Vec<String>) {
    let mut rows: Vec<&HistoryRow> = all.iter().copied().filter(|r| matches!(r.result.as_str(), "W" | "L") && r.rounds > 0).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.t));
    let (mut out, mut notes) = (Vec::new(), Vec::new());
    if rows.len() < 10 {
        return (out, vec![format!("Insights need at least 10 finished matches; {} stored so far.", rows.len())]);
    }
    let mut say = |kind, title: String, detail: String, n: i64, unit: &str, high: bool, method: &str| {
        out.push(Insight { kind, title, detail, n, unit: unit.into(), confidence: if high { "high" } else { "medium" }.into(), method: method.into() })
    };
    let won = |l: &[&HistoryRow]| l.iter().filter(|r| r.result == "W").count();
    let base = won(&rows) as f64 / rows.len() as f64;
    let split = |rows: &[&'_ HistoryRow], key: fn(&HistoryRow) -> Option<&String>| -> Vec<(String, Vec<usize>)> {
        let mut by: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let Some(k) = key(r).filter(|k| !k.is_empty()) else { continue };
            match by.iter_mut().find(|g| g.0 == *k) {
                Some(g) => g.1.push(i),
                None => by.push((k.clone(), vec![i])),
            }
        }
        by
    };
    let map = |id: &str| map_name(id).unwrap_or("this map".into());

    // Maps and agents: the whole range must lie above or below how often you win anyway.
    for what in ["map", "agent"] {
        let mut thin = 0;
        for (k, l) in split(&rows, if what == "map" { |r| r.map.as_ref() } else { |r| r.agent.as_ref() }) {
            let l: Vec<&HistoryRow> = l.iter().map(|i| rows[*i]).collect();
            if l.len() < 8 {
                thin += 1;
                continue;
            }
            let (w, n) = (won(&l), l.len());
            let (lo, hi) = wilson(w as f64, n as f64);
            let name = if what == "map" { map(&k) } else { agent_name(&k).unwrap_or("this agent".into()) };
            let detail = format!("You win {} on {name} ({w}–{}) vs {} overall. 95% range {}–{}.", pct(w as f64 / n as f64), n - w, pct(base), pct(lo), pct(hi));
            if lo > base {
                say(
                    Kind::Strength,
                    format!("{name} is a strength"),
                    detail,
                    n as i64,
                    "matches",
                    n >= 20,
                    "Wilson 95% interval on match win rate; shown only when the whole interval is above your overall win rate.",
                );
            } else if hi < base {
                say(
                    Kind::Weakness,
                    format!("{name} is costing you games"),
                    detail,
                    n as i64,
                    "matches",
                    n >= 20,
                    "Wilson 95% interval on match win rate; shown only when the whole interval is below your overall win rate.",
                );
            }
        }
        if thin > 0 {
            notes.push(format!("{thin} {what}{} with fewer than 8 matches: not enough to judge.", if thin == 1 { "" } else { "s" }));
        }
    }

    let sided: Vec<&HistoryRow> = rows.iter().copied().filter(|r| r.atk.is_some() && r.def.is_some()).collect();
    let tally = |l: &[&HistoryRow], attack: bool| l.iter().filter_map(|r| if attack { r.atk } else { r.def }).fold((0, 0), |a, s| (a.0 + s.0, a.1 + s.1));
    let share = |s: (i64, i64)| pct(s.0 as f64 / s.1 as f64);
    let (atk, def) = (tally(&sided, true), tally(&sided, false));
    if atk.1 >= 100 && def.1 >= 100 {
        let z = two_shares(atk, def);
        if z.abs() >= Z95 {
            let n = atk.1 + def.1;
            say(
                Kind::Info,
                format!("You're stronger on {}", if z > 0.0 { "attack" } else { "defense" }),
                format!("Round win rate: attack {} ({} rounds), defense {} ({} rounds).", share(atk), atk.1, share(def), def.1),
                n,
                "rounds",
                n >= 600,
                "Two-proportion z-test on rounds won per side (|z| ≥ 1.96). Sides from the round number: Red attacks rounds 1–12.",
            );
        }
    } else {
        notes.push("Attack/defense needs 100+ rounds on each side in competitive, unrated or premier.".into());
    }

    // The last 15 matches on a map against all before them.
    for (k, l) in split(&sided, |r| r.map.as_ref()) {
        let l: Vec<&HistoryRow> = l.iter().map(|i| sided[*i]).collect();
        if l.len() < 30 {
            continue;
        }
        let (recent, before) = l.split_at(15);
        for attack in [false, true] {
            let (a, b) = (tally(recent, attack), tally(before, attack));
            let z = two_shares(a, b);
            if z.abs() < Z95 {
                continue;
            }
            let (side, name) = (if attack { "attack" } else { "defense" }, map(&k));
            say(
                if z < 0.0 { Kind::TrendDown } else { Kind::TrendUp },
                format!("Your {side} on {name} has {}", if z < 0.0 { "declined" } else { "improved" }),
                format!("Over your last 15 eligible matches on {name} you won {} of {side} rounds ({}), vs {} in the {} before ({}).", share(a), a.1, share(b), before.len(), b.1),
                a.1 + b.1,
                "rounds",
                before.len() >= 30,
                "Two-proportion z-test, last 15 matches on the map vs all earlier ones (|z| ≥ 1.96).",
            );
        }
    }

    let duels: Vec<(f64, f64)> = rows.iter().filter_map(|r| Some((r.fk?, r.fd?))).collect();
    let (fk, fd) = duels.iter().fold((0.0, 0.0), |a, d| (a.0 + d.0, a.1 + d.1));
    if fk + fd >= 30.0 {
        let (lo, hi) = wilson(fk, fk + fd);
        if lo > 0.5 || hi < 0.5 {
            let good = lo > 0.5;
            say(
                if good { Kind::Strength } else { Kind::Weakness },
                if good { "You win your opening duels" } else { "You lose more opening duels than you win" }.into(),
                format!("First kills {fk}, first deaths {fd}: {} of the opening duels you took part in. 95% range {}–{}.", pct(fk / (fk + fd)), pct(lo), pct(hi)),
                (fk + fd) as i64,
                "duels",
                fk + fd >= 100.0,
                "Wilson 95% interval on first kills ÷ (first kills + first deaths); shown when it excludes 50%.",
            );
        }
    } else {
        notes.push(format!("Opening duels need 30+ recorded ({} so far).", fk + fd));
    }

    let acs = |l: &[&HistoryRow]| l.iter().map(|r| r.acs as f64).collect::<Vec<_>>();
    if rows.len() >= 45 {
        let (a, b) = (acs(&rows[..15]), acs(&rows[15..45]));
        if let Some(t) = differs(&a, &b) {
            say(
                if t > 0.0 { Kind::TrendUp } else { Kind::TrendDown },
                format!("Your recent form is {}", if t > 0.0 { "up" } else { "down" }),
                format!("Average ACS {} over your last 15 matches vs {} over the 30 before.", round(mean(&a)), round(mean(&b))),
                45,
                "matches",
                false,
                "Welch t-test on ACS, last 15 vs previous 30 matches (95%).",
            );
        }
    } else {
        notes.push("Form trend needs 45 matches.".into());
    }

    // Sittings, split at breaks of two hours: the first two games against the fourth and later.
    let mut sittings: Vec<Vec<&HistoryRow>> = Vec::new();
    for r in rows.iter().rev() {
        match sittings.last_mut() {
            Some(s) if s.last().is_some_and(|l| r.t - l.t < 2 * 3_600_000) => s.push(r),
            _ => sittings.push(vec![r]),
        }
    }
    sittings.retain(|s| s.len() >= 4);
    if sittings.len() >= 5 {
        let early: Vec<f64> = sittings.iter().flat_map(|s| acs(&s[..2])).collect();
        let late: Vec<f64> = sittings.iter().flat_map(|s| acs(&s[3..])).collect();
        if let Some(t) = differs(&late, &early) {
            say(
                if t < 0.0 { Kind::Weakness } else { Kind::Strength },
                format!("You {} in long sessions", if t < 0.0 { "fade" } else { "warm up" }),
                format!("Average ACS {} in the first two games of a session vs {} from game 4 on ({} sessions of 4+ games).", round(mean(&early)), round(mean(&late)), sittings.len()),
                sittings.len() as i64,
                "sessions",
                sittings.len() >= 15,
                "Sessions split at 2 h breaks; Welch t-test on ACS, games 1–2 vs 4+ (95%).",
            );
        }
    } else {
        notes.push("Session consistency needs 5 sessions of 4+ games.".into());
    }

    // Riot's own numbers.
    let ranked: Vec<&&HistoryRow> = rows.iter().filter(|r| r.rr.is_some()).take(20).collect();
    let rr = |res: &str| ranked.iter().filter(|r| r.result == res).filter_map(|r| r.rr).map(|n| n as f64).collect::<Vec<_>>();
    let (up, down) = (rr("W"), rr("L"));
    if ranked.len() >= 10 && up.len() >= 3 && down.len() >= 3 {
        let total: i64 = ranked.iter().filter_map(|r| r.rr).sum();
        let (g, l) = (mean(&up), mean(&down));
        say(
            Kind::Info,
            if g + l >= 0.0 { "Your wins are worth more RR than your losses cost" } else { "Your losses cost more RR than your wins give" }.into(),
            format!("Last {} ranked: +{} RR per win, {} RR per loss, {}{total} RR in total.", ranked.len(), round(g), round(l), if total >= 0 { "+" } else { "" }),
            ranked.len() as i64,
            "matches",
            true,
            "Averages of Riot’s competitive updates (RR earned) for the matches stored here. Exact figures, not an estimate.",
        );
    }
    out.sort_by(|a, b| a.kind.cmp(&b.kind).then(b.n.cmp(&a.n)));
    (out, notes)
}

/// The history as a table for a spreadsheet.
pub fn to_csv(rows: &[HistoryRow], map_name: impl Fn(&str) -> Option<String>, agent_name: impl Fn(&str) -> Option<String>) -> String {
    let cell = |s: String| if s.contains(['"', ',', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s };
    let mut out = "matchId,startedAt,queue,map,agent,result,rw,rl,rounds,k,d,a,acs,adr,hs,fk,fd,atk,def,lengthMs,tier,rr,tierAfter,rrAfter,act,mapName,agentName".to_owned();
    for r in rows {
        let text = |o: &Option<String>| o.clone().unwrap_or_default();
        let num = |o: Option<f64>| o.map_or(String::new(), |n| n.to_string());
        let int = |o: Option<i64>| o.map_or(String::new(), |n| n.to_string());
        let side = |o: Option<(i64, i64)>| o.map_or(String::new(), |s| format!("{}/{}", s.0, s.1));
        let (day, ms) = (crate::dates::utc_date(r.t), r.t.rem_euclid(86_400_000));
        let at = format!("{day}T{:02}:{:02}:{:02}.{:03}Z", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
        let cells = [
            r.match_id.clone(),
            at,
            r.queue.clone(),
            text(&r.map),
            text(&r.agent),
            r.result.clone(),
            r.rw.to_string(),
            r.rl.to_string(),
            r.rounds.to_string(),
            r.k.to_string(),
            r.d.to_string(),
            r.a.to_string(),
            r.acs.to_string(),
            num(r.adr),
            num(r.hs),
            num(r.fk),
            num(r.fd),
            side(r.atk),
            side(r.def),
            num(r.length_ms),
            num(r.tier),
            int(r.rr),
            int(r.tier_after),
            int(r.rr_after),
            text(&r.act),
            r.map.as_deref().and_then(&map_name).unwrap_or_default(),
            r.agent.as_deref().and_then(&agent_name).unwrap_or_default(),
        ];
        out.push('\n');
        out += &cells.map(cell).join(",");
    }
    out
}
