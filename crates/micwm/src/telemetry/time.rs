//! UTC timestamps as Aptabase and `telemetry.json` write them: `2026-12-16T09:30:00Z`.
//!
//! The calendar arithmetic is Howard Hinnant's `days_from_civil` and
//! `civil_from_days`, valid for every date from 1970 on.

/// Seconds in a day.
pub const DAY: u64 = 86_400;

/// The last second this module writes: 9999-12-31T23:59:59Z.
const LAST: u64 = 253_402_300_799;

/// The date of a day counted from 1970-01-01.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The day, counted from 1970-01-01, of a date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A Unix time as `yyyy-MM-ddTHH:mm:ssZ`. Times past the year 9999 are written as its
/// last second.
#[must_use]
pub fn utc(unix: u64) -> String {
    let unix = i64::try_from(unix.min(LAST)).unwrap_or_default();
    let (days, rest) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    let (year, month, day) = civil(days);
    let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// The Unix time of a timestamp [`utc`] wrote; `None` for anything else.
#[must_use]
pub fn parse(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.len() != 20 {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> {
        let digits = text.get(from..to)?;
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if year < 1970 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let unix = u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()?;
    // Separators, and days past the end of the month, fail the round trip.
    (utc(unix) == text).then_some(unix)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc(1_797_412_245), "2026-12-16T09:10:45Z");
        assert_eq!(utc(u64::MAX), "9999-12-31T23:59:59Z");
        assert_eq!(parse("2026-12-16T09:10:45Z"), Some(1_797_412_245));
    }

    #[test]
    fn anything_else_is_rejected() {
        for text in [
            "",
            "2026-12-16 09:10:45Z",
            "2026-12-16T09:10:45",
            "2026-02-30T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "1969-12-31T23:59:59Z",
            "2026-12-16T24:00:00Z",
            "2026-12-16T09:60:00Z",
            "2026-12-16T09:10:61Z",
            "+026-12-16T09:10:45Z",
            "2026-12-16T09:10:45+0",
            "２026-12-16T09:10:4Z",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    proptest! {
        #[test]
        fn every_time_round_trips(unix in 0..=LAST) {
            prop_assert_eq!(parse(&utc(unix)), Some(unix));
        }

        #[test]
        fn parsing_never_panics(text in "\\PC{0,24}") {
            let _ = parse(&text);
        }
    }
}
