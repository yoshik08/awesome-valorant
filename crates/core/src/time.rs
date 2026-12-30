//! The clocks. Rules that compare times take them from here, so tests can move them.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use sv_shared::reauth_policy::Clock;
use tokio::time::Instant;

pub trait Time: Send + Sync {
    /// Milliseconds since 1970, from the wall clock.
    fn wall_ms(&self) -> i64;
    /// Milliseconds on a clock that never jumps.
    fn mono_ms(&self) -> f64;
    /// This run of the app: monotonic times only compare within one.
    fn boot(&self) -> String;

    fn clock(&self) -> Clock {
        Clock { wall: self.wall_ms() as f64, mono: self.mono_ms(), boot: self.boot() }
    }
}

/// How old something from `at` is. What claims to come from the future was dated while the PC's clock was wrong: it
/// counts as very old, or it would stay "fresh" until that day comes.
pub fn age(now: i64, at: i64) -> i64 {
    if at > now + 60_000 { i64::MAX } else { now - at }
}

pub struct SystemTimes {
    start: Instant,
    boot: String,
}

impl SystemTimes {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { start: Instant::now(), boot: random_hex(6) })
    }
}

impl Time for SystemTimes {
    fn wall_ms(&self) -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
    }
    fn mono_ms(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }
    fn boot(&self) -> String {
        self.boot.clone()
    }
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("Windows' random number generator");
    b
}

pub fn random_hex(bytes: usize) -> String {
    random_bytes::<16>().iter().take(bytes).map(|b| format!("{b:02x}")).collect()
}

/// `new Date(ms).toLocaleString()` as an English Windows shows it: "12/29/2026, 1:05:09 PM".
pub fn local_date_time(ms: i64) -> String {
    let Ok(t) = jiff::Timestamp::from_millisecond(ms) else {
        return "an unknown time".into();
    };
    let z = t.to_zoned(jiff::tz::TimeZone::system());
    let hour = match z.hour() % 12 {
        0 => 12,
        h => h,
    };
    format!("{}/{}/{}, {}:{:02}:{:02} {}", z.month(), z.day(), z.year(), hour, z.minute(), z.second(), if z.hour() < 12 { "AM" } else { "PM" })
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use std::sync::Mutex;

    /// A clock that follows tokio's paused time, plus whatever a test adds to either side.
    pub struct TestTime {
        start: Instant,
        state: Mutex<(i64, f64, String)>,
    }

    pub const T0: i64 = 1_795_953_600_000;

    impl TestTime {
        pub fn new(boot: &str) -> Arc<Self> {
            Arc::new(Self { start: Instant::now(), state: Mutex::new((T0, 0.0, boot.into())) })
        }
        /// Hours on the wall clock and on the monotonic one.
        pub fn advance(&self, wall_h: f64, mono_h: f64) {
            let mut s = self.state.lock().unwrap();
            s.0 += (wall_h * 3_600_000.0) as i64;
            s.1 += mono_h * 3_600_000.0;
        }
    }

    impl Time for TestTime {
        fn wall_ms(&self) -> i64 {
            self.state.lock().unwrap().0 + self.start.elapsed().as_millis() as i64
        }
        fn mono_ms(&self) -> f64 {
            self.state.lock().unwrap().1 + self.start.elapsed().as_secs_f64() * 1000.0
        }
        fn boot(&self) -> String {
            self.state.lock().unwrap().2.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::age;

    #[test]
    fn what_comes_from_the_future_is_old() {
        assert_eq!((age(1_000_000, 400_000), age(1_000_000, 1_030_000), age(1_000_000, 1_060_001)), (600_000, -30_000, i64::MAX));
    }
}
