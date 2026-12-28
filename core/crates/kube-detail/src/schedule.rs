//! A CronJob's schedule, as its controller reads it: five fields, or `@hourly` and the like,
//! after an optional `TZ=`. And when it comes round next.

use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _, ZonedDateTime};
use serde_json::Value;

use crate::object::text;

/// Which numbers a field allows, a bit for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Field {
    allowed: u64,
    /// Written `*`.
    is_any: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    minutes: Field,
    hours: Field,
    days: Field,
    months: Field,
    /// 0 is Sunday.
    weekdays: Field,
    /// What stands in front of it: `TZ=`.
    zone: Option<String>,
}

/// What a CronJob says of when it runs next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    At {
        /// Milliseconds since 1970.
        at: i64,
        /// There: `2026-03-01 04:30`.
        said: String,
        zone: String,
        /// None is named: the controller's own counts, which is usually UTC.
        is_assumed: bool,
    },
    Suspended,
    /// The schedule as it is written.
    Unreadable(String),
    Never,
}

const MONTHS: [&str; 12] =
    ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
/// None that anybody wrote is longer.
const LONGEST: usize = 1_000;
const YEARS: i64 = 5;

impl Schedule {
    /// `None` for one that isn't read here: `@every`, or a mistake.
    pub fn read(written: &str) -> Option<Self> {
        if written.len() > LONGEST {
            return None;
        }
        let mut rest = written.trim();
        let mut zone = None;
        if let Some(named) = rest.strip_prefix("CRON_TZ=").or_else(|| rest.strip_prefix("TZ=")) {
            let (name, after) = named.split_once(' ')?;
            (zone, rest) = (Some(name.to_owned()), after.trim());
        }
        let fields = match &*rest.to_ascii_lowercase() {
            "@yearly" | "@annually" => "0 0 1 1 *",
            "@monthly" => "0 0 1 * *",
            "@weekly" => "0 0 * * 0",
            "@daily" | "@midnight" => "0 0 * * *",
            "@hourly" => "0 * * * *",
            _ => rest,
        };
        let fields: Vec<_> = fields.split_ascii_whitespace().collect();
        let [minutes, hours, days, months, weekdays] = fields[..] else { return None };
        let mut weekdays = field(weekdays, 0, 7, &DAYS, 0)?;
        // 7 is Sunday too.
        weekdays.allowed = (weekdays.allowed | weekdays.allowed >> 7) & 0x7f;
        Some(Self {
            minutes: field(minutes, 0, 59, &[], 0)?,
            hours: field(hours, 0, 23, &[], 0)?,
            days: field(days, 1, 31, &[], 0)?,
            months: field(months, 1, 12, &MONTHS, 1)?,
            weekdays,
            zone,
        })
    }

    fn is_day(&self, at: &ZonedDateTime) -> bool {
        let day = self.days.has(at.day());
        let weekday = self.weekdays.has(at.weekday().to_sunday_zero_offset());
        // Where both are given either will do.
        if self.days.is_any || self.weekdays.is_any { day && weekday } else { day || weekday }
    }

    /// The first minute after `now` that it names, within some years: the 30th of February
    /// never comes. An hour that the clocks leave out isn't one.
    pub fn next(&self, now: &ZonedDateTime) -> Option<ZonedDateTime> {
        let minute = |at: &ZonedDateTime| {
            let into = i64::from(at.second());
            at.timestamp().as_second().checked_sub(into)?.checked_add(60)
        };
        let zoned = |seconds: i64| {
            Some(Timestamp::from_second(seconds).ok()?.to_zoned_datetime(now.time_zone().clone()))
        };
        let mut at = zoned(minute(now)?)?;
        let last = now.checked_add(YEARS.years()).ok()?;
        while at <= last {
            let next = if !self.months.has(at.month()) {
                let first = at.first_of_month().ok()?;
                first.checked_add(1.month()).ok()?.start_of_day().ok()?
            } else if !self.is_day(&at) {
                at.tomorrow().ok()?.start_of_day().ok()?
            } else if !self.hours.has(at.hour()) {
                let left = 60 - i64::from(at.minute());
                zoned(at.timestamp().as_second() + left * 60)?
            } else if !self.minutes.has(at.minute()) {
                zoned(at.timestamp().as_second() + 60)?
            } else {
                return Some(at);
            };
            // Whatever a zone's clocks do, it ends.
            if next <= at {
                return None;
            }
            at = next;
        }
        None
    }
}

impl Field {
    fn has(self, number: i8) -> bool {
        u32::try_from(number).is_ok_and(|it| self.allowed >> it & 1 == 1)
    }
}

fn field(written: &str, low: u32, high: u32, names: &[&str], first: u32) -> Option<Field> {
    let number = |it: &str| {
        let named = || {
            let at = names.iter().position(|name| it.eq_ignore_ascii_case(name))?;
            Some(u32::try_from(at).ok()? + first)
        };
        it.parse::<u32>().ok().or_else(named)
    };
    let mut read = Field { allowed: 0, is_any: false };
    for part in written.split(',') {
        let (range, step) = match part.split_once('/') {
            None => (part, None),
            Some((range, step)) => (range, Some(step.parse::<u32>().ok().filter(|it| *it > 0)?)),
        };
        let (from, to) = if matches!(range, "*" | "?") {
            read.is_any |= step.unwrap_or(1) == 1;
            (low, high)
        } else if let Some((from, to)) = range.split_once('-') {
            (number(from)?, number(to)?)
        } else {
            let from = number(range)?;
            // `5/10` goes on to the end.
            (from, if step.is_some() { high } else { from })
        };
        if from < low || to > high || from > to {
            return None;
        }
        let steps = (from..=to).step_by(step.unwrap_or(1) as usize);
        read.allowed |= steps.fold(0, |all, it| all | 1 << it);
    }
    Some(read)
}

/// When `cron` runs next. `None` for a moment that is none.
pub(crate) fn next(cron: &Value, now: i64) -> Option<Next> {
    let spec = &cron["spec"];
    if spec["suspend"] == true {
        return Some(Next::Suspended);
    }
    let written = text(&spec["schedule"]).unwrap_or_default();
    let Some(schedule) = Schedule::read(written) else {
        return Some(Next::Unreadable(written.chars().take(100).collect()));
    };
    let named = text(&spec["timeZone"]).or(schedule.zone.as_deref());
    let named = named.and_then(|it| Some((it, TimeZone::get(it).ok()?)));
    let is_assumed = named.is_none();
    let (zone, clock) = named.unwrap_or(("UTC", TimeZone::UTC));
    let now = Timestamp::from_millisecond(now).ok()?.to_zoned_datetime(clock);
    Some(schedule.next(&now).map_or(Next::Never, |at| Next::At {
        at: at.timestamp().as_millisecond(),
        said: at.strftime("%Y-%m-%d %H:%M").to_string(),
        zone: zone.into(),
        is_assumed,
    }))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    fn said(schedule: &str, zone: Option<&str>, now: &str) -> String {
        let now = overterm_kube_rows::time::parse(now).unwrap();
        let cron = json!({ "spec": { "schedule": schedule, "timeZone": zone } });
        match next(&cron, now).unwrap() {
            Next::At { said, zone, .. } => format!("{said} {zone}"),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn a_schedule_comes_round_when_its_controller_says() {
        // A Thursday.
        let next = |schedule: &str| said(schedule, None, "2026-01-01T10:20:30Z");
        for (schedule, at) in [
            ("*/15 * * * *", "2026-01-01 10:30"),
            ("20 10 * * *", "2026-01-02 10:20"),
            ("@hourly", "2026-01-01 11:00"),
            ("@Weekly", "2026-01-04 00:00"),
            ("0 0 * * 7", "2026-01-04 00:00"),
            ("0 0 * * MON-fri", "2026-01-02 00:00"),
            ("0 0 29 feb ?", "2028-02-29 00:00"),
            ("5/20 3 * * *", "2026-01-02 03:05"),
            ("7,9-11 12 * * *", "2026-01-01 12:07"),
            // The 13th, or any Friday; every second day of a month that is a Friday.
            ("0 0 13 * 5", "2026-01-02 00:00"),
            ("0 0 * * 5", "2026-01-02 00:00"),
        ] {
            assert_eq!(next(schedule), format!("{at} UTC"), "{schedule}");
        }
        assert_eq!(next("0 0 30 2 *"), "Never");
        for bad in
            ["", "@every 5m", "* * * *", "60 * * * *", "5-1 * * * *", "*/0 * * * *", "TZ=UTC"]
        {
            assert_eq!(next(bad), format!("Unreadable({bad:?})"));
        }
    }

    #[test]
    fn it_runs_by_the_clock_of_its_zone() {
        let at = "2026-03-28T23:00:00Z";
        let berlin = Some("Europe/Berlin");
        assert_eq!(said("0 8 * * *", berlin, at), "2026-03-29 08:00 Europe/Berlin");
        assert_eq!(said("TZ=Asia/Tokyo 0 8 * * *", None, at), "2026-03-30 08:00 Asia/Tokyo");
        // That night the clocks went from two to three.
        assert_eq!(said("30 2 * * *", berlin, at), "2026-03-30 02:30 Europe/Berlin");
        // One that nobody knows is as good as none, and that is said.
        let cron = json!({ "spec": { "schedule": "0 8 * * *", "timeZone": "Nowhere/../x" } });
        let Some(Next::At { is_assumed, .. }) = next(&cron, 0) else { panic!() };
        assert!(is_assumed);
        assert_eq!(next(&json!({ "spec": { "suspend": true } }), 0), Some(Next::Suspended));
    }

    proptest! {
        #[test]
        fn no_schedule_is_too_strange(written in "[*?/,0-9a-z @=-]{0,40}", now: i64) {
            next(&json!({ "spec": { "schedule": written } }), now);
        }

        #[test]
        fn what_comes_next_is_later(
            fields in ("[0-9]|[1-5][0-9]", "[0-9]|1[0-9]", "[1-9]", "[1-9]", "[0-7]"),
            now in 0_i64..4_000_000_000_000,
        ) {
            let (minute, hour, day, month, weekday) = fields;
            let schedule = format!("{minute} {hour} {day} {month} {weekday}");
            let zone = "America/New_York";
            let cron = json!({ "spec": { "schedule": schedule, "timeZone": zone } });
            let Some(Next::At { at, .. }) = next(&cron, now) else { panic!() };
            prop_assert!(at > now);
        }
    }
}
