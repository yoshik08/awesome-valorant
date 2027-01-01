//! Only in check builds, and only with `AV_HEAP` set: who made the large blocks that are still in use.

use std::alloc::{GlobalAlloc, Layout, System};
use std::backtrace::Backtrace;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

pub struct Watched;
static ON: AtomicBool = AtomicBool::new(false);
static LIVE: Mutex<Option<HashMap<usize, (usize, Backtrace)>>> = Mutex::new(None);
thread_local!(static INSIDE: Cell<bool> = const { Cell::new(false) });
/// Every large block made since the last report, kept or not.
static MADE: Mutex<Vec<(usize, Backtrace)>> = Mutex::new(Vec::new());
const LARGE: usize = 100 * 1024;
const FROM: usize = 8 * 1024;
/// Of the smaller ones every so many-th is looked at, and counts for all of them.
const EVERY: usize = 61;
static NTH: AtomicUsize = AtomicUsize::new(0);

/// What a block of this size counts for now; 0: not looked at.
fn weight(size: usize) -> usize {
    if size >= FROM {
        size
    } else if NTH.fetch_add(1, Relaxed).is_multiple_of(EVERY) {
        size * EVERY
    } else {
        0
    }
}

pub fn start() {
    if std::env::var_os("AV_HEAP").is_some() {
        *LIVE.lock().unwrap() = Some(HashMap::new());
        ON.store(true, Relaxed);
    }
}

fn note(f: impl FnOnce(&mut HashMap<usize, (usize, Backtrace)>)) {
    _ = INSIDE.try_with(|i| {
        if !i.replace(true) {
            if let Ok(mut l) = LIVE.lock()
                && let Some(l) = l.as_mut()
            {
                f(l);
            }
            i.set(false);
        }
    });
}

unsafe impl GlobalAlloc for Watched {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if ON.load(Relaxed) {
            let w = weight(l.size());
            if w > 0 {
                note(|m| {
                    if l.size() >= LARGE {
                        MADE.lock().unwrap().push((l.size(), Backtrace::force_capture()));
                    }
                    m.insert(p as usize, (w, Backtrace::force_capture()));
                });
            }
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if ON.load(Relaxed) {
            note(|m| _ = m.remove(&(p as usize)));
        }
        unsafe { System.dealloc(p, l) }
    }
}

pub fn forget() {
    note(|_| MADE.lock().unwrap().clear());
}

/// Who made large blocks since the last time this was asked, whether or not they still exist.
pub fn made() -> String {
    let mut out = String::new();
    // Inside, like the one below: reading a trace takes a lock that making one takes too.
    note(|_| {
        let l = std::mem::take(&mut *MADE.lock().unwrap());
        out = grouped(l.iter().map(|(n, t)| (*n, t)), "made in large blocks");
    });
    out
}

/// The largest groups, by the first of our own functions on the way there.
pub fn report() -> String {
    let mut out = String::new();
    note(|m| out = grouped(m.values().map(|(n, t)| (*n, t)), "of our own"));
    out
}

fn grouped<'a>(blocks: impl Iterator<Item = (usize, &'a Backtrace)>, what: &str) -> String {
    let mut by: HashMap<String, (usize, usize)> = HashMap::new();
    for (size, t) in blocks {
        let text = t.to_string();
        let own: Vec<&str> = text
            .lines()
            .map(|l| l.trim().split_once(": ").map_or(l.trim(), |x| x.1))
            .filter(|l| {
                !l.starts_with("at ")
                    && ["awesome_valorant", "sv_core", "sv_shared", "sv_media", "sv_overlay", "gpui"].iter().any(|k| l.contains(k))
                    && !l.contains("heap::")
                    && !l.contains("__rust_")
                    && !l.contains("raw_vec::")
                    && !l.contains("hashbrown::")
            })
            .take(3)
            .collect();
        let e = by.entry(own.join(" < ")).or_default();
        *e = (e.0 + 1, e.1 + size);
    }
    let mut l: Vec<_> = by.into_iter().collect();
    l.sort_unstable_by_key(|x| std::cmp::Reverse(x.1.1));
    let all: usize = l.iter().map(|x| x.1.1).sum();
    let head = format!(" {:.1} MB {what}", all as f64 / 1048576.0);
    head + &l.iter().take(40).map(|(k, (n, b))| format!("\n[shots]   {:.1} MB in {n}: {}", *b as f64 / 1048576.0, k.chars().take(330).collect::<String>())).collect::<String>()
}
