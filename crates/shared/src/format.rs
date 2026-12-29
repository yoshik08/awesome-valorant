//! `renderer/src/lib/format.ts`, plus `localeCompare`.

use std::cmp::Ordering;
use unicode_normalization::UnicodeNormalization;

/// "512 KB", "3.4 MB", "1.5 GB".
pub fn fmt_bytes(n: u64) -> String {
    const MB: f64 = 1048576.0;
    let b = n as f64;
    if b < MB {
        format!("{} KB", (b / 1024.0).round())
    } else if b < 1024.0 * MB {
        format!("{:.*} MB", usize::from(b < 10.0 * MB), b / MB)
    } else {
        format!("{:.1} GB", b / (1024.0 * MB))
    }
}

/// How old a saved answer is: "Fetched 5 min ago".
pub fn cache_label(fetched_at: Option<i64>, now: i64) -> String {
    let Some(at) = fetched_at.filter(|t| *t > 0) else { return String::new() };
    let round = |a: i64, b: i64| (a + b / 2).div_euclid(b);
    let m = round(now - at, 60_000);
    match (m, round(m, 60)) {
        (..1, _) => "Fetched just now".into(),
        (1..60, _) => format!("Fetched {m} min ago"),
        (_, h @ ..48) => format!("Fetched {h} h ago"),
        (_, h) => format!("Fetched {} days ago", round(h, 24)),
    }
}

/// 1775 -> "1,775".
pub fn fmt_num(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Time left: "1d 2h 3m", "17h 42m", "4:05".
pub fn countdown(ms: i64) -> String {
    if ms <= 0 {
        return "0:00".into();
    }
    let s = ms / 1000;
    let (d, h, m, sec) = (s / 86_400, (s % 86_400) / 3600, (s % 3600) / 60, s % 60);
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// Seconds of a clip: 83.2 -> "1:23".
pub fn clock(sec: f64) -> String {
    if !sec.is_finite() || sec < 0.0 {
        return "0:00".into();
    }
    let s = sec as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// `a.localeCompare(b)` for the names SexyVal sorts: ICU's root order. Spaces, then punctuation, symbols, digits and
/// letters; accents only break ties between equal letters, and case only after that (lower first).
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    locale_key(a).cmp(&locale_key(b))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocaleKey(Vec<(u8, u32)>, Vec<u32>, Vec<bool>);

/// What `locale_compare` compares. Long lists make it once for each name: built anew at every comparison, sorting the
/// collection took 20 ms.
pub fn locale_key(s: &str) -> LocaleKey {
    let (mut primary, mut accents, mut upper) = (Vec::with_capacity(s.len()), Vec::new(), Vec::with_capacity(s.len()));
    for c in s.nfd() {
        if unicode_normalization::char::is_combining_mark(c) {
            accents.push(primary.len() as u32 * 0x10000 + c as u32);
            continue;
        }
        for l in c.to_lowercase() {
            primary.push(primary_weight(l));
        }
        upper.push(c.is_uppercase());
    }
    LocaleKey(primary, accents, upper)
}

fn primary_weight(c: char) -> (u8, u32) {
    /// Punctuation in the order ICU's root collation puts it.
    const PUNCTUATION: &str = "_-–—,;:!¡?¿.…·'‘’‚‹›\"“”„«»()[]{}§¶@*/\\&#%";
    const SYMBOLS: &str = "`^+<=>|~$";
    if c.is_whitespace() {
        (0, c as u32)
    } else if let Some(i) = PUNCTUATION.find(c) {
        (1, i as u32)
    } else if let Some(i) = SYMBOLS.find(c) {
        (3, i as u32)
    } else if c.is_numeric() {
        (4, c as u32)
    } else if c.is_alphabetic() {
        (5, c as u32)
    } else {
        // Anything rarer (™, ★): between punctuation and digits.
        (2, c as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_ages_read_like_sexyvals() {
        const MB: u64 = 1048576;
        assert_eq!([500, 600 * 1024, 3 * MB + MB / 2, 64 * MB, 1536 * MB].map(fmt_bytes), ["0 KB", "600 KB", "3.5 MB", "64 MB", "1.5 GB"]);
        let ago = |min: i64| cache_label(Some(1_000_000_000), 1_000_000_000 + min * 60_000);
        assert_eq!([0, 5, 60, 47 * 60, 72 * 60].map(ago), ["Fetched just now", "Fetched 5 min ago", "Fetched 1 h ago", "Fetched 47 h ago", "Fetched 3 days ago"]);
        assert_eq!(cache_label(None, 5), "");
    }

    #[test]
    fn numbers_and_times_read_as_before() {
        assert_eq!([fmt_num(0), fmt_num(999), fmt_num(1775), fmt_num(171_875), fmt_num(-1_234_567)], ["0", "999", "1,775", "171,875", "-1,234,567"]);
        assert_eq!([countdown(0), countdown(245_000), countdown(63_720_000), countdown(93_780_000)], ["0:00", "4:05", "17h 42m", "1d 2h 3m"]);
        assert_eq!([clock(83.2), clock(f64::NAN), clock(-1.0), clock(600.9)], ["1:23", "0:00", "0:00", "10:00"]);
    }

    /// Every skin, collection and title name in the catalog, in the order Node's `localeCompare` put them
    /// (tools/record-reference.mjs).
    #[test]
    fn sorts_every_catalog_name_like_javascript() {
        let want: Vec<String> = serde_json::from_str(include_str!("../fixtures/locale-order.json")).unwrap();
        assert!(want.len() > 1500, "only {} names recorded", want.len());
        let wrong: Vec<_> = want.windows(2).filter(|w| locale_compare(&w[0], &w[1]) == Ordering::Greater).collect();
        assert!(wrong.is_empty(), "{} pairs out of order, e.g. {:?}", wrong.len(), &wrong[..wrong.len().min(8)]);
    }
}
