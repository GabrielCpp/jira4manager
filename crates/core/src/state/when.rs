use std::fmt;
use std::sync::Arc;

use jira_api::{civil_from_days, parse_jira_day, parse_jira_time};
use serde_json::Number;

use crate::copy;
use crate::ports::Clock;

#[derive(Clone)]
pub struct Zone(Arc<dyn Fn(i64) -> i64 + Send + Sync>);

impl Zone {
    #[must_use]
    pub fn of(clock: Arc<dyn Clock>) -> Self {
        Self(Arc::new(move |unix| clock.offset_at(unix)))
    }

    #[must_use]
    pub fn fixed(offset: i64) -> Self {
        Self(Arc::new(move |_| offset))
    }

    #[must_use]
    pub fn offset_at(&self, unix: i64) -> i64 {
        (self.0)(unix)
    }

    fn local(&self, unix: i64) -> i64 {
        unix + self.offset_at(unix)
    }
}

impl Default for Zone {
    fn default() -> Self {
        Self::fixed(0)
    }
}

impl fmt::Debug for Zone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Zone")
    }
}

fn current_year(now: i64, zone: &Zone) -> i64 {
    civil_from_days(zone.local(now).div_euclid(86_400)).0
}

fn day_text(year: i64, month: i64, day: i64, now: i64, zone: &Zone) -> Option<String> {
    let name = copy::MONTHS.get(usize::try_from(month - 1).ok()?)?;
    if year == current_year(now, zone) {
        Some(format!("{name} {day}"))
    } else {
        Some(format!("{name} {day}, {year}"))
    }
}

#[must_use]
pub fn date_text(day: &str, now: i64, zone: &Zone) -> Option<String> {
    let (year, month, date) = parse_jira_day(day.trim())?;
    day_text(year, month, date, now, zone)
}

fn local_time(text: &str, zone: &Zone) -> Option<i64> {
    parse_jira_time(text.trim()).map(|instant| zone.local(instant))
}

fn local_day_text(local: i64, now: i64, zone: &Zone) -> Option<String> {
    let (year, month, day) = civil_from_days(local.div_euclid(86_400));
    day_text(year, month, day, now, zone)
}

#[must_use]
pub fn instant_day_text(text: &str, now: i64, zone: &Zone) -> Option<String> {
    local_day_text(local_time(text, zone)?, now, zone)
}

#[must_use]
pub fn sprint_dates(
    start: Option<&str>,
    end: Option<&str>,
    now: i64,
    zone: &Zone,
) -> Option<String> {
    Some(copy::date_range(
        &instant_day_text(start?, now, zone)?,
        &instant_day_text(end?, now, zone)?,
    ))
}

#[must_use]
pub fn date_time_text(text: &str, now: i64, zone: &Zone) -> Option<String> {
    let local = local_time(text, zone)?;
    let seconds = local.rem_euclid(86_400);
    let date = local_day_text(local, now, zone)?;
    Some(format!(
        "{date}, {:02}:{:02}",
        seconds / 3_600,
        seconds % 3_600 / 60
    ))
}

#[must_use]
pub fn number_text(number: &Number) -> String {
    if let Some(whole) = number.as_i64() {
        return whole.to_string();
    }
    match number.as_f64() {
        Some(value) if value.fract() == 0.0 && value.abs() < 1e15 => format!("{value:.0}"),
        Some(value) => value.to_string(),
        None => number.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_790_000_000;

    fn n(text: &str) -> Number {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_day_reads_without_its_year_in_the_current_year_and_with_it_otherwise() {
        let zone = Zone::default();

        assert_eq!(
            date_text("2026-11-27", NOW, &zone).as_deref(),
            Some("Nov 27")
        );
        assert_eq!(
            date_text("2025-11-27", NOW, &zone).as_deref(),
            Some("Nov 27, 2025")
        );
        assert_eq!(
            date_text("2026-01-01", NOW, &zone).as_deref(),
            Some("Jan 1")
        );
        assert_eq!(date_text("not a day", NOW, &zone), None);
        assert_eq!(date_text("2026-13-01", NOW, &zone), None);
    }

    #[test]
    fn the_current_year_is_the_year_in_the_managers_zone() {
        let new_year_utc = jira_api::days_from_civil(2027, 1, 1) * 86_400 + 600;

        assert_eq!(
            date_text("2027-01-01", new_year_utc, &Zone::default()).as_deref(),
            Some("Jan 1")
        );
        assert_eq!(
            date_text("2027-01-01", new_year_utc, &Zone::fixed(-3_600)).as_deref(),
            Some("Jan 1, 2027")
        );
    }

    #[test]
    fn a_date_time_reads_in_the_managers_zone() {
        let at = |text: &str, offset: i64| date_time_text(text, NOW, &Zone::fixed(offset));

        assert_eq!(
            at("2026-11-27T14:30:00.000+0000", 0).as_deref(),
            Some("Nov 27, 14:30")
        );
        assert_eq!(
            at("2025-11-27T14:30:00.000+0000", 0).as_deref(),
            Some("Nov 27, 2025, 14:30")
        );
        assert_eq!(
            at("2026-11-26T23:30:00.000+0000", 7_200).as_deref(),
            Some("Nov 27, 01:30")
        );
        assert_eq!(
            at("2026-11-27T01:30:00.000+0000", -7_200).as_deref(),
            Some("Nov 26, 23:30")
        );
        assert_eq!(
            at("2026-11-27T14:30:00.000-0500", 0).as_deref(),
            Some("Nov 27, 19:30")
        );
        assert_eq!(at("yesterday", 0), None);
    }

    #[test]
    fn the_offset_follows_the_instant_around_a_change() {
        let before = parse_jira_time("2026-03-08T06:00:00.000+0000").unwrap();
        let after = parse_jira_time("2026-03-08T08:00:00.000+0000").unwrap();
        let zone = Zone(Arc::new(move |unix| {
            if unix < after - 3_600 {
                -18_000
            } else {
                -14_400
            }
        }));

        assert!(before < after);
        assert_eq!(
            date_time_text("2026-03-08T06:00:00.000+0000", NOW, &zone).as_deref(),
            Some("Mar 8, 01:00")
        );
        assert_eq!(
            date_time_text("2026-03-08T08:00:00.000+0000", NOW, &zone).as_deref(),
            Some("Mar 8, 04:00")
        );
    }

    #[test]
    fn sprint_dates_read_both_days_in_the_managers_zone_or_nothing() {
        let dates = |start: &str, end: &str, offset: i64| {
            sprint_dates(Some(start), Some(end), NOW, &Zone::fixed(offset))
        };
        let start = "2026-11-17T09:00:00.000Z";
        let end = "2026-11-28T09:00:00.000Z";

        assert_eq!(dates(start, end, 0).as_deref(), Some("Nov 17 to Nov 28"));
        assert_eq!(
            dates(start, end, -36_000).as_deref(),
            Some("Nov 16 to Nov 27")
        );
        assert_eq!(
            dates(
                "2026-12-28T09:00:00.000+0000",
                "2027-01-08T09:00:00.000+0000",
                0
            )
            .as_deref(),
            Some("Dec 28 to Jan 8, 2027")
        );
        assert_eq!(dates("soon", end, 0), None);
        assert_eq!(dates(start, "", 0), None);
        for (start, end) in [(None, Some(end)), (Some(start), None), (None, None)] {
            assert_eq!(sprint_dates(start, end, NOW, &Zone::default()), None);
        }
    }

    #[test]
    fn a_number_reads_in_its_shortest_decimal_form() {
        for (text, shown) in [
            ("5", "5"),
            ("5.0", "5"),
            ("2.50", "2.5"),
            ("0", "0"),
            ("-7", "-7"),
            ("1000000", "1000000"),
            ("0.1", "0.1"),
        ] {
            assert_eq!(number_text(&n(text)), shown, "{text}");
        }
    }
}
