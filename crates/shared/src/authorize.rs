//! `core/auth/signIn.ts`: what a cookie-only re-auth answer means. The same rule the yoshik.xyz/val Worker and the
//! Android app run, so all three agree on when a sign-in is really gone.

use crate::connection::{AuthRedirect, expires_in, query_get};
use url::Url;

/// What a browser sends to Riot's authorize page. Never `application/json`: Riot answers that with 406 and no
/// redirect, whatever the session (found in the /val Worker on 2026-11-30).
pub const BROWSER_HEADERS: [(&str, &str); 3] = [
    ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36"),
    ("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    ("Accept-Language", "en-US,en;q=0.9"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthorizeVerdict {
    Ok(AuthRedirect),
    /// Riot's login page: the only answer that may count towards "Sign in again".
    Session(String),
    /// Riot was unreachable or failed (5xx): keep everything, retry with backoff.
    Network(String),
    /// Riot answered with something unusable (a 4xx, a challenge, an odd redirect): keep everything, retry later.
    Refused(String),
}

fn base() -> Url {
    Url::parse("https://auth.riotgames.com").expect("a constant URL")
}

/// Where a redirect went, without its query or fragment (those carry tokens): safe to log.
pub fn redirect_target(location: Option<&str>) -> String {
    match location.filter(|l| !l.is_empty()) {
        None => "no redirect".into(),
        Some(l) => match base().join(l) {
            Ok(u) => format!("{}{}", u.host_str().unwrap_or_default(), u.path()),
            Err(_) => "unreadable redirect".into(),
        },
    }
}

fn is_host_or_subdomain(host: &str, of: &str) -> bool {
    host.strip_suffix(of).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// A GET of the authorize URL with the saved cookies, redirects not followed.
pub fn classify_authorize(status: u16, location: Option<&str>) -> AuthorizeVerdict {
    let place = redirect_target(location);
    let Some(location) = location.filter(|l| !l.is_empty()) else {
        return if status >= 500 {
            AuthorizeVerdict::Network(format!("authorize HTTP {status}"))
        } else {
            AuthorizeVerdict::Refused(format!("authorize HTTP {status}, {place}"))
        };
    };
    let Ok(u) = base().join(location) else {
        return AuthorizeVerdict::Refused(format!("authorize {status}, unreadable redirect"));
    };
    let host = u.host_str().unwrap_or_default().to_lowercase();
    let path = u.path().to_lowercase();
    let hash = u.fragment().unwrap_or_default();
    if is_host_or_subdomain(&host, "playvalorant.com")
        && u.path().starts_with("/opt_in")
        && let Some(access_token) = query_get(hash, "access_token").filter(|t| !t.is_empty())
    {
        return AuthorizeVerdict::Ok(AuthRedirect {
            access_token,
            id_token: query_get(hash, "id_token").unwrap_or_default(),
            expires_in: expires_in(query_get(hash, "expires_in")),
        });
    }
    let riot = is_host_or_subdomain(&host, "authenticate.riotgames.com") || is_host_or_subdomain(&host, "auth.riotgames.com");
    let login = riot && (path.contains("/login") || path.contains("/signin"));
    let error = query_get(hash, "error");
    let asked = error.clone().or_else(|| query_get(u.query().unwrap_or_default(), "error")).unwrap_or_default().to_lowercase();
    if login || asked.contains("login_required") || asked.contains("interaction_required") {
        return AuthorizeVerdict::Session(format!("authorize {status} → {place}"));
    }
    let detail = error.filter(|e| !e.is_empty()).map(|e| format!(" ({e})")).unwrap_or_default();
    AuthorizeVerdict::Refused(format!("authorize {status} → {place}{detail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_with_a_token_is_signed_in() {
        let v = classify_authorize(303, Some("https://playvalorant.com/opt_in#access_token=T&id_token=I&expires_in=1200"));
        assert_eq!(v, AuthorizeVerdict::Ok(AuthRedirect { access_token: "T".into(), id_token: "I".into(), expires_in: 1200 }));
    }

    #[test]
    fn only_riots_login_page_counts_as_a_lost_session() {
        for l in ["https://authenticate.riotgames.com/login?client_id=x", "/login", "https://playvalorant.com/opt_in#error=login_required", "https://playvalorant.com/opt_in?error=interaction_required"] {
            assert!(matches!(classify_authorize(303, Some(l)), AuthorizeVerdict::Session(_)), "{l}");
        }
    }

    #[test]
    fn everything_else_keeps_the_account() {
        assert!(matches!(classify_authorize(503, None), AuthorizeVerdict::Network(_)));
        assert!(matches!(classify_authorize(406, None), AuthorizeVerdict::Refused(_)));
        assert!(matches!(classify_authorize(403, None), AuthorizeVerdict::Refused(_)));
        assert!(matches!(classify_authorize(302, Some("http://10.0.0.1/login")), AuthorizeVerdict::Refused(_)));
        assert!(matches!(classify_authorize(302, Some("https://auth.riotgames.com.evil.example/login")), AuthorizeVerdict::Refused(_)));
    }

    #[test]
    fn what_is_logged_never_holds_a_token() {
        assert_eq!(redirect_target(Some("https://playvalorant.com/opt_in#access_token=SECRET")), "playvalorant.com/opt_in");
        let AuthorizeVerdict::Refused(d) = classify_authorize(302, Some("https://example.com/x?t=SECRET#access_token=SECRET")) else { panic!() };
        assert!(!d.contains("SECRET"));
    }
}
