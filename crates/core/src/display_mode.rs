//! `main/services/displayMode.ts`: how Valorant is shown, from the settings file it saved. Only read.

use std::path::Path;
use std::time::SystemTime;
use sv_shared::overlay::{DisplayMode, display_mode};

fn is_account(folder: &str) -> bool {
    let b = folder.as_bytes();
    b.len() > 36 && b[36] == b'-' && b[..36].iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() })
}

/// Settings live per account in `<puuid>-<region>\WindowsClient` (some builds: `Windows`), with a copy for the whole PC
/// beside them. The newest of this account's files and that copy wins; without an account, the newest of all.
pub fn detect(config: &Path, puuid: Option<&str>) -> Option<DisplayMode> {
    let all: Vec<String> = std::fs::read_dir(config).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| is_account(n)).collect();
    let mine: Vec<&String> = all.iter().filter(|n| puuid.is_some_and(|p| n.to_lowercase().starts_with(&p.to_lowercase()))).collect();
    let folders = if mine.is_empty() { all.iter().collect() } else { mine };
    let each = folders.into_iter().flat_map(|f| ["WindowsClient", "Windows"].map(|s| config.join(f).join(s)));
    let mut files: Vec<(SystemTime, _)> = std::iter::once(config.join("WindowsClient"))
        .chain(each)
        .map(|d| d.join("GameUserSettings.ini"))
        .filter_map(|f| Some((std::fs::metadata(&f).ok()?.modified().ok()?, f)))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.iter().find_map(|(_, f)| display_mode(&String::from_utf8_lossy(&std::fs::read(f).ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn the_newest_file_of_this_account_counts() {
        let d = TempDir::new("display-mode");
        let (me, other) = ("a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa", "ffffffff-5e6f-4a1b-8c2d-0000000000aa");
        let put = |sub: &str, mode: &str, age: u64| {
            let dir = d.path().join(sub);
            std::fs::create_dir_all(&dir).unwrap();
            let f = dir.join("GameUserSettings.ini");
            std::fs::write(&f, format!("FullscreenMode={mode}\r\n")).unwrap();
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
        };
        assert_eq!(detect(d.path(), None), None);
        put("WindowsClient", "2", 300);
        put(&format!("{me}-ap/WindowsClient"), "1", 200);
        put(&format!("{other}-ap/Windows"), "0", 100);
        assert_eq!(detect(d.path(), Some(me)), Some(DisplayMode::Borderless));
        assert_eq!(detect(d.path(), None), Some(DisplayMode::Fullscreen));
        assert_eq!(detect(&d.path().join("nowhere"), None), None);
    }
}
