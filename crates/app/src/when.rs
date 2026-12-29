//! Times as this PC's clock shows them, summer time included.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn local(ms: i64) -> SYSTEMTIME {
    let ticks = (ms.max(0) as u64 + 11_644_473_600_000) * 10_000;
    let f = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&f, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut here).is_err() {
            return utc;
        }
    }
    here
}

pub fn month(m: u16) -> &'static str {
    MONTHS[(m.clamp(1, 12) - 1) as usize]
}

/// "11:00 AM"
pub fn clock(ms: i64) -> String {
    let t = local(ms);
    let h = match t.wHour % 12 {
        0 => 12,
        h => h,
    };
    format!("{h:02}:{:02} {}", t.wMinute, if t.wHour < 12 { "AM" } else { "PM" })
}

/// "Dec 29"
pub fn day(ms: i64) -> String {
    let t = local(ms);
    format!("{} {}", month(t.wMonth), t.wDay)
}

/// "Dec 29, 2026"
pub fn date(ms: i64) -> String {
    format!("{}, {}", day(ms), local(ms).wYear)
}

/// "Dec 29, 11:00 AM"
pub fn moment(ms: i64) -> String {
    format!("{}, {}", day(ms), clock(ms))
}

/// When today began.
pub fn midnight(now: i64) -> i64 {
    let t = local(now);
    now - ((i64::from(t.wHour) * 60 + i64::from(t.wMinute)) * 60 + i64::from(t.wSecond)) * 1000 - i64::from(t.wMilliseconds)
}
