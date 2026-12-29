//! `shared/warp.ts`: what Cloudflare's own `warp-cli` says, read without guessing.

/// The only place the installer is ever downloaded from.
pub const DOWNLOAD: &str = "https://downloads.cloudflareclient.com/v1/download/windows/ga";
pub const DEFAULT_CLI: &str = r"C:\Program Files\Cloudflare\Cloudflare WARP\warp-cli.exe";
pub const SERVICE: &str = "CloudflareWARP";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Nobody has looked yet.
    #[default]
    Unknown,
    NotInstalled,
    ServiceDown,
    Connected,
    Disconnected,
    Connecting,
    RegistrationMissing,
    /// An answer that is neither on nor off: never shown as a switch.
    Error,
}

impl Phase {
    pub fn text(self) -> &'static str {
        match self {
            Self::Unknown => "Checking…",
            Self::NotInstalled => "Not installed",
            Self::ServiceDown => "WARP service isn’t running",
            Self::Connected => "Connected",
            Self::Disconnected => "Disconnected",
            Self::Connecting => "Connecting…",
            Self::RegistrationMissing => "Disconnected · not registered yet",
            Self::Error => "Status unknown",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Install {
    #[default]
    Idle,
    /// `total` is 0 when the server didn't say.
    Downloading {
        attempt: u32,
        received: u64,
        total: u64,
    },
    /// Cloudflare's own installer is open.
    Installing,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub phase: Phase,
    /// In `warp-cli`'s own words.
    pub error: Option<String>,
    /// Switching on (`true`) or off right now.
    pub busy: Option<bool>,
    pub install: Install,
}

pub fn is_daemon_down(out: &str) -> bool {
    let t = out.to_lowercase();
    let has = |s: &str| t.contains(s);
    let after = |a: &str, l: &[&str]| t.lines().any(|x| x.find(a).is_some_and(|i| l.iter().any(|s| x[i..].contains(s))));
    has("unable to connect to the cloudflarewarp daemon")
        || has("daemon not running")
        || has("daemon is not running")
        || has("failed to connect to daemon")
        || has("failed to connect to the daemon")
        || after("ipc", &["refused", "not found"])
        || after("pipe", &["not found", "busy"])
}

pub fn is_unregistered(out: &str) -> bool {
    let t = out.to_lowercase();
    ["registration missing", "registrationmissing", "missing registration", "not registered", "no registration"].iter().any(|s| t.contains(s))
}

/// `warp-cli status`: "Status update: Connected", or its JSON form.
pub fn read_status(out: &str) -> Phase {
    if is_daemon_down(out) {
        return Phase::ServiceDown;
    }
    if is_unregistered(out) {
        return Phase::RegistrationMissing;
    }
    let t = out.to_lowercase();
    let word = t.match_indices("status").find_map(|(i, s)| {
        let rest = &t[i + s.len()..];
        let rest = rest.strip_prefix(" update").unwrap_or(rest);
        let rest = rest.strip_prefix('"').unwrap_or(rest).trim_start().strip_prefix([':', '='])?.trim_start();
        let rest = rest.strip_prefix('"').unwrap_or(rest);
        let word: &str = &rest[..rest.find(|c: char| !c.is_ascii_lowercase()).unwrap_or(rest.len())];
        (!word.is_empty()).then_some(word)
    });
    match word {
        Some("connected") => Phase::Connected,
        Some("disconnected") => Phase::Disconnected,
        Some("connecting" | "disconnecting") => Phase::Connecting,
        _ => Phase::Error,
    }
}

/// `sc query`: does the service run? `None`: can't tell.
pub fn is_service_running(out: &str) -> Option<bool> {
    let state = out.lines().filter_map(|l| l.trim().strip_prefix("STATE")?.trim_start().strip_prefix(':')).find_map(|r| r.split_whitespace().nth(1));
    match state {
        Some(s) => Some(s == "RUNNING"),
        None => (out.contains("1060") || out.to_lowercase().contains("does not exist")).then_some(false),
    }
}

/// What the tool printed, or `other` when it printed nothing.
pub fn said(out: &str, other: &str) -> String {
    let t = out.replace('\r', "");
    let t = t.trim();
    if t.is_empty() { other.into() } else { t.into() }
}

/// WARP's mode and, in proxy mode, the port (`warp-cli settings`).
pub fn read_settings(out: &str) -> (Option<String>, Option<u16>) {
    let mode = out.split_once("Mode:").map(|(_, r)| r.trim_start().chars().take_while(|c| c.is_ascii_alphabetic() || matches!(c, '+' | '_')).collect::<String>()).filter(|m| !m.is_empty());
    let port = out.lines().filter(|l| l.to_lowercase().contains("proxy")).find_map(|l| {
        let end: String = l.trim().chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        end.parse().ok().filter(|p| *p > 9)
    });
    (mode, port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warp_cli_is_read_as_it_speaks() {
        for (out, want) in [
            ("Status update: Connected\r\nNetwork: healthy\r\n", Phase::Connected),
            ("Status update: Disconnected\nReason: Manual Disconnection", Phase::Disconnected),
            ("Status update: Connecting\nReason: Performing Captive Portal Check", Phase::Connecting),
            ("Status update: Unable\nReason: Registration Missing", Phase::RegistrationMissing),
            ("{\n  \"status\": \"Connected\",\n  \"reason\": \"NetworkHealthy\"\n}", Phase::Connected),
            ("Error: Unable to connect to the CloudflareWARP daemon: The system cannot find the file specified. (os error 2)", Phase::ServiceDown),
            ("Status update: Sleeping", Phase::Error),
            ("something new", Phase::Error),
            ("", Phase::Error),
        ] {
            assert_eq!(read_status(out), want, "{out}");
        }
        assert!(!is_daemon_down("Success") && is_daemon_down("IPC error: connection refused"));
    }

    #[test]
    fn the_service_and_the_mode() {
        assert_eq!(is_service_running("SERVICE_NAME: CloudflareWARP\n        TYPE               : 10  WIN32_OWN_PROCESS\n        STATE              : 4  RUNNING"), Some(true));
        assert_eq!(is_service_running("        STATE              : 1  STOPPED"), Some(false));
        assert_eq!(is_service_running("[SC] EnumQueryServicesStatus:OpenService FAILED 1060:"), Some(false));
        assert_eq!(is_service_running("Access is denied."), None);
        assert_eq!(read_settings("Always On: true\nMode: WarpProxy on port 40000\nx"), (Some("WarpProxy".into()), Some(40000)));
        assert_eq!(read_settings("Mode: Warp\nDoH: 1.1.1.1"), (Some("Warp".into()), None));
        assert_eq!(read_settings(""), (None, None));
    }
}
