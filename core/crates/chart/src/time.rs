//! Moments as a person says them, where they are.

/// What the clocks on the wall are ahead of UTC, in seconds, at a moment.
#[derive(Clone, Copy)]
pub struct Zone(pub fn(i64) -> i32);

impl std::fmt::Debug for Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Zone")
    }
}

const DAY: i64 = 86_400;

impl Zone {
    pub const UTC: Self = Self(|_| 0);

    /// Seconds ahead of UTC.
    pub(crate) fn ahead(self, at: i64) -> i64 {
        i64::from((self.0)(at))
    }

    /// Seconds since 1970 on the clock on the wall.
    fn wall(self, at: i64) -> i64 {
        at.div_euclid(1_000).saturating_add(self.ahead(at))
    }

    /// `14:32`.
    pub fn clock(self, at: i64) -> String {
        let second = self.wall(at).rem_euclid(DAY);
        format!("{:02}:{:02}", second / 3_600, second / 60 % 60)
    }

    /// Year, month and day, the first of each 1.
    fn date(self, at: i64) -> (i64, usize, i64) {
        // Years begin in March: so the day that some have more is their last.
        let days = self.wall(at).div_euclid(DAY).saturating_add(719_468);
        let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
        let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let day = day - (153 * month + 2) / 5 + 1;
        // January and February belong to the year before.
        let is_next = month >= 10;
        let month = (month as usize + 2) % 12 + 1;
        (era * 400 + year + i64::from(is_next), month, day)
    }

    /// `Nov 7`.
    pub fn day(self, at: i64) -> String {
        const MONTHS: [&str; 12] =
            ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let (_, month, day) = self.date(at);
        format!("{} {day}", MONTHS[month - 1])
    }

    /// `2027-01-15T08:00:00Z`, whatever the zone is.
    pub(crate) fn iso(self, at: i64) -> String {
        let (year, month, day) = Self::UTC.date(at);
        let second = Self::UTC.wall(at).rem_euclid(60);
        format!("{year:04}-{month:02}-{day:02}T{}:{second:02}Z", Self::UTC.clock(at))
    }

    /// `Nov 7, 14:32:15 GMT+3`.
    pub fn full(self, at: i64) -> String {
        let second = self.wall(at).rem_euclid(60);
        format!("{}, {}:{second:02} {}", self.day(at), self.clock(at), self.name(at))
    }

    /// `GMT`, `GMT+5:30`.
    pub fn name(self, at: i64) -> String {
        let ahead = self.ahead(at);
        let sign = if ahead < 0 { '-' } else { '+' };
        let minutes = ahead.abs() / 60;
        match (minutes / 60, minutes % 60) {
            (0, 0) => "GMT".into(),
            (hours, 0) => format!("GMT{sign}{hours}"),
            (hours, minutes) => format!("GMT{sign}{hours}:{minutes:02}"),
        }
    }

    /// A tick's: `14:30`, and `Nov 8` where a day begins or ticks are a day apart, in seconds.
    pub(crate) fn tick(self, at: i64, apart: i64) -> String {
        let is_midnight = self.wall(at).rem_euclid(DAY) < 60;
        if apart >= DAY || is_midnight { self.day(at) } else { self.clock(at) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_is_said_as_the_clock_on_the_wall_has_it() {
        let ahead = Zone(|_| 3 * 3_600);
        let behind = Zone(|_| -(3 * 3_600 + 1_800));
        // 2027-01-15T08:00:00Z.
        let at = 1_800_000_000_000;
        assert_eq!(Zone::UTC.full(at), "Jan 15, 08:00:00 GMT");
        assert_eq!(ahead.full(at + 15_999), "Jan 15, 11:00:15 GMT+3");
        assert_eq!(behind.full(at), "Jan 15, 04:30:00 GMT-3:30");
        assert_eq!(ahead.clock(at + 14 * 3_600_000), "01:00");
        assert_eq!(ahead.day(at + 14 * 3_600_000), "Jan 16");
    }

    #[test]
    fn every_day_has_its_name() {
        let day = |days: i64| Zone::UTC.day(days * 86_400_000);
        for (days, name) in [
            (0, "Jan 1"),
            (-1, "Dec 31"),
            (58, "Feb 28"),
            (59, "Mar 1"),
            (789, "Feb 29"),
            (790, "Mar 1"),
            (11_016, "Feb 29"),
            (47_540, "Feb 28"),
            (47_541, "Mar 1"),
        ] {
            assert_eq!(day(days), name, "{days}");
        }
        for (days, date) in [
            (0, "1970-01-01"),
            (-1, "1969-12-31"),
            (789, "1972-02-29"),
            (11_016, "2000-02-29"),
            (11_017, "2000-03-01"),
            (20_453, "2025-12-31"),
            (47_541, "2100-03-01"),
        ] {
            assert_eq!(Zone::UTC.iso(days * 86_400_000), format!("{date}T00:00:00Z"));
        }
        for at in [i64::MIN, i64::MAX] {
            Zone(|_| i32::MIN).full(at);
            Zone(|_| i32::MAX).full(at);
            Zone::UTC.iso(at);
        }
    }

    #[test]
    fn a_tick_at_midnight_is_a_day() {
        let at = 1_800_000_000_000 - 8 * 3_600_000;
        let zone = Zone::UTC;
        assert_eq!([at, at + 3_600_000].map(|at| zone.tick(at, 3_600)), ["Jan 15", "01:00"]);
        assert_eq!(zone.tick(at + 3_600_000, 86_400), "Jan 15");
    }
}
