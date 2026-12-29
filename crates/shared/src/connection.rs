//! `shared/connection.ts`: which token source, region, shard and client version to use, from several fallbacks.

use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenSource {
    RiotClient,
    SignIn,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionSource {
    ValorantSession,
    RegionLocale,
    RiotGeo,
    DiskCache,
    ShooterLog,
    ShardProbe,
}

impl RegionSource {
    /// The name SexyVal shows and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ValorantSession => "valorant-session",
            Self::RegionLocale => "region-locale",
            Self::RiotGeo => "riot-geo",
            Self::DiskCache => "disk-cache",
            Self::ShooterLog => "shooter-log",
            Self::ShardProbe => "shard-probe",
        }
    }

    /// Sources that come from the game itself and need no verification.
    pub fn is_authoritative(self) -> bool {
        matches!(self, Self::ValorantSession | Self::RiotGeo)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionCandidate {
    pub source: RegionSource,
    pub region: Option<String>,
    pub shard: Option<String>,
}

impl RegionCandidate {
    pub fn new(source: RegionSource, region: Option<&str>, shard: Option<&str>) -> Self {
        Self { source, region: region.map(str::to_owned), shard: shard.map(str::to_owned) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedRegion {
    pub region: String,
    pub shard: String,
    pub source: RegionSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionSource {
    ValorantSession,
    DiskCache,
    ShooterLog,
    ValorantApi,
}

/// region -> shard. latam/br live on na.
pub fn shard_for(region: &str) -> Option<&'static str> {
    Some(match region.to_lowercase().as_str() {
        "na" | "latam" | "br" => "na",
        "eu" => "eu",
        "ap" => "ap",
        "kr" => "kr",
        "pbe" => "pbe",
        _ => return None,
    })
}

/// Riot Client region strings (region-locale, geo affinities) to a Valorant deployment region.
pub fn normalize_region(raw: &str) -> Option<&'static str> {
    let r = raw.trim().to_lowercase();
    Some(match r.as_str() {
        "" => return None,
        "na" => "na",
        "eu" => "eu",
        "ap" => "ap",
        "kr" => "kr",
        "latam" => "latam",
        "br" => "br",
        "pbe" => "pbe",
        _ if r.starts_with("na") => "na",
        _ if r.starts_with("eu") || matches!(r.as_str(), "tr" | "ru" | "me") => "eu",
        _ if r.starts_with("la") => "latam",
        _ if r.starts_with("br") => "br",
        _ if r.starts_with("kr") => "kr",
        "oc" | "oc1" | "jp" | "jp1" | "sg" | "sg2" | "tw" | "tw2" | "ph" | "ph2" | "th" | "th2" | "vn" | "vn2" | "id" => "ap",
        _ => return None,
    })
}

/// First candidate (in the given order) with a valid region wins.
pub fn resolve_region(candidates: &[RegionCandidate]) -> Option<ResolvedRegion> {
    candidates.iter().find_map(|c| {
        let region = normalize_region(c.region.as_deref()?)?;
        let shard = match region {
            "latam" | "br" => "na".to_owned(),
            _ => match c.shard.as_deref().filter(|s| !s.is_empty()) {
                Some(s) => s.to_lowercase(),
                None => shard_for(region)?.to_owned(),
            },
        };
        Some(ResolvedRegion { region: region.to_owned(), shard, source: c.source })
    })
}

pub const PROBE_SHARDS: [&str; 4] = ["na", "eu", "ap", "kr"];

/// Picks a region, verifying what doesn't come from the game against the shard ("does this account have data
/// there?"). The Riot Client's region-locale is the client's UI region and was seen saying NA for an AP account.
/// Nothing verifies: every shard is probed; still nothing: the first candidate, unverified.
pub async fn choose_region<F, Fut>(candidates: &[RegionCandidate], mut verify: F) -> Option<(ResolvedRegion, bool)>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = bool>,
{
    let mut tried: Vec<String> = Vec::new();
    for c in candidates {
        let Some(r) = resolve_region(std::slice::from_ref(c)) else { continue };
        if r.source.is_authoritative() {
            return Some((r, true));
        }
        if tried.contains(&r.shard) {
            continue;
        }
        tried.push(r.shard.clone());
        if verify(r.shard.clone()).await {
            return Some((r, true));
        }
    }
    for shard in PROBE_SHARDS {
        if tried.iter().any(|t| t == shard) {
            continue;
        }
        if verify(shard.to_owned()).await {
            let r = ResolvedRegion { region: shard.to_owned(), shard: shard.to_owned(), source: RegionSource::ShardProbe };
            return Some((r, true));
        }
    }
    resolve_region(candidates).map(|r| (r, false))
}

/// `/^release-\d+\.\d+/`
pub fn is_valid_version(v: &str) -> bool {
    let Some(rest) = v.strip_prefix("release-") else { return false };
    let major = rest.bytes().take_while(u8::is_ascii_digit).count();
    major > 0 && rest.as_bytes().get(major) == Some(&b'.') && rest.as_bytes().get(major + 1).is_some_and(u8::is_ascii_digit)
}

/// First candidate with a release-* version wins.
pub fn resolve_version(candidates: &[(VersionSource, Option<&str>)]) -> Option<(String, VersionSource)> {
    candidates.iter().find_map(|(source, v)| v.filter(|v| is_valid_version(v)).map(|v| (v.to_owned(), *source)))
}

/// Riot Client first (when it's running and gave tokens), else a signed-in session.
pub fn pick_token_source(riot_client_tokens: bool, signed_in_tokens: bool) -> TokenSource {
    if riot_client_tokens {
        TokenSource::RiotClient
    } else if signed_in_tokens {
        TokenSource::SignIn
    } else {
        TokenSource::None
    }
}

/// Tokens from Riot's redirect. Memory only; `Debug` never prints them.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthRedirect {
    pub access_token: String,
    pub id_token: String,
    pub expires_in: u64,
}

impl std::fmt::Debug for AuthRedirect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthRedirect").field("expires_in", &self.expires_in).finish_non_exhaustive()
    }
}

/// `new URLSearchParams(x).get(key)`
pub(crate) fn query_get(query: &str, key: &str) -> Option<String> {
    url::form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == key).map(|(_, v)| v.into_owned())
}

/// `Number(x) || 3600`
pub(crate) fn expires_in(raw: Option<String>) -> u64 {
    raw.and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| *n > 0.0 && n.is_finite()).map_or(3600, |n| n as u64)
}

/// Parses `https://playvalorant.com/opt_in#access_token=...&id_token=...&expires_in=3600`.
pub fn parse_auth_redirect(url: &str) -> Option<AuthRedirect> {
    let u = Url::parse(url).ok()?;
    if u.host_str() != Some("playvalorant.com") || !u.path().starts_with("/opt_in") {
        return None;
    }
    let hash = u.fragment().unwrap_or_default();
    let access_token = query_get(hash, "access_token").filter(|s| !s.is_empty())?;
    let id_token = query_get(hash, "id_token").filter(|s| !s.is_empty())?;
    Some(AuthRedirect { access_token, id_token, expires_in: expires_in(query_get(hash, "expires_in")) })
}

pub const AUTHORIZE_URL: &str = "https://auth.riotgames.com/authorize?redirect_uri=https%3A%2F%2Fplayvalorant.com%2Fopt_in&client_id=play-valorant-web-prod&response_type=token%20id_token&nonce=1&scope=account%20openid";

/// The Sign in with Riot endpoints; mock mode points them at the mock server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthUrls {
    pub authorize: String,
    pub entitlements: String,
    pub userinfo: String,
    pub geo: String,
}

impl AuthUrls {
    pub fn real() -> Self {
        Self {
            authorize: AUTHORIZE_URL.into(),
            entitlements: "https://entitlements.auth.riotgames.com/api/token/v1".into(),
            userinfo: "https://auth.riotgames.com/userinfo".into(),
            geo: "https://riot-geo.pas.si.riotgames.com/pas/v1/product/valorant".into(),
        }
    }

    /// The mock server's copies (`mock/extra.ts`).
    pub fn mock(base: &str) -> Self {
        Self {
            authorize: format!("{base}/__auth/authorize"),
            entitlements: format!("{base}/__auth/entitlements"),
            userinfo: format!("{base}/__auth/userinfo"),
            geo: format!("{base}/__auth/geo"),
        }
    }
}

/// `tests/connection.test.ts`
#[cfg(test)]
mod tests {
    use super::RegionSource::*;
    use super::*;
    use std::cell::RefCell;

    fn c(source: RegionSource, region: &str) -> RegionCandidate {
        RegionCandidate::new(source, Some(region), None)
    }

    fn resolved(region: &str, shard: &str, source: RegionSource) -> Option<ResolvedRegion> {
        Some(ResolvedRegion { region: region.into(), shard: shard.into(), source })
    }

    #[test]
    fn uses_the_first_valid_candidate_in_order() {
        let list = [RegionCandidate::new(ValorantSession, None, None), c(RegionLocale, "EUW"), RegionCandidate::new(DiskCache, Some("na"), Some("na"))];
        assert_eq!(resolve_region(&list), resolved("eu", "eu", RegionLocale));
    }

    #[test]
    fn session_args_win_over_everything() {
        let list = [RegionCandidate::new(ValorantSession, Some("ap"), Some("ap")), c(RegionLocale, "NA")];
        assert_eq!(resolve_region(&list).map(|r| r.source), Some(ValorantSession));
    }

    #[test]
    fn falls_through_garbage_to_disk_cache_then_log() {
        assert_eq!(resolve_region(&[c(RegionLocale, "XX9"), c(DiskCache, "kr")]), resolved("kr", "kr", DiskCache));
        let log = RegionCandidate::new(ShooterLog, Some("latam"), Some("na"));
        assert_eq!(resolve_region(&[c(RegionLocale, ""), log]), resolved("latam", "na", ShooterLog));
        assert_eq!(resolve_region(&[]), None);
    }

    #[test]
    fn maps_region_to_shard() {
        assert_eq!(shard_for("latam"), Some("na"));
        assert_eq!(shard_for("br"), Some("na"));
        assert_eq!(shard_for("eu"), Some("eu"));
        let br = RegionCandidate::new(RiotGeo, Some("br"), Some("br"));
        assert_eq!(resolve_region(&[br]).map(|r| r.shard).as_deref(), Some("na"));
    }

    #[test]
    fn normalises_riot_client_region_strings() {
        for (raw, want) in [("NA", Some("na")), ("EUNE", Some("eu")), ("LA2", Some("latam")), ("BR1", Some("br")), ("OC1", Some("ap")), ("KR", Some("kr")), ("mars", None)] {
            assert_eq!(normalize_region(raw), want, "{raw}");
        }
    }

    #[test]
    fn version_chain_skips_values_that_are_not_releases() {
        use VersionSource::*;
        let got = resolve_version(&[
            (ValorantSession, Some("111.0.0.123")),
            (DiskCache, None),
            (ShooterLog, Some("release-13.09-shipping-11-5777412")),
            (ValorantApi, Some("release-13.08-shipping-1-1")),
        ]);
        assert_eq!(got, Some(("release-13.09-shipping-11-5777412".into(), ShooterLog)));
        assert_eq!(resolve_version(&[(DiskCache, Some("release-12.01-x"))]).map(|v| v.1), Some(DiskCache));
        assert_eq!(resolve_version(&[(ValorantSession, Some(""))]), None);
    }

    #[test]
    fn riot_client_first_then_signed_in_else_none() {
        assert_eq!(pick_token_source(true, true), TokenSource::RiotClient);
        assert_eq!(pick_token_source(false, true), TokenSource::SignIn);
        assert_eq!(pick_token_source(false, false), TokenSource::None);
    }

    #[test]
    fn extracts_tokens_from_the_opt_in_fragment() {
        let url = "https://playvalorant.com/opt_in#access_token=AAA.BBB.CCC&scope=account+openid&iss=x&id_token=III&token_type=Bearer&session_state=s&expires_in=3600";
        let want = AuthRedirect { access_token: "AAA.BBB.CCC".into(), id_token: "III".into(), expires_in: 3600 };
        assert_eq!(parse_auth_redirect(url), Some(want));
    }

    #[test]
    fn ignores_other_hosts_paths_or_missing_tokens() {
        for bad in [
            "https://auth.riotgames.com/login#access_token=a&id_token=b",
            "https://evil.example/opt_in#access_token=a&id_token=b",
            "https://playvalorant.com/opt_in#access_token=a",
            "https://playvalorant.com/en-us/",
            "not a url",
        ] {
            assert_eq!(parse_auth_redirect(bad), None, "{bad}");
        }
        let url = "https://playvalorant.com/opt_in#access_token=a&id_token=b";
        assert_eq!(parse_auth_redirect(url).map(|r| r.expires_in), Some(3600));
    }

    #[test]
    fn debug_output_never_holds_a_token() {
        let r = AuthRedirect { access_token: "SECRET-A".into(), id_token: "SECRET-B".into(), expires_in: 1 };
        assert!(!format!("{r:?}").contains("SECRET"));
    }

    /// Runs a future that never waits on anything (the fake `verify` below answers at once).
    fn now<F: Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        match f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("the fake verify never waits"),
        }
    }

    fn choose(list: &[RegionCandidate], data_on: &[&str]) -> (Option<(ResolvedRegion, bool)>, Vec<String>) {
        let calls = RefCell::new(Vec::new());
        let got = now(choose_region(list, |s| {
            let hit = data_on.contains(&s.as_str());
            calls.borrow_mut().push(s);
            async move { hit }
        }));
        (got, calls.into_inner())
    }

    #[test]
    fn rejects_an_unverified_region_locale_and_probes_to_the_real_shard() {
        let (r, calls) = choose(&[c(RegionLocale, "NA")], &["ap"]);
        assert_eq!(r, resolved("ap", "ap", ShardProbe).map(|r| (r, true)));
        assert_eq!(calls, ["na", "eu", "ap"]);
    }

    #[test]
    fn accepts_the_log_when_the_shard_has_data_before_region_locale() {
        let (r, calls) = choose(&[RegionCandidate::new(ShooterLog, Some("ap"), Some("ap")), c(RegionLocale, "NA")], &["ap"]);
        assert_eq!(r, resolved("ap", "ap", ShooterLog).map(|r| (r, true)));
        assert_eq!(calls, ["ap"]);
    }

    #[test]
    fn trusts_the_valorant_session_without_probing() {
        let (r, calls) = choose(&[RegionCandidate::new(ValorantSession, Some("eu"), Some("eu"))], &[]);
        assert_eq!(r.map(|(r, ok)| (r.region, ok)), Some(("eu".into(), true)));
        assert!(calls.is_empty());
    }

    #[test]
    fn falls_back_unverified_for_an_account_with_no_data_anywhere() {
        let (r, _) = choose(&[c(RegionLocale, "NA")], &[]);
        assert_eq!(r.map(|(r, ok)| (r.region, ok)), Some(("na".into(), false)));
        assert_eq!(choose(&[], &[]).0, None);
    }
}
