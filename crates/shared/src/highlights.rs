//! What the clip recorder keeps and what a clip is called. Live, your kills come from the recorded picture
//! (`killfeed.rs`); after the match Riot's match details say what really happened, and every clip is checked against them.
//! Pure: times come in as arguments, in milliseconds.

use crate::killfeed::{Mine, ROWS, Seen};
use crate::live::queue_name;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// A row of the kill list stays this long.
const ROW_LIFE: i64 = 5600;
/// And never less than this: 4.75 seconds was the shortest measured.
const LEAVES: i64 = 4600;
/// A row that can't be seen for this long is gone: something bright behind it hides it for a moment.
const HIDDEN: i64 = 2500;
/// A row's width is measured this much apart from one look to the next: what is behind it shines through. Two kills may be
/// closer than that, but then they stand in different rows.
const WOBBLE: u32 = 12;
/// A row that stays where it was for this long is the same one, whatever its width seems to be.
const STAYS: i64 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Kill(i64),
    Death(i64),
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    kind: Mine,
    row: usize,
    first: i64,
    last: i64,
    looks: u32,
}

/// Turns what the list shows, look by look, into kills: each row counts once, however long it stays and wherever it moves.
#[derive(Default)]
pub struct Tracker {
    entries: Vec<Entry>,
}

impl Tracker {
    pub fn look(&mut self, seen: &Seen, now: i64) -> Vec<Moment> {
        let Some(rows) = seen else { return Vec::new() };
        self.entries.retain(|e| now - e.last <= HIDDEN && now - e.first <= ROW_LIFE + HIDDEN);
        let alike = |a: Mine, b: Mine| match (a, b) {
            (Mine::Kill(a), Mine::Kill(b)) => a.abs_diff(b) <= WOBBLE,
            (Mine::Death, Mine::Death) => true,
            _ => false,
        };
        // New rows come in below the others, and when the oldest leaves, all move up together. So first: by how many rows?
        // What fits speaks for a number, what doesn't against it.
        let at = |entries: &[Entry], row: usize| entries.iter().position(|e| e.row == row && now - e.last <= STAYS && now - e.first <= ROW_LIFE);
        let moved = (0..ROWS)
            .filter_map(|up| {
                let (mut fit, mut not) = (0, 0i32);
                for (row, mine) in rows.iter().enumerate() {
                    if let (Some(mine), Some(i)) = (mine, at(&self.entries, row + up)) {
                        *(if alike(self.entries[i].kind, *mine) { &mut fit } else { &mut not }) += 1;
                    }
                }
                // One that should be there now, and isn't.
                not += self.entries.iter().filter(|e| now - e.last <= STAYS && e.row >= up && rows[e.row - up].is_none()).count() as i32;
                // Those above have to be old enough to leave.
                let may = self.entries.iter().all(|e| e.row >= up || now - e.last > STAYS || now - e.first >= LEAVES);
                (up == 0 || (fit > 0 && may)).then_some((2 * fit - not, std::cmp::Reverse(up)))
            })
            .max()
            .map_or(0, |m| m.1.0);
        let mut found: [Option<usize>; ROWS] = [None; ROWS];
        // Who stands where they should is the same one, whatever the width seems to be. Then those not seen for a while.
        for hidden in [false, true] {
            for (row, mine) in rows.iter().enumerate() {
                let Some(mine) = mine.filter(|_| found[row].is_none()) else { continue };
                let free = |i: &usize| !found.contains(&Some(*i));
                found[row] = if hidden {
                    let same = |i: &usize| {
                        let e = &self.entries[*i];
                        alike(e.kind, mine) && row <= e.row && now - e.first <= ROW_LIFE
                    };
                    (0..self.entries.len()).filter(free).filter(same).min_by_key(|i| self.entries[*i].row)
                } else {
                    at(&self.entries, row + moved).filter(free).filter(|i| std::mem::discriminant(&self.entries[*i].kind) == std::mem::discriminant(&mine))
                };
            }
        }
        let mut out = Vec::new();
        for (row, mine) in rows.iter().enumerate() {
            let Some(mine) = *mine else { continue };
            let i = found[row].unwrap_or_else(|| {
                self.entries.push(Entry { kind: mine, row, first: now, last: now, looks: 0 });
                self.entries.len() - 1
            });
            let e = &mut self.entries[i];
            (e.kind, e.row, e.last, e.looks) = (mine, row, now, e.looks + 1);
            if e.looks == 2 {
                // The row is there at once: 61 kills lay a tenth of a second around what the game's log and Riot say.
                let at = e.first;
                out.push(if mine == Mine::Death { Moment::Death(at) } else { Moment::Kill(at) });
            }
        }
        out
    }
}

/// What a clip can be saved for. The names are Medal's, so nobody has to learn new ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    Kill,
    FirstBlood,
    Knife,
    Flawless,
    Thrifty,
    #[serde(rename = "2k")]
    K2,
    #[serde(rename = "3k")]
    K3,
    Clutch,
    #[serde(rename = "4k")]
    K4,
    Ace,
}

impl Event {
    /// The rarest last: it names the clip.
    pub const ALL: [Self; 10] = [Self::Kill, Self::FirstBlood, Self::Knife, Self::Flawless, Self::Thrifty, Self::K2, Self::K3, Self::Clutch, Self::K4, Self::Ace];

    pub fn label(self) -> &'static str {
        match self {
            Self::Kill => "Kill",
            Self::FirstBlood => "First Blood",
            Self::Knife => "Knife Kill",
            Self::Flawless => "Flawless",
            Self::Thrifty => "Thrifty",
            Self::K2 => "2K",
            Self::K3 => "3K",
            Self::Clutch => "Clutch",
            Self::K4 => "4K",
            Self::Ace => "Ace",
        }
    }

    pub fn key(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
    }

    /// Only Riot's match details tell these, so they are known after the match.
    pub fn is_after(self) -> bool {
        matches!(self, Self::FirstBlood | Self::Knife | Self::Flawless | Self::Thrifty | Self::Clutch)
    }

    fn of_kills(n: usize) -> Option<Self> {
        [None, Some(Self::Kill), Some(Self::K2), Some(Self::K3), Some(Self::K4)].get(n).copied().unwrap_or(Some(Self::Ace))
    }
}

/// On until you choose: what is rare enough to be worth a clip. Every kill and every 2K would be dozens a match.
pub const DEFAULT: [Event; 4] = [Event::K3, Event::Clutch, Event::K4, Event::Ace];

/// The events you ticked. Ticking 3K doesn't mean 4K: each stands for itself, as in the list.
pub fn wanted(saved: Option<&Value>) -> BTreeSet<Event> {
    match saved.and_then(Value::as_array) {
        Some(l) => l.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect(),
        None => DEFAULT.into(),
    }
}

/// Modes where you come back after dying. Kills there never stop, and a "round" says nothing.
pub fn has_rounds(queue: &str, mode: &str) -> bool {
    let (queue, mode) = (queue.to_lowercase(), mode.to_lowercase());
    let endless = |s: &str| ["deathmatch", "hurm", "ggteam", "gungame", "escalation", "shootingrange", "snowball"].iter().any(|m| s.contains(m));
    !endless(&queue) && !endless(&mode)
}

/// Skirmish: a round lasts some ten seconds, and the score is known only after the next one has begun. There is a warm-up
/// too, whose kills are in the list like any others.
pub fn is_quick(queue: &str, mode: &str) -> bool {
    queue.eq_ignore_ascii_case("skrm") || [queue, mode].iter().any(|m| m.to_lowercase().contains("skirmish"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Kept,
    /// Saved only because Riot's match details may find something in it. Not shown until then.
    Waiting,
}

/// What a clip knows about itself. It lies inside the file, so a clip that is moved or renamed still knows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Info {
    /// Saved with the key, not by itself.
    pub manual: bool,
    pub state: State,
    /// Riot's match details were looked at.
    pub checked: bool,
    /// When the first picture was taken.
    pub at: i64,
    /// Where each part of the clip starts: in the clip, and by the clock. Walking between two fights is left out.
    pub parts: Vec<(i64, i64)>,
    pub length: i64,
    pub events: Vec<Event>,
    /// When your kills happen in the clip.
    pub kills: Vec<i64>,
    /// Those of them that may be a teammate's you watched. Riot's details clear that up.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub doubt: Vec<i64>,
    pub match_id: Option<String>,
    /// Rounds played when it began.
    pub round: Option<i64>,
    pub map: Option<String>,
    pub agent: Option<String>,
    pub queue: Option<String>,
    pub who: Option<String>,
    pub favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Info {
    /// The clock when the clip is at `t`.
    fn clock(&self, t: i64) -> Option<i64> {
        self.parts.iter().rev().find(|p| p.0 <= t).map(|p| p.1 + t - p.0)
    }

    /// Where a time by the clock is in the clip, if it is in it. A little before and after counts: the two clocks are
    /// compared by pictures.
    fn place(&self, clock: i64) -> Option<i64> {
        let ends = |i: usize| self.parts.get(i + 1).map_or(self.length, |n| n.0);
        self.parts.iter().enumerate().find_map(|(i, p)| {
            let t = p.0 + clock - p.1;
            (t >= p.0 - 500 && t <= ends(i) + 500).then(|| t.clamp(p.0, ends(i)))
        })
    }

    /// What a part of this clip knows: it starts at `from` and lasts `length`.
    pub fn cut(&self, from: i64, length: i64) -> Self {
        let inside = |t: &i64| (0..=length).contains(&(t - from));
        let mut parts = vec![(0, self.clock(from).unwrap_or(self.at))];
        parts.extend(self.parts.iter().filter(|p| p.0 > from && p.0 < from + length).map(|p| (p.0 - from, p.1)));
        Self { at: parts[0].1, parts, length, kills: self.kills.iter().filter(|k| inside(k)).map(|k| k - from).collect(), doubt: Vec::new(), ..self.clone() }
    }

    /// What is on the card: your own name for it, or the best thing in it.
    pub fn name(&self) -> String {
        if let Some(t) = self.title.as_ref().filter(|t| !t.trim().is_empty()) {
            return t.trim().to_owned();
        }
        let best = self.events.iter().max().map(|e| e.label());
        // A clutch with three kills is both.
        let many = self.events.iter().filter(|e| matches!(e, Event::K2 | Event::K3 | Event::K4)).max();
        match (best, many) {
            (Some("Clutch"), Some(k)) => format!("{} Clutch", k.label()),
            (Some(b), _) => b.to_owned(),
            (None, _) => "Clip".to_owned(),
        }
    }

    /// "Ace, Jett, Ascent". Windows refuses some signs in file names.
    pub fn file_name(&self, when: &str) -> String {
        let words = [Some(self.name()), self.agent.clone(), self.map.clone()];
        let name = words.into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        let fits: String = format!("{name} {when}").chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).take(120).collect();
        fits.trim().trim_end_matches('.').to_owned()
    }

    pub fn queue_name(&self) -> Option<String> {
        // A live match only has the short form.
        let long = |q: &str| {
            match q {
                "COMP" => "Competitive",
                "UNR" => "Unrated",
                "SWIFT" => "Swiftplay",
                "SPIKE" => "Spike Rush",
                "DM" => "Deathmatch",
                "TDM" => "Team Deathmatch",
                "ESC" => "Escalation",
                "REPL" => "Replication",
                "SNOW" => "Snowball Fight",
                "PREM" => "Premier",
                "NEW" => "New Map",
                "SKRM" => "Skirmish",
                "CUSTOM" | "—" => "Custom",
                _ => return queue_name(q),
            }
            .to_owned()
        };
        self.queue.as_deref().map(long)
    }
}

/// The events known at once, from the kills counted in a round.
pub fn live_events(kills: usize) -> Vec<Event> {
    Event::of_kills(kills).into_iter().collect()
}

/// Worth showing now, worth keeping until the match details are there, or neither. `sure` of the kills were yours without
/// doubt; the others may be a teammate's you watched.
pub fn verdict(kills: usize, sure: usize, wanted: &BTreeSet<Event>) -> Option<State> {
    let worth = |n: usize| live_events(n).iter().any(|e| wanted.contains(e));
    if worth(sure) {
        return Some(State::Kept);
    }
    // Revived or not, between the two numbers every one is possible.
    let maybe = (sure + 1..=kills).any(worth) || (kills > 0 && wanted.iter().any(|e| e.is_after()));
    maybe.then_some(State::Waiting)
}

// ---------- after the match ----------

#[derive(Clone, Debug, PartialEq)]
struct Shot {
    /// Since the match began.
    t: i64,
    round: i64,
    knife: bool,
    first: bool,
}

fn int(v: &Value) -> i64 {
    v.as_f64().unwrap_or(0.0) as i64
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// Your kills on enemies, and what was special about each round.
struct Truth {
    shots: Vec<Shot>,
    /// Which of them belong together: one round and one life. The number of each one's group.
    streaks: Vec<usize>,
    /// When the barriers fell, by the match's clock.
    begins: BTreeMap<i64, i64>,
    /// A Skirmish: the round before is only seconds away.
    quick: bool,
    rounds: BTreeMap<i64, BTreeSet<Event>>,
}

impl Truth {
    fn read(raw: &Value, me: &str) -> Option<Self> {
        let players = list(&raw["players"]);
        let team = |who: &str| players.iter().find(|p| p["subject"] == who).and_then(|p| p["teamId"].as_str());
        let mine = team(me)?;
        let mut kills: Vec<&Value> = list(&raw["kills"]).iter().collect();
        kills.sort_by_key(|k| (int(&k["round"]), int(&k["roundTime"])));
        // Without the match's own clock there is nothing to compare the clips with.
        let by_clock = kills.iter().any(|k| int(&k["round"]) > 0 && int(&k["gameTime"]) > int(&k["roundTime"]));
        let (mut shots, mut deaths, mut begins) = (Vec::new(), Vec::new(), BTreeMap::new());
        let mut begun = BTreeSet::new();
        for k in &kills {
            let round = int(&k["round"]);
            let (killer, victim) = (k["killer"].as_str().unwrap_or_default(), k["victim"].as_str().unwrap_or_default());
            let fair = !killer.is_empty() && team(killer) != team(victim);
            let first = fair && begun.insert(round);
            begins.insert(round, int(&k["gameTime"]) - int(&k["roundTime"]));
            if victim == me {
                deaths.push(int(&k["gameTime"]));
            }
            if killer == me && fair && by_clock {
                shots.push(Shot { t: int(&k["gameTime"]), round, knife: k["finishingDamage"]["damageType"] == "Melee", first });
            }
        }
        let mut rounds = BTreeMap::new();
        for r in list(&raw["roundResults"]) {
            let n = int(&r["roundNum"]);
            let of_round: Vec<&&Value> = kills.iter().filter(|k| int(&k["round"]) == n).collect();
            let won = r["winningTeam"] == mine;
            let mut events: BTreeSet<Event> = BTreeSet::new();
            let ceremony = r["roundCeremony"].as_str().unwrap_or_default().to_lowercase();
            if won && ceremony.contains("thrifty") {
                events.insert(Event::Thrifty);
            }
            let mates: Vec<&str> = players.iter().filter(|p| p["teamId"] == mine).filter_map(|p| p["subject"].as_str()).collect();
            let died = |who: &str| of_round.iter().any(|k| k["victim"] == who);
            if won && !mates.is_empty() && !mates.iter().any(|m| died(m)) && !of_round.is_empty() {
                events.insert(Event::Flawless);
            }
            if won && clutch(&of_round, me, &mates) {
                events.insert(Event::Clutch);
            }
            rounds.insert(n, events);
        }
        let info = &raw["matchInfo"];
        let (queue, mode) = (info["queueID"].as_str().unwrap_or_default(), info["gameMode"].as_str().unwrap_or_default());
        let respawns = !has_rounds(queue, mode);
        let mut streaks = vec![0; shots.len()];
        for i in 1..shots.len() {
            let (a, b): (&Shot, &Shot) = (&shots[i - 1], &shots[i]);
            // A grenade may still get somebody just after you died.
            let died = deaths.iter().any(|d| a.t < *d && b.t > d + POSTHUMOUS);
            let new = a.round != b.round || died || (respawns && b.t - a.t > FIGHT);
            streaks[i] = streaks[i - 1] + usize::from(new);
        }
        Some(Self { shots, streaks, begins, quick: is_quick(queue, mode), rounds })
    }
}

/// You won the round as the last of your team alive, and killed somebody after that.
fn clutch(kills: &[&&Value], me: &str, mates: &[&str]) -> bool {
    if mates.len() < 2 {
        return false;
    }
    let mut left: BTreeSet<&str> = mates.iter().copied().collect();
    let mut alone = false;
    let mut since = 0;
    for k in kills {
        let victim = k["victim"].as_str().unwrap_or_default();
        if alone && k["killer"] == me && !mates.contains(&victim) {
            since += 1;
        }
        left.remove(victim);
        alone = alone || (left.len() == 1 && left.contains(me));
    }
    alone && since > 0
}

/// How far Riot's clock and this PC's may be apart for one kill: the picture is looked at four times a second.
const CLOSE: i64 = 900;

/// How many milliseconds to add to the match's own clock to get this PC's: the one that explains most of the kills seen.
fn offset(seen: &[i64], shots: &[Shot], began: i64) -> Option<i64> {
    let fits = |d: i64| {
        let near = |s: &i64| shots.iter().map(|g| (g.t + d - s).abs()).min().filter(|gap| *gap <= CLOSE);
        let gaps: Vec<i64> = seen.iter().filter_map(near).collect();
        (gaps.len(), -gaps.iter().sum::<i64>())
    };
    let all = seen.iter().flat_map(|s| shots.iter().map(move |g| s - g.t));
    // The clocks can't be minutes apart: the match says when it began. Of two that explain as many kills, that decides, and
    // only then how well they fit.
    let far = |d: i64| (d - began).abs();
    let best = all.filter(|d| far(*d) < 180_000).max_by_key(|d| {
        let (n, gaps) = fits(*d);
        (n, -(far(*d) / 20_000), gaps, -far(*d))
    })?;
    let (n, _) = fits(best);
    // Two kills that fit, at the time the match says, are no accident, whatever else was taken for a kill.
    if n == 0 || (n * 2 < seen.len() && !(n >= 2 && far(best) < 20_000)) {
        return None;
    }
    // The middle of what the single kills say.
    let mut each: Vec<i64> = seen.iter().filter_map(|s| shots.iter().map(|g| s - g.t).min_by_key(|d| (d - best).abs()).filter(|d| (d - best).abs() <= CLOSE)).collect();
    each.sort_unstable();
    each.get(each.len() / 2).copied()
}

/// Kills within this time after your own death still count as the same life's.
const POSTHUMOUS: i64 = 1500;
/// Where you come back after dying, kills further apart than this are no streak.
const FIGHT: i64 = 10_000;
/// A Skirmish begins this long before the barriers fall. Elsewhere it is longer, and then nothing was shot before.
const BARRIERS: i64 = 4100;
/// A clip can only begin with a whole picture, one a second, and takes the last one before. Asked for this much later, that
/// one is no longer the round before's.
const WHOLE: i64 = 1050;

/// What Riot's details make of one clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Settled {
    /// The clip as it is, under an honest name.
    pub whole: Info,
    /// What of it is worth keeping: from where to where, or all of it. More than one when several rounds or lives got into
    /// one clip. Nothing when there is nothing you wanted.
    pub pieces: Vec<(Option<(i64, i64)>, Info)>,
}

/// What Riot's match details make of the clips of one match. `None`: they can't be lined up, and everything stays as it is.
/// `around`: milliseconds kept before the first kill of a piece and after its last.
pub fn settle(clips: &[Info], raw: &Value, me: &str, wanted: &BTreeSet<Event>, around: (i64, i64)) -> Option<Vec<Settled>> {
    let truth = Truth::read(raw, me)?;
    let of = |sure: bool| -> Vec<i64> { clips.iter().flat_map(|c| c.kills.iter().filter(move |t| !sure || !c.doubt.contains(t)).filter_map(|t| c.clock(*t))).collect() };
    // What may be somebody else's has no say in this, unless there is nothing else.
    let seen = Some(of(true)).filter(|s| !s.is_empty()).unwrap_or_else(|| of(false));
    let add = offset(&seen, &truth.shots, int(&raw["matchInfo"]["gameStartMillis"]))?;
    let one = |c: &Info| {
        let inside: Vec<(usize, i64)> = (0..truth.shots.len()).filter_map(|i| Some((i, c.place(truth.shots[i].t + add)?))).collect();
        // Each streak in it: its kills by number and place, and what they are worth.
        let mut streaks: Vec<(Vec<(usize, i64)>, BTreeSet<Event>)> = Vec::new();
        for k in &inside {
            match streaks.last_mut().filter(|s| truth.streaks[s.0[0].0] == truth.streaks[k.0]) {
                Some(s) => s.0.push(*k),
                None => streaks.push((vec![*k], BTreeSet::new())),
            }
        }
        for (kills, events) in &mut streaks {
            events.extend(Event::of_kills(kills.len()));
            let shots = || kills.iter().map(|k| &truth.shots[k.0]);
            events.extend(shots().any(|s| s.knife).then_some(Event::Knife));
            events.extend(shots().any(|s| s.first).then_some(Event::FirstBlood));
            events.extend(truth.rounds.get(&truth.shots[kills[0].0].round).into_iter().flatten());
        }
        let info = |s: Option<&(Vec<(usize, i64)>, BTreeSet<Event>)>| Info {
            events: s.map_or(Vec::new(), |s| s.1.iter().copied().collect()),
            kills: inside.iter().map(|k| k.1).collect(),
            doubt: Vec::new(),
            round: s.map(|s| truth.shots[s.0[0].0].round).or(c.round),
            checked: true,
            state: State::Kept,
            ..c.clone()
        };
        let whole = info(streaks.iter().max_by_key(|s| s.1.iter().max().copied()));
        let good: Vec<usize> = (0..streaks.len()).filter(|i| streaks[*i].1.iter().any(|e| wanted.contains(e))).collect();
        let window = |i: usize| {
            let kills = &streaks[i].0;
            let (first, last) = (kills[0].1, kills[kills.len() - 1].1);
            // Not over a cut, not into the round before, and not into the streak before or after.
            let part = c.parts.iter().rev().find(|p| p.0 <= first).map_or(0, |p| p.0);
            let begins = truth.begins.get(&truth.shots[kills[0].0].round).and_then(|b| c.place(b - BARRIERS + add)).filter(|b| *b < first).map_or(0, |b| (b + WHOLE).min(first - 1500).max(b));
            let before = i.checked_sub(1).map_or(0, |b| streaks[b].0.last().map_or(0, |k| k.1 + 500));
            let after = streaks.get(i + 1).map_or(c.length, |n| n.0[0].1 - 300);
            let from = (first - around.0).max(part).max(begins).max(before.min(first));
            (from, (last + around.1).min(after.max(last + 300)).min(c.length))
        };
        // One streak, and nothing of the round before: it stays as it is.
        let fine = streaks.len() == 1 && good.len() == 1 && !(truth.quick && window(0).0 > 1500);
        let pieces = if c.manual || c.favorite || fine { vec![(None, whole.clone())] } else { good.iter().map(|i| (Some(window(*i)), info(Some(&streaks[*i])))).collect() };
        Settled { whole, pieces }
    };
    Some(clips.iter().map(one).collect())
}

/// Which clips go when they take more than `limit` bytes: the oldest first, never a favourite. Takes and gives `(size, when,
/// favourite)` by place.
pub fn over_limit(clips: &[(u64, i64, bool)], limit: u64) -> Vec<usize> {
    let mut left: u64 = clips.iter().map(|c| c.0).sum();
    let mut order: Vec<usize> = (0..clips.len()).filter(|i| !clips[*i].2).collect();
    order.sort_by_key(|i| clips[*i].1);
    order
        .into_iter()
        .take_while(|i| {
            let go = left > limit;
            left -= if go { clips[*i].0 } else { 0 };
            go
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows(r: &[(usize, Mine)]) -> Seen {
        let mut all = [None; ROWS];
        r.iter().for_each(|(i, m)| all[*i] = Some(*m));
        Some(all)
    }

    /// Shows each picture for a second, four looks.
    fn watch(pictures: &[Seen]) -> Vec<Moment> {
        let mut t = Tracker::default();
        pictures.iter().enumerate().flat_map(|(s, p)| (0..4).map(move |q| (s as i64 * 1000 + q * 250, p))).flat_map(|(now, p)| t.look(p, now)).collect()
    }

    #[test]
    fn a_row_counts_once_while_it_moves_up_and_hides() {
        use Mine::Kill;
        let (a, b) = (Kill(455), Kill(410));
        let seen = watch(&[rows(&[]), rows(&[(1, a)]), rows(&[(0, a), (1, b)]), rows(&[]), rows(&[(0, a), (1, b)]), rows(&[(0, b)]), rows(&[])]);
        assert_eq!(seen, [Moment::Kill(1000), Moment::Kill(2000)]);
    }

    #[test]
    fn the_same_enemy_revived_and_killed_again_is_two_kills() {
        let a = Mine::Kill(455);
        assert_eq!(watch(&[rows(&[(0, a)]), rows(&[(0, a), (1, a)]), rows(&[(0, a)])]).len(), 2);
        // After the first row is gone, one further down is new as well.
        assert_eq!(watch(&[rows(&[(0, a)]), rows(&[(2, a)])]).len(), 2);
    }

    #[test]
    fn a_single_odd_look_and_a_covered_corner_are_nothing() {
        let mut t = Tracker::default();
        assert!(t.look(&rows(&[(0, Mine::Kill(300))]), 0).is_empty());
        assert!(t.look(&rows(&[]), 250).is_empty());
        assert!(t.look(&None, 500).is_empty());
        assert!(t.look(&rows(&[(0, Mine::Kill(350))]), 750).is_empty());
        assert_eq!(watch(&[rows(&[(0, Mine::Death)]), rows(&[(0, Mine::Death)])]), [Moment::Death(0)]);
    }

    #[test]
    fn ticked_events_decide_what_is_kept() {
        let on = wanted(None);
        assert_eq!(verdict(3, 3, &on), Some(State::Kept));
        assert_eq!(verdict(7, 7, &on), Some(State::Kept));
        // One or two kills may turn out to be a clutch.
        assert_eq!(verdict(1, 1, &on), Some(State::Waiting));
        assert_eq!(verdict(0, 0, &on), None);
        let only = wanted(Some(&json!(["ace", "nonsense", 3])));
        assert_eq!(only, [Event::Ace].into());
        assert_eq!((verdict(4, 4, &only), verdict(5, 4, &only), verdict(5, 5, &only)), (None, Some(State::Waiting), Some(State::Kept)));
        assert!(wanted(Some(&json!([]))).is_empty());
        for e in Event::ALL {
            assert_eq!(wanted(Some(&json!([e.key()]))), [e].into());
        }
    }

    const AROUND: (i64, i64) = (8000, 4000);

    /// What is kept of each clip, when it stays in one piece.
    fn kept(clips: &[Info], raw: &Value, me: &str, on: &BTreeSet<Event>) -> Option<Vec<Option<Info>>> {
        let all = settle(clips, raw, me, on, AROUND)?;
        Some(all.into_iter().map(|s| s.pieces.into_iter().next().inspect(|p| assert_eq!(p.0, None)).map(|p| p.1)).collect())
    }

    /// Two teams of two. Kills are (round, second of the round, killer, victim, how).
    fn details(kills: &[(i64, i64, &str, &str, &str)], won: &[&str]) -> Value {
        let kills: Vec<Value> = kills
            .iter()
            .map(|(r, t, k, v, how)| json!({ "round": r, "roundTime": t * 1000, "gameTime": r * 100_000 + t * 1000, "killer": k, "victim": v, "finishingDamage": { "damageType": how } }))
            .collect();
        let rounds: Vec<Value> = won.iter().enumerate().map(|(n, w)| json!({ "roundNum": n, "winningTeam": w, "roundCeremony": if n == 2 { "CeremonyThrifty" } else { "" } })).collect();
        let players: Vec<Value> = [("me", "Blue"), ("mate", "Blue"), ("e1", "Red"), ("e2", "Red")].iter().map(|(s, t)| json!({ "subject": s, "teamId": t })).collect();
        json!({ "matchInfo": { "gameStartMillis": 1_000_000 }, "players": players, "kills": kills, "roundResults": rounds })
    }

    /// A clip that starts at `at` seconds of the match, by a clock that is `late` milliseconds behind Riot's.
    fn clip(at: i64, length: i64, kills: &[i64], late: i64) -> Info {
        Info {
            at: 1_000_000 + at * 1000 + late,
            parts: vec![(0, 1_000_000 + at * 1000 + late)],
            length: length * 1000,
            kills: kills.iter().map(|k| k * 1000).collect(),
            state: State::Waiting,
            ..Default::default()
        }
    }

    #[test]
    fn riots_details_name_the_clips_and_throw_out_the_rest() {
        let raw = details(
            &[
                (0, 30, "me", "e1", "Weapon"),
                (1, 20, "e1", "mate", "Weapon"),
                (1, 40, "me", "e1", "Weapon"),
                (1, 44, "me", "e2", "Melee"),
                (2, 15, "mate", "e1", "Weapon"),
                (2, 50, "me", "e2", "Weapon"),
                (3, 12, "me", "mate", "Weapon"),
            ],
            &["Red", "Blue", "Blue", "Red"],
        );
        for late in [0, 7300, -41_000] {
            let clips = [
                clip(20, 15, &[10], late),
                clip(130, 19, &[10, 14], late),
                clip(240, 15, &[10], late),
                // A teammate's kill while you were watching them.
                clip(205, 15, &[10], late),
                Info { manual: true, ..clip(300, 30, &[], late) },
            ];
            let on = [Event::Clutch, Event::Thrifty, Event::K3].into();
            let done = kept(&clips, &raw, "me", &on).expect("lined up");
            assert!(done[0].is_none(), "a first blood wasn't asked for");
            let won = done[1].as_ref().expect("the clutch");
            assert_eq!(won.events, [Event::Knife, Event::K2, Event::Clutch]);
            assert_eq!((won.name(), won.kills.clone(), won.round, won.state, won.checked), ("2K Clutch".into(), vec![10_000, 14_000], Some(1), State::Kept, true));
            // Nobody of your team died either.
            assert_eq!(done[2].as_ref().expect("thrifty").events, [Event::Kill, Event::Flawless, Event::Thrifty]);
            assert!(done[3].is_none(), "not your kill");
            assert!(done[4].as_ref().is_some_and(|c| c.events.is_empty() && c.name() == "Clip"), "the key always keeps");
        }
    }

    #[test]
    fn details_that_dont_fit_change_nothing() {
        let raw = details(&[(0, 30, "me", "e1", "Weapon"), (1, 20, "me", "e2", "Weapon")], &["Blue", "Blue"]);
        let on = wanted(None);
        assert!(kept(&[clip(0, 90, &[5, 41, 77], 0)], &raw, "me", &on).is_none());
        assert!(kept(&[clip(20, 15, &[10], 0)], &raw, "someone else", &on).is_none());
        // The same kill, but an hour off: another match's.
        assert!(kept(&[clip(20, 15, &[10], 3_600_000)], &raw, "me", &on).is_none());
        // Details without the match's own clock.
        let mut flat = raw.clone();
        flat["kills"].as_array_mut().unwrap().iter_mut().for_each(|k| k["gameTime"] = k["roundTime"].clone());
        assert!(kept(&[clip(20, 15, &[10], 0)], &flat, "me", &on).is_none());
    }

    #[test]
    fn a_teammates_kills_dont_move_the_clock() {
        // You: two kills in round 1. Your teammate, whom you watched: as far apart, in round 2, seen twice.
        let raw = details(&[(1, 20, "me", "e1", "Weapon"), (1, 24, "me", "e2", "Weapon"), (2, 20, "mate", "e1", "Weapon"), (2, 24, "mate", "e2", "Weapon")], &["Red", "Blue", "Blue"]);
        let watched = Info { doubt: vec![10_000, 14_000], ..clip(210, 20, &[10, 14], 0) };
        let clips = [clip(110, 20, &[10, 14], 0), watched.clone(), watched];
        let done = kept(&clips, &raw, "me", &[Event::K2].into()).unwrap();
        assert_eq!(done.iter().map(Option::is_some).collect::<Vec<_>>(), [true, false, false]);
        // Even if they were taken for yours, when the match began decides.
        let clips = [clip(110, 20, &[10, 14], 0), clip(210, 20, &[10, 14], 300)];
        let done = kept(&clips, &raw, "me", &[Event::K2].into()).unwrap();
        assert_eq!(done.iter().map(Option::is_some).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn a_clip_of_two_parts_finds_its_kills_in_both() {
        let raw = details(&[(0, 10, "me", "e1", "Weapon"), (0, 80, "me", "e2", "Weapon")], &["Blue"]);
        // Nothing but round 0: its clock can't be told from the round's.
        assert!(kept(&[clip(0, 15, &[10], 0)], &raw, "me", &wanted(None)).is_none());
        let raw = details(&[(1, 10, "me", "e1", "Weapon"), (1, 80, "me", "e2", "Weapon")], &["Red", "Blue"]);
        let c = Info { parts: vec![(0, 1_100_000), (15_000, 1_170_000)], length: 30_000, kills: vec![10_000, 25_000], ..Default::default() };
        let done = kept(&[c], &raw, "me", &[Event::K2].into()).unwrap();
        assert_eq!(done[0].as_ref().unwrap().kills, [10_000, 25_000]);
    }

    #[test]
    fn a_rows_width_wobbles() {
        // As measured in front of a sandy wall: one row, and its width is another one each time.
        let mut t = Tracker::default();
        let looks = [468, 462, 464, 468, 466, 390, 372, 462, 462, 464];
        let seen: Vec<Moment> = looks.iter().enumerate().flat_map(|(i, w)| t.look(&rows(&[(1, Mine::Kill(*w))]), i as i64 * 250)).collect();
        assert_eq!(seen, [Moment::Kill(0)]);
    }

    #[test]
    fn rows_move_up_together() {
        use Mine::{Death, Kill};
        // Measured: the first row's width jumps for a moment, and the third looks like the first.
        let looks = [
            rows(&[(0, Kill(402)), (1, Death), (2, Kill(416))]),
            rows(&[(0, Kill(402)), (1, Death), (2, Kill(414))]),
            rows(&[(0, Kill(458)), (1, Death), (2, Kill(414))]),
            rows(&[(0, Kill(402)), (1, Death), (2, Kill(416))]),
            rows(&[(1, Kill(404))]),
            rows(&[(0, Kill(406))]),
        ];
        let mut t = Tracker::default();
        let seen: Vec<Moment> = looks.iter().enumerate().flat_map(|(i, l)| t.look(l, i as i64 * 250)).collect();
        assert_eq!(seen.iter().filter(|m| matches!(m, Moment::Kill(_))).count(), 2, "{seen:?}");
        // Measured: both widths jump in the look in which a second one comes in.
        let mut t = Tracker::default();
        let looks = [(400, None), (402, None), (400, None), (421, Some(410)), (400, Some(408)), (442, Some(444)), (402, Some(408)), (400, Some(408))];
        let all = looks.iter().map(|(a, b)| rows(&[Some((1, Kill(*a))), b.map(|b| (2, Kill(b)))].into_iter().flatten().collect::<Vec<_>>()));
        assert_eq!(all.enumerate().flat_map(|(i, l)| t.look(&l, i as i64 * 250)).count(), 2);
        // The oldest leaves in the same moment as a new one comes in.
        let mut t = Tracker::default();
        let (two, next) = (rows(&[(0, Kill(470)), (1, Kill(466))]), rows(&[(0, Kill(466)), (1, Kill(430))]));
        assert_eq!((0..24).flat_map(|i| t.look(if i < 20 { &two } else { &next }, i * 250)).count(), 3);
        // Measured: a new one slides in, and for a look the old one seems to be it.
        let mut t = Tracker::default();
        let mut count = (0..17).flat_map(|i| t.look(&rows(&[(0, Kill(432))]), i * 250)).count();
        let slides = [
            rows(&[(0, Kill(434)), (1, Kill(434))]),
            rows(&[(0, Kill(444)), (1, Kill(476))]),
            rows(&[(0, Kill(432)), (1, Kill(438))]),
            rows(&[(1, Kill(434))]),
            rows(&[(0, Kill(432))]),
            rows(&[(0, Kill(432))]),
        ];
        count += slides.iter().enumerate().flat_map(|(i, l)| t.look(l, 4250 + i as i64 * 250)).count();
        assert_eq!(count, 2);
    }

    #[test]
    fn one_clip_is_one_round_and_one_life() {
        // Round 1: two kills. Round 2: one kill, you die, and a teammate revives you for another.
        let raw = details(
            &[(1, 10, "me", "e1", "Weapon"), (1, 14, "me", "e2", "Weapon"), (2, 3, "me", "e1", "Weapon"), (2, 5, "e2", "me", "Weapon"), (2, 20, "me", "e2", "Weapon")],
            &["Red", "Blue", "Blue"],
        );
        // The walking between the rounds was left out.
        let c = Info { parts: vec![(0, 1_102_000), (16_000, 1_199_000)], length: 41_000, kills: vec![8000, 12_000, 20_000, 37_000], ..Default::default() };
        let done = settle(std::slice::from_ref(&c), &raw, "me", &[Event::K2].into(), AROUND).unwrap();
        let p = &done[0].pieces;
        assert_eq!(p.iter().map(|p| p.0).collect::<Vec<_>>(), [Some((0, 16_000))], "round 2 is no 2K");
        assert_eq!((p[0].1.events.contains(&Event::K2), p[0].1.round), (true, Some(1)));
        let done = settle(&[c], &raw, "me", &[Event::K2, Event::Kill].into(), AROUND).unwrap();
        // The first of round 2 begins with its part, the last one after your death.
        assert_eq!(done[0].pieces.iter().map(|p| p.0.unwrap()).collect::<Vec<_>>(), [(0, 16_000), (16_000, 24_000), (29_000, 41_000)]);
        assert_eq!(done[0].whole.name(), "2K");
    }

    #[test]
    fn a_skirmish_clip_loses_the_round_before() {
        let mut raw = details(&[(1, 10, "me", "e1", "Weapon"), (1, 14, "me", "e2", "Weapon")], &["Red", "Blue"]);
        raw["kills"].as_array_mut().unwrap().iter_mut().for_each(|k| k["roundTime"] = json!(k["roundTime"].as_i64().unwrap() - 9000));
        // The barriers fell at 109 s, and the round began four seconds before that.
        let window = |raw: &Value| settle(&[clip(102, 16, &[8, 12], 0)], raw, "me", &[Event::K2].into(), AROUND).unwrap()[0].pieces[0].0;
        assert_eq!(window(&raw), None);
        raw["matchInfo"]["queueID"] = json!("skirmish2v2");
        assert_eq!(window(&raw), Some((3950, 16_000)));
    }

    #[test]
    fn a_death_ends_a_streak_in_deathmatch() {
        let mut raw = details(&[(1, 10, "me", "e1", "Weapon"), (1, 12, "e2", "me", "Weapon"), (1, 15, "me", "e2", "Weapon"), (1, 18, "me", "e1", "Weapon"), (1, 40, "me", "e1", "Weapon")], &[]);
        raw["matchInfo"]["queueID"] = json!("deathmatch");
        let c = clip(102, 20, &[8, 13, 16], 0);
        let done = settle(&[c], &raw, "me", &[Event::K2, Event::K3].into(), AROUND).unwrap();
        assert_eq!(done[0].pieces.iter().map(|p| (p.0, p.1.name())).collect::<Vec<_>>(), [(Some((8500, 20_000)), "2K".into())]);
    }

    #[test]
    fn a_cut_clip_keeps_what_is_still_in_it() {
        let c = Info { at: 1_000_000, parts: vec![(0, 1_000_000), (15_000, 1_070_000)], length: 30_000, kills: vec![10_000, 25_000], events: vec![Event::K2], ..Default::default() };
        let cut = c.cut(12_000, 15_000);
        assert_eq!((cut.at, cut.parts, cut.length, cut.kills, cut.events), (1_012_000, vec![(0, 1_012_000), (3000, 1_070_000)], 15_000, vec![13_000], vec![Event::K2]));
        assert_eq!(c.cut(0, 30_000), c);
    }

    #[test]
    fn names_fit_windows() {
        let c = Info { events: vec![Event::Ace], agent: Some("KAY/O".into()), map: Some("Ascent".into()), ..Default::default() };
        assert_eq!(c.file_name("2026-12-30 21.14"), "Ace KAYO Ascent 2026-12-30 21.14");
        assert_eq!(Info { title: Some(" my <best>: one. ".into()), ..Default::default() }.file_name(""), "my best one");
        assert!(has_rounds("competitive", "") && has_rounds("", "/Game/GameModes/Bomb/BombGameMode.BombGameMode_C"));
        // As a live match says it.
        assert!(!has_rounds("DM", "Deathmatch") && !has_rounds("TDM", "Team Deathmatch") && !has_rounds("ESC", "Escalation") && has_rounds("SKRM", "Skirmish") && has_rounds("COMP", "Standard"));
        assert!(is_quick("SKRM", "") && is_quick("skirmish2v2", "") && !is_quick("COMP", "Standard"));
        assert_eq!(Info { queue: Some("SKRM".into()), ..Default::default() }.queue_name().as_deref(), Some("Skirmish"));
        assert!(!has_rounds("deathmatch", "") && !has_rounds("hurm", "") && !has_rounds("", "/Game/GameModes/ShootingRange/x"));
    }

    #[test]
    fn the_oldest_go_first_and_favourites_never() {
        let clips = [(50, 3, false), (50, 1, true), (50, 2, false), (50, 4, false)];
        assert_eq!(over_limit(&clips, 200), Vec::<usize>::new());
        assert_eq!(over_limit(&clips, 150), [2]);
        assert_eq!(over_limit(&clips, 0), [2, 0, 3]);
    }
}
