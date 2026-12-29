//! What was paid for VP (`shared/spending.ts`): Riot's own purchase history, pasted text or rows added by hand, totals,
//! and a rule of thumb for what the account is worth. Pure: local days come from the caller.

use crate::dates::parse_time;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

pub const VP: &str = "85ad13f7-3d1b-5128-9eb2-7cd8ee0b5741";
/// Everything is shown in rupees, like SexyVal.
pub const CURRENCY: &str = "INR";
/// One VP in the 1,000 VP pack of the India store. Only for payments and collections without a real price.
pub const PER_VP: f64 = 799.0 / 1000.0;
pub const PACK: &str = "1,000 VP = ₹799 (India store)";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Manual,
    Riot,
    Paste,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Purchase {
    pub id: String,
    /// Milliseconds; local midnight when the source had no time.
    pub at: i64,
    /// 0: not known.
    pub vp: i64,
    /// "wallet": Riot's VP log. "price-list": the standard pack at that price.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vp_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Whose payment (Riot's rows only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refunded: Option<bool>,
}

impl Purchase {
    pub fn is_refunded(&self) -> bool {
        self.refunded == Some(true)
    }
    fn paid(&self) -> Option<(f64, &str)> {
        self.amount.zip(self.currency.as_deref())
    }
    /// In rupees; `None`: no price recorded, or a currency without a rate.
    pub fn converted(&self, fx: &Rates) -> Option<f64> {
        let (a, c) = self.paid()?;
        if c == CURRENCY { Some(a) } else { fx.convert(a, c, CURRENCY) }
    }
}

/// What one dollar is in each currency, and since when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    pub date: String,
    pub rates: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<bool>,
}

impl Default for Rates {
    /// Until live ones are there; the screen says so.
    fn default() -> Self {
        const R: [(&str, f64); 25] = [
            ("USD", 1.0),
            ("INR", 94.25),
            ("EUR", 0.905),
            ("GBP", 0.756),
            ("CAD", 1.426),
            ("AUD", 1.474),
            ("SGD", 1.288),
            ("PHP", 63.8),
            ("IDR", 18245.0),
            ("JPY", 160.0),
            ("KRW", 1337.0),
            ("BRL", 5.66),
            ("TRY", 50.4),
            ("MYR", 4.09),
            ("THB", 33.9),
            ("HKD", 7.85),
            ("MXN", 18.6),
            ("NZD", 1.81),
            ("PLN", 3.99),
            ("SEK", 10.05),
            ("NOK", 9.56),
            ("DKK", 6.76),
            ("CHF", 0.838),
            ("ZAR", 16.96),
            ("CNY", 6.67),
        ];
        Self { date: "2026-11-13".into(), rates: R.map(|(c, r)| (c.to_owned(), r)).into(), fallback: Some(true) }
    }
}

impl Rates {
    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        let rate = |c: &str| if c == "USD" { Some(1.0) } else { self.rates.get(c).copied().filter(|r| *r > 0.0) };
        Some(amount / rate(from)? * rate(to)?)
    }
}

/// "₹1,40,804" with Indian digit groups, "$9.99" and the rest the American way.
pub fn money(v: f64, currency: &str) -> String {
    const SYMBOLS: [(&str, &str); 14] = [
        ("INR", "₹"),
        ("USD", "$"),
        ("EUR", "€"),
        ("GBP", "£"),
        ("CAD", "CA$"),
        ("AUD", "A$"),
        ("PHP", "₱"),
        ("JPY", "¥"),
        ("KRW", "₩"),
        ("BRL", "R$"),
        ("MXN", "MX$"),
        ("HKD", "HK$"),
        ("NZD", "NZ$"),
        ("CNY", "CN¥"),
    ];
    let whole = v >= 100.0;
    let mut text = if whole { v.round().to_string() } else { format!("{:.2}", (v * 100.0).round() / 100.0) };
    if matches!(currency, "JPY" | "KRW" | "IDR") && !whole {
        text = text.trim_end_matches('0').trim_end_matches('.').into();
    }
    let (units, cents) = text.split_once('.').map_or((text.as_str(), None), |(u, c)| (u, Some(c)));
    let mut out = String::new();
    for (i, d) in units.chars().enumerate() {
        let left = units.len() - i;
        let split = if currency == "INR" { left == 3 || (left > 3 && left % 2 == 1) } else { left % 3 == 0 };
        if i > 0 && split {
            out.push(',');
        }
        out.push(d);
    }
    if let Some(c) = cents {
        out = format!("{out}.{c}");
    }
    match SYMBOLS.iter().find(|s| s.0 == currency) {
        Some((_, s)) => format!("{s}{out}"),
        None => format!("{currency}\u{a0}{out}"),
    }
}

// ---------- Riot's purchase history ----------

fn pack(currency: &str, price: &str) -> Option<i64> {
    let list: &[(&str, i64)] = match currency {
        "USD" => &[("4.99", 475), ("9.99", 1000), ("19.99", 2050), ("34.99", 3650), ("49.99", 5350), ("99.99", 11000)],
        "INR" => &[("415.00", 475), ("830.00", 1000), ("1660.00", 2050), ("2905.00", 3650), ("4150.00", 5350), ("8300.00", 11000)],
        _ => return None,
    };
    list.iter().find(|p| p.0 == price).map(|p| p.1)
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite())
}

/// "20261101T075856.000Z"
fn compact_time(s: &str) -> Option<i64> {
    let p = |a: usize, b: usize| s.get(a..b);
    parse_time(&format!("{}-{}-{}T{}:{}:{}Z", p(0, 4)?, p(4, 6)?, p(6, 8)?, p(9, 11)?, p(11, 13)?, p(13, 15)?))
}

/// Riot's answer as purchases, newest first, and how many VP credits no payment explains (gifts, not counted). Each
/// payment takes its VP from the wallet credit made within minutes of it, else from another payment of the same price
/// that had one, else from the pack list; else it stays unknown.
pub fn riot_history(json: &Value, puuid: &str) -> Result<(Vec<Purchase>, usize), String> {
    let (pay, wallet) = (json["account"]["billing"]["paymentHistory"].as_array(), json["account"]["ares"]["walletTransactions"].as_array());
    if pay.is_none() && wallet.is_none() {
        return Err("Riot’s purchase history came back in a format Awesome Valorant doesn’t know".into());
    }
    let mut credits: Vec<(i64, i64, bool)> = wallet
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let vp = t["deltas"].as_array()?.iter().find(|d| d["type"] == VP).and_then(|d| number(&d["amount"])).filter(|n| *n > 0.0)?;
            Some((compact_time(t["createdTime"].as_str()?)?, vp.round() as i64, false))
        })
        .collect();
    credits.sort_by_key(|c| c.0);
    let mut rows: Vec<Purchase> = pay
        .into_iter()
        .flatten()
        .filter(|p| p["storefrontAccountCode"].as_str().is_some_and(|c| c.starts_with("valorant-")))
        .filter_map(|p| {
            let raw = p["dateCreatedStr"].as_str()?;
            let amount = number(&p["amount"]).filter(|a| *a >= 0.0)?;
            let currency = p["currency"].as_str().map(str::to_uppercase);
            Some(Purchase {
                id: format!("riot-{raw}-{amount}{}", currency.as_deref().unwrap_or_default()),
                at: parse_time(raw)?,
                amount: Some(amount),
                currency,
                method: p["paymentMethodId"].as_str().map(str::to_owned),
                source: Source::Riot,
                puuid: Some(puuid.into()),
                ..Default::default()
            })
        })
        .collect();
    rows.sort_by_key(|p| p.at);
    let price = |p: &Purchase| format!("{:.2}", p.amount.unwrap_or(0.0));
    let key = |p: &Purchase| (p.currency.clone(), price(p));
    let mut learned = HashMap::new();
    for p in &mut rows {
        // From two minutes before to half an hour after; the nearest, the earlier of two equally near.
        let near = credits.iter_mut().filter(|c| !c.2 && c.0 >= p.at - 120_000 && c.0 <= p.at + 1_800_000).min_by_key(|c| (c.0 - p.at).abs());
        if let Some(c) = near {
            c.2 = true;
            (p.vp, p.vp_from) = (c.1, Some("wallet".into()));
            learned.insert(key(p), c.1);
        }
    }
    for p in rows.iter_mut().filter(|p| p.vp_from.is_none()) {
        if let Some(vp) = learned.get(&key(p)).copied().or_else(|| pack(p.currency.as_deref()?, &price(p))) {
            (p.vp, p.vp_from) = (vp, Some("price-list".into()));
        }
    }
    rows.sort_by_key(|p| std::cmp::Reverse(p.at));
    Ok((rows, credits.iter().filter(|c| !c.2).count()))
}

/// Riot's own names for how something was paid; an unknown one is shown as it is.
pub fn method_label(id: &str) -> &str {
    match id.to_lowercase().as_str() {
        "epay" | "blackhawk" | "incomm" => "Riot gift card",
        "riotaccess" => "Riot Access code",
        "riotpin" | "eprepag" => "Riot PIN code",
        "adyen" | "payon" | "yandex-bankcard" | "softbank-creditcard" => "Credit/Debit card",
        "inicis-creditcard" => "Credit card",
        "paypal" => "PayPal",
        "paysafecard" => "Paysafecard",
        "payu" => "PayU",
        "boku" | "codapay-carrierbilling" | "softbank-mobile" => "Carrier billing",
        "codapay-gcash" => "GCash",
        "codapay-gopay" => "GoPay",
        "codapay-truemoney" => "TrueMoney",
        "codapay-banktransfer-idn" | "codapay-banktransfer-phl" => "Bank transfer",
        "codapay-7eleven-phl" => "7-Eleven",
        "codapay-conveniencestore" => "Convenience store",
        "sofort" => "Sofort",
        "neosurf" => "Neosurf",
        _ => id,
    }
}

// ---------- pasted text ----------

const CODES: [&str; 25] =
    ["USD", "INR", "EUR", "GBP", "CAD", "AUD", "SGD", "PHP", "IDR", "JPY", "KRW", "BRL", "TRY", "MYR", "THB", "HKD", "MXN", "NZD", "PLN", "SEK", "NOK", "DKK", "CHF", "ZAR", "CNY"];
/// What a price can be written with. `true`: only when a number follows.
const SIGNS: [(&[&str], bool, &str); 19] = [
    (&["R$"], false, "BRL"),
    (&["A$", "AU$"], false, "AUD"),
    (&["C$", "CA$"], false, "CAD"),
    (&["S$", "SG$"], false, "SGD"),
    (&["HK$"], false, "HKD"),
    (&["NZ$"], false, "NZD"),
    (&["MX$"], false, "MXN"),
    (&["US$", "$"], false, "USD"),
    (&["₹"], false, "INR"),
    (&["Rs.", "Rs"], true, "INR"),
    (&["€"], false, "EUR"),
    (&["£"], false, "GBP"),
    (&["₱"], false, "PHP"),
    (&["₩"], false, "KRW"),
    (&["¥", "円"], false, "JPY"),
    (&["₺"], false, "TRY"),
    (&["Rp"], true, "IDR"),
    (&["RM"], true, "MYR"),
    (&["฿"], false, "THB"),
];

/// "1,234.56", "1.234,56" and "1 234".
pub fn parse_number(s: &str) -> f64 {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let plain = |s: &str| s.replace([',', '.'], "");
    match t.rfind([',', '.']) {
        // One or two digits after the last mark: that is the decimal point.
        Some(i) if t.len() - i <= 3 => format!("{}.{}", plain(&t[..i]), &t[i + 1..]).parse().unwrap_or(0.0),
        _ => plain(&t).parse().unwrap_or(0.0),
    }
}

/// Where a number starting at `from` can end: thousands in groups or plain digits, longest first, never in the middle of
/// a longer one.
fn number_ends(s: &str, from: usize) -> Vec<usize> {
    let b = s.as_bytes();
    let digits = |at: usize| b[at.min(b.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
    let lead = digits(from);
    if lead == 0 || (from > 0 && b[from - 1].is_ascii_digit()) {
        return Vec::new();
    }
    let mark = |at: usize, space: bool| s[at..].chars().next().filter(|c| matches!(c, ',' | '.') || (space && c.is_whitespace())).map(char::len_utf8);
    let mut stops = Vec::new();
    if lead <= 3 {
        let mut at = from + lead;
        while let Some(m) = mark(at, true).filter(|m| digits(at + m) >= 3) {
            at += m + 3;
            stops.push(at);
        }
        stops.reverse();
    }
    stops.push(from + lead);
    let mut out = Vec::new();
    for at in stops {
        if let Some(m) = mark(at, false) {
            let cents = digits(at + m);
            if (1..=2).contains(&cents) {
                out.push(at + m + cents);
            }
        }
        if digits(at) == 0 {
            out.push(at);
        }
    }
    out
}

fn after_space(s: &str, at: usize) -> usize {
    at + s[at..].len() - s[at..].trim_start().len()
}
fn after_one_space(s: &str, at: usize) -> usize {
    at + s[at..].chars().next().filter(|c| c.is_whitespace()).map_or(0, char::len_utf8)
}
fn is_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether "VP" or "VALORANT Points" stands here.
fn vp_word(s: &str, at: usize) -> bool {
    let rest = &s[at..];
    let has = |s: &str, w: &str| s.get(..w.len()).is_some_and(|p| p.eq_ignore_ascii_case(w));
    (has(rest, "VP") && !is_word(rest[2..].chars().next())) || (has(rest, "VALORANT") && has(rest[8..].trim_start(), "POINTS"))
}

/// "1,000 VP", "1000 VALORANT Points", "VP 1,000".
pub fn parse_vp(line: &str) -> Option<i64> {
    let starts = || line.char_indices().map(|(i, _)| i);
    let before = || starts().find_map(|i| number_ends(line, i).into_iter().find(|e| vp_word(line, after_space(line, *e))).map(|e| (i, e)));
    let after = || {
        starts().filter(|i| line.get(*i..i + 2).is_some_and(|w| w.eq_ignore_ascii_case("VP")) && !is_word(line[..*i].chars().next_back())).find_map(|i| {
            let from = after_space(line, i + 2);
            Some((from, *number_ends(line, from).first()?))
        })
    };
    let (a, b) = before().or_else(after)?;
    Some(parse_number(&line[a..b]).round() as i64).filter(|v| *v > 0 && *v < 1_000_000)
}

/// "$9.99", "₹ 799", "INR 799.00", "9,99 €".
pub fn parse_money(line: &str) -> Option<(f64, &'static str)> {
    let starts = || line.char_indices().map(|(i, _)| i);
    let code_at = |at: usize| CODES.into_iter().find(|c| line[at..].starts_with(c));
    let coded = starts().find_map(|i| {
        if let Some(c) = code_at(i).filter(|_| !is_word(line[..i].chars().next_back())) {
            let from = after_space(line, i + 3);
            if let Some(e) = number_ends(line, from).first() {
                return Some((parse_number(&line[from..*e]), c));
            }
        }
        number_ends(line, i).into_iter().find_map(|e| {
            let at = after_space(line, e);
            code_at(at).filter(|_| !is_word(line[at + 3..].chars().next())).map(|c| (parse_number(&line[i..e]), c))
        })
    });
    if let Some(m) = coded.filter(|m| m.0 > 0.0) {
        return Some(m);
    }
    SIGNS.iter().chain(std::iter::once(&(["zł"].as_slice(), false, "PLN"))).find_map(|(signs, needs_number, currency)| {
        let sign = |at: usize| {
            signs.iter().find(|w| line[at..].starts_with(**w)).map(|w| at + w.len()).filter(|e| !needs_number || line[after_one_space(line, *e)..].starts_with(|c: char| c.is_ascii_digit()))
        };
        let before = starts().find_map(|i| {
            let from = after_one_space(line, sign(i)?);
            Some((from, *number_ends(line, from).first()?))
        });
        let after = || starts().find_map(|i| number_ends(line, i).into_iter().find(|e| sign(after_one_space(line, *e)).is_some()).map(|e| (i, e)));
        before.or_else(after).map(|(a, b)| (parse_number(&line[a..b]), *currency)).filter(|m| m.0 > 0.0)
    })
}

/// Local days: midnight of a date (a day 31 in a short month runs on), and the date of a moment.
pub struct Zone {
    pub midnight: fn(i64, i64, i64) -> i64,
    pub date: fn(i64) -> (i64, i64, i64),
}

/// The first date in a line: 2026-11-14, 11/14/2026, 14.11.2026, Nov 14, 2026, 14 Nov 2026.
pub fn parse_date(line: &str, day_first: bool, zone: &Zone) -> Option<i64> {
    static ALL: LazyLock<[Regex; 4]> = LazyLock::new(|| {
        [
            r"([0-9]{4})-([0-9]{1,2})-([0-9]{1,2})",
            r"(?i)(?-u:\b)([a-z]{3,9})\.?\s+([0-9]{1,2})(?:st|nd|rd|th)?,?\s+([0-9]{4})",
            r"(?i)(?-u:\b)([0-9]{1,2})(?:st|nd|rd|th)?\s+([a-z]{3,9})\.?,?\s+([0-9]{4})",
            r"(?-u:\b)([0-9]{1,2})[/.]([0-9]{1,2})[/.]([0-9]{4})(?-u:\b)",
        ]
        .map(|r| Regex::new(r).expect("a good pattern"))
    });
    let find = |i: usize| ALL[i].captures(line).map(|c| [1, 2, 3].map(|n| c[n].to_lowercase()));
    let n = |s: &str| s.parse::<i64>().unwrap_or(0);
    let month = |s: &str| ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| s.starts_with(m)).map(|i| i as i64 + 1);
    if let Some([y, m, d]) = find(0) {
        return Some((zone.midnight)(n(&y), n(&m), n(&d)));
    }
    if let Some([m, d, y]) = find(1)
        && let Some(m) = month(&m)
    {
        return Some((zone.midnight)(n(&y), m, n(&d)));
    }
    if let Some([d, m, y]) = find(2)
        && let Some(m) = month(&m)
    {
        return Some((zone.midnight)(n(&y), m, n(&d)));
    }
    let [a, b, y] = find(3)?.map(|s| n(&s));
    let (d, m) = if day_first { (a, b) } else { (b, a) };
    let (d, m) = if m > 12 { (m, d) } else { (d, m) };
    Some((zone.midnight)(y, m, d))
}

/// Purchases in a page's text: a table is one line each, cards spread one over a few lines. Lines about Radianite or
/// Kingdom Credits aren't VP purchases.
pub fn parse_purchases(text: &str, source: Source, day_first: bool, zone: &Zone) -> Vec<Purchase> {
    static TABS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\t+").expect("a good pattern"));
    static VPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)([0-9])\s*(?:VP(?-u:\b)|VALORANT\s*Points)").expect("a good pattern"));
    static ANY_VP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)VP(?-u:\b)|VALORANT\s*Points").expect("a good pattern"));
    let lines: Vec<String> = text.lines().map(|l| TABS.replace_all(l, "  ").trim().to_owned()).filter(|l| !l.is_empty()).collect();
    let (vp_in, date_in) = (|l: &str| parse_vp(l), |l: &str| parse_date(l, day_first, zone));
    let money_in = |l: &str| parse_money(&VPS.replace_all(l, "$1 "));
    let word = match source {
        Source::Manual => "manual",
        Source::Riot => "riot",
        Source::Paste => "paste",
    };
    let mut out: Vec<Purchase> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        // Up to four lines from here, only as far as needed.
        let (mut joined, mut end) = (lines[i].clone(), i);
        let (mut vp, mut at, mut money) = (vp_in(&joined), date_in(&joined), money_in(&joined));
        while (vp.is_none() || at.is_none() || money.is_none()) && end < i + 3 && end + 1 < lines.len() {
            let next = &lines[end + 1];
            // The next purchase's date starts a new one.
            if at.is_some() && vp.is_some() && date_in(next).is_some() {
                break;
            }
            end += 1;
            joined = format!("{joined}  {next}");
            vp = vp.or_else(|| vp_in(next));
            at = at.or_else(|| date_in(next));
            money = money.or_else(|| money_in(next));
        }
        let low = joined.to_lowercase();
        let other = (low.contains("radianite") || low.contains("kingdom credit")) && !ANY_VP.is_match(&joined);
        let (Some(vp), Some(at), false) = (vp, at, other) else {
            i += 1;
            continue;
        };
        let refunded = ["refund", "chargeback", "reversed"].iter().any(|w| low.contains(w));
        out.push(Purchase {
            id: format!("{word}-{at}-{vp}-{}-{}", money.map_or("x".into(), |(a, c)| format!("{a}{c}")), out.len()),
            at,
            vp,
            amount: money.map(|m| m.0),
            currency: money.map(|m| m.1.into()),
            source,
            refunded: refunded.then_some(true),
            ..Default::default()
        });
        i = end + 1;
    }
    out
}

/// Same day, VP and amount is the same purchase, unless the new list has more of them than are there already. Says how
/// many were added. `stamp` makes their ids new.
pub fn merge(list: &mut Vec<Purchase>, incoming: Vec<Purchase>, stamp: &str, zone: &Zone) -> usize {
    let key = |p: &Purchase| ((zone.date)(p.at), p.vp, p.amount.map(f64::to_bits), p.currency.clone());
    let mut have: HashMap<_, usize> = HashMap::new();
    for p in list.iter() {
        *have.entry(key(p)).or_default() += 1;
    }
    let mut met: HashMap<_, usize> = HashMap::new();
    let mut added = 0;
    for p in incoming {
        let k = key(&p);
        let n = met.entry(k.clone()).or_default();
        *n += 1;
        if *n > have.get(&k).copied().unwrap_or(0) {
            list.push(Purchase { id: format!("{}-{stamp}{added}", p.id), ..p });
            added += 1;
        }
    }
    list.sort_by_key(|p| std::cmp::Reverse(p.at));
    added
}

// ---------- totals ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// Without refunded ones.
    pub count: usize,
    pub vp: i64,
    pub spent: f64,
    /// No amount recorded: counted at the pack price.
    pub priced_from_vp: usize,
    pub converted: usize,
    pub vp_unknown: usize,
    /// Newest first.
    pub by_year: Vec<Year>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Year {
    pub year: i64,
    pub spent: f64,
    pub vp: i64,
}

pub fn summarize(list: &[Purchase], fx: &Rates, zone: &Zone) -> Summary {
    let mut s = Summary::default();
    let mut years: BTreeMap<i64, Year> = BTreeMap::new();
    for p in list.iter().filter(|p| !p.is_refunded()) {
        let paid = p.converted(fx);
        s.converted += usize::from(paid.is_some() && p.currency.as_deref() != Some(CURRENCY));
        s.priced_from_vp += usize::from(paid.is_none() && p.vp != 0);
        let v = paid.unwrap_or(p.vp as f64 * PER_VP);
        s.count += 1;
        s.vp += p.vp;
        s.spent += v;
        s.vp_unknown += usize::from(p.vp == 0);
        let y = (zone.date)(p.at).0;
        let e = years.entry(y).or_insert(Year { year: y, ..Default::default() });
        e.spent += v;
        e.vp += p.vp;
    }
    s.by_year = years.into_values().rev().collect();
    s
}

/// (what went in without Battle Passes, a third of it). A pass costs 1,000 VP.
pub fn account_value(spent: f64, battle_passes: i64) -> (f64, f64) {
    let base = (spent - battle_passes as f64 * 1000.0 * PER_VP).max(0.0);
    (base, base / 3.0)
}

/// The purchases as SexyVal exports them.
pub fn csv(list: &[Purchase], fx: &Rates) -> String {
    let esc = |v: String| if v.contains(['"', ',', '\n']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v };
    let mut out = vec![format!("Date,VP,Paid,Currency,Paid ({CURRENCY}),Source,Refunded")];
    for p in list {
        let paid = if p.paid().is_some() { p.converted(fx) } else { Some(p.vp as f64 * PER_VP) };
        let word = match p.source {
            Source::Manual => "manual",
            Source::Riot => "riot",
            Source::Paste => "paste",
        };
        let cells = [
            crate::dates::utc_date(p.at),
            p.vp.to_string(),
            p.amount.map_or(String::new(), |a| a.to_string()),
            p.currency.clone().unwrap_or_default(),
            paid.map_or(String::new(), |v| format!("{v:.2}")),
            word.into(),
            if p.is_refunded() { "yes".into() } else { String::new() },
        ];
        out.push(cells.map(esc).join(","));
    }
    out.join("\r\n")
}
