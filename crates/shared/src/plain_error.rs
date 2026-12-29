//! `shared/plainError.ts` and `shared/storeErrors.ts`: error text as a player reads it. Riot's paths, ids and network
//! jargon go to the log, never on screen.

/// A request that never got an answer.
pub const NETWORK: &str = "Riot couldn’t be reached. Check your connection and try again.";
const UNKNOWN: &str = "Something went wrong. Try again.";

pub fn riot_status_text(status: u16) -> String {
    match status {
        400 | 401 | 403 => "Riot didn’t accept the sign-in just now. Try again in a minute.".into(),
        404 => "Riot has nothing for this right now (error 404).".into(),
        408 => "Riot took too long to answer. Try again in a minute.".into(),
        429 => "Riot is limiting requests right now. Try again in a minute.".into(),
        500.. => format!("Riot is having trouble (error {status}). Try again in a minute."),
        _ => format!("Riot answered with error {status}. Try again in a minute."),
    }
}

/// The status in "HTTP 503 on /pd/…".
fn http_status(text: &str) -> Option<u16> {
    text.split("HTTP ").skip(1).find_map(|t| t.get(3..)?.starts_with(" on /").then(|| t[..3].parse().ok())?)
}

pub fn plain_error(raw: &str) -> String {
    let text = raw.trim();
    if let Some(s) = http_status(text) {
        return riot_status_text(s);
    }
    let low = text.to_ascii_lowercase();
    const NO_ANSWER: [&str; 14] = [
        "fetch failed",
        "failed to fetch",
        "network error",
        "networkerror",
        "econn",
        "etimedout",
        "enotfound",
        "eai_again",
        "socket hang up",
        "timed out",
        "timedout",
        "timeout",
        "aborted",
        "connection re",
    ];
    if NO_ANSWER.iter().any(|m| low.contains(m)) {
        return NETWORK.into();
    }
    if text.is_empty() {
        return UNKNOWN.into();
    }
    const TECHNICAL: [&str; 9] = ["/pd/", "/glz/", "/shared/", "/__auth/", "/store/", "/mmr/", "/match-", "{", "}"];
    if TECHNICAL.iter().any(|m| text.contains(m)) || text.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "HTTP") {
        return "Riot answered in a way Awesome Valorant didn’t expect. Try again in a minute.".into();
    }
    without_ids(text)
}

/// Ids mean nothing to a player and are private.
fn without_ids(text: &str) -> String {
    let id = |b: &[u8]| b.len() == 36 && b.iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() });
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(c) = rest.chars().next() {
        if rest.as_bytes().get(..36).is_some_and(id) {
            out.push('…');
            rest = &rest[36..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// What a failed store refresh says. `status` is Riot's, when it answered.
pub fn store_error_text(status: Option<u16>, message: &str) -> String {
    const AGAIN: &str = "Awesome Valorant tries again in a minute.";
    match status {
        Some(400 | 401 | 403) => format!("Riot didn’t accept the sign-in for the store just now. {AGAIN}"),
        Some(404) => format!("Riot didn’t return a store for this account. {AGAIN}"),
        Some(429) => format!("Riot is limiting requests right now. {AGAIN}"),
        Some(s @ 500..) => format!("Riot’s store is having trouble (error {s}). {AGAIN}"),
        Some(s) => format!("Riot’s store answered with error {s}. {AGAIN}"),
        None => {
            let low = message.to_ascii_lowercase();
            if ["not signed in", "not authenticated", "sign in"].iter().any(|m| low.contains(m)) {
                return "Sign in with Riot to see your store.".into();
            }
            // Plain reasons say what to do; only network failures get the connection advice.
            match plain_error(message) {
                p if p == NETWORK || p == UNKNOWN => "Riot’s store couldn’t be reached. Check your connection; Awesome Valorant tries again in a minute.".into(),
                p => p,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa";

    #[test]
    fn riots_errors_become_plain_words_without_paths_or_ids() {
        assert_eq!(plain_error(&format!("HTTP 503 on /pd/store/v3/storefront/{ID}")), "Riot is having trouble (error 503). Try again in a minute.");
        assert!(plain_error(&format!("HTTP 429 on /pd/mmr/v1/players/{ID}")).contains("limiting requests"));
        assert!(plain_error(&format!("HTTP 403 on /pd/contracts/v1/contracts/{ID}")).contains("sign-in"));
        assert!(plain_error("HTTP undefined on /pd/store/v3/storefront/x. {\"errorCode\":\"X\"}").contains("didn’t expect"));
        assert_eq!(plain_error(&format!("Player {ID} not found")), "Player … not found");
        assert_eq!(plain_error("Party is full."), "Party is full.");
        assert_eq!(plain_error(""), UNKNOWN);
    }

    #[test]
    fn network_failures_are_named_as_such() {
        for m in ["fetch failed", "TypeError: Failed to fetch", "connect ETIMEDOUT 1.2.3.4:443", "The operation was aborted", "Request timed out", "ConnectException: Connection refused"] {
            assert_eq!(plain_error(m), NETWORK, "{m}");
        }
    }

    #[test]
    fn a_failed_store_says_what_happened_and_what_happens_next() {
        for (status, want) in [(401, "sign-in"), (404, "didn’t return a store"), (429, "limiting"), (503, "error 503"), (418, "error 418")] {
            let t = store_error_text(Some(status), "");
            assert!(t.contains(want) && t.contains("tries again in a minute"), "{t}");
        }
        assert!(store_error_text(None, "fetch failed").contains("couldn’t be reached"));
        assert_eq!(store_error_text(None, "not signed in: x"), "Sign in with Riot to see your store.");
        assert_eq!(store_error_text(None, "Incomplete store. Try again shortly."), "Incomplete store. Try again shortly.");
    }
}
