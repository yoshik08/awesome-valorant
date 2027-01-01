//! Sound in step with the picture. Windows sends nothing while a program is silent, and some devices stamp their sound up
//! to 200 ms into the future; what comes out here has no holes and no overlaps. Pure. Sound is 48 kHz, two channels.
//!
//! The rules for holes and early stamps are Crust's (github.com/kleo6647/Crust, MIT, see THIRD_PARTY.md).

use crate::mp4::SECOND;
use std::collections::VecDeque;

pub const RATE: i64 = 48_000;
pub const CHANNELS: usize = 2;
/// A gap smaller than this is jitter.
const JITTER: i64 = SECOND / 25;

/// One source: where its next sample belongs, and what isn't taken yet.
pub struct Line {
    start: i64,
    /// Frames since `start`, and how many of them were taken.
    come: i64,
    gone: i64,
    samples: VecDeque<i16>,
    early: i64,
}

impl Line {
    pub fn new(now: i64) -> Self {
        Self { start: now, come: 0, gone: 0, samples: VecDeque::new(), early: 0 }
    }

    /// When the next sample belongs.
    fn next(&self) -> i64 {
        self.start + self.come * SECOND / RATE
    }

    fn push(&mut self, samples: impl Iterator<Item = i16>) {
        let before = self.samples.len();
        self.samples.extend(samples);
        self.come += ((self.samples.len() - before) / CHANNELS) as i64;
    }

    fn silence(&mut self, until: i64) {
        let frames = (until - self.next()).max(0) * RATE / SECOND;
        self.push(std::iter::repeat_n(0, frames as usize * CHANNELS));
    }

    /// `at`: the device's stamp, if it gave one. A piece of sound can't end after it was read.
    pub fn sound(&mut self, at: Option<i64>, now: i64, samples: &[i16]) {
        let frames = (samples.len() / CHANNELS) as i64;
        let at = match at {
            Some(t) => {
                self.early = self.early.max(t + frames * SECOND / RATE - now);
                t - self.early
            }
            None => self.next(),
        };
        let gap = at - self.next();
        if gap > JITTER {
            self.silence(at);
        }
        let over = if gap < -JITTER { (-gap * RATE / SECOND).min(frames) as usize } else { 0 };
        self.push(samples[over * CHANNELS..].iter().copied());
    }

    /// Sound comes within some 20 ms, so nothing for 200 means silence.
    pub fn quiet(&mut self, now: i64) {
        if now - self.next() > SECOND / 5 {
            self.silence(now - SECOND / 10);
        }
    }

    /// Frames that can be taken.
    fn ready(&self) -> i64 {
        self.come - self.gone
    }
}

/// The game and, if wanted, the microphone. Gives pieces of one length, the same for both.
pub struct Mixer {
    pub game: Line,
    pub voice: Option<Line>,
    /// In percent.
    pub volume: i32,
}

impl Mixer {
    pub fn new(now: i64, voice: bool, volume: i32) -> Self {
        Self { game: Line::new(now), voice: voice.then(|| Line::new(now)), volume }
    }

    /// The PC slept: hours of silence aren't made up.
    pub fn is_lost(&self, now: i64) -> bool {
        now - self.game.next() > 5 * SECOND || self.voice.as_ref().is_some_and(|v| now - v.next() > 5 * SECOND)
    }

    /// The next `frames` of every track: everything together, then the game alone and the voice alone. With no microphone
    /// there is only the game. With the time of the first one.
    pub fn take(&mut self, frames: usize) -> Option<(i64, Vec<Vec<i16>>)> {
        let n = frames as i64;
        if self.game.ready() < n || self.voice.as_ref().is_some_and(|v| v.ready() < n) {
            return None;
        }
        let at = self.game.start + self.game.gone * SECOND / RATE;
        let of = |l: &mut Line| -> Vec<i16> {
            l.gone += n;
            l.samples.drain(..frames * CHANNELS).collect()
        };
        let game = of(&mut self.game);
        let Some(v) = &mut self.voice else { return Some((at, vec![game])) };
        let loud = |s: i16, volume: i32| (i32::from(s) * volume / 100).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        let voice: Vec<i16> = of(v).into_iter().map(|s| loud(s, self.volume)).collect();
        let both = game.iter().zip(&voice).map(|(a, b)| a.saturating_add(*b)).collect();
        Some((at, vec![both, game, voice]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = SECOND / 1000;

    fn tone(ms: i64, v: i16) -> Vec<i16> {
        vec![v; (ms * RATE / 1000) as usize * CHANNELS]
    }

    /// Everything that was taken, one sample per millisecond.
    fn all(m: &mut Mixer) -> Vec<Vec<i16>> {
        let mut tracks: Vec<Vec<i16>> = Vec::new();
        let mut next = m.game.start;
        while let Some((at, t)) = m.take(48) {
            assert!((at - next).abs() <= 1, "no hole and no overlap");
            next = at + MS;
            tracks.resize(t.len(), Vec::new());
            tracks.iter_mut().zip(&t).for_each(|(all, t)| all.push(t[0]));
        }
        tracks
    }

    #[test]
    fn silence_is_filled_in_and_nothing_is_heard_twice() {
        let mut m = Mixer::new(0, false, 100);
        m.game.sound(Some(0), 10 * MS, &tone(10, 1));
        m.game.sound(Some(12 * MS), 25 * MS, &tone(10, 2)); // small jitter
        m.game.sound(Some(500 * MS), 510 * MS, &tone(10, 3));
        m.game.sound(Some(450 * MS), 560 * MS, &tone(100, 4)); // half of it was there already
        m.game.quiet(1000 * MS);
        let t = &all(&mut m)[0];
        assert_eq!(t.len(), 900);
        assert_eq!((t[5], t[15], t[25], t[499], t[505], t[515], t[548], t[560]), (1, 2, 0, 0, 3, 4, 4, 0));
    }

    #[test]
    fn a_device_from_the_future_is_put_back() {
        let mut m = Mixer::new(0, false, 100);
        for i in 1..50 {
            // Stamped 200 ms late, read as soon as it is there.
            m.game.sound(Some((i * 10 - 10 + 200) * MS), i * 10 * MS, &tone(10, 7));
        }
        let t = &all(&mut m)[0];
        assert!((t.len() as i64 - 490).abs() <= 1 && t.iter().all(|s| *s == 7), "{}", t.len());
    }

    #[test]
    fn the_microphone_is_added_and_kept_apart() {
        let mut m = Mixer::new(0, true, 50);
        m.game.sound(Some(0), 30 * MS, &tone(30, 20_000));
        assert!(m.take(480).is_none(), "the microphone isn't there yet");
        m.voice.as_mut().unwrap().sound(Some(0), 30 * MS, &[tone(10, 100), tone(20, 30_000)].concat());
        let t = all(&mut m);
        assert_eq!(t.iter().map(|t| (t[5], t[20])).collect::<Vec<_>>(), [(20_050, i16::MAX), (20_000, 20_000), (50, 15_000)]);
    }

    #[test]
    fn sleep_starts_over() {
        let mut m = Mixer::new(0, true, 100);
        m.game.quiet(4 * SECOND);
        assert!(m.is_lost(6 * SECOND), "the microphone has nothing since the start");
        m.voice.as_mut().unwrap().quiet(4 * SECOND);
        assert!(!m.is_lost(6 * SECOND));
        assert!(m.is_lost(3600 * SECOND));
    }
}
