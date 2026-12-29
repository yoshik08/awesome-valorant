//! `shared/valWeb.ts` and the snapshot half of `core/services/valWebSync.ts`: the yoshik.xyz/val contract.
//!
//! What this moves off the PC: the Riot single-sign-on cookies behind silent re-login. They are the login credential;
//! the Worker stores them encrypted and uses them only to fetch this account's own store. No password is ever read,
//! stored or sent.

use crate::dates::shop_date_key;
use crate::types::{NightMarket, ShopBundle, ShopItem, ShopView, Wallet};
use base64::Engine;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// The cookies silent re-login needs. Everything else on Riot's site (analytics, consent, captcha, `__cf_bm`) is left
/// out: it isn't needed and must not leave the machine.
pub const RIOT_SSO_COOKIE_NAMES: [&str; 7] = ["ssid", "clid", "csid", "ccid", "tdid", "sub", "asid"];

/// Only riotgames.com SSO cookies are ever kept or uploaded.
pub fn is_uploadable_cookie(name: &str, domain: &str) -> bool {
    let domain = domain.strip_prefix('.').unwrap_or(domain).to_lowercase();
    RIOT_SSO_COOKIE_NAMES.contains(&name.to_lowercase().as_str()) && (domain == "riotgames.com" || domain.ends_with(".riotgames.com"))
}

/// A Riot sign-in cookie. `Debug` never prints its value.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// Seconds since the epoch; none for a session cookie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiration_date: Option<f64>,
}

impl std::fmt::Debug for ValCookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValCookie").field("name", &self.name).field("domain", &self.domain).field("expiration_date", &self.expiration_date).finish_non_exhaustive()
    }
}

/// A `Cookie:` header value.
pub fn cookie_header(cookies: &[ValCookie]) -> String {
    cookies.iter().map(|c| format!("{}={}", c.name, c.value)).collect::<Vec<_>>().join("; ")
}

/// The Add device PIN: exactly four digits.
pub fn is_valid_pin(pin: &str) -> bool {
    pin.len() == 4 && pin.bytes().all(|b| b.is_ascii_digit())
}

/// A Riot ID as a lookup key: case-insensitive, width-normalised, spaces ignored. Mirrored in the Worker; both must
/// agree or a phone can't find its window.
pub fn normalize_riot_id(raw: &str) -> Option<String> {
    let s: String = raw.nfkc().collect::<String>().to_lowercase().split_whitespace().collect();
    let (name, tag) = s.split_once('#')?;
    let fits = |s: &str, max| (1..=max).contains(&s.encode_utf16().count());
    (!tag.contains('#') && fits(name, 24) && fits(tag, 8)).then(|| format!("{name}#{tag}"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValSnapshot {
    pub v: u32,
    pub puuid: String,
    /// Rotation day this store belongs to, YYYY-MM-DD.
    pub shop_date: String,
    pub daily: Vec<ShopItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_ends_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<NightMarket>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundles: Option<Vec<ShopBundle>>,
    pub wallet: Option<Wallet>,
    pub fetched_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The page may only load https://media.valorant-api.com. Art saved by SexyVal is `svasset://img/<base64url>`.
pub fn web_art_url(u: Option<&str>) -> Option<String> {
    let u = u.filter(|u| !u.is_empty())?;
    let url = match u.strip_prefix("svasset://img/") {
        Some(b64) => String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(b64.trim_end_matches('=')).ok()?).ok()?,
        None => u.to_owned(),
    };
    let p = url::Url::parse(&url).ok()?;
    (p.scheme() == "https" && p.host_str() == Some("media.valorant-api.com")).then(|| p.to_string())
}

/// An item as the page gets it: https art only, and no fallback list (it never leaves the PC).
fn web_item(i: &ShopItem) -> ShopItem {
    let mut i = i.clone();
    i.icon_alts = None;
    i.icon = web_art_url(i.icon.as_deref());
    if let Some(t) = &mut i.tier {
        t.icon = web_art_url(t.icon.as_deref());
    }
    i
}

/// The snapshot the page shows, or `None` when there's nothing worth sending yet.
pub fn to_snapshot(view: &ShopView, puuid: &str, now: i64) -> Option<ValSnapshot> {
    if view.daily.is_empty() {
        return None;
    }
    let items = |list: &[ShopItem]| list.iter().map(web_item).collect::<Vec<_>>();
    Some(ValSnapshot {
        v: 1,
        puuid: puuid.into(),
        shop_date: shop_date_key(view.daily_ends_at.unwrap_or(now)),
        daily: items(&view.daily),
        daily_ends_at: view.daily_ends_at,
        night: view.night.as_ref().map(|n| NightMarket { items: items(&n.items), ends_at: n.ends_at }),
        bundles: view.bundles.as_ref().map(|list| list.iter().map(|b| ShopBundle { icon: web_art_url(b.icon.as_deref()), items: items(&b.items), ..b.clone() }).collect()),
        wallet: view.wallet,
        fetched_at: view.fetched_at.unwrap_or(now),
        source: view.source.clone(),
    })
}

/// `tests/valWeb.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ItemTier;

    #[test]
    fn accepts_only_sso_cookies_on_riotgames_com() {
        for (name, domain) in [("ssid", "auth.riotgames.com"), ("clid", ".riotgames.com"), ("tdid", "riotgames.com")] {
            assert!(is_uploadable_cookie(name, domain), "{name} {domain}");
        }
        for (name, domain) in
            [("_ga", ".riotgames.com"), ("osano_consentmanager", ".authenticate.riotgames.com"), ("__cf_bm", ".riotgames.com"), ("ssid", "riotgames.com.evil.com"), ("ssid", "notriotgames.com")]
        {
            assert!(!is_uploadable_cookie(name, domain), "{name} {domain}");
        }
    }

    #[test]
    fn a_cookie_is_joined_for_riot_and_never_printed() {
        let c =
            |name: &str, value: &str| ValCookie { name: name.into(), value: value.into(), domain: "auth.riotgames.com".into(), path: "/".into(), secure: true, http_only: true, expiration_date: None };
        assert_eq!(cookie_header(&[c("ssid", "a"), c("clid", "b")]), "ssid=a; clid=b");
        assert!(!format!("{:?}", c("ssid", "SECRET")).contains("SECRET"));
    }

    #[test]
    fn a_pin_is_exactly_four_digits() {
        assert!(is_valid_pin("1111") && is_valid_pin("0420"));
        for bad in ["111", "11111", "12a4", " 1111", "", "１１１１"] {
            assert!(!is_valid_pin(bad), "{bad:?}");
        }
    }

    #[test]
    fn matches_riot_ids_like_the_worker() {
        assert_eq!(normalize_riot_id("Yoshik#767").as_deref(), Some("yoshik#767"));
        assert_eq!(normalize_riot_id("  Yo Shik #767 ").as_deref(), Some("yoshik#767"));
        assert_eq!(normalize_riot_id("ＹＯＳＨＩＫ#７６７").as_deref(), Some("yoshik#767"));
        for bad in ["yoshik", "#767", "yoshik#", "a#b#c", "", &format!("{}#tag", "x".repeat(30))] {
            assert_eq!(normalize_riot_id(bad), None, "{bad:?}");
        }
    }

    fn wrap(u: &str) -> Option<String> {
        Some(format!("svasset://img/{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(u)))
    }
    fn base() -> ShopView {
        ShopView {
            daily: vec![ShopItem { offer_id: "o1".into(), name: "Skin".into(), cost: 1775, ..Default::default() }],
            daily_ends_at: Some(1_795_867_200_000 + 43_200_000),
            wallet: Some(Wallet { vp: 1000, rad: 20, kc: 0 }),
            fetched_at: Some(123),
            source: Some("v3 POST".into()),
            ..Default::default()
        }
    }

    #[test]
    fn keys_the_snapshot_by_the_rotation_day() {
        let s = to_snapshot(&base(), "puuid-1", 0).unwrap();
        assert_eq!((s.shop_date.as_str(), s.daily.len(), s.wallet.unwrap().vp, s.source.as_deref()), ("2026-11-28", 1, 1000, Some("v3 POST")));
        assert_eq!(to_snapshot(&ShopView { daily: vec![], ..base() }, "p", 0), None);
    }

    #[test]
    fn sends_only_art_the_page_can_load() {
        const REAL: &str = "https://media.valorant-api.com/weaponskinlevels/l1/displayicon.png";
        let item = ShopItem { icon: wrap(REAL), icon_alts: Some(vec!["keep-me-here".into()]), tier: Some(ItemTier { name: "Premium".into(), icon: wrap(REAL), color: None }), ..Default::default() };
        let view = ShopView { daily: vec![item.clone()], bundles: Some(vec![ShopBundle { icon: wrap(REAL), items: vec![item], ..Default::default() }]), ..base() };
        let s = to_snapshot(&view, "p", 0).unwrap();
        assert_eq!(s.daily[0].icon.as_deref(), Some(REAL));
        assert_eq!(s.bundles.as_ref().unwrap()[0].icon.as_deref(), Some(REAL));
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("svasset:") && !json.contains("keep-me-here"));
        for bad in [wrap("https://blitz-cdn.blitz.gg/x.png"), wrap("http://media.valorant-api.com/x.png"), Some("svasset://img/%%%".into())] {
            assert_eq!(web_art_url(bad.as_deref()), None);
        }
    }
}
