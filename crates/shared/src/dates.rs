//! UTC dates from millisecond timestamps (`utcDate`, `shopDateKey`, `nextFetchAt` in `shared/storeArchive.ts`).

const DAY_MS: i64 = 86_400_000;

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian (Howard Hinnant's `civil_from_days`).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

/// YYYY-MM-DD in UTC.
pub fn utc_date(t: i64) -> String {
    let (y, m, d) = civil_from_days(t.div_euclid(DAY_MS));
    format!("{y:04}-{m:02}-{d:02}")
}

/// The shop's rotation date from when it ends: the UTC date at the middle of its 24 h window, so it never depends on
/// the PC's time zone or daylight saving.
pub fn shop_date_key(ends_at: i64) -> String {
    utc_date(ends_at - DAY_MS / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_known_dates() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(-1), "1969-12-31");
        assert_eq!(utc_date(951_782_400_000), "2000-02-29");
        assert_eq!(utc_date(1_795_867_200_000), "2026-11-28");
        // Ends at noon on the 28th, or at midnight after it: both are the 28th's shop.
        assert_eq!(shop_date_key(1_795_867_200_000), "2026-11-28");
        assert_eq!(shop_date_key(1_795_867_200_000 + DAY_MS / 2), "2026-11-28");
    }
}
