//! `shared/netRoute.ts`: which way store requests go (Settings › Network), and which proxies are allowed.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetMode {
    #[default]
    Direct,
    /// The proxy only when the direct way looks blocked.
    Fallback,
    Proxy,
}

impl NetMode {
    pub const ALL: [(Self, &'static str); 3] = [(Self::Direct, "direct"), (Self::Fallback, "fallback"), (Self::Proxy, "proxy")];

    pub fn read(s: Option<&str>) -> Self {
        Self::ALL.iter().find(|m| Some(m.1) == s).map_or(Self::Direct, |m| m.0)
    }
}

/// A proxy on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proxy {
    pub socks: bool,
    pub host: String,
    pub port: u16,
}

/// Only proxies on this PC, with a port and no login. One elsewhere would sit between you and Riot.
pub fn parse_proxy(text: &str) -> Result<Proxy, &'static str> {
    let s = text.trim();
    if s.is_empty() {
        return Err("No proxy is set (Settings › Network)");
    }
    let (scheme, rest) = s.split_once("://").ok_or("Proxy address is not a valid URL (example: socks5://127.0.0.1:40000)")?;
    let socks = match scheme.to_ascii_lowercase().as_str() {
        "socks5" | "socks5h" | "socks" => true,
        "http" => false,
        _ => return Err("Use socks5:// or http://"),
    };
    let at = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if at.contains('@') {
        return Err("Proxies with a login are not supported");
    }
    let (host, port) = match at.strip_prefix('[') {
        Some(v6) => v6.split_once(']').map(|(h, p)| (h, p.strip_prefix(':'))).ok_or("Proxy address is not a valid URL (example: socks5://127.0.0.1:40000)")?,
        None => at.split_once(':').map_or((at, None), |(h, p)| (h, Some(p))),
    };
    let host = match host.to_ascii_lowercase().as_str() {
        "127.0.0.1" | "localhost" => "127.0.0.1",
        "::1" => "::1",
        _ => return Err("Only a proxy running on this PC (127.0.0.1) is allowed"),
    };
    let port = port.and_then(|p| p.parse().ok()).filter(|p| *p > 0).ok_or("The proxy address needs a port (example: socks5://127.0.0.1:40000)")?;
    Ok(Proxy { socks, host: host.into(), port })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Direct,
    Proxy,
}

/// How store requests went last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RouteStatus {
    pub last: Option<Route>,
    pub ok_at: Option<i64>,
    pub error: Option<String>,
    /// The last failure looked like a blocked way, not an answer from Riot.
    pub blocked: bool,
    /// None: not used yet.
    pub proxy_works: Option<bool>,
    pub proxy_error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_proxy_on_this_pc_without_a_login() {
        let ok = |s: &str, socks, host: &str, port| assert_eq!(parse_proxy(s), Ok(Proxy { socks, host: host.into(), port }), "{s}");
        ok("socks5://127.0.0.1:40000", true, "127.0.0.1", 40000);
        ok(" socks5h://LOCALHOST:1080/ ", true, "127.0.0.1", 1080);
        ok("http://localhost:8080", false, "127.0.0.1", 8080);
        ok("http://[::1]:8080", false, "::1", 8080);
        for bad in [
            "",
            "127.0.0.1:40000",
            "socks5://10.0.0.5:1080",
            "socks5://user:pw@127.0.0.1:1080",
            "socks5://127.0.0.1",
            "socks5://127.0.0.1:0",
            "socks5://127.0.0.1:99999",
            "https://127.0.0.1:443",
            "http://127.0.0.1.evil.example:80",
            "http://127.0.0.1@evil.example:80",
            "http://[::1",
        ] {
            assert!(parse_proxy(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_unknown_way_is_the_direct_one() {
        assert_eq!((NetMode::read(Some("fallback")), NetMode::read(Some("x")), NetMode::read(None)), (NetMode::Fallback, NetMode::Direct, NetMode::Direct));
    }
}
