//! Valorant's own log says to the millisecond when a round begins and ends (`ShooterGame.log`, an ordinary text file). The
//! score that the Riot Client knows comes five to ten seconds later, and by then the next round of a Skirmish is decided.
//! Only these lines are looked at, and nothing of the log is kept.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// More than this at once is an old log, not news.
const MOST: u64 = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// A round begins: everybody stands behind the barriers again.
    Begins,
    /// The round with this number is over, counted from 0. Its last kill was some seconds before.
    Over(i64),
}

/// A line's time (Unix, in milliseconds) and what it says about rounds.
fn read_line(l: &str) -> Option<(i64, Said)> {
    // "[2027.01.01-13.40.26:123][456]LogShooterGameState: Warning: AShooterGameState::OnRoundEnded for round '1'"
    let (time, rest) = l.strip_prefix('[')?.split_once(']')?;
    let said = if let Some((_, n)) = rest.split_once("AShooterGameState::OnRoundEnded for round '") {
        Said::Over(n.split('\'').next()?.parse().ok()?)
    } else {
        // Said twice for a round: at 0 when it begins, and some seconds later when the barriers fall.
        let at: f64 = rest.split_once("Gameplay started at local time ")?.1.split(' ').next()?.parse().ok()?;
        (at < 1.0).then_some(Said::Begins)?
    };
    let (day, clock) = time.split_once('-')?;
    let (hms, ms) = clock.split_once(':')?;
    let at = jiff::Timestamp::strptime("%Y.%m.%d-%H.%M.%S %z", format!("{day}-{hms} +0000")).ok()?;
    Some((at.as_millisecond() + ms.parse::<i64>().ok()?, said))
}

pub struct GameLog {
    file: PathBuf,
    at: u64,
}

impl GameLog {
    /// From where the log ends now. Also gives the time of the last thing it said about a round.
    pub fn open(file: &Path) -> (Self, Option<i64>) {
        let mut l = Self { file: file.into(), at: 0 };
        let last = l.news().last().map(|n| n.0);
        (l, last)
    }

    /// What was written since the last time.
    pub fn news(&mut self) -> Vec<(i64, Said)> {
        // The game has it open. Rust lets others write, rename and delete by itself.
        let read = || -> std::io::Result<(u64, Vec<u8>)> {
            let mut f = File::open(&self.file)?;
            let end = f.metadata()?.len();
            // Each start of the game begins a new one.
            let from = if end < self.at { 0 } else { self.at }.max(end.saturating_sub(MOST));
            let mut b = Vec::new();
            if end > from {
                f.seek(SeekFrom::Start(from))?;
                f.take(end - from).read_to_end(&mut b)?;
            }
            // A line that is still being written is read next time.
            let whole = b.iter().rposition(|c| *c == b'\n').map_or(0, |p| p + 1);
            b.truncate(whole);
            Ok((from + whole as u64, b))
        };
        let Ok((at, b)) = read() else { return Vec::new() };
        self.at = at;
        String::from_utf8_lossy(&b).lines().filter_map(read_line).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::io::Write;

    #[test]
    fn rounds_are_read_as_they_are_written() {
        let d = TempDir::new("game-log");
        let f = d.path().join("ShooterGame.log");
        let say = |t: &str| std::fs::OpenOptions::new().append(true).create(true).open(&f).unwrap().write_all(t.as_bytes()).unwrap();
        assert!(GameLog::open(&f).1.is_none(), "not there yet");
        say("Log file open\r\n[2027.01.01-13.40.26:423][ 12]LogShooterGameState: Warning: AShooterGameState::OnRoundEnded for round '0'\r\n");
        let (mut l, last) = GameLog::open(&f);
        assert_eq!(last, Some(1_798_810_826_423));
        assert!(l.news().is_empty());
        say(
            "[2027.01.01-13.40.26:430][ 13]LogShooterGameState: Warning: Gameplay started at local time 0.000000 (server time 3.1)\r\n[2027.01.01-13.40.30:675][ 19]LogShooterGameState: Warning: Gameplay started at local time 4.250000 (server time 7.3)\r\n[2027.01.01-13.40.50:8",
        );
        assert_eq!(l.news(), [(1_798_810_826_430, Said::Begins)], "the barriers are no new round, and half a line waits");
        say("00][ 99]LogShooterGameState: Warning: AShooterGameState::OnRoundEnded for round '1'\r\nsomething else\r\n");
        assert_eq!(l.news(), [(1_798_810_850_800, Said::Over(1))]);
        // The game starts again, with a new log.
        std::fs::write(&f, "[2027.01.01-14.00.00:000][  0]LogShooterGameState: Warning: AShooterGameState::OnRoundEnded for round '0'\r\n").unwrap();
        assert_eq!(l.news().len(), 1);
    }
}
