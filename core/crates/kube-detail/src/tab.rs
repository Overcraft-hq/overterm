//! The parts of a detail, one of which shows.

use crate::history::Source;
use crate::object::Place;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Overview,
    /// A CronJob's Jobs.
    Runs,
    Logs,
    Yaml,
    Events,
    History,
    Metrics,
    Network,
    Files,
}

impl Tab {
    const ALL: [Self; 9] = [
        Self::Overview,
        Self::Runs,
        Self::Logs,
        Self::Yaml,
        Self::Events,
        Self::History,
        Self::Metrics,
        Self::Network,
        Self::Files,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Runs => "Runs",
            Self::Logs => "Logs",
            Self::Yaml => "YAML",
            Self::Events => "Events",
            Self::History => "History",
            Self::Metrics => "Metrics",
            Self::Network => "Network",
            Self::Files => "Files",
        }
    }

    /// Those of an object of this kind.
    pub fn of(place: &Place) -> impl Iterator<Item = Self> {
        let is = |all: &[(&str, &str)]| all.iter().any(|it| place.is(it.0, it.1));
        let is_workload = is(&WORKLOADS);
        let is_pod = place.is_pod();
        let is_logged = place.namespace.is_some()
            && (is_pod || is_workload || is(&[("batch", "jobs"), ("", "services")]));
        let is_measured = is_pod
            || is_workload
            || is(&[
                ("batch", "jobs"),
                ("autoscaling", "horizontalpodautoscalers"),
                ("", "nodes"),
                ("", "namespaces"),
            ]);
        let has = [
            true,
            is(&[("batch", "cronjobs")]),
            is_logged,
            true,
            true,
            Source::of(place).is_some() || is(&[("", "namespaces")]),
            is_measured,
            is_pod || is(&[("", "services")]),
            is_pod,
        ];
        Self::ALL.into_iter().zip(has).filter(|it| it.1).map(|it| it.0)
    }
}

/// What has pods by a selector of its own.
const WORKLOADS: [(&str, &str); 4] = [
    ("apps", "deployments"),
    ("apps", "statefulsets"),
    ("apps", "daemonsets"),
    ("apps", "replicasets"),
];
