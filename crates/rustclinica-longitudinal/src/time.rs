//! Observation times: numbers in a unit, or ISO 8601 date-times, as hours.

use serde::{Deserialize, Serialize};

/// The unit of a numeric time column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeUnit {
    Minutes,
    #[default]
    Hours,
    Days,
}

impl TimeUnit {
    pub fn hours(self, v: f64) -> f64 {
        match self {
            TimeUnit::Minutes => v / 60.0,
            TimeUnit::Hours => v,
            TimeUnit::Days => v * 24.0,
        }
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse `YYYY-MM-DD`, `YYYY-MM-DD HH:MM`, `YYYY-MM-DDTHH:MM:SS` (optionally with fractional
/// seconds and a `Z` or `±HH:MM` offset) as hours since 1970-01-01 00:00 UTC. Times without an
/// offset are taken as written (local clock time); only differences between them are used.
pub fn parse_datetime_hours(s: &str) -> Option<f64> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let mut hours = days_from_civil(y, mo, d) as f64 * 24.0;
    let rest = &s[10..];
    if rest.is_empty() {
        return Some(hours);
    }
    let rest = rest.strip_prefix(['T', ' '])?;
    // Split off a time-zone suffix.
    let (clock, offset_h) = if let Some(c) = rest.strip_suffix('Z') {
        (c, 0.0)
    } else if let Some(i) = rest.rfind(['+', '-']).filter(|&i| i >= 5) {
        let (c, z) = rest.split_at(i);
        let sign = if z.starts_with('-') { -1.0 } else { 1.0 };
        let z = &z[1..];
        let (zh, zm) = z
            .split_once(':')
            .unwrap_or((z.get(0..2)?, z.get(2..).unwrap_or("0")));
        let zm = if zm.is_empty() { "0" } else { zm };
        (
            c,
            sign * (zh.parse::<f64>().ok()? + zm.parse::<f64>().ok()? / 60.0),
        )
    } else {
        (rest, 0.0)
    };
    let mut it = clock.split(':');
    let h: f64 = it.next()?.parse().ok()?;
    let m: f64 = it.next().map_or(Some(0.0), |x| x.parse().ok())?;
    let sec: f64 = it.next().map_or(Some(0.0), |x| x.parse().ok())?;
    if !(0.0..24.0).contains(&h) || !(0.0..60.0).contains(&m) || !(0.0..61.0).contains(&sec) {
        return None;
    }
    hours += h + m / 60.0 + sec / 3600.0 - offset_h;
    Some(hours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso_dates_and_times() {
        assert_eq!(parse_datetime_hours("1970-01-01"), Some(0.0));
        assert_eq!(parse_datetime_hours("1970-01-02T06:30"), Some(30.5));
        // 2000-03-01 is 11,017 days after the epoch (a leap-year February before it).
        assert_eq!(
            parse_datetime_hours("2000-03-01 00:00:00"),
            Some(11_017.0 * 24.0)
        );
        let a = parse_datetime_hours("2026-12-31T23:00:00Z").unwrap();
        let b = parse_datetime_hours("2027-01-01T01:00:00+01:00").unwrap();
        assert!((b - a - 1.0).abs() < 1e-9);
        assert_eq!(parse_datetime_hours("2026-13-01"), None);
        assert_eq!(parse_datetime_hours("12.5"), None);
        assert_eq!(TimeUnit::Minutes.hours(90.0), 1.5);
    }
}
