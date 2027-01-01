//! What this program itself uses, as Windows counts it.

use std::sync::Mutex;
use std::time::Instant;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
use windows::Win32::System::ProcessStatus::{EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX, QueryWorkingSet};
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetProcessTimes, NORMAL_PRIORITY_CLASS, SetPriorityClass};

/// Private memory and working set, in MB.
pub fn memory() -> (f64, f64) {
    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&c) as u32;
    _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), size) };
    (c.PrivateUsage as f64 / 1048576.0, c.WorkingSetSize as f64 / 1048576.0)
}

/// Processor seconds since the start.
pub fn cpu() -> f64 {
    let mut t = [FILETIME::default(); 4];
    let [a, b, k, u] = &mut t;
    _ = unsafe { GetProcessTimes(GetCurrentProcess(), a, b, k, u) };
    [t[2], t[3]].iter().map(|f| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64 / 1e7).sum()
}

/// Windows gives others the processor first.
pub fn step_aside(on: bool) {
    let class = if on { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS };
    if let Err(e) = unsafe { SetPriorityClass(GetCurrentProcess(), class) } {
        log::warn!("priority: {}", e.message());
    }
}

/// How busy the program was between two looks, the way Task Manager counts: 100 % is every core.
#[derive(Clone, Copy)]
pub struct Meter {
    cpu: f64,
    at: Instant,
}

impl Meter {
    pub fn new() -> Self {
        Self { cpu: cpu(), at: Instant::now() }
    }

    pub fn read(&mut self) -> f64 {
        let now = Self::new();
        let wall = (now.at - self.at).as_secs_f64().max(0.001);
        let used = (now.cpu - self.cpu) / wall / std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64) * 100.0;
        *self = now;
        used
    }
}

/// The pages that were in memory when they were handed back behind an open window.
static LEFT: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Hands every page of this program back to Windows. What is still needed comes back by itself at the next touch; the
/// rest was only used to start, by a screen that is gone or by the graphics driver, and other programs get it.
/// `remember`: for `come_back`.
pub fn let_go(remember: bool) {
    let mut left = LEFT.lock().unwrap();
    if remember {
        // Those of an earlier time stay: the window hasn't been in front since.
        left.extend(pages());
        left.sort_unstable();
        left.dedup();
    } else {
        *left = Vec::new();
    }
    drop(left);
    if let Err(e) = unsafe { EmptyWorkingSet(GetCurrentProcess()) } {
        log::warn!("memory isn’t handed back: {}", e.message());
    }
}

/// The window is in front again: its pages are fetched before it needs them. A screen that has to wait for them itself
/// takes 2 to 3 ms longer for its first frame.
pub fn come_back() {
    let pages = std::mem::take(&mut *LEFT.lock().unwrap());
    if pages.is_empty() {
        return;
    }
    let fetch = move || {
        let (t, mut byte, mut here) = (Instant::now(), 0u8, 0);
        let (mut end, mut whole) = (0, false);
        for p in pages {
            if p >= end {
                let mut b = MEMORY_BASIC_INFORMATION::default();
                unsafe { VirtualQuery(Some(p as *const _), &mut b, size_of_val(&b)) };
                // Never the page that guards a thread's stack: it only works until somebody looks at it.
                whole = b.State == MEM_COMMIT && !b.Protect.contains(PAGE_GUARD) && !b.Protect.contains(PAGE_NOACCESS);
                end = b.BaseAddress as usize + b.RegionSize.max(1);
            }
            // Not read directly: it may be gone by now, and this only says so.
            here += usize::from(whole && unsafe { ReadProcessMemory(GetCurrentProcess(), p as *const _, (&raw mut byte).cast(), 1, None) }.is_ok());
        }
        log::info!("back in front: {} MB fetched in {} ms", here / 256, t.elapsed().as_millis());
    };
    _ = std::thread::Builder::new().name("memory".into()).stack_size(64 * 1024).spawn(fetch);
}

/// Every page of this program that is in memory now.
fn pages() -> Vec<usize> {
    // The first number says how many follow.
    let mut list = vec![0usize; 1 + memory().1 as usize * 256 + 4096];
    let size = (list.len() * size_of::<usize>()) as u32;
    if unsafe { QueryWorkingSet(GetCurrentProcess(), list.as_mut_ptr().cast(), size) }.is_err() {
        return Vec::new();
    }
    let n = list[0];
    // The lower twelve bits say what kind of page it is.
    list[1..].iter().take(n).map(|p| p & !0xfff).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Window {
    Front,
    /// Another program's is in front of it.
    Behind,
    /// In the tray.
    None,
}

/// What the program is busy with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Doing {
    pub window: Window,
    /// When the window was last touched.
    pub touched: Option<Instant>,
    pub video: bool,
    pub recording: bool,
}

/// Decides when memory goes back to Windows: once after each time something happened, and never while the window is in
/// front: whoever uses it shouldn't wait for a single page.
#[derive(Default)]
pub struct Rest {
    seen: Option<Doing>,
    /// Seconds: since when nothing changed, and when memory last went back.
    since: u64,
    last: Option<u64>,
    done: bool,
    /// The same, in this recording.
    recorded: Option<u64>,
}

impl Rest {
    /// Whoever only looks something up in another program comes back sooner.
    const BEHIND: u64 = 60;
    /// Long enough for a start by Windows to be over.
    const TRAY: u64 = 20;
    /// Soon: the last seconds of the game are kept in memory from now on, and those have to stay.
    const RECORDING: u64 = 10;
    /// For what gathers while nobody is there. During a recording nothing more often than this.
    const AGAIN: u64 = 600;

    /// `now` in seconds, from any point on.
    pub fn is_due(&mut self, now: u64, doing: Doing) -> bool {
        if !doing.recording {
            self.recorded = None;
        }
        if doing.window == Window::Front || doing.video || self.seen != Some(doing) {
            (self.seen, self.since, self.done) = (Some(doing), now, false);
            return false;
        }
        let wait = match doing {
            Doing { recording: true, .. } => Self::RECORDING,
            Doing { window: Window::Behind, .. } => Self::BEHIND,
            _ => Self::TRAY,
        };
        let long_ago = |t: Option<u64>| t.is_none_or(|t| now - t >= Self::AGAIN);
        let due = now - self.since >= wait && if doing.recording { !self.done && long_ago(self.recorded) } else { !self.done || long_ago(self.last) };
        if due {
            (self.done, self.last) = (true, Some(now));
            self.recorded = doing.recording.then_some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_handed_back_can_be_fetched_again() {
        let mine = vec![7u8; 8 << 20];
        let at = mine.as_ptr() as usize;
        let of_mine = |l: &[usize]| l.iter().filter(|p| (at..at + mine.len()).contains(p)).count();
        assert!(of_mine(&pages()) > 2000);
        let_go(true);
        assert!(of_mine(&pages()) < 200);
        // Again after a while, with next to nothing there: what was there the first time still counts.
        let_go(true);
        come_back();
        let t = Instant::now();
        while of_mine(&pages()) < 2000 {
            assert!(t.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(mine.iter().all(|b| *b == 7));
    }

    /// The seconds at which memory goes back, looked at every five.
    fn dues(rest: &mut Rest, from: u64, to: u64, doing: Doing) -> Vec<u64> {
        (from..to).step_by(5).filter(|t| rest.is_due(*t, doing)).collect()
    }

    #[test]
    fn memory_goes_back_when_nothing_happens() {
        let (tray, r) = (Doing { window: Window::None, touched: None, video: false, recording: false }, &mut Rest::default());
        assert_eq!(dues(r, 0, 1300, tray), [20, 620, 1220]);
        let open = Doing { window: Window::Behind, touched: Some(Instant::now()), ..tray };
        assert_eq!(dues(r, 1300, 1600, open), [1360]);
        // Touched every half minute: never.
        for n in 0..10 {
            let t = Doing { touched: Some(Instant::now()), ..open };
            assert!(dues(r, 1600 + n * 30, 1630 + n * 30, t).is_empty());
        }
        assert!(dues(r, 1900, 2900, Doing { video: true, ..open }).is_empty());
        assert!(dues(r, 2900, 4900, Doing { window: Window::Front, ..open }).is_empty());
    }

    #[test]
    fn a_recording_hands_back_what_its_start_took_and_then_keeps_its_memory() {
        let (tray, r) = (Doing { window: Window::None, touched: None, video: false, recording: false }, &mut Rest::default());
        assert_eq!(dues(r, 0, 100, tray), [20]);
        let match_ = Doing { recording: true, ..tray };
        assert_eq!(dues(r, 100, 2000, match_), [110]);
        // Somebody looks at the window now and then, but not more often than every ten minutes counts.
        let look = |r: &mut Rest, from| dues(r, from, from + 60, Doing { window: Window::Behind, touched: Some(Instant::now()), ..match_ });
        assert_eq!((look(r, 2000), look(r, 2060), look(r, 2700)), (vec![2010], vec![], vec![2710]));
        assert_eq!(dues(r, 2760, 2800, tray), [2780]);
        // The next match starts anew.
        assert_eq!(dues(r, 2800, 2900, match_), [2810]);
    }
}
