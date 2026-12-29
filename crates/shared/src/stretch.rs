//! `shared/stretch.ts`: Valorant's settings file for a stretched picture, which display mode to use, and what happens when
//! the game starts, ends or loses the focus. Decides only; nothing here touches the display.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Res {
    pub w: u32,
    pub h: u32,
}

impl std::fmt::Display for Res {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}×{}", self.w, self.h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub res: Res,
    pub hz: u32,
    /// `DMDFO_*`: how the driver fills the screen.
    pub fixed: u32,
}

pub const PRESETS: [Res; 4] = [Res { w: 1440, h: 1080 }, Res { w: 1280, h: 960 }, Res { w: 1280, h: 1024 }, Res { w: 1080, h: 1080 }];

pub const SECTION: &str = "[/Script/ShooterGame.ShooterGameUserSettings]";

/// All of these were seen in a real GameUserSettings.ini. Mode 1 is Windowed Fullscreen, which the overlay needs.
pub fn keys(r: Res) -> Vec<(&'static str, String)> {
    let (w, h) = (r.w.to_string(), r.h.to_string());
    let size = [
        ("ResolutionSizeX", &w),
        ("ResolutionSizeY", &h),
        ("LastUserConfirmedResolutionSizeX", &w),
        ("LastUserConfirmedResolutionSizeY", &h),
        ("DesiredScreenWidth", &w),
        ("DesiredScreenHeight", &h),
        ("LastUserConfirmedDesiredScreenWidth", &w),
        ("LastUserConfirmedDesiredScreenHeight", &h),
    ];
    let mut l: Vec<_> = size.into_iter().map(|(k, v)| (k, v.clone())).collect();
    l.extend(["bShouldLetterbox", "bLastConfirmedShouldLetterbox"].map(|k| (k, "False".to_owned())));
    l.extend(["FullscreenMode", "LastConfirmedFullscreenMode", "PreferredFullscreenMode"].map(|k| (k, "1".to_owned())));
    l
}

fn is_section(l: &str) -> bool {
    let l = l.trim();
    l.starts_with('[') && l.ends_with(']')
}

/// The name before "=", unless the line is a comment.
fn key_of(l: &str) -> Option<&str> {
    let k = l.split_once('=')?.0.trim();
    (!k.is_empty() && !k.starts_with([';', '#'])).then_some(k)
}

/// Sets keys in one section and keeps every other line, the order and the line endings. Missing keys go to the end of the
/// section, a missing section to the end of the file.
pub fn set_ini(text: &str, section: &str, keys: &[(&str, String)]) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = if text.is_empty() { Vec::new() } else { text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned()).collect() };
    let trailing = lines.last().is_some_and(String::is_empty);
    if trailing {
        lines.pop();
    }
    let start = lines.iter().position(|l| l.trim().eq_ignore_ascii_case(section)).unwrap_or_else(|| {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(section.to_owned());
        lines.len() - 1
    });
    let end = lines.iter().skip(start + 1).position(|l| is_section(l)).map_or(lines.len(), |i| start + 1 + i);
    let mut todo: Vec<&(&str, String)> = keys.iter().collect();
    for l in &mut lines[start + 1..end] {
        let Some(at) = key_of(l).and_then(|k| todo.iter().position(|t| t.0 == k)) else { continue };
        let (k, v) = todo.remove(at);
        let indent: String = l.chars().take_while(|c| c.is_whitespace()).collect();
        *l = format!("{indent}{k}={v}");
    }
    // Before the empty lines that separate this section from the next one.
    let mut at = end;
    while at > start + 1 && lines[at - 1].trim().is_empty() {
        at -= 1;
    }
    lines.splice(at..at, todo.into_iter().map(|(k, v)| format!("{k}={v}")));
    lines.join(eol) + if trailing || text.is_empty() { eol } else { "" }
}

pub fn read_ini(text: &str, section: &str) -> Vec<(String, String)> {
    let mut inside = false;
    let mut out = Vec::new();
    for l in text.lines() {
        if is_section(l) {
            inside = l.trim().eq_ignore_ascii_case(section);
        } else if inside && let Some(k) = key_of(l) {
            out.push((k.to_owned(), l.split_once('=').map_or("", |x| x.1).trim().to_owned()));
        }
    }
    out
}

pub fn stretch_ini(text: &str, r: Res) -> String {
    set_ini(text, SECTION, &keys(r))
}

/// The monitor's highest refresh rate at that size: never from 240 down to 60.
pub fn pick_mode(modes: &[Mode], r: Res) -> Option<Mode> {
    modes.iter().filter(|m| m.res == r).max_by_key(|m| m.hz).copied()
}

pub fn is_same(a: Mode, b: Mode) -> bool {
    a.res == b.res && a.hz == b.hz
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Off,
    Idle,
    Stretched,
    /// Back to native while you are in another window.
    AltTabbed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    /// The settings file waits for Valorant to close.
    pub ini_pending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Enable {
        game: bool,
    },
    Disable,
    GameStart,
    GameExit,
    FocusLost,
    FocusGained,
    /// The app started; the desktop may still be stretched from a crash.
    Startup {
        stretched: bool,
        game: bool,
    },
    Changed {
        game: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    SaveNative,
    Apply,
    RestoreNative,
    WriteIni,
    RestoreIni,
    Watchdog,
}

pub fn step(s: State, e: Event, native_on_alt_tab: bool) -> (State, Vec<Action>) {
    use Action::*;
    let on = |ini_pending| (State { phase: Phase::Stretched, ini_pending }, vec![SaveNative, Apply, Watchdog]);
    let idle = State { phase: Phase::Idle, ini_pending: false };
    match (e, s.phase) {
        // The game already runs: its file waits until it closes, the display changes at once.
        (Event::Enable { game: true }, Phase::Off) => on(true),
        (Event::Enable { game: false }, Phase::Off) => (idle, vec![WriteIni]),
        (Event::Changed { .. }, Phase::Off) => (s, vec![]),
        (Event::Changed { game: true }, p) => (State { ini_pending: true, ..s }, if p == Phase::Stretched { vec![Apply] } else { vec![] }),
        (Event::Changed { game: false }, _) => (State { ini_pending: false, ..s }, vec![WriteIni]),
        (Event::Disable, p) => {
            let mut l = Vec::new();
            if matches!(p, Phase::Stretched | Phase::AltTabbed) {
                l.push(RestoreNative);
            }
            if p != Phase::Off {
                l.push(RestoreIni);
            }
            (State::default(), l)
        }
        (Event::GameStart, Phase::Idle) => on(s.ini_pending),
        (Event::GameExit, Phase::Stretched | Phase::AltTabbed) => {
            let mut l = if s.phase == Phase::Stretched { vec![RestoreNative] } else { vec![] };
            if s.ini_pending {
                l.push(WriteIni);
            }
            (idle, l)
        }
        (Event::FocusLost, Phase::Stretched) if native_on_alt_tab => (State { phase: Phase::AltTabbed, ..s }, vec![RestoreNative]),
        (Event::FocusGained, Phase::AltTabbed) => (State { phase: Phase::Stretched, ..s }, vec![Apply]),
        (Event::Startup { stretched: true, game: false }, p) => (State { phase: if p == Phase::Off { Phase::Off } else { Phase::Idle }, ..s }, vec![RestoreNative]),
        (Event::Startup { game: true, .. }, Phase::Idle) => on(s.ini_pending),
        _ => (s, vec![]),
    }
}

/// What the watchdog reads when this app dies while the picture is stretched.
pub fn watchdog_state(device: &str, native: Option<Mode>) -> String {
    native.map_or("stretched=0\r\n".into(), |n| format!("stretched=1\r\ndevice={device}\r\nw={}\r\nh={}\r\nhz={}\r\nfixed={}\r\n", n.res.w, n.res.h, n.hz, n.fixed))
}

/// Which display is stretched, and the mode it had. `None`: nothing to put back.
pub fn read_watchdog(text: &str) -> Option<(String, Mode)> {
    let get = |k: &str| text.lines().filter_map(|l| l.split_once('=')).find(|(n, _)| n.trim() == k).map(|(_, v)| v.trim());
    let n = |k: &str| get(k)?.parse().ok();
    (get("stretched")? == "1").then_some(())?;
    Some((get("device")?.to_owned(), Mode { res: Res { w: n("w")?, h: n("h")? }, hz: n("hz")?, fixed: n("fixed").unwrap_or(0) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Res = Res { w: 1440, h: 1080 };

    #[test]
    fn only_the_wanted_keys_change_and_the_rest_stays_as_it_was() {
        let ini = "[A]\r\nx=1\r\n\r\n[S]\r\n  a = 5\r\n;a=9\r\nkeep=me=too\r\n\r\n[B]\r\na=7\r\n";
        let new = set_ini(ini, "[s]", &[("a", "6".into()), ("b", "2".into())]);
        assert_eq!(new, "[A]\r\nx=1\r\n\r\n[S]\r\n  a=6\r\n;a=9\r\nkeep=me=too\r\nb=2\r\n\r\n[B]\r\na=7\r\n");
        assert_eq!(set_ini(&new, "[S]", &[("a", "6".into()), ("b", "2".into())]), new);
        assert_eq!(set_ini("", "[S]", &[("a", "1".into())]), "[S]\na=1\n");
        assert_eq!(set_ini("[A]\nx=1", "[S]", &[("a", "1".into())]), "[A]\nx=1\n\n[S]\na=1");
        assert_eq!(read_ini(&new, "[S]"), [("a", "6"), ("keep", "me=too"), ("b", "2")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    }

    #[test]
    fn a_stretched_file_has_the_size_everywhere_and_stays_borderless() {
        let l = read_ini(&stretch_ini("", R), SECTION);
        assert_eq!((l.len(), l.iter().filter(|x| x.1 == "1440").count(), l.iter().filter(|x| x.1 == "1080").count()), (13, 4, 4));
        assert_eq!(crate::overlay::display_mode(&stretch_ini("", R)), Some(crate::overlay::DisplayMode::Borderless));
    }

    #[test]
    fn the_fastest_mode_of_that_size_is_used() {
        let m = |w, h, hz| Mode { res: Res { w, h }, hz, fixed: 0 };
        let l = [m(1440, 1080, 60), m(1440, 1080, 144), m(1920, 1080, 240)];
        assert_eq!((pick_mode(&l, R).unwrap().hz, pick_mode(&l, PRESETS[3])), (144, None));
    }

    #[test]
    fn a_whole_evening_ends_where_it_began() {
        use Action::*;
        let mut s = State::default();
        let mut go = |e, alt| {
            let (n, a) = step(s, e, alt);
            s = n;
            (s.phase, a)
        };
        assert_eq!(go(Event::GameStart, false), (Phase::Off, vec![]));
        assert_eq!(go(Event::Enable { game: false }, false), (Phase::Idle, vec![WriteIni]));
        assert_eq!(go(Event::GameStart, false), (Phase::Stretched, vec![SaveNative, Apply, Watchdog]));
        assert_eq!(go(Event::FocusLost, false), (Phase::Stretched, vec![]));
        assert_eq!(go(Event::FocusLost, true), (Phase::AltTabbed, vec![RestoreNative]));
        assert_eq!(go(Event::FocusGained, true), (Phase::Stretched, vec![Apply]));
        assert_eq!(go(Event::Changed { game: true }, true), (Phase::Stretched, vec![Apply]));
        assert_eq!(go(Event::GameExit, true), (Phase::Idle, vec![RestoreNative, WriteIni]));
        assert_eq!(go(Event::Disable, true), (Phase::Off, vec![RestoreIni]));
        assert_eq!(go(Event::Enable { game: true }, true).1, [SaveNative, Apply, Watchdog]);
        assert_eq!(go(Event::Disable, true), (Phase::Off, vec![RestoreNative, RestoreIni]));
    }

    #[test]
    fn after_a_crash_the_desktop_goes_back() {
        let native = Mode { res: Res { w: 1920, h: 1080 }, hz: 144, fixed: 0 };
        let file = watchdog_state(r"\\.\DISPLAY1", Some(native));
        assert_eq!(read_watchdog(&file), Some((r"\\.\DISPLAY1".into(), native)));
        assert_eq!((read_watchdog(&watchdog_state("", None)), read_watchdog("")), (None, None));
        assert_eq!(step(State::default(), Event::Startup { stretched: true, game: false }, false), (State::default(), vec![Action::RestoreNative]));
        assert_eq!(step(State::default(), Event::Startup { stretched: true, game: true }, false).1, []);
    }
}
