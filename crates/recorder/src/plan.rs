//! What is kept of the picture and the sound: the last seconds in memory, and which part of them goes to the disk. Pure:
//! the clock comes in as an argument. All times are Windows' performance counter in 100 ns.
//!
//! While nothing happens nothing is written. A kill begins a take: the seconds before it are still in memory, and the
//! seconds after it follow as they come. Until the next kill the file rests, so an ace shows its five fights and not the
//! walking in between, and the disk only ever sees what may become a clip.

use crate::mp4::SECOND;
use std::collections::VecDeque;
use std::sync::Arc;

/// An encoded picture or piece of sound.
#[derive(Clone, Debug)]
pub struct Packet {
    /// 0 is the picture, the others are sound.
    pub track: usize,
    pub pts: i64,
    /// A clip can start here.
    pub key: bool,
    pub data: Arc<[u8]>,
}

/// The last seconds, encoded.
pub struct Ring {
    keep: i64,
    tracks: Vec<VecDeque<Packet>>,
    bytes: usize,
}

impl Ring {
    pub fn new(keep: i64, sounds: usize) -> Self {
        Self { keep, tracks: vec![VecDeque::new(); 1 + sounds], bytes: 0 }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn push(&mut self, p: Packet) {
        self.bytes += p.data.len();
        let (track, key, oldest) = (p.track, p.key, p.pts - self.keep);
        self.tracks[track].push_back(p);
        if track == 0 {
            if !key {
                return;
            }
            // Only whole groups go: without its first picture a group can't be shown.
            while let Some(next) = self.tracks[0].iter().skip(1).position(|p| p.key).map(|i| i + 1).filter(|n| self.tracks[0][*n].pts <= oldest) {
                self.drop_front(0, next);
            }
        } else {
            let from = self.tracks[0].front().map_or(oldest, |v| v.pts) - SECOND / 2;
            let n = self.tracks[track].iter().take_while(|p| p.pts < from).count();
            self.drop_front(track, n);
        }
    }

    fn drop_front(&mut self, track: usize, n: usize) {
        let gone: usize = self.tracks[track].drain(..n).map(|p| p.data.len()).sum();
        self.bytes -= gone;
    }

    /// The last place before `t` where a clip can start, or the first there is.
    fn start(&self, t: i64) -> Option<i64> {
        let keys = || self.tracks[0].iter().filter(|p| p.key);
        keys().rev().find(|p| p.pts <= t).or_else(|| keys().next()).map(|p| p.pts)
    }

    /// Everything of a track after `after` and before `to`.
    fn between(&self, track: usize, after: i64, to: i64) -> impl Iterator<Item = &Packet> {
        let q = &self.tracks[track];
        let first = q.partition_point(|p| p.pts <= after);
        q.range(first..).take_while(move |p| p.pts < to)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// Kept before the first kill of a fight, and after the last.
    pub before: i64,
    pub after: i64,
    /// Fights closer together than this stay one piece.
    pub join: i64,
    /// Without a kill for this long the round is over, when nobody says so.
    pub quiet: i64,
    /// No clip gets longer.
    pub longest: i64,
}

impl Rules {
    /// What has to stay in memory so that nothing of a take is missing. `key`: seconds the key saves.
    pub fn memory(&self, key: i64) -> i64 {
        // A kill is seen a moment late, and pictures come out of the encoder a little later.
        (self.before + self.join + 2 * SECOND).max(key) + SECOND
    }
}

#[derive(Debug)]
struct Take {
    id: u64,
    manual: bool,
    parts: Vec<(i64, i64)>,
    kills: Vec<(i64, bool)>,
    round: Option<i64>,
    /// Nothing is added any more.
    closing: bool,
    /// When its round was over. A kill from before that may still be on its way: it is seen half a second late.
    over: Option<i64>,
    /// The part being written, and up to where each track was.
    part: usize,
    sent: Option<Vec<i64>>,
}

impl Take {
    fn end(&self) -> i64 {
        self.parts.last().map_or(0, |p| p.1)
    }
    fn length(&self) -> i64 {
        self.parts.iter().map(|p| p.1 - p.0).sum()
    }
}

/// What the writing thread has to do.
#[derive(Debug)]
pub enum Job {
    /// What follows starts a new part of this take. The first one opens its file.
    Cut(u64),
    Write(u64, Vec<Packet>),
    Close(Closed),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    pub id: u64,
    pub manual: bool,
    /// When, and whether it was yours for sure.
    pub kills: Vec<(i64, bool)>,
    pub round: Option<i64>,
}

/// A round's last kill is known this long after the round ended, or never.
const LAST_KILL: i64 = 2 * SECOND;
/// Pictures leave the encoder a little after they were taken.
const LATE: i64 = SECOND / 2;

pub struct Plan {
    rules: Rules,
    takes: Vec<Take>,
    next: u64,
    round: Option<i64>,
    /// When the round that is played began.
    began: Option<i64>,
}

impl Plan {
    /// `after`: the takes' numbers go on from here.
    pub fn new(rules: Rules, after: u64) -> Self {
        Self { rules, takes: Vec::new(), next: after, round: None, began: None }
    }

    /// The take kills go to right now.
    fn open(&mut self) -> Option<&mut Take> {
        self.takes.iter_mut().find(|t| !t.manual && !t.closing)
    }

    fn begin(&mut self, manual: bool, part: (i64, i64), kills: Vec<(i64, bool)>) -> u64 {
        self.next += 1;
        self.takes.push(Take { id: self.next, manual, parts: vec![part], kills, round: self.round, closing: manual, over: None, part: 0, sent: None });
        self.next
    }

    /// A kill of yours, or, if it isn't `sure`, maybe of a teammate you watch. Gives the take it belongs to.
    pub fn kill(&mut self, at: i64, sure: bool) -> u64 {
        let r = self.rules;
        // Nothing of the round before.
        // Nor its last moment: a part begins with the last whole picture before `from`, and there is one a second.
        let began = self.began.filter(|b| *b < at).map_or(i64::MIN, |b| (b + SECOND * 105 / 100).min(at - SECOND * 3 / 2).max(b));
        let (from, to) = ((at - r.before).max(began), at + r.after);
        if let Some(t) = self.open() {
            let more = to - from.max(t.end());
            if t.over.is_some_and(|o| at > o) || t.kills.last().is_some_and(|k| at - k.0 > r.quiet) || t.length() + more > r.longest {
                t.closing = true;
            } else {
                t.kills.push((at, sure));
                if from <= t.end() + r.join {
                    let end = t.end().max(to);
                    t.parts.last_mut().expect("a take has a part").1 = end;
                } else {
                    t.parts.push((from, to));
                }
                return t.id;
            }
        }
        self.begin(false, (from, to), vec![(at, sure)])
    }

    /// Rounds played so far. Another number: every kill from `now` on is another round's.
    pub fn round(&mut self, n: i64, now: i64) {
        if self.round.replace(n).is_some_and(|before| before != n) {
            self.over(now);
        }
    }

    /// A round begins.
    pub fn begins(&mut self, at: i64) {
        self.over(at);
        self.began = Some(at);
    }

    /// The round is over at `at`, or your part in it: you died. What comes later belongs to something new.
    pub fn over(&mut self, at: i64) {
        if let Some(t) = self.open() {
            t.over = Some(t.over.map_or(at, |o| o.min(at)));
        }
    }

    /// The key was pressed: the last `length` up to now.
    pub fn save(&mut self, now: i64, length: i64) -> u64 {
        self.begin(true, (now - length, now), Vec::new())
    }

    /// The recording ends: what is open gets finished with what there is.
    pub fn stop(&mut self, now: i64) {
        for t in &mut self.takes {
            t.closing = true;
            t.parts.retain(|p| p.0 < now);
            if let Some(p) = t.parts.last_mut() {
                p.1 = p.1.min(now - LATE);
            }
        }
    }

    /// The highest number given so far.
    pub fn last(&self) -> u64 {
        self.next
    }

    /// Hands over what is due. Asked a few times a second, so the disk gets few large pieces.
    pub fn work(&mut self, ring: &Ring, now: i64) -> Vec<Job> {
        let (mut jobs, quiet) = (Vec::new(), self.rules.quiet);
        for t in &mut self.takes {
            t.closing |= t.over.is_some_and(|o| now > o + LAST_KILL) || t.kills.last().is_some_and(|k| now - k.0 > quiet);
            while let Some(&(from, to)) = t.parts.get(t.part) {
                let sent = match &mut t.sent {
                    Some(s) => s,
                    None => {
                        // Its first picture may not be out of the encoder yet.
                        let Some(start) = ring.start(from) else { break };
                        jobs.push(Job::Cut(t.id));
                        // A little sound from before the first picture, so the writer can take the frame that fits best.
                        t.sent.insert((0..ring.tracks.len()).map(|n| start - 1 - if n == 0 { 0 } else { SECOND / 50 }).collect())
                    }
                };
                let mut due = Vec::new();
                for (n, sent) in sent.iter_mut().enumerate() {
                    due.extend(ring.between(n, *sent, to).cloned());
                    *sent = due.iter().rev().find(|p| p.track == n).map_or(*sent, |p| p.pts);
                }
                if !due.is_empty() {
                    jobs.push(Job::Write(t.id, due));
                }
                if now < to + LATE || t.part + 1 == t.parts.len() {
                    break;
                }
                (t.part, t.sent) = (t.part + 1, None);
            }
        }
        self.takes.retain(|t| {
            let done = t.closing && now >= t.end() + LATE;
            if done {
                jobs.push(Job::Close(Closed { id: t.id, manual: t.manual, kills: t.kills.clone(), round: t.round }));
            }
            !done
        });
        jobs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules { before: 8 * SECOND, after: 4 * SECOND, join: 3 * SECOND, quiet: 60 * SECOND, longest: 120 * SECOND };
    const FPS: i64 = 10;

    /// Runs a round: pictures and sound for `seconds`, and what happens at which second. Gives each take's written seconds
    /// (first and last picture of each part) and what it was closed with.
    fn play(seconds: i64, mut events: Vec<(i64, fn(&mut Plan, i64))>) -> (Vec<(u64, Vec<(i64, i64)>)>, Vec<Closed>, usize) {
        let mut ring = Ring::new(RULES.memory(0), 1);
        let mut plan = Plan::new(RULES, 0);
        let (mut parts, mut closed): (Vec<(u64, Vec<(i64, i64)>)>, Vec<Closed>) = Default::default();
        let mut most = 0;
        for i in 0..seconds * FPS {
            let now = i * SECOND / FPS;
            ring.push(Packet { track: 0, pts: now, key: i % FPS == 0, data: vec![0; 100].into() });
            for k in 0..5 {
                ring.push(Packet { track: 1, pts: now + k * SECOND / 50, key: true, data: vec![0; 4].into() });
            }
            most = most.max(ring.bytes());
            while events.first().is_some_and(|e| e.0 * SECOND <= now) {
                events.remove(0).1(&mut plan, now);
            }
            if i % 3 != 0 {
                continue;
            }
            for j in plan.work(&ring, now) {
                match j {
                    Job::Cut(id) => match parts.iter_mut().find(|p| p.0 == id) {
                        Some(p) => p.1.push((i64::MAX, 0)),
                        None => parts.push((id, vec![(i64::MAX, 0)])),
                    },
                    Job::Write(id, all) => {
                        let p = parts.iter_mut().find(|p| p.0 == id).unwrap().1.last_mut().unwrap();
                        for v in all.iter().filter(|a| a.track == 0) {
                            assert!(v.pts > p.1 || p.0 == i64::MAX, "every picture once and in order");
                            assert!(p.0 != i64::MAX || v.key, "a part starts with a whole picture");
                            (p.0, p.1) = (p.0.min(v.pts), v.pts);
                        }
                    }
                    Job::Close(c) => closed.push(c),
                }
            }
        }
        let in_seconds = parts.into_iter().map(|(id, p)| (id, p.into_iter().map(|(a, b)| (a / SECOND, (b + SECOND / FPS) / SECOND)).collect())).collect();
        (in_seconds, closed, most)
    }

    fn kill(p: &mut Plan, now: i64) {
        // Seen half a second late.
        p.kill(now - SECOND / 2, true);
    }

    #[test]
    fn a_round_without_a_kill_writes_nothing() {
        let (parts, closed, most) = play(60, vec![]);
        assert!(parts.is_empty() && closed.is_empty());
        // 8 + 3 + 2 + 1 seconds, and up to one more until a whole group can go.
        assert!(most <= 16 * (1000 + 200), "{most}");
    }

    #[test]
    fn one_round_is_one_take_without_the_walking() {
        let (parts, closed, _) = play(140, vec![(20, kill), (23, kill), (60, kill), (130, |p, now| p.round(1, now))]);
        // 19.5 - 8 = 11.5, so from the whole picture at 11, to 22.5 + 4. Then the third kill by itself.
        assert_eq!(parts, [(1, vec![(11, 26), (51, 63)])]);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].kills.len(), 3);
    }

    #[test]
    fn a_new_round_and_a_long_silence_end_a_take() {
        let round = |p: &mut Plan, now: i64| p.round(now / SECOND / 30, now);
        let (parts, closed, _) = play(200, vec![(1, round), (20, kill), (31, round), (40, kill), (130, kill)]);
        assert_eq!(parts.iter().map(|p| p.1.len()).collect::<Vec<_>>(), [1, 1, 1]);
        assert_eq!(closed.iter().map(|c| (c.kills.len(), c.round)).collect::<Vec<_>>(), [(1, Some(0)), (1, Some(1)), (1, Some(1))]);
    }

    #[test]
    fn a_rounds_last_kill_may_be_seen_after_its_end() {
        // The score changes at 22, and a moment later the list shows the kill that ended the round.
        let (_, closed, _) = play(
            100,
            vec![
                (1, |p, now| p.round(0, now)),
                (20, kill),
                (22, |p, now| {
                    p.round(1, now);
                    p.kill(now - SECOND / 2, true);
                }),
                (23, kill),
            ],
        );
        assert_eq!(closed.iter().map(|c| (c.kills.len(), c.round)).collect::<Vec<_>>(), [(2, Some(0)), (1, Some(1))]);
    }

    #[test]
    fn a_death_ends_it_and_a_clip_shows_one_round() {
        // You kill at 20 and die at 22; the kills at 24 and 26 are another life's. Then a round begins at 40.
        let (parts, closed, _) = play(140, vec![(20, kill), (22, |p, now| p.over(now)), (24, kill), (26, kill), (40, |p, now| p.begins(now)), (43, kill)]);
        assert_eq!(closed.iter().map(|c| c.kills.len()).collect::<Vec<_>>(), [1, 2, 1]);
        assert_eq!(parts[2].1[0].0, 41, "eight seconds before the kill another round was played, and 40 may still show its end");
    }

    #[test]
    fn the_key_saves_what_was_while_a_take_goes_on() {
        let save = |p: &mut Plan, now: i64| _ = p.save(now, 10 * SECOND);
        let (parts, closed, _) = play(60, vec![(20, kill), (22, save)]);
        assert_eq!(parts, [(1, vec![(11, 23)]), (2, vec![(12, 22)])]);
        assert_eq!(closed.iter().map(|c| (c.id, c.manual)).collect::<Vec<_>>(), [(2, true)], "the round may go on");
    }

    #[test]
    fn right_after_the_start_there_is_less() {
        let save = |p: &mut Plan, now: i64| _ = p.save(now, 30 * SECOND);
        let (parts, closed, _) = play(10, vec![(3, save)]);
        assert_eq!(parts, [(1, vec![(0, 3)])]);
        assert_eq!(closed.len(), 1);
    }

    #[test]
    fn stopping_finishes_what_is_open() {
        let (parts, closed, _) = play(30, vec![(20, kill), (22, |p, now| p.stop(now))]);
        assert_eq!(parts, [(1, vec![(11, 22)])], "what was written before stays");
        assert_eq!(closed.len(), 1);
    }

    #[test]
    fn no_take_grows_without_end() {
        let all: Vec<(i64, fn(&mut Plan, i64))> = (1..40).map(|i| (i * 10, kill as fn(&mut Plan, i64))).collect();
        let (parts, closed, _) = play(480, all);
        assert!(closed.len() >= 3);
        assert!(parts.iter().all(|p| p.1.iter().map(|q| q.1 - q.0).sum::<i64>() <= 122), "{parts:?}");
        assert_eq!(closed.iter().map(|c| c.kills.len()).sum::<usize>(), 39);
    }
}
