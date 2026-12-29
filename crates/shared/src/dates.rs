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

/// "2026-01-02T03:04:05.678Z" in milliseconds since 1970. Only UTC, which is all Riot and valorant-api.com send.
pub fn parse_time(s: &str) -> Option<i64> {
    let (date, clock) = s.trim().strip_suffix('Z')?.split_once('T')?;
    let mut d = date.splitn(3, '-').map(|n| n.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (clock, part) = clock.split_once('.').unwrap_or((clock, "0"));
    let mut c = clock.splitn(3, ':').map(|n| n.parse::<i64>().ok());
    let (h, min, sec) = (c.next()??, c.next()??, c.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || h > 24 || min > 59 || sec > 60 {
        return None;
    }
    let ms: i64 = format!("{part:0<3}").get(..3)?.parse().ok()?;
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + day - 1 - 719_468;
    Some((((days * 24 + h) * 60 + min) * 60 + sec) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_and_junk_is_not() {
        assert_eq!([parse_time("1970-01-01T00:00:00Z"), parse_time("2026-12-29T15:11:02.25Z")], [Some(0), Some(1_798_557_062_250)]);
        assert_eq!([parse_time(""), parse_time("2026-13-01T00:00:00Z"), parse_time("soon")], [None; 3]);
    }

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
