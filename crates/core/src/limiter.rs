//! `shared/rateLimit.ts`: how many requests run at once, who goes first, and the pause Riot asks for.
//!
//! A waiting request with a higher priority takes the next free slot, first come first served within one priority. A 429
//! pauses everyone and halves the slots; answered requests give them back one by one. A request left unanswered for a
//! while gives its slot away, so a few hanging ones can't stop the rest.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::Instant;

pub struct LimiterOptions {
    pub concurrency: usize,
    /// Slots grow back up to `concurrency` after a 429 halved them.
    pub adaptive: bool,
    /// Requests nobody waits for (priority below 0) take at most this many.
    pub background: usize,
    pub stuck: Option<Duration>,
}

struct Waiting {
    priority: f64,
    key: String,
    go: oneshot::Sender<Slot>,
}

struct State {
    active: usize,
    behind: usize,
    stuck: usize,
    limit: usize,
    answered: usize,
    queue: Vec<Waiting>,
    paused_until: Option<Instant>,
}

pub struct Limiter {
    o: LimiterOptions,
    s: Mutex<State>,
}

/// One running request. Dropping it lets the next one go.
pub struct Slot {
    of: Arc<Limiter>,
    behind: bool,
    /// Its place went to someone else: it only counts as stuck now.
    stuck: Arc<Mutex<Option<bool>>>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let was_stuck = self.stuck.lock().unwrap_or_else(|e| e.into_inner()).take() == Some(true);
        let mut s = self.of.state();
        if was_stuck {
            s.stuck -= 1;
        } else {
            s.active -= 1;
            s.behind -= usize::from(self.behind);
        }
        drop(s);
        self.of.next();
    }
}

impl Limiter {
    pub fn new(o: LimiterOptions) -> Arc<Self> {
        let limit = o.concurrency;
        Arc::new(Self { o, s: Mutex::new(State { active: 0, behind: 0, stuck: 0, limit, answered: 0, queue: Vec::new(), paused_until: None }) })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.s.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is_free(&self, s: &State, priority: f64) -> bool {
        s.active < s.limit && (priority >= 0.0 || s.behind < self.o.background)
    }

    fn take(self: &Arc<Self>, s: &mut State, priority: f64) -> Slot {
        let behind = priority < 0.0;
        s.active += 1;
        s.behind += usize::from(behind);
        Slot { of: self.clone(), behind, stuck: Arc::new(Mutex::new(Some(false))) }
    }

    /// Slots are taken here, before a waiter wakes: a request arriving in between can't slip into one.
    fn next(self: &Arc<Self>) {
        loop {
            let (go, slot) = {
                let mut s = self.state();
                let Some(i) = s.queue.iter().position(|q| self.is_free(&s, q.priority)) else { return };
                let w = s.queue.remove(i);
                (w.go, self.take(&mut s, w.priority))
            };
            // Whoever gave up waiting hands it on (the slot is dropped here).
            _ = go.send(slot);
        }
    }

    fn enqueue(s: &mut State, w: Waiting) {
        let at = s.queue.iter().position(|q| q.priority < w.priority).unwrap_or(s.queue.len());
        s.queue.insert(at, w);
    }

    /// Someone looks at this now: a request still waiting moves up. Never down.
    pub fn raise(self: &Arc<Self>, key: &str, priority: f64) {
        {
            let mut s = self.state();
            let Some(i) = s.queue.iter().position(|q| q.key == key && q.priority < priority) else { return };
            let mut w = s.queue.remove(i);
            w.priority = priority;
            Self::enqueue(&mut s, w);
        }
        self.next();
    }

    pub fn pause(&self, by: Duration) {
        let mut s = self.state();
        let now = Instant::now();
        // One 429 in a burst is one signal: its siblings arrive while the pause already runs.
        if self.o.adaptive && s.paused_until.is_none_or(|t| t <= now) {
            s.limit = (s.limit / 2).max(2);
        }
        s.answered = 0;
        s.paused_until = Some(s.paused_until.unwrap_or(now).max(now + by));
    }

    fn pause_left(&self) -> Option<Instant> {
        self.state().paused_until.filter(|t| *t > Instant::now())
    }

    /// Runs `job` when its turn comes. Dropping this future gives the place up.
    pub async fn run<T>(self: &Arc<Self>, priority: f64, key: &str, job: impl Future<Output = T>) -> T {
        let wait = {
            let mut s = self.state();
            if self.is_free(&s, priority) {
                Ok(self.take(&mut s, priority))
            } else {
                let (go, turn) = oneshot::channel();
                Self::enqueue(&mut s, Waiting { priority, key: key.into(), go });
                Err(turn)
            }
        };
        let slot = match wait {
            Ok(s) => s,
            Err(turn) => turn.await.expect("a waiting request is never dropped by the limiter"),
        };
        while let Some(t) = self.pause_left() {
            tokio::time::sleep_until(t).await;
        }
        if let Some(after) = self.o.stuck {
            let (me, flag, behind) = (self.clone(), slot.stuck.clone(), slot.behind);
            tokio::spawn(async move {
                tokio::time::sleep(after).await;
                {
                    let mut f = flag.lock().unwrap_or_else(|e| e.into_inner());
                    let mut s = me.state();
                    if *f != Some(false) || s.stuck >= me.o.concurrency {
                        return;
                    }
                    *f = Some(true);
                    s.stuck += 1;
                    s.active -= 1;
                    s.behind -= usize::from(behind);
                }
                me.next();
            });
        }
        let out = job.await;
        {
            let mut s = self.state();
            if self.o.adaptive && s.limit < self.o.concurrency && s.paused_until.is_none_or(|t| t <= Instant::now()) {
                s.answered += 1;
                if s.answered >= s.limit * 2 {
                    s.answered = 0;
                    s.limit += 1;
                }
            }
        }
        out
    }
}

/// `Retry-After` in seconds or as a date.
pub fn retry_after(value: Option<&str>, now_ms: i64) -> Option<Duration> {
    let v = value?.trim();
    if let Ok(s) = v.parse::<f64>() {
        return (s >= 0.0 && s.is_finite()).then(|| Duration::from_secs_f64(s.min(600.0)));
    }
    // "Wed, 21 Oct 2015 07:28:00 GMT"
    let p: Vec<&str> = v.split_whitespace().collect();
    let [_, day, month, year, clock, "GMT"] = p[..] else { return None };
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|x| *x == month)? + 1;
    let at = sv_shared::dates::parse_time(&format!("{year}-{m:02}-{day}T{clock}Z"))?;
    Some(Duration::from_millis((at - now_ms).clamp(0, 600_000) as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(concurrency: usize) -> Arc<Limiter> {
        Limiter::new(LimiterOptions { concurrency, adaptive: false, background: 9, stuck: None })
    }

    async fn order(l: &Arc<Limiter>, jobs: &[(&'static str, f64)], raise: &[(&str, f64)]) -> Vec<&'static str> {
        let (open, gate) = oneshot::channel::<()>();
        let out = Arc::new(Mutex::new(Vec::new()));
        let first = tokio::spawn({
            let l = l.clone();
            async move { l.run(9.0, "first", async { _ = gate.await }).await }
        });
        tokio::task::yield_now().await;
        let mut rest = Vec::new();
        for (k, p) in jobs {
            let (l, out, k, p) = (l.clone(), out.clone(), *k, *p);
            rest.push(tokio::spawn(async move { l.run(p, k, async { out.lock().unwrap().push(k) }).await }));
            tokio::task::yield_now().await;
        }
        raise.iter().for_each(|(k, p)| l.raise(k, *p));
        open.send(()).unwrap();
        first.await.unwrap();
        for r in rest {
            r.await.unwrap();
        }
        Arc::try_unwrap(out).unwrap().into_inner().unwrap()
    }

    #[tokio::test]
    async fn the_most_urgent_goes_first_and_a_raised_one_moves_up() {
        assert_eq!(order(&one(1), &[("a", 0.0), ("b", 2.0), ("c", 0.0)], &[]).await, ["b", "a", "c"]);
        assert_eq!(order(&one(1), &[("a", 0.0), ("b", 0.0), ("c", 0.0)], &[("c", 0.15), ("missing", 9.0), ("c", 0.1)]).await, ["c", "a", "b"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_pause_holds_everyone_and_halves_the_slots_once() {
        let l = Limiter::new(LimiterOptions { concurrency: 4, adaptive: true, background: 2, stuck: None });
        l.pause(Duration::from_secs(3));
        l.pause(Duration::from_secs(2));
        assert_eq!(l.state().limit, 2);
        let t = Instant::now();
        l.run(0.0, "x", async {}).await;
        assert_eq!(t.elapsed().as_secs(), 3);
        for _ in 0..12 {
            l.run(0.0, "x", async {}).await;
        }
        assert_eq!(l.state().limit, 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hanging_request_gives_its_place_away_and_a_given_up_one_leaves_no_gap() {
        let l = Limiter::new(LimiterOptions { concurrency: 1, adaptive: false, background: 1, stuck: Some(Duration::from_secs(3)) });
        let hangs = tokio::spawn({
            let l = l.clone();
            async move { l.run(0.0, "hangs", tokio::time::sleep(Duration::from_secs(60))).await }
        });
        tokio::task::yield_now().await;
        // Gave up while waiting.
        assert!(tokio::time::timeout(Duration::from_secs(1), l.run(0.0, "gone", async {})).await.is_err());
        let t = Instant::now();
        l.run(0.0, "next", async {}).await;
        assert!(t.elapsed() < Duration::from_secs(4));
        hangs.await.unwrap();
        let s = l.state();
        assert_eq!((s.active, s.stuck, s.queue.len()), (0, 0, 0));
    }

    #[test]
    fn retry_after_is_seconds_or_a_date() {
        let at = sv_shared::dates::parse_time("2015-10-21T07:28:00Z").unwrap();
        let ms = |v: &str| retry_after(Some(v), at).map(|d| d.as_millis());
        assert_eq!([ms("3"), ms("1.5"), ms("Wed, 21 Oct 2015 07:28:10 GMT"), ms("soon")], [Some(3000), Some(1500), Some(10_000), None]);
    }
}
