//! `shared/reauthPolicy.ts`: when a saved Riot sign-in counts as signed out.
//!
//! SexyVal never signs an account out on its own. Only Riot's own sign-in form, three times in a row and hours
//! apart, may turn an account into "Sign in again". No answer, a 5xx, a captcha, a wrong clock, an update or a
//! restart keep the account and retry with backoff.

use crate::authorize::AuthorizeVerdict;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MIN: u64 = 60_000;
const HOUR: u64 = 3_600_000;

/// What the page a re-auth ended on was (a DOM probe of the page Riot served).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKind {
    LoginForm,
    Challenge,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReauthOutcome {
    Ok,
    LoginRequired,
    Challenge,
    Network,
}

#[derive(Clone, Debug, Default)]
pub struct PageAttempt<'a> {
    pub redirect: bool,
    pub last_url: Option<&'a str>,
    pub load_failed: bool,
    pub finished_loads: u32,
    pub page: Option<PageKind>,
}

/// What a silent re-login through a web page means. Only Riot's sign-in form is "Riot says the session is invalid".
pub fn classify_reauth(o: &PageAttempt<'_>) -> ReauthOutcome {
    if o.redirect {
        return ReauthOutcome::Ok;
    }
    match o.page {
        Some(PageKind::LoginForm) => return ReauthOutcome::LoginRequired,
        Some(PageKind::Challenge) => return ReauthOutcome::Challenge,
        _ => {}
    }
    // `Other`: e.g. Riot's page still spinning when the time ran out.
    if o.load_failed || o.finished_loads == 0 || o.page == Some(PageKind::Other) {
        return ReauthOutcome::Network;
    }
    if let Some(u) = o.last_url.and_then(|u| url::Url::parse(u).ok()) {
        let host = u.host_str().unwrap_or_default().to_lowercase();
        let path = u.path().to_lowercase();
        let riot = ["authenticate.riotgames.com", "auth.riotgames.com"].iter().any(|h| host == *h || host.ends_with(&format!(".{h}")));
        if (riot && !path.contains("/authorize")) || path.contains("login") || path.contains("signin") {
            return ReauthOutcome::LoginRequired;
        }
    }
    ReauthOutcome::Network
}

/// The direct HTTP re-auth's answer in the same terms.
pub fn outcome_of(v: &AuthorizeVerdict) -> ReauthOutcome {
    match v {
        AuthorizeVerdict::Ok(_) => ReauthOutcome::Ok,
        AuthorizeVerdict::Session(_) => ReauthOutcome::LoginRequired,
        AuthorizeVerdict::Refused(_) => ReauthOutcome::Challenge,
        AuthorizeVerdict::Network(_) => ReauthOutcome::Network,
    }
}

/// Runs inside the sign-in page and names it. The form wins over a captcha widget (Riot's page embeds hCaptcha).
pub const PAGE_PROBE: &str = r#"(() => {
  const q = (s) => document.querySelector(s);
  if (q('input[type="password"]') || q('input[name="username"]') || q('[data-testid="input-username"]')) return 'login-form';
  if (q('iframe[src*="hcaptcha"], iframe[src*="challenges.cloudflare.com"], #challenge-form, #cf-challenge-running, .cf-turnstile') || /just a moment|verify you are human|attention required/i.test(document.title)) return 'challenge';
  return 'other';
})()"#;

/// A login-form answer counts again only this long after the last one that counted.
pub const STRIKE_GAP_MS: u64 = 2 * HOUR;
/// Strikes, hours apart and with no success in between, before "Sign in again".
pub const STRIKES_TO_EXPIRE: u32 = 3;
/// Retries after a login form: quick ones first (Riot's re-auth flakes ~7–9 % of the time), then every 2 h.
pub const LOGIN_RETRY_MS: [u64; 5] = [2 * MIN, 10 * MIN, 30 * MIN, HOUR, 2 * HOUR];
/// Once it says "Sign in again", still check quietly now and then: if Riot takes the session back, so do we.
pub const EXPIRED_RECHECK_MS: u64 = 6 * HOUR;

/// Wall clock, a monotonic clock, and an id for this run (monotonic times only compare within one).
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    pub wall: f64,
    pub mono: f64,
    pub boot: String,
}

/// Saved on the account (accounts.json), so a restart or an update continues the count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginStreak {
    /// Login-form answers that counted (hours apart).
    pub strikes: u32,
    /// Login-form answers in a row, counted or not.
    pub attempts: u32,
    pub first_at: f64,
    pub last_strike_at: f64,
    pub last_strike_mono: f64,
    pub boot: String,
}

/// Time since `then`, never more than both clocks agree on. Across a restart only the wall clock exists; one that
/// went backwards counts as no time at all.
pub fn elapsed_ms(then: &Clock, now: &Clock) -> f64 {
    let wall = (now.wall - then.wall).max(0.0);
    if then.boot != now.boot { wall } else { wall.min((now.mono - then.mono).max(0.0)) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoginFormResult {
    pub streak: LoginStreak,
    pub counted: bool,
    pub expire: bool,
    pub retry_in_ms: u64,
}

/// One more login-form answer: does it count, is the account now signed out, and when to try again.
pub fn on_login_form(prev: Option<&LoginStreak>, now: &Clock) -> LoginFormResult {
    let attempts = prev.map_or(0, |p| p.attempts) + 1;
    let counted = prev.is_none_or(|p| {
        let last = Clock { wall: p.last_strike_at, mono: p.last_strike_mono, boot: p.boot.clone() };
        p.strikes == 0 || elapsed_ms(&last, now) >= STRIKE_GAP_MS as f64
    });
    let strikes = prev.map_or(0, |p| p.strikes) + u32::from(counted);
    let streak = match prev {
        Some(p) if !counted => LoginStreak { attempts, ..p.clone() },
        _ => LoginStreak {
            strikes,
            attempts,
            first_at: prev.map_or(now.wall, |p| p.first_at),
            last_strike_at: now.wall,
            last_strike_mono: now.mono,
            boot: now.boot.clone(),
        },
    };
    let expire = strikes >= STRIKES_TO_EXPIRE;
    let retry_in_ms = if expire { EXPIRED_RECHECK_MS } else { LOGIN_RETRY_MS[(attempts as usize - 1).min(LOGIN_RETRY_MS.len() - 1)] };
    LoginFormResult { streak, counted, expire, retry_in_ms }
}

/// A streak read back from accounts.json, or `None` if it isn't one.
pub fn read_streak(v: Option<&Value>) -> Option<LoginStreak> {
    let s = v?.as_object()?;
    let n = |k: &str| s.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
    let count = |k: &str| n(k).filter(|n| *n >= 0.0).map(|n| n as u32);
    Some(LoginStreak {
        strikes: count("strikes")?,
        attempts: count("attempts")?,
        first_at: n("firstAt")?,
        last_strike_at: n("lastStrikeAt")?,
        last_strike_mono: n("lastStrikeMono").unwrap_or(0.0),
        boot: s.get("boot").and_then(Value::as_str).unwrap_or_default().to_owned(),
    })
}

/// Offline retries: 30 s, 1, 2, 4, 8, 15 min, then every 15 min. Nothing ever deletes the account.
pub fn offline_backoff(attempt: u32) -> u64 {
    (30_000 * 2u64.pow(attempt.min(10))).min(15 * MIN)
}

/// When tokens were minted and how long they last, on both clocks.
#[derive(Clone, Debug, PartialEq)]
pub struct TokenLife {
    pub expires_at: f64,
    pub minted_mono: f64,
    pub ttl_ms: f64,
    pub boot: String,
}

/// Still good for 2 more minutes? Both clocks must say yes, so a clock that jumped either way refreshes early
/// instead of sending an expired token.
pub fn tokens_fresh(t: &TokenLife, now: &Clock) -> bool {
    const MARGIN_MS: f64 = (2 * MIN) as f64;
    t.expires_at - now.wall >= MARGIN_MS && t.boot == now.boot && t.minted_mono + t.ttl_ms - now.mono >= MARGIN_MS
}

/// `tests/signInPolicy.test.ts`, and the classification cases of `tests/accountLifecycle.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const H: f64 = HOUR as f64;
    const T0: f64 = 1_795_953_600_000.0;

    fn at(wall_h: f64, mono_h: f64, boot: &str) -> Clock {
        Clock { wall: T0 + wall_h * H, mono: mono_h * H, boot: boot.into() }
    }
    fn hour(h: f64) -> Clock {
        at(h, h, "run1")
    }
    fn page(kind: Option<PageKind>) -> PageAttempt<'static> {
        PageAttempt { finished_loads: 1, last_url: Some("https://authenticate.riotgames.com/?client_id=play-valorant-web-prod"), page: kind, ..Default::default() }
    }

    #[test]
    fn only_riots_sign_in_form_says_the_session_is_invalid() {
        assert_eq!(classify_reauth(&page(Some(PageKind::LoginForm))), ReauthOutcome::LoginRequired);
        assert_eq!(classify_reauth(&page(Some(PageKind::Challenge))), ReauthOutcome::Challenge);
        assert_eq!(classify_reauth(&page(Some(PageKind::Other))), ReauthOutcome::Network);
        assert_eq!(classify_reauth(&PageAttempt { redirect: true, ..page(Some(PageKind::LoginForm)) }), ReauthOutcome::Ok);
    }

    #[test]
    fn no_answer_a_failed_load_or_a_block_page_is_the_network() {
        let blocked = PageAttempt { finished_loads: 1, last_url: Some("http://10.0.0.1/blocked"), ..Default::default() };
        let failed_late = PageAttempt { load_failed: true, finished_loads: 1, last_url: Some("https://auth.riotgames.com/authorize?x"), page: Some(PageKind::Other), ..Default::default() };
        for a in [PageAttempt { load_failed: true, ..Default::default() }, PageAttempt::default(), blocked, failed_late] {
            assert_eq!(classify_reauth(&a), ReauthOutcome::Network, "{a:?}");
        }
        assert_eq!(classify_reauth(&page(None)), ReauthOutcome::LoginRequired);
        let login = PageAttempt { finished_loads: 1, last_url: Some("https://auth.riotgames.com/login"), ..Default::default() };
        assert_eq!(classify_reauth(&login), ReauthOutcome::LoginRequired);
    }

    #[test]
    fn quick_retries_first_then_every_two_hours() {
        let mut s = None;
        let waits: Vec<u64> = (0..7)
            .map(|i| {
                let r = on_login_form(s.as_ref(), &hour(f64::from(i) * 0.01));
                s = Some(r.streak);
                r.retry_in_ms
            })
            .collect();
        assert_eq!(waits, [2 * MIN, 10 * MIN, 30 * MIN, HOUR, 2 * HOUR, 2 * HOUR, 2 * HOUR]);
    }

    #[test]
    fn answers_minutes_apart_are_one_strike() {
        let mut s = None;
        for i in 0..10 {
            let r = on_login_form(s.as_ref(), &hour(f64::from(i) * 0.1));
            assert!(!r.expire);
            s = Some(r.streak);
        }
        let s = s.unwrap();
        assert_eq!((s.strikes, s.attempts), (1, 10));
    }

    #[test]
    fn three_strikes_two_hours_apart_sign_out() {
        let a = on_login_form(None, &hour(0.0));
        assert!(a.counted && !a.expire);
        let b = on_login_form(Some(&a.streak), &hour(1.99));
        assert!(!b.counted);
        let c = on_login_form(Some(&b.streak), &hour(2.0));
        assert!(c.counted && !c.expire);
        assert_eq!(c.streak.strikes, 2);
        let d = on_login_form(Some(&c.streak), &hour(4.0));
        assert!(d.counted && d.expire);
        assert_eq!(d.retry_in_ms, EXPIRED_RECHECK_MS);
        assert_eq!(d.streak.first_at, T0);
    }

    #[test]
    fn a_wall_clock_that_jumped_cannot_fake_the_hours() {
        let a = on_login_form(None, &at(0.0, 0.0, "run1"));
        let b = on_login_form(Some(&a.streak), &at(3.0, 0.02, "run1"));
        assert!(!b.counted);
        let c = on_login_form(Some(&b.streak), &at(9.0, 0.05, "run1"));
        assert_eq!((c.streak.strikes, c.expire), (1, false));
        let back = on_login_form(None, &at(5.0, 5.0, "run1"));
        assert!(!on_login_form(Some(&back.streak), &at(1.0, 7.0, "run1")).counted);
    }

    #[test]
    fn across_a_restart_the_wall_clock_carries_the_count_on() {
        let a = on_login_form(None, &at(0.0, 0.0, "run1"));
        assert!(on_login_form(Some(&a.streak), &at(2.0, 0.0, "run2")).counted);
        assert_eq!(elapsed_ms(&at(0.0, 999.0, "run1"), &at(2.0, 0.0, "run2")), 2.0 * H);
        assert_eq!(elapsed_ms(&at(0.0, 0.0, "run1"), &at(2.0, 1.0, "run1")), H);
    }

    #[test]
    fn a_streak_from_disk_is_checked() {
        assert_eq!(read_streak(None), None);
        assert_eq!(read_streak(Some(&Value::Null)), None);
        assert_eq!(read_streak(Some(&json!({ "strikes": "x" }))), None);
        let got = read_streak(Some(&json!({ "strikes": 2, "attempts": 3, "firstAt": 1, "lastStrikeAt": 2 })));
        assert_eq!(got, Some(LoginStreak { strikes: 2, attempts: 3, first_at: 1.0, last_strike_at: 2.0, last_strike_mono: 0.0, boot: String::new() }));
    }

    #[test]
    fn tokens_need_both_clocks() {
        let minted = TokenLife { expires_at: T0 + H, minted_mono: 0.0, ttl_ms: H, boot: "run1".into() };
        assert!(tokens_fresh(&minted, &hour(0.5)));
        assert!(!tokens_fresh(&minted, &hour(0.98)));
        assert!(!tokens_fresh(&minted, &at(-5.0, 1.5, "run1")));
        assert!(!tokens_fresh(&minted, &at(0.1, 0.1, "run2")));
    }

    #[test]
    fn offline_retries_back_off_and_cap() {
        assert_eq!([offline_backoff(0), offline_backoff(1), offline_backoff(10), offline_backoff(u32::MAX)], [30_000, 60_000, 15 * MIN, 15 * MIN]);
    }
}
