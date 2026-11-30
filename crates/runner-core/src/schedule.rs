//! Minimal 5-field cron matching for standing-crew schedules (KIRO-02).
//!
//! Standard shape `minute hour dom month dow` with `*`, `*/n`, lists,
//! ranges, `a-b/n`, and 3-letter month/dow names (`JAN`, `MON`, …; Sunday is
//! 0 or 7). Day matching follows the standard rule: when both dom and dow
//! are restricted they OR, otherwise both must match.
//!
//! Deliberately NOT supported: seconds, years, `@` shorthands, `L`/`W`/`#`,
//! named timezones (UTC and system local only — there is no tz database
//! bundled; IANA names fail closed with a clear error). Anything fancier
//! belongs in a real cron crate once the offline constraint lifts.

use chrono::{DateTime, Datelike, Timelike, Utc};

/// One parsed cron field: the set of matching values.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Field {
    values: Vec<u32>,
    /// True when the field text was exactly `*` (matters for dom/dow OR).
    star: bool,
}

impl Field {
    fn contains(&self, value: u32) -> bool {
        self.values.contains(&value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    minute: Field,
    hour: Field,
    dom: Field,
    month: Field,
    dow: Field,
}

fn parse_field(
    text: &str,
    min: u32,
    max: u32,
    names: Option<&[(&str, u32)]>,
) -> Result<Field, String> {
    let star = text.trim() == "*";
    let mut values = Vec::new();
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => {
                let step: u32 = step.parse().map_err(|_| format!("bad step in {part:?}"))?;
                if step == 0 {
                    return Err(format!("zero step in {part:?}"));
                }
                (range, step)
            }
            None => (part, 1),
        };
        let (lo, hi) = if range == "*" {
            (min, max)
        } else if let Some(dash) = range.split_once('-') {
            (
                parse_value(dash.0, names).ok_or_else(|| format!("bad value in {part:?}"))?,
                parse_value(dash.1, names).ok_or_else(|| format!("bad value in {part:?}"))?,
            )
        } else {
            let value =
                parse_value(range, names).ok_or_else(|| format!("bad value in {part:?}"))?;
            (value, value)
        };
        if lo < min || hi > max || lo > hi {
            return Err(format!("out of range in {part:?}"));
        }
        // Steps anchor at the range start: `2-10/3` is 2,5,8 and `*/15`
        // is 0,15,30,45. Walk from lo; overflow is impossible (fields top
        // out in the low hundreds, far from u32::MAX).
        let mut value = lo;
        while value <= hi {
            if !values.contains(&value) {
                values.push(value);
            }
            value += step;
        }
    }
    if values.is_empty() {
        return Err(format!("empty field {text:?}"));
    }
    values.sort_unstable();
    Ok(Field { values, star })
}

fn parse_value(text: &str, names: Option<&[(&str, u32)]>) -> Option<u32> {
    if let Some(names) = names {
        let upper = text.to_ascii_uppercase();
        for (name, value) in names {
            if *name == upper {
                // Sunday may be written 7; normalize to 0.
                return Some(if *value == 7 { 0 } else { *value });
            }
        }
    }
    text.parse::<u32>().ok()
}

const MONTHS: &[(&str, u32)] = &[
    ("JAN", 1),
    ("FEB", 2),
    ("MAR", 3),
    ("APR", 4),
    ("MAY", 5),
    ("JUN", 6),
    ("JUL", 7),
    ("AUG", 8),
    ("SEP", 9),
    ("OCT", 10),
    ("NOV", 11),
    ("DEC", 12),
];

const DOWS: &[(&str, u32)] = &[
    ("SUN", 0),
    ("MON", 1),
    ("TUE", 2),
    ("WED", 3),
    ("THU", 4),
    ("FRI", 5),
    ("SAT", 6),
];

/// Parse a 5-field cron expression. Errors name the offending field.
pub fn parse_cron(expr: &str) -> Result<Cron, String> {
    let fields: Vec<&str> = expr.split_ascii_whitespace().collect();
    if fields.len() != 5 {
        return Err(format!(
            "cron needs 5 fields (minute hour dom month dow), got {} in {expr:?}",
            fields.len()
        ));
    }
    Ok(Cron {
        minute: parse_field(fields[0], 0, 59, None).map_err(|e| format!("minute: {e}"))?,
        hour: parse_field(fields[1], 0, 23, None).map_err(|e| format!("hour: {e}"))?,
        dom: parse_field(fields[2], 1, 31, None).map_err(|e| format!("dom: {e}"))?,
        month: parse_field(fields[3], 1, 12, Some(MONTHS)).map_err(|e| format!("month: {e}"))?,
        dow: parse_field(fields[4], 0, 7, Some(DOWS)).map_err(|e| format!("dow: {e}"))?,
    })
}

impl Cron {
    /// True when the cron fires in the wall-clock minute `dt` describes.
    /// `dt` is already in the schedule's timezone; day-of-week follows
    /// chrono (`Monday = 0`).
    pub fn matches_minute(&self, dt: &chrono::NaiveDateTime) -> bool {
        if !self.minute.contains(dt.minute()) {
            return false;
        }
        if !self.hour.contains(dt.hour()) {
            return false;
        }
        if !self.month.contains(dt.month()) {
            return false;
        }
        let dom_match = self.dom.contains(dt.day());
        // chrono Monday=0..Sunday=6; cron Sunday=0..Saturday=6.
        let dow = dt.weekday().number_from_monday() % 7;
        let dow_match = self.dow.contains(dow);
        if self.dom.star && self.dow.star {
            return true;
        }
        if self.dom.star {
            return dow_match;
        }
        if self.dow.star {
            return dom_match;
        }
        dom_match || dow_match
    }
}

/// Schedule timezones. UTC or system local only — see module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleZone {
    Utc,
    Local,
}

/// Parse a schedule timezone: `UTC` (also `Z`, case-insensitive) or
/// `local` (the daemon host's timezone). Anything else is rejected so a
/// misspelled IANA name fails closed instead of silently firing in UTC.
pub fn parse_zone(text: &str) -> Result<ScheduleZone, String> {
    let upper = text.trim().to_ascii_uppercase();
    if upper == "UTC" || upper == "Z" {
        Ok(ScheduleZone::Utc)
    } else if upper == "LOCAL" {
        Ok(ScheduleZone::Local)
    } else {
        Err(format!(
            "unknown timezone {text:?}: use UTC or local (IANA names need a tz database)"
        ))
    }
}

/// Wall-clock minute containing `now`, in the schedule's timezone,
/// truncated to the minute. Infallible: every instant exists somewhere.
pub fn wall_minute(now: DateTime<Utc>, zone: ScheduleZone) -> chrono::NaiveDateTime {
    match zone {
        ScheduleZone::Utc => now
            .date_naive()
            .and_hms_opt(now.hour(), now.minute(), 0)
            .expect("UTC wall minute always builds"),
        ScheduleZone::Local => {
            let local = now.with_timezone(&chrono::Local);
            local
                .date_naive()
                .and_hms_opt(local.hour(), local.minute(), 0)
                .expect("local wall minute always builds")
        }
    }
}

/// Resolve a wall-clock minute back to a UTC instant. `None` when the
/// wall time is ambiguous or nonexistent (DST transitions) — the caller
/// skips the tick rather than firing on a guess.
pub fn resolve_wall(wall: chrono::NaiveDateTime, zone: ScheduleZone) -> Option<DateTime<Utc>> {
    match zone {
        ScheduleZone::Utc => Some(DateTime::<Utc>::from_naive_utc_and_offset(wall, Utc)),
        ScheduleZone::Local => {
            use chrono::{Local, TimeZone};
            match Local.from_local_datetime(&wall) {
                chrono::LocalResult::Single(dt) => Some(dt.to_utc()),
                _ => None,
            }
        }
    }
}

/// Start of the wall-clock minute containing `now`, as a UTC instant, in
/// the schedule's timezone. See [`resolve_wall`] for the `None` case.
pub fn minute_start(now: DateTime<Utc>, zone: ScheduleZone) -> Option<DateTime<Utc>> {
    resolve_wall(wall_minute(now, zone), zone)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(y, mo, d)
            .unwrap()
            .and_hms_opt(h, mi, 0)
            .unwrap()
    }

    #[test]
    fn every_minute_matches_everything() {
        let cron = parse_cron("* * * * *").unwrap();
        assert!(cron.matches_minute(&naive(2026, 11, 28, 3, 7)));
    }

    #[test]
    fn steps_lists_and_ranges() {
        let cron = parse_cron("*/30 9-17 * * MON-FRI").unwrap();
        assert!(cron.matches_minute(&naive(2026, 11, 27, 9, 30))); // Friday
        assert!(!cron.matches_minute(&naive(2026, 11, 27, 9, 15)));
        assert!(!cron.matches_minute(&naive(2026, 11, 27, 18, 30)));
        assert!(!cron.matches_minute(&naive(2026, 11, 28, 9, 30))); // Saturday
        assert!(!cron.matches_minute(&naive(2026, 11, 29, 9, 30))); // Sunday
    }

    #[test]
    fn dom_and_dow_or_when_both_restricted() {
        // Fires on the 1st of the month OR on Mondays at midnight.
        let cron = parse_cron("0 0 1 * MON").unwrap();
        assert!(cron.matches_minute(&naive(2026, 11, 30, 0, 0))); // Monday, not the 1st
        assert!(cron.matches_minute(&naive(2026, 12, 1, 0, 0))); // 1st, a Tuesday
        assert!(!cron.matches_minute(&naive(2026, 11, 27, 0, 0))); // Friday, not the 1st
    }

    #[test]
    fn steps_anchor_at_the_range_start() {
        // 2,5,8 — not 3,6,9.
        let cron = parse_cron("2-10/3 * * * *").unwrap();
        assert!(cron.matches_minute(&naive(2026, 11, 28, 0, 2)));
        assert!(cron.matches_minute(&naive(2026, 11, 28, 0, 5)));
        assert!(cron.matches_minute(&naive(2026, 11, 28, 0, 8)));
        assert!(!cron.matches_minute(&naive(2026, 11, 28, 0, 3)));
        assert!(!cron.matches_minute(&naive(2026, 11, 28, 0, 11)));
    }

    #[test]
    fn feb_30_never_matches() {
        let cron = parse_cron("0 0 30 2 *").unwrap();
        assert!(!cron.matches_minute(&naive(2026, 2, 27, 0, 0)));
        assert!(!cron.matches_minute(&naive(2026, 2, 28, 0, 0)));
    }

    #[test]
    fn month_and_dow_names_parse() {
        let cron = parse_cron("0 0 * JAN MON").unwrap();
        assert!(cron.matches_minute(&naive(2026, 1, 5, 0, 0))); // a Monday in January
        assert!(!cron.matches_minute(&naive(2026, 2, 2, 0, 0))); // a Monday in February
    }

    #[test]
    fn bad_expressions_fail_with_field() {
        assert!(parse_cron("* * * *").is_err());
        assert!(parse_cron("* * * * * *").is_err());
        assert!(parse_cron("*/0 * * * *").is_err());
        assert!(parse_cron("61 * * * *").is_err());
        assert!(parse_cron("* * * * FUNDAY").is_err());
        assert!(parse_cron("* * 0 * *").is_err());
    }

    #[test]
    fn zones_accept_utc_and_local_only() {
        assert_eq!(parse_zone("UTC").unwrap(), ScheduleZone::Utc);
        assert_eq!(parse_zone("utc").unwrap(), ScheduleZone::Utc);
        assert_eq!(parse_zone("Z").unwrap(), ScheduleZone::Utc);
        assert_eq!(parse_zone("local").unwrap(), ScheduleZone::Local);
        assert!(parse_zone("America/New_York").is_err());
        assert!(parse_zone("").is_err());
    }

    #[test]
    fn utc_minute_start_truncates() {
        let now = DateTime::<Utc>::from_naive_utc_and_offset(naive(2026, 11, 28, 3, 7), Utc)
            .checked_add_signed(chrono::Duration::seconds(42))
            .unwrap();
        let start = minute_start(now, ScheduleZone::Utc).unwrap();
        assert_eq!(
            start,
            DateTime::<Utc>::from_naive_utc_and_offset(naive(2026, 11, 28, 3, 7), Utc)
        );
    }
}
