//! How an object is by Argo CD's rules, where no Application says it: its
//! built-in ones, as far as what was read can tell.
//!
//! A list's cells say much of it, and not all: a Deployment whose new pod never
//! starts has all its cells ready, for the old one still serves. So what is said
//! from cells says so, until the object is read ([`Workload`]).
//!
//! [`Workload`]: crate::workload::Workload

use std::fmt;

use overterm_kube_rows::row::Row;
use overterm_kube_rows::table::Columns;
use overterm_masking::excerpt;

use crate::ladder::State;
use crate::plain::plain;

/// An object's kind, as far as there is a rule for it. In the order in which an
/// app's objects are shown.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Deployment,
    /// Argo Rollouts'.
    Rollout,
    StatefulSet,
    DaemonSet,
    CronJob,
    Job,
    Service,
    Ingress,
    Claim,
    Autoscaler,
    /// No rule is known for it here.
    Other {
        group: String,
        kind: String,
    },
}

impl Kind {
    pub fn of(group: &str, kind: &str) -> Self {
        match (group, kind) {
            ("apps", "Deployment") => Self::Deployment,
            ("argoproj.io", "Rollout") => Self::Rollout,
            ("apps", "StatefulSet") => Self::StatefulSet,
            ("apps", "DaemonSet") => Self::DaemonSet,
            ("batch", "CronJob") => Self::CronJob,
            ("batch", "Job") => Self::Job,
            ("", "Service") => Self::Service,
            ("networking.k8s.io", "Ingress") => Self::Ingress,
            ("", "PersistentVolumeClaim") => Self::Claim,
            ("autoscaling", "HorizontalPodAutoscaler") => Self::Autoscaler,
            _ => Self::Other { group: group.into(), kind: kind.into() },
        }
    }

    /// Empty for the core group.
    pub fn group(&self) -> &str {
        match self {
            Self::Deployment | Self::StatefulSet | Self::DaemonSet => "apps",
            Self::Rollout => "argoproj.io",
            Self::CronJob | Self::Job => "batch",
            Self::Service | Self::Claim => "",
            Self::Ingress => "networking.k8s.io",
            Self::Autoscaler => "autoscaling",
            Self::Other { group, .. } => group,
        }
    }

    /// `Deployment`.
    pub fn name(&self) -> &str {
        match self {
            Self::Deployment => "Deployment",
            Self::Rollout => "Rollout",
            Self::StatefulSet => "StatefulSet",
            Self::DaemonSet => "DaemonSet",
            Self::CronJob => "CronJob",
            Self::Job => "Job",
            Self::Service => "Service",
            Self::Ingress => "Ingress",
            Self::Claim => "PersistentVolumeClaim",
            Self::Autoscaler => "HorizontalPodAutoscaler",
            Self::Other { kind, .. } => kind,
        }
    }

    /// `Deployments`.
    pub fn plural(&self) -> String {
        let name = self.name();
        format!("{name}{}", if name.ends_with('s') { "es" } else { "s" })
    }

    /// As it is counted: `2 Deploy`.
    pub fn short(&self) -> &str {
        match self {
            Self::Deployment => "Deploy",
            Self::StatefulSet => "STS",
            Self::DaemonSet => "DS",
            Self::Service => "Svc",
            Self::Ingress => "Ing",
            Self::Claim => "PVC",
            Self::Autoscaler => "HPA",
            _ => self.name(),
        }
    }

    /// Whether it runs an app's code. Of an app without one that was read
    /// nothing can be said: a Service is well whatever is behind it.
    pub fn is_workload(&self) -> bool {
        matches!(
            self,
            Self::Deployment
                | Self::Rollout
                | Self::StatefulSet
                | Self::DaemonSet
                | Self::CronJob
                | Self::Job
        )
    }

    /// Whether its cells may be all well while it isn't: paused, not looked at
    /// yet, or stuck with its old pods still there.
    pub fn may_hide(&self) -> bool {
        matches!(self, Self::Deployment | Self::Rollout | Self::StatefulSet | Self::DaemonSet)
    }
}

/// Argo CD's words, in its order: an app is as its worst object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Health {
    Healthy,
    Suspended,
    Progressing,
    Missing,
    Degraded,
    Unknown,
}

impl Health {
    pub const ALL: [Self; 6] = [
        Self::Healthy,
        Self::Suspended,
        Self::Progressing,
        Self::Missing,
        Self::Degraded,
        Self::Unknown,
    ];

    /// The state it is listed under. Whether something waits for another, or
    /// differs from git, only its Application knows.
    pub fn state(self) -> State {
        match self {
            Self::Healthy => State::Ready,
            Self::Suspended => State::Paused,
            Self::Progressing => State::Progressing,
            Self::Degraded => State::Failed,
            Self::Missing | Self::Unknown => State::Unknown,
        }
    }
}

/// `Healthy`.
impl fmt::Display for Health {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// How one object is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finding {
    /// `None` while its cells can't say it: its object is to be read.
    pub health: Option<Health>,
    /// Why, in one short line of our own words.
    pub why: String,
    /// From its cells alone.
    pub is_from_row: bool,
    /// It is to run nothing, as an Argo Rollout has the Deployment it stands for.
    pub is_scaled_to_zero: bool,
    pub since: Option<Since>,
    /// What the cluster says of it, to be shown when asked for.
    pub detail: Option<String>,
}

/// Since when it is so, as far as anybody can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Since {
    pub at: i64,
    pub by: Told,
}

/// What a time was told by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Condition,
    LastRun,
    /// When it was first read here and wasn't well.
    FirstRead,
    /// When its row was first read here, or last changed.
    Row,
    /// An app's: when Argo CD last changed one of its objects.
    ArgoCd,
    /// An app's: when its newest object was made.
    Newest,
}

impl fmt::Display for Told {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Condition => "since its condition changed",
            Self::LastRun => "since its last scheduled run",
            Self::FirstRead => "since it was first read not ready here — it may be longer",
            Self::Row => "since its row was first read here or last changed",
            Self::ArgoCd => "last change applied by Argo CD",
            Self::Newest => "its newest object's age",
        })
    }
}

/// What a Deployment may hide of which some pods aren't available: a list of
/// Deployments has no pods.
pub(crate) const PODS_MAY_FAIL: &str =
    "not every updated replica is available: its pods may be failing, which the detail shows";

impl Finding {
    pub(crate) fn new(health: Health, why: impl Into<String>) -> Self {
        Self { health: Some(health), why: why.into(), ..Self::default() }
    }

    pub(crate) fn scaled_to_zero() -> Self {
        Self { is_scaled_to_zero: true, ..Self::new(Health::Healthy, "scaled to 0") }
    }

    fn unread(why: &str) -> Self {
        Self { why: why.into(), ..Self::default() }
    }

    fn by_row(self) -> Self {
        Self { is_from_row: true, ..self }
    }

    pub(crate) fn detail(self, detail: Option<String>) -> Self {
        Self { detail, ..self }
    }

    pub(crate) fn since(self, at: Option<i64>, by: Told) -> Self {
        Self { since: at.map(|at| Since { at, by }), ..self }
    }

    /// Since when it is so where nothing in it says: only of what isn't well, for
    /// nobody asks since when all is.
    pub fn or_since(self, since: Option<Since>) -> Self {
        let is_asked = self.health.is_some_and(|health| health != Health::Healthy);
        Self { since: self.since.or(since.filter(|_| is_asked)), ..self }
    }

    /// What `row` says of itself, one of a list of `kind`. `None` for a kind
    /// without a rule, and for a row without the cells its rule reads; what is
    /// being deleted needs neither.
    pub fn of_row(kind: &Kind, row: &Row, columns: &Columns, is_deleting: bool) -> Option<Self> {
        use Health::*;
        let cells = Cells { row, columns };
        if is_deleting {
            return Some(Self::new(Progressing, "pending deletion"));
        }
        let part = |health, count: i64, of: i64, what: &str| {
            Self::new(health, format!("{count}/{of} {what}")).by_row()
        };
        Some(match kind {
            Kind::Deployment => {
                let (ready, wanted) = parts(cells.text("Ready"))?;
                let updated = cells.number("Up-to-date").unwrap_or(wanted);
                let available = cells.number("Available").unwrap_or(wanted);
                if (wanted, ready, available) == (0, 0, 0) {
                    Self::scaled_to_zero()
                } else if updated < wanted {
                    part(Progressing, updated, wanted, "updated")
                } else if available < updated {
                    part(Progressing, available, updated, "available")
                        .detail(Some(PODS_MAY_FAIL.into()))
                } else if ready < wanted {
                    part(Progressing, ready, wanted, "ready")
                } else {
                    part(Healthy, ready, wanted, "ready")
                }
            }
            // Its phase is in no column, and a rollout that was stopped half way
            // has as many pods as any.
            Kind::Rollout => Self::unread("its phase isn't read yet"),
            Kind::StatefulSet => match parts(cells.text("Ready"))? {
                (_, 0) => Self::scaled_to_zero().by_row(),
                (ready, wanted) if ready < wanted => part(Progressing, ready, wanted, "ready"),
                (ready, wanted) => part(Healthy, ready, wanted, "ready"),
            },
            Kind::DaemonSet => {
                let wanted = cells.number("Desired")?;
                let updated = cells.number("Up-to-date").unwrap_or(wanted);
                let available = cells.number("Available").unwrap_or(wanted);
                if updated < wanted {
                    part(Progressing, updated, wanted, "updated")
                } else {
                    let health = if available < wanted { Progressing } else { Healthy };
                    part(health, available, wanted, "available")
                }
            }
            Kind::CronJob => Self::unread("its last run isn't read yet"),
            Kind::Job => match cells.text("Status") {
                "Failed" => Self::new(Degraded, "job failed"),
                "Complete" | "Completed" => Self::new(Healthy, "job complete"),
                "Suspended" => Self::new(Suspended, "job suspended"),
                // A server from before the column says how many ended.
                _ if parts(cells.text("Completions")).is_some_and(|(done, of)| done >= of) => {
                    Self::new(Healthy, "job complete")
                }
                _ => Self::new(Progressing, "job running"),
            }
            .by_row(),
            Kind::Service => match (cells.text("Type"), cells.text("External-IP")) {
                ("LoadBalancer", "" | "<pending>" | "<none>") => {
                    Self::new(Progressing, "load balancer not assigned")
                }
                ("LoadBalancer", _) => Self::new(Healthy, "load balancer assigned"),
                _ => Self::new(Healthy, "service"),
            },
            Kind::Ingress if cells.text("Address").is_empty() => {
                let why = "as Argo CD shows it: many ingress controllers never fill the address";
                Self::new(Progressing, "no address yet").detail(Some(why.into()))
            }
            Kind::Ingress => Self::new(Healthy, "address assigned"),
            Kind::Claim => match cells.text("Status") {
                "Bound" => Self::new(Healthy, "volume claim Bound"),
                "Pending" => Self::new(Progressing, "volume claim Pending"),
                "Lost" => Self::new(Degraded, "volume claim Lost"),
                "" => Self::new(Unknown, "volume claim's phase not said"),
                other => Self::new(Unknown, format!("volume claim {}", word(other))),
            },
            Kind::Autoscaler if cells.text("Targets").contains("<unknown>") => {
                Self::unread("a target reads <unknown>")
            }
            Kind::Autoscaler => Self::new(Healthy, "every target read").by_row(),
            Kind::Other { .. } => return None,
        })
    }

    /// How a pod is, by its row: below its workload, and never counted as its
    /// app's.
    pub fn of_pod(row: &Row, columns: &Columns) -> Self {
        use Health::*;
        let cells = Cells { row, columns };
        let status = cells.text("Status");
        let is_failing = |status: &str| {
            status.starts_with("Err") || status.ends_with("Error") || status.ends_with("BackOff")
        };
        let ready = parts(cells.text("Ready"));
        let said = ready.map_or("not ready".into(), |(ready, of)| format!("{ready}/{of} ready"));
        // `3 (2m ago)`.
        let restarts = cells.text("Restarts").split(' ').next().unwrap_or_default();
        let restarts = restarts.parse::<i64>().unwrap_or(0);
        let finding = match status {
            "" => Self::new(Unknown, "its state isn't said"),
            // Its own containers haven't begun, whatever the one before them does.
            "Pending" | "ContainerCreating" | "PodInitializing" => {
                Self::new(Progressing, word(status))
            }
            _ if status.starts_with("Init:") => Self::new(Progressing, word(status)),
            _ if is_failing(status) => Self::new(Degraded, word(status)),
            "Completed" | "Succeeded" => Self::new(Healthy, "completed"),
            "Running" if ready.is_some_and(|(ready, of)| of > 0 && ready >= of) => {
                Self::new(Healthy, said)
            }
            "Running" if restarts > 0 => {
                let what = if restarts == 1 { "restart" } else { "restarts" };
                Self::new(Degraded, format!("{said} after {restarts} {what}"))
            }
            "Running" => Self::new(Progressing, said),
            "Terminating" => Self::new(Progressing, "terminating"),
            "Failed" | "Evicted" | "OOMKilled" | "ContainerCannotRun" | "DeadlineExceeded"
            | "NodeLost" | "Shutdown" => Self::new(Degraded, status),
            _ => Self::new(Unknown, word(status)),
        };
        finding.by_row()
    }

    /// How a ReplicaSet is, by its row. An old one has nothing to run.
    pub fn of_replica_set(row: &Row, columns: &Columns) -> Option<Self> {
        let cells = Cells { row, columns };
        let wanted = cells.number("Desired")?;
        let ready = cells.number("Ready").unwrap_or(0);
        let finding = match wanted {
            0 => Self::scaled_to_zero(),
            _ => {
                let health = if ready < wanted { Health::Progressing } else { Health::Healthy };
                Self::new(health, format!("{ready}/{wanted} ready"))
            }
        };
        Some(finding.by_row())
    }
}

/// A row's cells by their columns' names.
struct Cells<'a> {
    row: &'a Row,
    columns: &'a Columns,
}

impl<'a> Cells<'a> {
    fn text(&self, name: &str) -> &'a str {
        self.columns.find(name).map_or("", |at| self.row.cell(at).text.trim())
    }

    fn number(&self, name: &str) -> Option<i64> {
        self.text(name).parse().ok()
    }
}

/// `3/4`.
fn parts(text: &str) -> Option<(i64, i64)> {
    let (count, of) = text.split_once('/')?;
    Some((count.trim().parse().ok()?, of.trim().parse().ok()?))
}

/// A word of the cluster's in a sentence of ours.
pub(crate) fn word(text: &str) -> String {
    excerpt(&plain(text), 64)
}
