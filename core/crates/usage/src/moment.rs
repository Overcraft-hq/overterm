//! When something was, as the logs write it.

use std::time::SystemTime;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde_json::Value;

/// `2026-10-15T14:23:45.123Z`, with or without a fraction, in any zone. One
/// that names none is in UTC: the agents write no other.
pub(crate) fn moment(text: &str) -> Option<Timestamp> {
    let in_utc = || TimeZone::UTC.to_timestamp(text.parse::<DateTime>().ok()?).ok();
    text.parse().ok().or_else(in_utc)
}

/// A time as the agents' answers give it: written, or a number of seconds since
/// 1970, or of milliseconds.
pub(crate) fn given(value: &Value) -> Option<Timestamp> {
    if let Some(text) = value.as_str() {
        return moment(text);
    }
    let number = value.as_f64().filter(|&number| number > 0.0)?;
    let milliseconds = if number > 1e11 { number } else { number * 1000.0 };
    Timestamp::from_millisecond(milliseconds as i64).ok()
}

/// Whole seconds since 1970, which is all that a reply's time is asked for.
pub(crate) fn seconds(at: Timestamp) -> u32 {
    at.as_second().clamp(0, u32::MAX.into()) as u32
}

pub(crate) fn at(seconds: u32) -> Timestamp {
    Timestamp::from_second(seconds.into()).unwrap_or_default()
}

/// The time a disk gives, in the same.
pub(crate) fn of_disk(time: SystemTime) -> Option<Timestamp> {
    Timestamp::try_from(time).ok()
}

#[cfg(test)]
pub(crate) fn on_disk(at: Timestamp) -> SystemTime {
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(at.as_second() as u64)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_shape_that_the_logs_use() {
        let second = |text| moment(text).map(|at| at.as_second());
        assert_eq!(second("2026-10-15T11:10:00.812478+00:00"), Some(1_792_062_600));
        assert_eq!(second("2026-10-15T11:10:00Z"), Some(1_792_062_600));
        assert_eq!(second("2026-10-15T14:10:00+03:00"), Some(1_792_062_600));
        assert_eq!(second("2026-10-15T11:10:00"), Some(1_792_062_600));
        assert_eq!(second("2026-11-05T07:59:00+00:00"), Some(1_793_865_540));
        assert_eq!(second("yesterday"), None);
        assert_eq!(second("2026-13-45T11:10:00Z"), None);
        assert_eq!(second(""), None);
    }

    #[test]
    fn a_time_in_an_answer_is_written_or_counted() {
        let second = |value| given(&value).map(|at| at.as_second());
        assert_eq!(second(json!("2026-10-15T11:10:00Z")), Some(1_792_062_600));
        assert_eq!(second(json!(1_792_062_600)), Some(1_792_062_600));
        assert_eq!(second(json!(1_792_062_600_123.0)), Some(1_792_062_600));
        for nothing in [json!(null), json!(0), json!(-5), json!(1e300), json!("soon"), json!([])] {
            assert_eq!(second(nothing.clone()), None, "{nothing}");
        }
    }

    #[test]
    fn a_time_before_1970_is_no_later_one() {
        assert_eq!(seconds("1969-12-31T00:00:00Z".parse().unwrap()), 0);
        assert_eq!(at(1_792_062_600).to_string(), "2026-10-15T11:10:00Z");
    }
}
