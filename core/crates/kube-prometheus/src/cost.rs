//! What a query would read, before it is sent.
//!
//! A server reads every sample of every series that a query names, and gives up after some
//! fifty million of them. A big cluster has ten thousand containers' series: over a week that
//! is a hundred million samples, and thirty seconds of a server that others need. So the
//! series of all containers are read over six hours at most, and longer only from rules,
//! which have them added up already.

use crate::profile::{CPU, Profile};
use crate::query::duration;

const HOUR: i64 = 3_600;
/// The containers of the whole cluster, or of a namespace with so many series, are read over
/// so many seconds at most.
pub const EVERYWHERE: i64 = 6 * HOUR;
pub const NAMESPACE: usize = 2_000;
/// Finding out which are the largest reads each sample once: that many, or only a day's.
const RANKED: u64 = 10_000_000;
const RANKED_OVER: i64 = 24 * HOUR;
/// A query inside a query reads all of it for each point, so only for so many pods.
pub const PODS: usize = 50;
/// So many names stand in one query: each is tried on every series there is, and all of them
/// have to fit into an address.
const NAMES: usize = 50;

/// Whose series they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of<'a> {
    Cluster,
    /// `series`: how many it has, once somebody counted.
    Namespace {
        name: &'a str,
        series: Option<usize>,
    },
    Workload {
        pods: usize,
    },
    Pod,
}

/// How many samples that many series have over so many seconds.
pub fn samples(series: usize, seconds: i64, scrape: i64) -> u64 {
    let (seconds, scrape) = (seconds.max(0) as f64, scrape.max(1) as f64);
    (series as f64 * seconds / scrape).round() as u64
}

/// `30M`, `450k`, `800`.
pub fn said(samples: u64) -> String {
    let of = |unit: f64| (samples as f64 / unit).round() as u64;
    match samples {
        1_000_000.. => format!("{}M", of(1e6)),
        1_000.. => format!("{}k", of(1e3)),
        _ => samples.to_string(),
    }
}

/// Why so many namespaces aren't asked for by their names, where they aren't.
pub fn is_too_many(namespaces: usize) -> Option<String> {
    let why = || {
        format!(
            "{namespaces} namespaces are too many to ask for by name. Pick {NAMES} at most, or all."
        )
    };
    (namespaces > NAMES).then(why)
}

impl Profile {
    /// Why the containers of `of` aren't read over so many seconds, where they aren't.
    pub fn is_too_much(&self, of: Of, seconds: i64) -> Option<String> {
        let (what, series, has_rules, pick) = match of {
            Of::Namespace { name, series: Some(series) } => {
                if series < NAMESPACE {
                    return None;
                }
                let what = format!("Raw container metrics of {name} ({series} series)");
                (what, Some(series), self.has_container_rules(), "a workload in it".to_owned())
            }
            // One that nobody counted may be as large as all of it.
            Of::Cluster | Of::Namespace { series: None, .. } if seconds > EVERYWHERE => {
                let what = "Raw container metrics".to_owned();
                let pick = format!("{} or less", duration(EVERYWHERE));
                (what, self.count(CPU), self.has_node_rules(), pick)
            }
            _ => return None,
        };
        let read = match series {
            Some(series) => {
                let samples = said(samples(series, seconds, self.scrape()));
                format!("would read about {samples} samples")
            }
            None => "are too many samples to read".into(),
        };
        let over = duration(seconds);
        Some(format!("{what} over {over} {read}{}. Pick {pick}.", without(has_rules)))
    }

    /// The same of a query inside a query.
    pub fn is_too_much_within(&self, of: Of) -> Option<String> {
        let what = match of {
            Of::Pod => return None,
            Of::Workload { pods } if pods <= PODS => return None,
            _ if self.has_container_rules() => return None,
            Of::Workload { pods } => format!("A subquery over {pods} pods"),
            Of::Namespace { name, .. } => format!("A subquery over {name}"),
            Of::Cluster => "A subquery across the cluster".into(),
        };
        Some(format!(
            "{what} over the range are too many samples to read{}. Pick one workload of at most \
             {PODS} pods.",
            without(false)
        ))
    }

    /// Why a namespace's containers aren't read over so many seconds.
    pub fn is_namespace_too_much(&self, name: &str, seconds: i64) -> Option<String> {
        if self.uncounted.contains(name) {
            return Some(format!(
                "{name}'s container series couldn't be counted, so its raw usage isn't read: \
                 counted again at the next refresh."
            ));
        }
        let series = self.namespaces.get(name).copied();
        self.is_too_much(Of::Namespace { name, series }, seconds)
    }
}

fn without(has_rules: bool) -> &'static str {
    if has_rules { "" } else { ", and this Prometheus has no recording rules" }
}

/// Over how many seconds the largest are looked for: all of them, or only the last day's, and
/// then that is to be said.
pub fn ranked_over(series: usize, seconds: i64, scrape: i64) -> (i64, Option<String>) {
    if seconds <= RANKED_OVER || samples(series, seconds, scrape) < RANKED {
        return (seconds, None);
    }
    (RANKED_OVER, Some(format!("ranked by the last {}", duration(RANKED_OVER))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * HOUR;

    fn profile(metrics: &[(&str, usize)]) -> Profile {
        let metrics = metrics.iter().map(|(name, count)| ((*name).to_owned(), *count)).collect();
        Profile { metrics: Some(metrics), scrape: Some(30), ..Profile::default() }
    }

    #[test]
    fn the_whole_cluster_is_read_over_a_few_hours_only() {
        let big = profile(&[(CPU, 10_000)]);
        assert_eq!(big.is_too_much(Of::Cluster, EVERYWHERE), None);
        assert_eq!(
            big.is_too_much(Of::Cluster, 7 * DAY).unwrap(),
            "Raw container metrics over 168h would read about 202M samples, and this Prometheus \
             has no recording rules. Pick 6h or less."
        );
        assert_eq!(
            Profile::default().is_too_much(Of::Cluster, DAY).unwrap(),
            "Raw container metrics over 24h are too many samples to read, and this Prometheus has \
             no recording rules. Pick 6h or less."
        );
        for of in [Of::Pod, Of::Workload { pods: 1_000 }] {
            assert_eq!(big.is_too_much(of, 7 * DAY), None);
        }
    }

    #[test]
    fn a_namespace_is_read_by_how_large_it_is() {
        let mut profile = profile(&[(CPU, 10_000)]);
        assert_eq!(profile.is_namespace_too_much("shop", HOUR), None);
        let unknown = profile.is_namespace_too_much("shop", DAY).unwrap();
        assert!(unknown.starts_with("Raw container metrics over 24h"), "{unknown}");
        profile.namespaces = [("shop".into(), 1_999), ("big".into(), 2_000)].into();
        assert_eq!(profile.is_namespace_too_much("shop", 7 * DAY), None);
        assert_eq!(
            profile.is_namespace_too_much("big", HOUR).unwrap(),
            "Raw container metrics of big (2000 series) over 1h would read about 240k samples, and \
             this Prometheus has no recording rules. Pick a workload in it."
        );
        profile.uncounted.insert("shop".into());
        let why = profile.is_namespace_too_much("shop", HOUR).unwrap();
        assert!(why.starts_with("shop's container series couldn't be counted"), "{why}");
    }

    #[test]
    fn so_many_names_are_asked_for_and_no_more() {
        assert_eq!([0, 50].map(is_too_many), [None, None]);
        let why = "51 namespaces are too many to ask for by name. Pick 50 at most, or all.";
        assert_eq!(is_too_many(51).unwrap(), why);
    }

    #[test]
    fn a_query_inside_a_query_is_for_a_few_pods() {
        let raw = profile(&[(CPU, 10)]);
        assert_eq!(raw.is_too_much_within(Of::Workload { pods: PODS }), None);
        assert_eq!(raw.is_too_much_within(Of::Pod), None);
        for of in
            [Of::Workload { pods: 51 }, Of::Cluster, Of::Namespace { name: "a", series: None }]
        {
            assert!(raw.is_too_much_within(of).unwrap().starts_with("A subquery"));
        }
        let cpu = "node_namespace_pod_container:container_cpu_usage_seconds_total:sum_irate";
        let ruled = profile(&[(cpu, 10), (crate::profile::MEMORY_RULE, 10)]);
        assert_eq!(ruled.is_too_much_within(Of::Cluster), None);
    }

    #[test]
    fn the_largest_are_looked_for_in_a_day_where_there_are_many() {
        assert_eq!(ranked_over(100, 7 * DAY, 30), (7 * DAY, None));
        let (over, note) = ranked_over(10_000, 7 * DAY, 30);
        assert_eq!((over, note.as_deref()), (DAY, Some("ranked by the last 24h")));
        assert_eq!(ranked_over(1_000_000, DAY, 30), (DAY, None));
        assert_eq!([800, 450_400, 30_200_000].map(said), ["800", "450k", "30M"]);
        assert_eq!(samples(usize::MAX, i64::MAX, 0), u64::MAX);
    }
}
