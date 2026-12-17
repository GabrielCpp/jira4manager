#[must_use]
pub const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[must_use]
pub const fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[must_use]
pub fn format_jira_time(unix: i64) -> String {
    let (year, month, day) = civil_from_days(unix.div_euclid(86_400));
    let rest = unix.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000+0000",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

fn digits(text: &str) -> Option<i64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[must_use]
pub fn parse_jira_day(text: &str) -> Option<(i64, i64, i64)> {
    let mut parts = text.split('-');
    let year = digits(parts.next()?)?;
    let month = digits(parts.next()?)?;
    let day = digits(parts.next()?)?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

fn split_offset(rest: &str) -> Option<(&str, i64)> {
    let sign_at = rest.rfind(['+', '-'])?;
    let (clock, zone) = rest.split_at(sign_at);
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let zone: String = zone[1..].chars().filter(|c| *c != ':').collect();
    if zone.len() != 4 {
        return None;
    }
    let offset = digits(&zone[..2])? * 3_600 + digits(&zone[2..])? * 60;
    Some((clock, sign * offset))
}

#[must_use]
pub fn parse_jira_time(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once('T')?;
    let (year, month, day) = parse_jira_day(date)?;
    let (clock, offset) = match rest.strip_suffix('Z') {
        Some(clock) => (clock, 0),
        None => split_offset(rest)?,
    };
    let clock = clock.split_once('.').map_or(clock, |(whole, _)| whole);
    let mut parts = clock.split(':');
    let hour = digits(parts.next()?)?;
    let minute = digits(parts.next()?)?;
    let second = digits(parts.next()?)?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second - offset)
}

#[must_use]
pub fn parse_jira_millis(text: &str) -> Option<i64> {
    let seconds = parse_jira_time(text)?;
    let fraction = text.split_once('.').map_or("", |(_, fraction)| fraction);
    let millis: String = fraction
        .chars()
        .take_while(char::is_ascii_digit)
        .chain("000".chars())
        .take(3)
        .collect();
    Some(seconds * 1_000 + digits(&millis)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_keeps_its_milliseconds() {
        let second = parse_jira_millis("2026-11-19T09:00:11+0000").unwrap();
        for (written, millis) in [(".5", 500), (".05", 50), (".123", 123), (".1234", 123)] {
            let text = format!("2026-11-19T10:00:11{written}+0100");
            assert_eq!(parse_jira_millis(&text), Some(second + millis), "{text}");
        }
        assert_eq!(parse_jira_millis("soon"), None);
    }

    #[test]
    fn the_epoch_day_is_zero() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }

    #[test]
    fn civil_dates_round_trip_through_days() {
        for days in [-1, 0, 59, 60, 365, 20_411, 20_500] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn a_zero_offset_stamp_reads_as_utc() {
        let at = days_from_civil(2026, 11, 19) * 86_400 + 9 * 3_600;
        assert_eq!(parse_jira_time("2026-11-19T09:00:00.000+0000"), Some(at));
    }

    #[test]
    fn an_offset_moves_the_stamp_back_to_utc() {
        let utc = parse_jira_time("2026-11-19T09:00:00.000+0000");
        assert_eq!(
            parse_jira_time("2026-11-19T11:00:00.000+0200"),
            utc,
            "east of utc"
        );
        assert_eq!(
            parse_jira_time("2026-11-19T04:00:00.000-0500"),
            utc,
            "west of utc"
        );
        assert_eq!(parse_jira_time("2026-11-19T11:00:00+02:00"), utc);
    }

    #[test]
    fn a_z_stamp_reads_as_utc() {
        assert_eq!(
            parse_jira_time("2026-11-19T09:00:00.000Z"),
            parse_jira_time("2026-11-19T09:00:00.000+0000")
        );
        assert_eq!(parse_jira_time("2026-11-19Z"), None);
    }

    #[test]
    fn text_that_is_not_a_stamp_reads_as_none() {
        for text in [
            "",
            "yesterday",
            "2026-11-19",
            "2026-13-19T09:00:00.000+0000",
        ] {
            assert_eq!(parse_jira_time(text), None, "{text:?}");
        }
    }
}

#[cfg(test)]
mod format_tests {
    use super::{format_jira_time, parse_jira_time};

    #[test]
    fn a_formatted_time_parses_back_to_the_same_second() {
        for unix in [0, 86_399, 1_795_000_000, 1_795_012_345] {
            assert_eq!(parse_jira_time(&format_jira_time(unix)), Some(unix));
        }
    }
}
