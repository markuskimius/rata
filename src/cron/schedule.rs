//! Job schedules: five-field cron entries and the `@` names.
//!
//! | Entry | Runs |
//! |---|---|
//! | `m h dom mon dow` | Standard five-field cron, in local time |
//! | `@hourly`, `@daily` (`@midnight`), `@weekly`, `@monthly`, `@yearly` (`@annually`) | `0 * * * *`, `0 0 * * *`, `0 0 * * 0`, `0 0 1 * *`, `0 0 1 1 *` |
//! | `@reboot` | When rata-cron starts |
//! | `@shutdown` | When rata-cron is told to stop |
//!
//! Cron fields follow Vixie cron: `*`, numbers, ranges (`1-5`), lists
//! (`1,15`), and steps (`*/15`, `0-30/10`). Months and weekdays also take
//! three-letter names, in any case; weekday `0` and `7` are both Sunday.
//! When both day-of-month and day-of-week are restricted (neither starts
//! with `*`), a day matches when **either** matches.

use std::fmt;

use jiff::civil::{Date, DateTime};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};

/// One `schedule` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    text: String,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Cron(Cron),
    Reboot,
    Shutdown,
}

/// What starts a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// A timed entry (cron fields or `@hourly` and the like).
    Timed,
    /// `@reboot`: rata-cron started.
    Reboot,
    /// `@shutdown`: rata-cron is stopping.
    Shutdown,
}

/// The five cron fields, as bit sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cron {
    minutes: u64,
    hours: u32,
    /// Bits 1 to 31.
    days: u32,
    /// Bits 1 to 12.
    months: u16,
    /// Bits 0 (Sunday) to 6.
    weekdays: u8,
    /// The day-of-month field starts with `*`.
    days_star: bool,
    /// The day-of-week field starts with `*`.
    weekdays_star: bool,
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

impl Entry {
    /// Parse one entry. The error says what is wrong, without the entry.
    pub fn parse(s: &str) -> Result<Entry, String> {
        let text = s.trim();
        let alias = |cron: &str| Cron::parse(cron).expect("built-in alias is valid");
        let kind = match text.to_ascii_lowercase().as_str() {
            "" => return Err("empty schedule entry".into()),
            "@reboot" => Kind::Reboot,
            "@shutdown" => Kind::Shutdown,
            "@hourly" => Kind::Cron(alias("0 * * * *")),
            "@daily" | "@midnight" => Kind::Cron(alias("0 0 * * *")),
            "@weekly" => Kind::Cron(alias("0 0 * * 0")),
            "@monthly" => Kind::Cron(alias("0 0 1 * *")),
            "@yearly" | "@annually" => Kind::Cron(alias("0 0 1 1 *")),
            other if other.starts_with('@') => {
                return Err(format!(
                    "unknown schedule '{text}' (expected @hourly, @daily, @midnight, @weekly, @monthly, @yearly, @annually, @reboot, or @shutdown)"
                ));
            }
            _ => Kind::Cron(Cron::parse(text)?),
        };
        if let Kind::Cron(c) = &kind
            && !c.can_match()
        {
            return Err(format!("schedule '{text}' never matches a real date"));
        }
        Ok(Entry {
            text: text.to_string(),
            kind,
        })
    }

    /// The entry as written (trimmed).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What kind of trigger this entry is.
    pub fn trigger(&self) -> Trigger {
        match self.kind {
            Kind::Cron(_) => Trigger::Timed,
            Kind::Reboot => Trigger::Reboot,
            Kind::Shutdown => Trigger::Shutdown,
        }
    }

    /// Whether a timed entry matches the local minute `dt` (seconds are
    /// ignored). `@reboot` and `@shutdown` never match.
    pub fn matches(&self, dt: DateTime) -> bool {
        match &self.kind {
            Kind::Cron(c) => c.matches(dt),
            _ => false,
        }
    }

    /// The first time after `after` that a timed entry runs, in `after`'s
    /// time zone. A time skipped by a daylight-saving change runs right
    /// after the change. `None` for `@reboot` and `@shutdown`, or if
    /// nothing matches within eight years.
    pub fn next_after(&self, after: &ZonedDateTime) -> Option<ZonedDateTime> {
        let Kind::Cron(c) = &self.kind else {
            return None;
        };
        let tz = after.time_zone().clone();
        let start = after.datetime();
        let first = start
            .date()
            .at(start.hour(), start.minute(), 0, 0)
            .checked_add(jiff::Span::new().minutes(1))
            .ok()?;
        let mut date = first.date();
        for _ in 0..(366 * 8) {
            if c.day_matches(date) {
                for h in 0..24i8 {
                    if c.hours & (1 << h) == 0 {
                        continue;
                    }
                    for m in 0..60i8 {
                        if c.minutes & (1 << m) == 0 {
                            continue;
                        }
                        let dt = date.at(h, m, 0, 0);
                        if dt < first {
                            continue;
                        }
                        if let Some(z) = resolve(&tz, dt)
                            && z.timestamp() > after.timestamp()
                        {
                            return Some(z);
                        }
                    }
                }
            }
            date = date.tomorrow().ok()?;
        }
        None
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// When a local time happens: the first time, when clocks go back; right
/// after the change, when it falls in a gap.
fn resolve(tz: &TimeZone, dt: DateTime) -> Option<ZonedDateTime> {
    let amb = tz.to_ambiguous_zoned_datetime(dt);
    match amb.offset() {
        AmbiguousOffset::Gap { .. } => {
            // Walk back to the last minute before the gap; the change is
            // one minute after it.
            let mut before = dt;
            for _ in 0..(24 * 60) {
                before = before.checked_sub(jiff::Span::new().minutes(1)).ok()?;
                let a = tz.to_ambiguous_zoned_datetime(before);
                if !matches!(a.offset(), AmbiguousOffset::Gap { .. }) {
                    let z = a.earlier().ok()?;
                    return z.checked_add(jiff::Span::new().minutes(1)).ok();
                }
            }
            None
        }
        _ => amb.earlier().ok(),
    }
}

impl Cron {
    fn parse(s: &str) -> Result<Cron, String> {
        let fields: Vec<&str> = s.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(format!(
                "'{s}' has {} field{}; a cron schedule has 5 (minute hour day-of-month month day-of-week)",
                fields.len(),
                if fields.len() == 1 { "" } else { "s" }
            ));
        }
        let minutes = field(fields[0], "minute", 0, 59, &[])?;
        let hours = field(fields[1], "hour", 0, 23, &[])? as u32;
        let days = field(fields[2], "day of month", 1, 31, &[])? as u32;
        let months = field(fields[3], "month", 1, 12, &MONTHS)? as u16;
        let mut weekdays = field(fields[4], "day of week", 0, 7, &WEEKDAYS)?;
        if weekdays & (1 << 7) != 0 {
            weekdays = (weekdays | 1) & 0x7f;
        }
        Ok(Cron {
            minutes,
            hours,
            days,
            months,
            weekdays: weekdays as u8,
            days_star: fields[2].starts_with('*'),
            weekdays_star: fields[4].starts_with('*'),
        })
    }

    fn matches(&self, dt: DateTime) -> bool {
        self.minutes & (1 << dt.minute()) != 0
            && self.hours & (1 << dt.hour()) != 0
            && self.day_matches(dt.date())
    }

    fn day_matches(&self, d: Date) -> bool {
        if self.months & (1 << d.month()) == 0 {
            return false;
        }
        let dom = self.days & (1 << d.day()) != 0;
        let dow = self.weekdays & (1 << d.weekday().to_sunday_zero_offset()) != 0;
        if self.days_star || self.weekdays_star {
            dom && dow
        } else {
            dom || dow
        }
    }

    /// Whether any real date matches. Only day-of-month and month together
    /// can rule every date out (`30 2`), when day-of-week does not add days.
    fn can_match(&self) -> bool {
        if !(self.days_star || self.weekdays_star) {
            return true;
        }
        if self.weekdays == 0 {
            return false;
        }
        const MAX_DAYS: [u32; 13] = [0, 31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        (1..=12).any(|m| {
            self.months & (1 << m) != 0 && (1..=MAX_DAYS[m]).any(|d| self.days & (1 << d) != 0)
        })
    }
}

/// Parse one cron field into a bit set of the values from `min` to `max`.
fn field(s: &str, what: &str, min: u32, max: u32, names: &[&str]) -> Result<u64, String> {
    let bad = |why: String| format!("{what} field '{s}': {why}");
    let value = |v: &str| -> Result<u32, String> {
        let n = match v.parse::<u32>() {
            Ok(n) => n,
            Err(_) => names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(v))
                .map(|i| i as u32 + if min == 1 { 1 } else { 0 })
                .ok_or_else(|| bad(format!("'{v}' is not a number{}", name_hint(names))))?,
        };
        if n < min || n > max {
            return Err(bad(format!("{n} is out of range ({min}-{max})")));
        }
        Ok(n)
    };
    let mut bits = 0u64;
    for part in s.split(',') {
        if part.is_empty() {
            return Err(bad("empty list item".into()));
        }
        let (range, step) = match part.split_once('/') {
            Some((r, st)) => {
                let n: u32 = st
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| bad(format!("step '{st}' is not a positive number")))?;
                (r, Some(n))
            }
            None => (part, None),
        };
        let (lo, hi) = if range == "*" {
            (min, max)
        } else if let Some((a, b)) = range.split_once('-') {
            let (a, b) = (value(a)?, value(b)?);
            if a > b {
                return Err(bad(format!("range {a}-{b} is backwards")));
            }
            (a, b)
        } else {
            let v = value(range)?;
            if step.is_some() {
                return Err(bad(format!(
                    "a step needs * or a range before it, such as */{0} or {v}-{max}/{0}",
                    step.unwrap_or(1)
                )));
            }
            (v, v)
        };
        let step = step.unwrap_or(1);
        let mut v = lo;
        while v <= hi {
            bits |= 1 << v;
            v += step;
        }
    }
    Ok(bits)
}

fn name_hint(names: &[&str]) -> String {
    match names.first() {
        Some(first) => format!(" or a name such as {first}"),
        None => String::new(),
    }
}

/// The local minutes the scheduler should run at a tick.
///
/// `last` is the previous tick: its instant and the latest local minute
/// handled so far. `now` is this tick. The rules:
///
/// * The first tick handles only its own minute.
/// * When at most [`CATCH_UP`] of real time has passed, every local minute
///   since the last one is handled. This covers a late tick, and the hour a
///   daylight-saving change skips (those entries run right after it).
/// * After a longer pause (downtime, sleep, a clock stepped forward), only
///   the current minute is handled: missed runs are never made up.
/// * A local minute that was already handled is not handled again (when
///   clocks go back), unless the clock moved back by more than
///   [`CLOCK_RESET`], which is a clock correction.
pub fn due_minutes(
    last: Option<(Timestamp, DateTime)>,
    now: Timestamp,
    local: DateTime,
) -> Vec<DateTime> {
    let local = minute_of(local);
    let Some((last_ts, last_local)) = last else {
        return vec![local];
    };
    if local <= last_local {
        let back = last_local.duration_since(local);
        return if back > jiff::SignedDuration::from_secs(CLOCK_RESET.as_secs() as i64) {
            vec![local]
        } else {
            Vec::new()
        };
    }
    let real = now.duration_since(last_ts);
    let civil = local.duration_since(last_local);
    let catch_up = jiff::SignedDuration::from_secs(CATCH_UP.as_secs() as i64);
    if real > catch_up || civil > jiff::SignedDuration::from_hours(3) {
        return vec![local];
    }
    let mut out = Vec::new();
    let mut m = last_local;
    while let Ok(next) = m.checked_add(jiff::Span::new().minutes(1)) {
        if next > local {
            break;
        }
        out.push(next);
        m = next;
    }
    out
}

/// How much real time may pass between ticks and still have every minute
/// in between handled.
pub const CATCH_UP: std::time::Duration = std::time::Duration::from_secs(180);

/// How far the local clock must move back to count as a correction rather
/// than a daylight-saving change.
pub const CLOCK_RESET: std::time::Duration = std::time::Duration::from_secs(3 * 3600);

/// `dt` with its seconds and below cut off.
pub fn minute_of(dt: DateTime) -> DateTime {
    dt.date().at(dt.hour(), dt.minute(), 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn e(s: &str) -> Entry {
        Entry::parse(s).unwrap_or_else(|err| panic!("{s}: {err}"))
    }

    fn err(s: &str) -> String {
        Entry::parse(s).unwrap_err()
    }

    #[test]
    fn fields_and_aliases() {
        let at = |y, mo, d, h, mi| date(y, mo, d).at(h, mi, 0, 0);
        assert!(e("15 3 * * *").matches(at(2026, 11, 28, 3, 15)));
        assert!(!e("15 3 * * *").matches(at(2026, 11, 28, 3, 16)));
        assert!(e("*/15 * * * *").matches(at(2026, 11, 28, 9, 45)));
        assert!(!e("*/15 * * * *").matches(at(2026, 11, 28, 9, 46)));
        assert!(e("0-30/10 9-17 * * mon-FRI").matches(at(2026, 11, 27, 17, 30)));
        assert!(!e("0-30/10 9-17 * * mon-fri").matches(at(2026, 11, 28, 9, 0))); // Saturday
        assert!(e("0 0 * * 7").matches(at(2026, 11, 29, 0, 0))); // Sunday
        assert!(e("0 0 * * 0").matches(at(2026, 11, 29, 0, 0)));
        assert!(e("0 8,20 * jan,Jul *").matches(at(2026, 7, 1, 20, 0)));
        assert!(e("@hourly").matches(at(2026, 11, 28, 5, 0)));
        assert!(e("@DAILY").matches(at(2026, 11, 28, 0, 0)));
        assert!(e("@midnight").matches(at(2026, 11, 28, 0, 0)));
        assert!(e("@weekly").matches(at(2026, 11, 29, 0, 0)));
        assert!(e("@monthly").matches(at(2026, 12, 1, 0, 0)));
        assert!(e("@yearly").matches(at(2027, 1, 1, 0, 0)));
        assert!(e("@annually").matches(at(2027, 1, 1, 0, 0)));
        assert_eq!(e("@reboot").trigger(), Trigger::Reboot);
        assert_eq!(e("@shutdown").trigger(), Trigger::Shutdown);
        assert!(!e("@reboot").matches(at(2026, 11, 28, 0, 0)));
        assert_eq!(e("  15 3 * * *  ").text(), "15 3 * * *");
    }

    #[test]
    fn day_of_month_or_day_of_week() {
        let at = |mo, d| date(2026, mo, d).at(0, 0, 0, 0);
        // Both restricted: either one matches (the 1st, or any Monday).
        let c = e("0 0 1 * mon");
        assert!(c.matches(at(12, 1))); // Tuesday the 1st
        assert!(c.matches(at(11, 30))); // a Monday
        assert!(!c.matches(at(12, 2)));
        // A star in either: both must match.
        let c = e("0 0 1-7 * */1");
        assert!(c.matches(at(12, 2)));
        assert!(!c.matches(at(12, 8)));
        let c = e("0 0 * * mon");
        assert!(!c.matches(at(12, 1)));
    }

    #[test]
    fn errors() {
        assert!(err("15 3 * *").contains("has 4 fields"));
        assert!(err("60 * * * *").contains("minute field '60': 60 is out of range (0-59)"));
        assert!(err("* * 0 * *").contains("out of range (1-31)"));
        assert!(err("* * * foo *").contains("'foo' is not a number or a name such as jan"));
        assert!(err("5-1 * * * *").contains("backwards"));
        assert!(err("*/0 * * * *").contains("step '0'"));
        assert!(err("5/10 * * * *").contains("a step needs * or a range"));
        assert!(err("1,,2 * * * *").contains("empty list item"));
        assert!(err("@often").contains("unknown schedule '@often'"));
        assert!(err("0 0 30 2 *").contains("never matches"));
        assert!(err("0 0 31 4,6 *").contains("never matches"));
        assert!(err("").contains("empty"));
        // Feb 29 exists in leap years; Feb 30 with a weekday adds days.
        e("0 0 29 2 *");
        e("0 0 30 2 mon");
    }

    #[test]
    fn next_after_simple_and_dst() {
        let tz = TimeZone::get("America/New_York").unwrap();
        let z = |y, mo, d, h, mi| {
            date(y, mo, d)
                .at(h, mi, 0, 0)
                .to_zoned_datetime(tz.clone())
                .unwrap()
        };
        let c = e("15 3 * * *");
        assert_eq!(
            c.next_after(&z(2026, 11, 28, 3, 15)).unwrap(),
            z(2026, 11, 29, 3, 15)
        );
        assert_eq!(
            c.next_after(&z(2026, 11, 28, 3, 14)).unwrap(),
            z(2026, 11, 28, 3, 15)
        );
        // 2027-03-14 02:30 does not exist in New York: it runs at 03:00.
        let gap = e("30 2 * * *").next_after(&z(2027, 3, 14, 0, 0)).unwrap();
        assert_eq!(gap.datetime(), date(2027, 3, 14).at(3, 0, 0, 0));
        // 2026-11-01 01:30 happens twice: the first one counts.
        let fold = e("30 1 * * *").next_after(&z(2026, 11, 1, 0, 0)).unwrap();
        assert_eq!(fold.datetime(), date(2026, 11, 1).at(1, 30, 0, 0));
        assert_eq!(fold.offset().seconds(), -4 * 3600);
        // Feb 29 is found years ahead; @reboot has no next time.
        assert_eq!(
            e("0 0 29 2 *").next_after(&z(2026, 11, 28, 0, 0)).unwrap(),
            z(2028, 2, 29, 0, 0)
        );
        assert!(e("@reboot").next_after(&z(2026, 11, 28, 0, 0)).is_none());
    }

    #[test]
    fn due_minutes_rules() {
        let ts = |s: i64| Timestamp::from_second(1_790_000_000 + s).unwrap();
        let at = |h, m| date(2026, 11, 28).at(h, m, 0, 0);
        // First tick: its own minute only (seconds cut off).
        assert_eq!(
            due_minutes(None, ts(0), date(2026, 11, 28).at(9, 0, 7, 0)),
            vec![at(9, 0)]
        );
        // The next minute.
        assert_eq!(
            due_minutes(Some((ts(0), at(9, 0))), ts(60), at(9, 1)),
            vec![at(9, 1)]
        );
        // A late tick: both minutes.
        assert_eq!(
            due_minutes(Some((ts(0), at(9, 0))), ts(120), at(9, 2)),
            vec![at(9, 1), at(9, 2)]
        );
        // Downtime: only now.
        assert_eq!(
            due_minutes(Some((ts(0), at(9, 0))), ts(3600), at(10, 0)),
            vec![at(10, 0)]
        );
        // Spring forward: one real minute, 61 local minutes.
        let due = due_minutes(Some((ts(0), at(1, 59))), ts(60), at(3, 0));
        assert_eq!(due.len(), 61);
        assert_eq!(due.first(), Some(&at(2, 0)));
        // Fall back: the repeated minutes are not handled again.
        assert!(due_minutes(Some((ts(0), at(1, 59))), ts(60), at(1, 0)).is_empty());
        // A big correction backwards starts over.
        assert_eq!(
            due_minutes(Some((ts(0), at(23, 0))), ts(60), at(9, 0)),
            vec![at(9, 0)]
        );
    }
}
