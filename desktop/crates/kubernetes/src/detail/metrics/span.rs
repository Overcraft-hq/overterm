//! What time the charts are of, and where their numbers come from. Nothing in here asks for
//! anything.
//!
//! metrics-server keeps no history: of what somebody looked at there are the samples of the
//! last quarter of an hour, and six hours by the minute. Anything else is Prometheus'.

use overterm_chart::Window;
use overterm_kube_charts::Back;
use overterm_kube_prometheus::reads::When;
use overterm_kube_prometheus::span::{NotOne, Range, check};

const MINUTE: i64 = 60_000;

/// What there is to read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Has {
    pub samples: bool,
    pub prometheus: bool,
}

/// A part of the time that is looked at more closely.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub window: Window,
    /// It was dragged over; else it was written down, or is around a mark.
    pub is_zoom: bool,
    /// Prometheus is asked for it: else what is there is only narrowed.
    pub is_asked: bool,
    /// Which samples it is a part of.
    pub back: Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Nothing,
    Samples(Back),
    /// What is used from the samples, which are newer, and what only Prometheus has beside it.
    Both,
    Prometheus(When),
}

impl Source {
    pub fn back(self) -> Option<Back> {
        match self {
            Self::Samples(back) => Some(back),
            Self::Both => Some(Back::Quarter),
            Self::Nothing | Self::Prometheus(_) => None,
        }
    }

    pub fn when(self) -> Option<When> {
        match self {
            Self::Prometheus(when) => Some(when),
            Self::Both => Some(When::Last(Range::Live)),
            Self::Nothing | Self::Samples(_) => None,
        }
    }
}

impl Has {
    pub fn offers(self, range: Range) -> bool {
        match range {
            Range::Live | Range::SixHours => self.samples || self.prometheus,
            Range::Hour | Range::Day | Range::Week => self.prometheus,
        }
    }

    /// What is shown of what was `picked`.
    pub fn range(self, picked: Option<Range>) -> Range {
        let usual = if self.samples || !self.prometheus { Range::Live } else { Range::Hour };
        picked.filter(|range| self.offers(*range)).unwrap_or(usual)
    }

    /// Where the charts of `range` are from, or those of the stretch that is looked at.
    pub fn source(self, range: Range, stretch: Option<&Stretch>) -> Source {
        match stretch {
            Some(stretch) if stretch.is_asked && self.prometheus => {
                let Window { start, end } = stretch.window;
                let (start, end) = (start.div_euclid(1_000), end.div_euclid(1_000));
                return Source::Prometheus(When::Between { start, end });
            }
            Some(stretch) if self.samples && (stretch.is_asked || !stretch.is_zoom) => {
                return Source::Samples(stretch.back);
            }
            _ => {}
        }
        match (self.samples, self.prometheus) {
            (true, true) if range == Range::Live => Source::Both,
            (_, true) => Source::Prometheus(When::Last(range)),
            (true, false) if range == Range::SixHours => Source::Samples(Back::SixHours),
            (true, false) => Source::Samples(Back::Quarter),
            (false, false) => Source::Nothing,
        }
    }

    /// `window` was dragged over on charts of `source`. `None` where it is too short to be
    /// asked for.
    pub fn zoom(self, window: Window, source: Source) -> Option<Stretch> {
        let is_asked = matches!(source, Source::Prometheus(_));
        let back = source.back().unwrap_or(Back::SixHours);
        let is_long = window.length() >= if is_asked { MINUTE } else { 1 };
        is_long.then_some(Stretch { window, is_zoom: true, is_asked, back })
    }

    /// One that was written down, or is around a mark.
    pub fn around(self, window: Window) -> Stretch {
        let is_asked = self.prometheus;
        Stretch { window, is_zoom: false, is_asked, back: Back::SixHours }
    }
}

/// What `,` and `.` come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    To(Range),
    /// Past the longest there is a stretch of one's own.
    Custom,
    Stays,
}

pub fn step(from: Range, by: isize, has: Has) -> Step {
    let all: Vec<_> = Range::ALL.into_iter().filter(|range| has.offers(*range)).collect();
    let Some(at) = all.iter().position(|range| *range == from) else { return Step::Stays };
    match at.checked_add_signed(by).map(|at| all.get(at)) {
        Some(Some(range)) => Step::To(*range),
        Some(None) if has.prometheus => Step::Custom,
        _ => Step::Stays,
    }
}

/// A stretch that a person wrote, in milliseconds. `kept`: from when on the server has
/// something, in seconds. The sentence is for them.
pub fn written(
    from: Option<i64>,
    to: Option<i64>,
    now: i64,
    kept: Option<i64>,
    said: impl Fn(i64) -> String,
) -> Result<Window, String> {
    let unread = "Write both as 2026-01-31 14:30.";
    let (Some(start), Some(end)) = (from, to) else { return Err(unread.into()) };
    let seconds = |at: i64| at.div_euclid(1_000);
    match check(seconds(start), seconds(end), seconds(now), kept) {
        Ok(()) => Ok(Window { start, end: end.min(now) }),
        Err(NotOne::Order) => Err("The start must be before the end.".into()),
        Err(NotOne::Future) => Err("The end can't be in the future.".into()),
        Err(NotOne::TooShort) => Err("Pick a minute or more.".into()),
        Err(NotOne::TooOld { from, is_known: true }) => {
            Err(format!("Prometheus keeps data from {}: start then or later.", said(from * 1_000)))
        }
        Err(NotOne::TooOld { .. }) => Err("At most 30 days back.".into()),
    }
}

/// What the charts are of, in a line under their buttons.
pub fn caption(source: Source, range: Range) -> &'static str {
    match source {
        Source::Nothing => "",
        Source::Samples(Back::Quarter) => "The last 15 minutes, as metrics-server sampled them",
        Source::Samples(Back::SixHours) => {
            "What was sampled while shown, up to 6 hours, in 1-minute buckets"
        }
        Source::Both => {
            "The last 15 minutes: sampled from metrics-server where it answers, the rest from \
             Prometheus"
        }
        Source::Prometheus(When::Between { .. }) => "From Prometheus",
        Source::Prometheus(When::Last(_)) => match range {
            Range::Live => "The last 15 minutes from Prometheus",
            Range::Hour => "The last hour from Prometheus",
            Range::SixHours => "The last 6h from Prometheus",
            Range::Day => "The last 24h from Prometheus",
            Range::Week => "The last 7d from Prometheus",
        },
    }
}

/// The queries of a panel, by their ids: what `Copy PromQL` copies.
pub fn queries_of(panel: &str) -> Vec<String> {
    let parts: Vec<_> = panel.split('/').collect();
    // `Node/name/…`, `Pod/namespace/name/…`.
    let whole = matches!(parts.first(), Some(&"Node" | &"Namespace"));
    let rest = parts.get(if whole { 2 } else { 3 }..).unwrap_or_default();
    let ids: &[&str] = match *rest {
        ["container", _, ref last @ ..] => return queries_of_container(last),
        ["saved", place] => return vec![format!("saved-{place}")],
        ["gpus", ..] => &["gpus"],
        ["pods", "cpu"] => &["cpu-of-pods"],
        ["pods", "memory"] => &["memory-of-pods"],
        ["metric", ..] => &["scaler-metrics"],
        ["replicas"] if parts[0] == "HorizontalPodAutoscaler" => &["scaler"],
        ["replicas"] => &["replicas", "scaler"],
        ["cpu" | "memory", ..] if parts[0] == "Pod" => return queries_of_container(rest),
        ["network"] if parts[0] == "Node" => &["node-network"],
        [name, ..] if name.starts_with("disk") => &["disks"],
        [name] => return vec![name.to_owned()],
        _ => &[],
    };
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn queries_of_container(rest: &[&str]) -> Vec<String> {
    let ids: &[&str] = match rest {
        ["cpu"] => &["cpu", "peaks"],
        ["memory"] => &["memory", "resident"],
        [name] => return vec![(*name).to_owned()],
        _ => &[],
    };
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: Has = Has { samples: true, prometheus: false };
    const PROMETHEUS: Has = Has { samples: false, prometheus: true };
    const BOTH: Has = Has { samples: true, prometheus: true };
    const HOUR: i64 = 3_600_000;

    #[test]
    fn the_newest_is_sampled_and_the_rest_is_prometheus() {
        let of = |has: Has, picked| has.source(has.range(picked), None);
        assert_eq!(of(SAMPLES, None), Source::Samples(Back::Quarter));
        assert_eq!(of(SAMPLES, Some(Range::SixHours)), Source::Samples(Back::SixHours));
        // There are no days without Prometheus, and what was picked elsewhere isn't kept to.
        assert_eq!(of(SAMPLES, Some(Range::Day)), Source::Samples(Back::Quarter));
        assert_eq!(of(PROMETHEUS, None), Source::Prometheus(When::Last(Range::Hour)));
        assert_eq!(of(PROMETHEUS, Some(Range::Live)), Source::Prometheus(When::Last(Range::Live)));
        assert_eq!(of(BOTH, None), Source::Both);
        assert_eq!(of(BOTH, Some(Range::Week)), Source::Prometheus(When::Last(Range::Week)));
        assert_eq!(of(Has::default(), None), Source::Nothing);
    }

    #[test]
    fn a_zoom_into_samples_asks_for_nothing() {
        let window = Window { start: HOUR, end: HOUR + 90_000 };
        for (has, range) in [(SAMPLES, Range::Live), (BOTH, Range::Live)] {
            let source = has.source(range, None);
            let zoom = has.zoom(window, source).unwrap();
            assert_eq!(has.source(range, Some(&zoom)), source);
        }
        let source = PROMETHEUS.source(Range::Hour, None);
        let zoom = PROMETHEUS.zoom(window, source).unwrap();
        let between = When::Between { start: 3_600, end: 3_690 };
        assert_eq!(PROMETHEUS.source(Range::Hour, Some(&zoom)), Source::Prometheus(between));
        let short = Window { start: 0, end: 30_000 };
        assert_eq!(PROMETHEUS.zoom(short, source), None);
        assert!(SAMPLES.zoom(short, SAMPLES.source(Range::Live, None)).is_some());
    }

    #[test]
    fn the_time_around_a_mark_is_the_longer_samples_or_prometheus() {
        let window = Window { start: HOUR, end: 2 * HOUR };
        let around = SAMPLES.around(window);
        assert_eq!(SAMPLES.source(Range::Live, Some(&around)), Source::Samples(Back::SixHours));
        let around = BOTH.around(window);
        let between = When::Between { start: 3_600, end: 7_200 };
        assert_eq!(BOTH.source(Range::Live, Some(&around)), Source::Prometheus(between));
    }

    #[test]
    fn the_ranges_are_stepped_through_as_far_as_there_are_any() {
        assert_eq!(step(Range::Live, 1, SAMPLES), Step::To(Range::SixHours));
        assert_eq!(step(Range::SixHours, 1, SAMPLES), Step::Stays);
        assert_eq!(step(Range::Live, -1, BOTH), Step::Stays);
        assert_eq!(step(Range::Day, 1, BOTH), Step::To(Range::Week));
        assert_eq!(step(Range::Week, 1, BOTH), Step::Custom);
    }

    #[test]
    fn what_is_written_down_is_checked() {
        let now = 100 * 24 * HOUR;
        let of = |from: i64, to: i64, kept| {
            written(Some(from), Some(to), now, kept, |at| format!("day {}", at / 24 / HOUR))
        };
        let window = Window { start: now - HOUR, end: now };
        assert_eq!(of(now - HOUR, now, None), Ok(window));
        assert!(of(now, now - HOUR, None).unwrap_err().contains("before the end"));
        assert!(of(now, now + HOUR, None).unwrap_err().contains("future"));
        assert!(of(now - 1_000, now, None).unwrap_err().contains("a minute or more"));
        assert_eq!(of(0, now, None).unwrap_err(), "At most 30 days back.");
        let kept = Some(90 * 24 * 3_600);
        assert!(of(0, now, kept).unwrap_err().contains("keeps data from day 90"));
        assert!(written(None, Some(now), now, None, |_| String::new()).is_err());
    }

    #[test]
    fn a_panel_knows_what_was_asked_for_it() {
        for (panel, expected) in [
            ("Pod/shop/cart/cpu", &["cpu", "peaks"][..]),
            ("Pod/shop/cart/container/app/memory", &["memory", "resident"]),
            ("Pod/shop/cart/container/app/throttling", &["throttling"]),
            ("Deployment/shop/web/cpu", &["cpu"]),
            ("Deployment/shop/web/saved/2", &["saved-2"]),
            ("HorizontalPodAutoscaler/shop/web/metric/cpu/a", &["scaler-metrics"]),
            ("HorizontalPodAutoscaler/shop/web/replicas", &["scaler"]),
            ("Node/one/pods/memory", &["memory-of-pods"]),
            ("Node/one/pods", &["pods"]),
            ("Node/one/disk/var/lib", &["disks"]),
            ("Node/one/disk/", &["disks"]),
            ("Node/one/network", &["node-network"]),
            ("Namespace/shop/phases", &["phases"]),
            ("Pod", &[]),
        ] {
            assert_eq!(queries_of(panel), expected, "{panel}");
        }
    }
}
