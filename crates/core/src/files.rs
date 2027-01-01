//! `main/paths.ts`: saved files that are never half written, and never replaced by a default.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// "Missing" and "there but unreadable" (locked by an antivirus, half written, corrupt) are different answers: only the
/// first may be replaced with a fresh file.
#[derive(Debug)]
pub enum Saved<T> {
    Ok(T),
    Missing,
    Unreadable(String),
}

impl<T> Saved<T> {
    pub fn ok(self) -> Option<T> {
        match self {
            Self::Ok(v) => Some(v),
            _ => None,
        }
    }
}

pub fn read_bytes(file: &Path) -> Saved<Vec<u8>> {
    let mut last = String::new();
    for attempt in 1..=3 {
        match fs::read(file) {
            Ok(b) => return Saved::Ok(b),
            Err(e) if e.kind() == ErrorKind::NotFound => return Saved::Missing,
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(Duration::from_millis(50 * attempt));
    }
    Saved::Unreadable(last)
}

pub fn read_json<T: DeserializeOwned>(file: &Path) -> Saved<T> {
    match read_bytes(file) {
        // Files other programs saved can start with a byte order mark.
        Saved::Ok(b) => match serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)) {
            Ok(v) => Saved::Ok(v),
            Err(e) => Saved::Unreadable(e.to_string()),
        },
        Saved::Missing => Saved::Missing,
        Saved::Unreadable(e) => Saved::Unreadable(e),
    }
}

/// One writer at a time: Windows refuses two renames onto one file at once.
static WRITING: Mutex<()> = Mutex::new(());
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Set once a restore has put other data in place: what this process still holds is the old data.
static FROZEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From here on nothing is written any more, until the app starts again.
pub(crate) fn freeze() {
    FROZEN.store(true, Ordering::SeqCst);
}

pub fn is_frozen() -> bool {
    FROZEN.load(Ordering::SeqCst)
}

/// Temp file, flushed, then renamed over the old one. A failed write (a full disk) leaves the old file and no temp file.
pub fn write_atomic(file: &Path, data: &[u8]) -> std::io::Result<()> {
    if FROZEN.load(Ordering::SeqCst) {
        return Err(std::io::Error::other("the app is about to start again on restored data"));
    }
    write_even_frozen(file, data)
}

pub(crate) fn write_even_frozen(file: &Path, data: &[u8]) -> std::io::Result<()> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = suffixed(file, &format!(".{}.{}.tmp", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed)));
    let written = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        // On disk before the rename, so a power cut can't leave a renamed but empty file.
        f.sync_all()?;
        drop(f);
        let mut attempt = 0;
        loop {
            match fs::rename(&tmp, file) {
                Ok(()) => return Ok(()),
                // An antivirus or the indexer has the file open for a moment.
                Err(e) if attempt < 3 && matches!(e.kind(), ErrorKind::PermissionDenied | ErrorKind::ResourceBusy) => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(40 * attempt));
                }
                Err(e) => return Err(e),
            }
        }
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

pub fn write_json<T: Serialize + ?Sized>(file: &Path, data: &T) -> std::io::Result<()> {
    write_atomic(file, &serde_json::to_vec(data)?)
}

/// Keeps the previous version as `<file>.bak`.
pub fn write_json_with_backup<T: Serialize + ?Sized>(file: &Path, data: &T) -> std::io::Result<()> {
    let _ = fs::copy(file, backup_of(file));
    write_json(file, data)
}

pub fn backup_of(file: &Path) -> PathBuf {
    suffixed(file, ".bak")
}

fn suffixed(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn tells_missing_from_unreadable() {
        let dir = TempDir::new("files");
        let f = dir.path().join("a.json");
        assert!(matches!(read_json::<Vec<i32>>(&f), Saved::Missing));
        fs::write(&f, "[1,2").unwrap();
        assert!(matches!(read_json::<Vec<i32>>(&f), Saved::Unreadable(_)));
        fs::write(&f, b"\xef\xbb\xbf[1,2]").unwrap();
        assert_eq!(read_json::<Vec<i32>>(&f).ok(), Some(vec![1, 2]));
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_leaves_nothing_behind() {
        let dir = TempDir::new("files");
        let f = dir.path().join("a.json");
        write_json(&f, &[1]).unwrap();
        // Held open without sharing, like a scanner that doesn't let go: every rename is refused.
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        assert!(write_json(&f, &[2]).is_err());
        drop(held);
        assert_eq!(read_json::<Vec<i32>>(&f).ok(), Some(vec![1]));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn many_writers_never_leave_a_broken_file() {
        let dir = TempDir::new("files");
        let f = dir.path().join("a.json");
        std::thread::scope(|s| {
            for n in 0..8 {
                let f = &f;
                s.spawn(move || (0..10).for_each(|_| write_json(f, &vec![n; 2000]).unwrap()));
            }
        });
        assert_eq!(read_json::<Vec<i32>>(&f).ok().map(|v| v.len()), Some(2000));
    }
}
