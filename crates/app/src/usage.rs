//! What this program itself uses, as Windows counts it.

use std::time::Instant;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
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
