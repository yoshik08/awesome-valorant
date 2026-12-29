//! Each account's Riot sign-in cookies, in its own file, encrypted with Windows DPAPI (only this Windows user can read
//! it). Electron kept them in one browser partition per account.

use crate::files::{self, Saved};
use crate::http::Response;
use std::path::{Path, PathBuf};
use sv_shared::authorize::AuthorizeVerdict;
use sv_shared::val_web::{ValCookie, is_uploadable_cookie};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::core::w;

/// How long a sign-in cookie is kept when Riot sends none ("Stay signed in" wasn't ticked). Such session cookies used to
/// vanish at every restart and sign people out; every working re-login refreshes this, so Riot's own session still
/// decides whether the sign-in is valid.
pub const KEEP_SIGNED_IN_S: f64 = 30.0 * 86_400.0;

/// Riot's sign-in host. The mock server plays it, so its cookies are filed under this name too.
pub const RIOT_AUTH_HOST: &str = "auth.riotgames.com";

fn dpapi(data: &[u8], protect: bool) -> windows::core::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` points at `data` for the whole call and is only read; on success `out` is a buffer Windows
    // allocated, copied here and then freed with LocalFree as the API asks.
    unsafe {
        if protect {
            CryptProtectData(&input, w!("Awesome Valorant sign-in"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        }
        let copy = if out.pbData.is_null() { Vec::new() } else { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(copy)
    }
}

#[derive(Clone, Debug)]
pub struct Jars {
    dir: PathBuf,
}

impl Jars {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Account ids name files: hex this app made, nothing else.
    fn file(&self, id: &str) -> Option<PathBuf> {
        let safe = (6..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        safe.then(|| self.dir.join(format!("{id}.jar")))
    }

    /// The saved cookies. `Unreadable` (another Windows user's file, damage) must never be taken for "signed out".
    pub fn load(&self, id: &str) -> Saved<Vec<ValCookie>> {
        let Some(file) = self.file(id) else {
            return Saved::Missing;
        };
        match files::read_bytes(&file) {
            Saved::Ok(b) => match dpapi(&b, false).map_err(|e| e.message()).and_then(|b| serde_json::from_slice(&b).map_err(|_| "not a cookie jar".into())) {
                Ok(list) => Saved::Ok(list),
                Err(e) => Saved::Unreadable(e),
            },
            Saved::Missing => Saved::Missing,
            Saved::Unreadable(e) => Saved::Unreadable(e),
        }
    }

    /// Keeps only Riot's sign-in cookies, each with an expiry so it survives a restart.
    pub fn save(&self, id: &str, cookies: &[ValCookie], now_ms: i64) -> std::io::Result<()> {
        let file = self.file(id).ok_or_else(|| std::io::Error::other("bad account id"))?;
        let keep: Vec<ValCookie> = cookies.iter().filter(|c| is_uploadable_cookie(&c.name, &c.domain)).map(|c| persistent(c, now_ms)).collect();
        let sealed = dpapi(&serde_json::to_vec(&keep)?, true).map_err(std::io::Error::other)?;
        files::write_atomic(&file, &sealed)
    }

    pub fn remove(&self, id: &str) {
        if let Some(f) = self.file(id) {
            let _ = std::fs::remove_file(f);
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// A session-only cookie with an expiry 30 days out; anything else unchanged.
fn persistent(c: &ValCookie, now_ms: i64) -> ValCookie {
    ValCookie { expiration_date: Some(c.expiration_date.unwrap_or(now_ms as f64 / 1000.0 + KEEP_SIGNED_IN_S)), ..c.clone() }
}

/// What a browser would send to `https://auth.riotgames.com/`: that host's cookies and its parents', not expired.
pub fn for_authorize(cookies: &[ValCookie], now_ms: i64) -> Vec<ValCookie> {
    let sent = |c: &&ValCookie| {
        let d = c.domain.strip_prefix('.').unwrap_or(&c.domain).to_lowercase();
        let matches = d == RIOT_AUTH_HOST || (c.domain.starts_with('.') && RIOT_AUTH_HOST.ends_with(&format!(".{d}")));
        matches && is_uploadable_cookie(&c.name, &c.domain) && c.expiration_date.is_none_or(|e| e > now_ms as f64 / 1000.0)
    };
    cookies.iter().filter(sent).cloned().collect()
}

/// Applies the cookies of a re-login that worked. A fresh value replaces the old one; an empty value or an expiry in the
/// past deletes it (Riot clearing a cookie). A login-page answer is never merged, so it can't take the session with it.
pub fn merge_answer(current: &[ValCookie], answer: &Response, verdict: &AuthorizeVerdict, now_ms: i64) -> Vec<ValCookie> {
    let mut out = current.to_vec();
    if !matches!(verdict, AuthorizeVerdict::Ok(_)) {
        return out;
    }
    let now = now_ms as f64 / 1000.0;
    for (_, line) in answer.headers.iter().filter(|(k, _)| k == "set-cookie") {
        let mut parts = line.split(';').map(str::trim);
        let Some((name, value)) = parts.next().and_then(|p| p.split_once('=')) else {
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        let (mut domain, mut path, mut secure, mut http_only) = (RIOT_AUTH_HOST.to_owned(), "/".to_owned(), false, false);
        let (mut max_age, mut expires) = (None, None);
        for attr in parts {
            let (k, v) = attr.split_once('=').map_or((attr, ""), |(k, v)| (k.trim(), v.trim()));
            match k.to_lowercase().as_str() {
                "domain" if !v.is_empty() => domain = format!(".{}", v.trim_start_matches('.')),
                "path" if !v.is_empty() => path = v.into(),
                "secure" => secure = true,
                "httponly" => http_only = true,
                "max-age" => max_age = v.parse::<f64>().ok().map(|s| now + s),
                "expires" => expires = jiff::fmt::rfc2822::parse(&v.replace('-', " ")).ok().map(|z| z.timestamp().as_second() as f64),
                _ => {}
            }
        }
        if !is_uploadable_cookie(name, &domain) {
            continue;
        }
        let until = max_age.or(expires);
        out.retain(|c| c.name != name);
        if !value.is_empty() && until.is_none_or(|t| t > now) {
            out.push(ValCookie { name: name.into(), value: value.into(), domain, path, secure, http_only, expiration_date: until });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use sv_shared::connection::AuthRedirect;

    const NOW: i64 = 1_795_953_600_000;

    fn cookie(name: &str, value: &str, domain: &str, expires: Option<f64>) -> ValCookie {
        ValCookie { name: name.into(), value: value.into(), domain: domain.into(), path: "/".into(), secure: true, http_only: true, expiration_date: expires }
    }
    fn answer(lines: &[&str]) -> Response {
        Response { status: 303, headers: lines.iter().map(|l| ("set-cookie".to_owned(), l.to_string())).collect(), body: vec![] }
    }
    fn ok() -> AuthorizeVerdict {
        AuthorizeVerdict::Ok(AuthRedirect { access_token: "t".into(), id_token: "i".into(), expires_in: 1 })
    }

    #[test]
    fn keeps_a_session_only_sign_in_across_a_restart_and_nothing_readable_on_disk() {
        let dir = TempDir::new("jar");
        let jars = Jars::new(dir.path());
        let own = NOW as f64 / 1000.0 + 99.0;
        let list = [
            cookie("ssid", "SECRET-VALUE", RIOT_AUTH_HOST, None),
            cookie("tdid", "t", ".riotgames.com", Some(own)),
            cookie("_ga", "x", ".riotgames.com", None),
            cookie("ssid", "x", "riotgames.com.evil.example", None),
        ];
        jars.save("a1b2c3", &list, NOW).unwrap();
        let back = Jars::new(dir.path()).load("a1b2c3").ok().unwrap();
        assert_eq!(back.iter().map(|c| (c.name.as_str(), c.expiration_date)).collect::<Vec<_>>(), [("ssid", Some(NOW as f64 / 1000.0 + KEEP_SIGNED_IN_S)), ("tdid", Some(own))]);
        let raw = std::fs::read(dir.path().join("a1b2c3.jar")).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"SECRET") && !raw.windows(4).any(|w| w == b"ssid"));
    }

    #[test]
    fn a_damaged_jar_is_unreadable_not_empty() {
        let dir = TempDir::new("jar");
        let jars = Jars::new(dir.path());
        assert!(matches!(jars.load("a1b2c3"), Saved::Missing));
        std::fs::write(dir.path().join("a1b2c3.jar"), b"garbage").unwrap();
        assert!(matches!(jars.load("a1b2c3"), Saved::Unreadable(_)));
    }

    #[test]
    fn an_account_id_can_never_name_another_file() {
        let jars = Jars::new("x");
        for id in ["../../evil", "a", "A1B2C3", "a1b2c3/..", ""] {
            assert!(jars.file(id).is_none(), "{id}");
            assert!(jars.save(id, &[], NOW).is_err());
        }
    }

    #[test]
    fn sends_what_a_browser_would_to_riots_sign_in_host() {
        let old = NOW as f64 / 1000.0 - 1.0;
        let list = [
            cookie("ssid", "s", RIOT_AUTH_HOST, None),
            cookie("tdid", "t", ".riotgames.com", None),
            cookie("sub", "x", "authenticate.riotgames.com", None),
            cookie("clid", "x", "riotgames.com", None),
            cookie("csid", "x", RIOT_AUTH_HOST, Some(old)),
        ];
        assert_eq!(for_authorize(&list, NOW).iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["ssid", "tdid"]);
    }

    #[test]
    fn a_working_re_login_refreshes_the_cookies() {
        let now = [cookie("ssid", "old", RIOT_AUTH_HOST, None), cookie("clid", "keep", RIOT_AUTH_HOST, None), cookie("asid", "gone", RIOT_AUTH_HOST, None)];
        let a = answer(&[
            "ssid=new; Path=/; Max-Age=3600; Secure; HttpOnly",
            "tdid=t; Domain=.riotgames.com; Expires=Tue, 29 Dec 2026 12:00:00 GMT",
            "asid=; Max-Age=0",
            "__cf_bm=x",
            "sub=x; Domain=evil.example",
            "junk",
        ]);
        let got = merge_answer(&now, &a, &ok(), NOW);
        assert_eq!(got.iter().map(|c| format!("{}={}", c.name, c.value)).collect::<Vec<_>>(), ["clid=keep", "ssid=new", "tdid=t"]);
        assert_eq!(got[1].expiration_date, Some(NOW as f64 / 1000.0 + 3600.0));
        assert_eq!((got[2].domain.as_str(), got[2].expiration_date), (".riotgames.com", Some(1_798_545_600.0)));
    }

    #[test]
    fn a_login_page_cannot_take_the_saved_cookies_with_it() {
        let now = [cookie("ssid", "S", RIOT_AUTH_HOST, None)];
        let a = answer(&["ssid=; Max-Age=0", "ssid=other"]);
        assert_eq!(merge_answer(&now, &a, &AuthorizeVerdict::Session(String::new()), NOW), now);
    }
}
