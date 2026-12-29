//! `renderer/src/lib/format.ts`, plus `localeCompare`.

use std::cmp::Ordering;
use unicode_normalization::UnicodeNormalization;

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
    let keys = |s: &str| -> (Vec<(u8, u32)>, Vec<u32>, Vec<bool>) {
        let (mut primary, mut accents, mut upper) = (Vec::new(), Vec::new(), Vec::new());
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
        (primary, accents, upper)
    };
    keys(a).cmp(&keys(b))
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
