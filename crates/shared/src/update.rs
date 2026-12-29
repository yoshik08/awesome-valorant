//! `shared/update.ts`, and the release list `electron-updater` reads (`latest.yml`): what is newer, when it may be
//! installed without getting in the way, and what is new in it.

use crate::live::Phase;
use std::cmp::Ordering;

/// So long in the background, though on screen, and nobody misses the window.
const UNFOCUSED_MS: i64 = 5 * 60_000;
/// Nobody touched the PC for this long.
const IDLE_S: u64 = 300;

#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub phase: Phase,
    pub video: bool,
    pub unsaved: bool,
    /// Only the tray icon is left; a minimized window doesn't count.
    pub hidden: bool,
    /// 0 while the window is in front.
    pub unfocused_ms: i64,
    pub idle_s: u64,
}

/// A queue, a match, a video or unsaved work always wait. Otherwise in the tray is fine at once, on screen only when nobody
/// is looking.
pub fn is_safe(m: Moment) -> bool {
    matches!(m.phase, Phase::Closed | Phase::Menus) && !m.video && !m.unsaved && (m.hidden || m.unfocused_ms >= UNFOCUSED_MS || m.idle_s >= IDLE_S)
}

/// The newest release, from `latest.yml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// A plain file name beside the list.
    pub file: String,
    /// Base64.
    pub sha512: String,
    pub size: Option<u64>,
}

/// Reads the few lines that matter. Nothing when one is missing or odd: a list that can't be trusted is no update.
pub fn read_feed(text: &str) -> Option<Release> {
    let value = |l: &str| l.trim().trim_matches(['\'', '"']).to_owned();
    let top = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(':')).map(value);
    let size = text.lines().find_map(|l| l.trim_start_matches([' ', '-']).strip_prefix("size:")).and_then(|s| s.trim().parse().ok());
    let r = Release { version: top("version")?, file: top("path")?, sha512: top("sha512")?, size };
    let is_name = r.file.to_lowercase().ends_with(".exe") && !r.file.starts_with('.') && !r.file.contains("..") && r.file.chars().all(|c| c.is_ascii_alphanumeric() || " .-_".contains(c));
    (numbers(&r.version).is_some() && is_name && r.sha512.len() == 88).then_some(r)
}

/// "3.1.0-beta.2" as numbers and what follows the dash.
fn numbers(v: &str) -> Option<([u64; 3], &str)> {
    let v = v.split('+').next()?;
    let (n, pre) = v.split_once('-').unwrap_or((v, ""));
    let mut parts = n.split('.').map(|p| p.parse().ok());
    let r = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((r, pre))
}

/// Semantic versions: a beta comes before its release.
pub fn is_newer(new: &str, than: &str) -> bool {
    let (Some((a, pre_a)), Some((b, pre_b))) = (numbers(new), numbers(than)) else { return false };
    let by_pre = || match (pre_a.is_empty(), pre_b.is_empty()) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => {
            let (mut x, mut y) = (pre_a.split('.'), pre_b.split('.'));
            loop {
                break match (x.next(), y.next()) {
                    (None, None) => Ordering::Equal,
                    (None, _) => Ordering::Less,
                    (_, None) => Ordering::Greater,
                    (Some(p), Some(q)) => match (p.parse::<u64>(), q.parse::<u64>()) {
                        (Ok(p), Ok(q)) if p == q => continue,
                        (Ok(p), Ok(q)) => p.cmp(&q),
                        (Ok(_), _) => Ordering::Less,
                        (_, Ok(_)) => Ordering::Greater,
                        _ if p == q => continue,
                        _ => p.cmp(q),
                    },
                };
            }
        }
    };
    a.cmp(&b).then_with(by_pre) == Ordering::Greater
}

/// A piece of a line, bold or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Heading(String),
    Point(Vec<Run>),
    Text(Vec<Run>),
}

fn runs(line: &str) -> Vec<Run> {
    // An odd number of ** leaves the last one as it was typed.
    let parts: Vec<&str> = line.split("**").collect();
    let whole = parts.len() % 2 == 1;
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let text = if last && !whole { format!("**{p}") } else { (*p).to_owned() };
        if !text.is_empty() {
            out.push(Run { text, bold: i % 2 == 1 && !(last && !whole) });
        }
    }
    out
}

/// One version's part of `CHANGELOG.md`: headings, points and bold text.
pub fn notes_of(changelog: &str, version: &str) -> Vec<Note> {
    let is_mine =
        |l: &str| l.strip_prefix("## ").is_some_and(|h| h.trim_start_matches(['[', 'v']).strip_prefix(version).is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-'))));
    let lines = changelog.lines().skip_while(|l| !is_mine(l)).skip(1).take_while(|l| !l.starts_with("## "));
    let one = |l: &str| {
        let l = l.trim();
        if let Some(h) = l.strip_prefix('#') {
            Note::Heading(h.trim_start_matches('#').trim().to_owned())
        } else if let Some(p) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            Note::Point(runs(p))
        } else {
            Note::Text(runs(l))
        }
    };
    lines.filter(|l| !l.trim().is_empty()).map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Moment = Moment { phase: Phase::Menus, video: false, unsaved: false, hidden: false, unfocused_ms: 0, idle_s: 0 };

    #[test]
    fn an_update_waits_for_a_quiet_moment() {
        for phase in [Phase::Queue, Phase::AgentSelect, Phase::InGame] {
            assert!(!is_safe(Moment { phase, hidden: true, ..QUIET }), "{phase:?}");
        }
        assert!(!is_safe(Moment { hidden: true, video: true, ..QUIET }) && !is_safe(Moment { hidden: true, unsaved: true, ..QUIET }));
        assert!(is_safe(Moment { hidden: true, ..QUIET }) && is_safe(Moment { hidden: true, phase: Phase::Closed, ..QUIET }));
        assert!(!is_safe(QUIET));
        assert!(!is_safe(Moment { unfocused_ms: UNFOCUSED_MS - 1, ..QUIET }) && is_safe(Moment { unfocused_ms: UNFOCUSED_MS, ..QUIET }));
        assert!(!is_safe(Moment { idle_s: IDLE_S - 1, ..QUIET }) && is_safe(Moment { idle_s: IDLE_S, ..QUIET }));
    }

    #[test]
    fn the_release_list_is_read_and_not_trusted() {
        let sha = "a".repeat(86) + "==";
        // As electron-builder writes it.
        let yml = |file: &str| format!("version: 9.9.9\nfiles:\n  - url: {file}\n    sha512: {sha}\n    size: 2097152\npath: {file}\nsha512: {sha}\nreleaseDate: '2026-12-29T00:00:00.000Z'\n");
        assert_eq!(read_feed(&yml("SexyVal-Setup-9.9.9.exe")), Some(Release { version: "9.9.9".into(), file: "SexyVal-Setup-9.9.9.exe".into(), sha512: sha.clone(), size: Some(2_097_152) }));
        for bad in [r"..\..\evil.exe", "a/b.exe", "https://evil.example/x.exe", "setup.msi", "C:x.exe"] {
            assert_eq!(read_feed(&yml(bad)), None, "{bad}");
        }
        assert_eq!(read_feed(&yml("a.exe").replace("9.9.9\n", "soon\n")), None);
        assert_eq!(read_feed(&yml("a.exe").replace(&sha, "short")), None);
        assert_eq!((read_feed(""), read_feed("<html>not found</html>")), (None, None));
    }

    #[test]
    fn newer_means_newer() {
        for (a, b) in [
            ("3.0.1", "3.0.0"),
            ("3.10.0", "3.9.9"),
            ("4.0.0", "3.99.99"),
            ("1.0.0", "1.0.0-beta"),
            ("1.0.0-beta.2", "1.0.0-beta.1"),
            ("1.0.0-beta.11", "1.0.0-beta.2"),
            ("1.0.0-rc", "1.0.0-beta.9"),
            ("1.0.0-a.1", "1.0.0-a"),
        ] {
            assert!(is_newer(a, b) && !is_newer(b, a), "{a} > {b}");
        }
        assert!(!is_newer("1.0.0", "1.0.0") && !is_newer("1.0.0+2", "1.0.0+1") && !is_newer("next", "1.0.0") && !is_newer("2.0", "1.0.0"));
    }

    #[test]
    fn one_version_of_the_changelog() {
        let log = "# Changelog\n\n## 1.10.0\n- no\n\n## 1.1.0 (soon)\n\n### Store\n- **Fast.** Really\n* other\nplain **bold\n\n## 1.0.0\n- old\n";
        let r = |t: &str, bold| Run { text: t.into(), bold };
        assert_eq!(
            notes_of(log, "1.1.0"),
            [Note::Heading("Store".into()), Note::Point(vec![r("Fast.", true), r(" Really", false)]), Note::Point(vec![r("other", false)]), Note::Text(vec![r("plain ", false), r("**bold", false)])]
        );
        assert_eq!((notes_of(log, "1.1"), notes_of(log, "2.0.0")), (vec![], vec![]));
    }
}
