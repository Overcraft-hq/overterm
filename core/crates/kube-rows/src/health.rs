//! What a row's cells say of the object: whether a pod fails and why, whether a
//! workload has all its replicas.
//!
//! Only what the server says is read. That something is production is never
//! among it: a person marks that, and no name does.

use std::fmt;

use crate::kind::{Kind, Known};
use crate::row::Row;
use crate::table::{Column, Columns};

/// A pod, as `kubectl get pods` has it.
///
/// Its Status is `kubectl`'s own reading: why a container waits or ended,
/// `Init:…` while the first ones have not finished, else the phase. Restarts
/// may say when the last one was: `5 (2m ago)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pod<'a> {
    pub status: &'a str,
    /// How many containers are ready, and how many there are.
    pub ready: Option<(i64, i64)>,
    pub restarts: Option<i64>,
    /// `2m ago`.
    pub last_restart: Option<&'a str>,
}

/// Why a container waits or ended, where that means it fails.
const FAILING: [&str; 17] = [
    "CrashLoopBackOff",
    "Error",
    "OOMKilled",
    "ImagePullBackOff",
    "ErrImagePull",
    "ErrImageNeverPull",
    "InvalidImageName",
    "CreateContainerConfigError",
    "CreateContainerError",
    "RunContainerError",
    "ContainerCannotRun",
    "StartError",
    "DeadlineExceeded",
    "Evicted",
    "Failed",
    "PreStartHookError",
    "PostStartHookError",
];

impl<'a> Pod<'a> {
    /// `None` for a list without a Status.
    pub fn of(row: &'a Row, columns: &Columns) -> Option<Self> {
        let restarts = columns.restarts.map(|at| row.cell(at).text.trim());
        Some(Self {
            status: row.cell(columns.status.filter(|at| *at < row.cells())?).text,
            ready: columns.ready.and_then(|at| of(row.cell(at).text)),
            restarts: restarts.and_then(count),
            last_restart: restarts.and_then(|text| {
                let (open, close) = (text.find('(')?, text.rfind(')')?);
                text.get(open + 1..close)
            }),
        })
    }

    /// Whether the status is about a container that runs before the others.
    pub fn is_starting(&self) -> bool {
        self.status.starts_with("Init:")
    }

    fn bare(&self) -> &'a str {
        self.status.strip_prefix("Init:").unwrap_or(self.status)
    }

    /// A container fails, or ended with a signal or a code.
    pub fn is_failing(&self) -> bool {
        let bare = self.bare();
        FAILING.contains(&bare) || bare.starts_with("Signal:") || bare.starts_with("ExitCode:")
    }

    /// Why it fails, while it does.
    pub fn failure(&self) -> Option<Failure<'a>> {
        self.is_failing().then_some(Failure { reason: self.bare(), starting: self.is_starting() })
    }

    /// It runs, and every container is ready.
    pub fn is_ready(&self) -> bool {
        self.status == "Running" && self.ready.is_some_and(|(ready, all)| ready == all)
    }

    pub fn is_completed(&self) -> bool {
        matches!(self.status, "Completed" | "Succeeded")
    }

    pub fn tone(&self) -> Tone {
        match () {
            _ if self.is_failing() => Tone::Failed,
            _ if self.is_ready() => Tone::Good,
            _ if self.is_completed() => Tone::Done,
            _ => Tone::Waiting,
        }
    }
}

/// Why a pod fails, as a list says it: `CrashLoopBackOff (init container)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure<'a> {
    pub reason: &'a str,
    /// It is a container that runs before the others.
    pub starting: bool,
}

impl fmt::Display for Failure<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}{}", self.reason, if self.starting { " (init container)" } else { "" })
    }
}

/// How a Deployment does, read off its counts: the server's Table has no Status
/// for one, and the conditions that would say it don't come with rows only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rollout {
    Available,
    ScaledToZero,
    /// Fewer replicas than wanted have the newest template.
    RollingOut {
        updated: i64,
        desired: i64,
    },
    Unavailable {
        available: i64,
        desired: i64,
    },
    NotReady {
        ready: i64,
        desired: i64,
    },
}

impl Rollout {
    /// Whether a list of this kind, with these columns, is given a Status.
    pub fn applies(kind: &Kind, columns: &Columns) -> bool {
        kind.known() == Known::Deployments && columns.status.is_none() && columns.ready.is_some()
    }

    pub fn of(row: &Row, columns: &Columns) -> Option<Self> {
        let (ready, desired) = of(row.cell(columns.ready?).text)?;
        let count = |at: Option<usize>| at.and_then(|at| row.cell(at).whole());
        let updated = count(columns.updated).unwrap_or(desired);
        let available = count(columns.available).unwrap_or(ready);
        Some(match () {
            _ if desired == 0 => Self::ScaledToZero,
            _ if updated < desired => Self::RollingOut { updated, desired },
            _ if available < desired => Self::Unavailable { available, desired },
            _ if ready < desired => Self::NotReady { ready, desired },
            _ => Self::Available,
        })
    }

    pub fn tone(self) -> Tone {
        match self {
            Self::Available => Tone::Good,
            Self::ScaledToZero => Tone::Done,
            Self::Unavailable { .. } => Tone::Failed,
            Self::RollingOut { .. } | Self::NotReady { .. } => Tone::Waiting,
        }
    }
}

impl fmt::Display for Rollout {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Available => f.write_str("Available"),
            Self::ScaledToZero => f.write_str("Scaled to 0"),
            Self::RollingOut { updated, desired } => write!(f, "Rolling out {updated}/{desired}"),
            Self::Unavailable { available, desired } => {
                write!(f, "Unavailable {available}/{desired}")
            }
            Self::NotReady { ready, desired } => write!(f, "Not ready {ready}/{desired}"),
        }
    }
}

/// How a status is drawn: only what is wrong or waits stands out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Failed,
    Waiting,
    Done,
}

impl Tone {
    /// Of a Status that nothing above reads: a node's, a Job's, a claim's.
    /// `None` for a word, or a kind, that nobody here knows.
    pub fn of_status(status: &str, kind: &Kind) -> Option<Self> {
        Self::of_known(status, kind.known())
    }

    /// Of a Helm release's status.
    pub fn of_release(status: &str) -> Self {
        match status {
            "deployed" => Self::Good,
            "failed" => Self::Failed,
            "superseded" | "uninstalled" => Self::Done,
            _ => Self::Waiting,
        }
    }

    pub(crate) fn of_known(status: &str, kind: Known) -> Option<Self> {
        Some(match (kind, status) {
            (Known::Nodes, "") => return None,
            (Known::Nodes, _) if !node_is_ready(status) => Self::Failed,
            (Known::Nodes, _) if status.contains(',') => Self::Waiting,
            (Known::Nodes, _) | (Known::Jobs, "Running") | (Known::Namespaces, "Active") => {
                Self::Good
            }
            (Known::Claims | Known::Volumes, "Bound") | (Known::Volumes, "Available") => Self::Good,
            (Known::Jobs, "Complete") | (Known::Volumes, "Released") => Self::Done,
            (Known::Jobs | Known::Volumes, "Failed") | (Known::Claims, "Lost") => Self::Failed,
            (Known::Jobs, "Suspended") | (Known::Claims | Known::Volumes, "Pending") => {
                Self::Waiting
            }
            (Known::Namespaces | Known::Claims | Known::Volumes, "Terminating") => Self::Waiting,
            _ => return None,
        })
    }
}

/// Whether a row's workload is where it should be: every replica ready (`0/0`,
/// scaled to nothing, is fine), a Job not failed, a node Ready. `None` where
/// the kind, or the row, says nothing of it.
pub(crate) fn is_well(row: &Row, columns: &Columns, kind: Known) -> Option<bool> {
    let cell = |at: Option<usize>| at.map(|at| row.cell(at));
    let counted = || Some(cell(columns.ready)?.whole()? >= cell(columns.desired)?.whole()?);
    match kind {
        Known::Pods => Pod::of(row, columns).map(|pod| !pod.is_failing()),
        Known::Deployments | Known::StatefulSets | Known::ReplicaSets => {
            let of = cell(columns.ready).and_then(|ready| of(ready.text));
            of.map(|(ready, all)| ready >= all)
                .or_else(|| (kind == Known::ReplicaSets).then(counted)?)
        }
        Known::DaemonSets => counted(),
        Known::Jobs => Some(!matches!(cell(columns.status)?.text, "Failed" | "FailureTarget")),
        Known::Nodes => Some(node_is_ready(cell(columns.status)?.text)),
        _ => None,
    }
}

/// Whether a list of this kind says which of its rows are wrong.
pub fn says_what_is_wrong(kind: &Kind) -> bool {
    use Known::{DaemonSets, Deployments, Jobs, Nodes, Pods, ReplicaSets, StatefulSets};
    matches!(
        kind.known(),
        Pods | Deployments | StatefulSets | ReplicaSets | DaemonSets | Jobs | Nodes
    )
}

/// `Ready,SchedulingDisabled` is ready, and takes no new pods.
fn node_is_ready(status: &str) -> bool {
    status.split(',').find(|word| !word.is_empty()) == Some("Ready")
}

/// `2/3`, as two and three.
pub(crate) fn of(text: &str) -> Option<(i64, i64)> {
    let (some, all) = text.split_once('/')?;
    Some((some.trim().parse().ok()?, all.trim().parse().ok()?))
}

/// The number a text begins with.
pub(crate) fn count(text: &str) -> Option<i64> {
    text[..text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len())].parse().ok()
}

/// Whether a column has numbers, which are drawn to the right: by its type, or
/// by a name that Kubernetes' own kinds use so. A custom resource's Ready is a
/// word.
pub fn is_numeric(column: &Column, kind: &Kind) -> bool {
    let is = |names: &[&str]| names.iter().any(|name| column.name.eq_ignore_ascii_case(name));
    matches!(&*column.kind, "integer" | "number")
        || is(&["Age", "Created At", "Duration", "Last Schedule", "Last Seen"])
        || ["", "apps", "batch", "autoscaling", "policy"].contains(&&*kind.group)
            && (is(&[
                "Ready",
                "Restarts",
                "Up-to-date",
                "Available",
                "Desired",
                "Current",
                "Completions",
                "Capacity",
            ]) || is(&["Data", "Min Available", "Max Unavailable", "Allowed Disruptions"]))
}
