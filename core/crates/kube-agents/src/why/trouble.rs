//! What is wrong with a pod or a Deployment, as the object itself says it.

use overterm_kube_detail::rollout::{Rollout, State};
use serde_json::Value;

use crate::text::{count, each, said, whole};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// A container ends again and again, and is started less and less often.
    CrashLoop(String),
    /// It took more memory than it may, now or when it ended last.
    OutOfMemory(String),
    ImagePull {
        container: String,
        reason: String,
    },
    /// A key of a Secret or a ConfigMap isn't there, mostly.
    Config {
        container: String,
        reason: String,
    },
    /// A container ended with an error, or the pod as a whole did: it was evicted.
    Failed {
        container: Option<String>,
        reason: String,
        exit: Option<i64>,
    },
    Pending,
    /// A Deployment past its deadline.
    Stuck,
    Unavailable {
        available: i64,
        wanted: i64,
    },
}

const PULLS: [&str; 4] =
    ["ImagePullBackOff", "ErrImagePull", "ErrImageNeverPull", "InvalidImageName"];
const CONFIGS: [&str; 2] = ["CreateContainerConfigError", "CreateContainerError"];
const FAILURES: [&str; 5] = [
    "RunContainerError",
    "ContainerCannotRun",
    "StartError",
    "PreStartHookError",
    "PostStartHookError",
];

/// The states of a pod's containers, those first that run first.
pub(super) fn statuses(pod: &Value) -> impl Iterator<Item = &Value> {
    let status = &pod["status"];
    each(&status["initContainerStatuses"]).chain(each(&status["containerStatuses"]))
}

/// Whether it waits for what it is made of, and so has written nothing yet.
pub(super) fn is_unmade(reason: &str) -> bool {
    PULLS.contains(&reason) || CONFIGS.contains(&reason)
}

impl Trouble {
    /// `None` for a pod that runs or is done.
    pub fn of_pod(pod: &Value) -> Option<Self> {
        for container in statuses(pod) {
            let name = || said(&container["name"]).unwrap_or("?").to_owned();
            let state = &container["state"];
            if let Some(reason) = state["waiting"]["reason"].as_str() {
                let (container_name, why) = (name(), reason.to_owned());
                match reason {
                    "CrashLoopBackOff" => {
                        let last = &container["lastState"]["terminated"]["reason"];
                        return Some(match last == "OOMKilled" {
                            true => Self::OutOfMemory(container_name),
                            false => Self::CrashLoop(container_name),
                        });
                    }
                    _ if PULLS.contains(&reason) => {
                        return Some(Self::ImagePull { container: container_name, reason: why });
                    }
                    _ if CONFIGS.contains(&reason) => {
                        return Some(Self::Config { container: container_name, reason: why });
                    }
                    _ if FAILURES.contains(&reason) => {
                        let container = Some(container_name);
                        return Some(Self::Failed { container, reason: why, exit: None });
                    }
                    _ => {}
                }
            }
            let ended = &state["terminated"];
            if ended.is_object() {
                let exit = count(&ended["exitCode"]);
                if ended["reason"] == "OOMKilled" {
                    return Some(Self::OutOfMemory(name()));
                }
                if exit != 0 {
                    let reason = ended["reason"].as_str().unwrap_or("Error").to_owned();
                    return Some(Self::Failed {
                        container: Some(name()),
                        reason,
                        exit: Some(exit),
                    });
                }
            }
        }
        let status = &pod["status"];
        match status["phase"].as_str() {
            Some("Failed") => {
                let reason = status["reason"].as_str().unwrap_or("Failed").to_owned();
                Some(Self::Failed { container: None, reason, exit: None })
            }
            Some("Pending") => Some(Self::Pending),
            _ => None,
        }
    }

    /// `None` for a Deployment with as many pods as it wants.
    pub fn of_deployment(deployment: &Value) -> Option<Self> {
        let rollout = Rollout::of(deployment, "Deployment");
        if rollout.is_some_and(|it| it.state == State::Stuck) {
            return Some(Self::Stuck);
        }
        let wanted = whole(&deployment["spec"]["replicas"]).unwrap_or(1);
        let available = count(&deployment["status"]["availableReplicas"]);
        (available < wanted).then_some(Self::Unavailable { available, wanted })
    }

    /// As `kubectl` says it.
    pub fn reason(&self) -> String {
        match self {
            Self::CrashLoop(_) => "CrashLoopBackOff".into(),
            Self::OutOfMemory(_) => "OOMKilled".into(),
            Self::ImagePull { reason, .. }
            | Self::Config { reason, .. }
            | Self::Failed { reason, .. } => reason.clone(),
            Self::Pending => "Pending".into(),
            Self::Stuck => "ProgressDeadlineExceeded".into(),
            Self::Unavailable { available, wanted } => format!("Unavailable {available}/{wanted}"),
        }
    }

    pub fn container(&self) -> Option<&str> {
        match self {
            Self::CrashLoop(container)
            | Self::OutOfMemory(container)
            | Self::ImagePull { container, .. }
            | Self::Config { container, .. } => Some(container),
            Self::Failed { container, .. } => container.as_deref(),
            Self::Pending | Self::Stuck | Self::Unavailable { .. } => None,
        }
    }

    /// Of `what`: `pod shop/web-7d9`.
    pub fn question(&self, what: &str) -> String {
        match self {
            Self::CrashLoop(_) => format!("Why does {what} keep crashing (CrashLoopBackOff)?"),
            Self::OutOfMemory(_) => format!("Why does {what} run out of memory (OOMKilled)?"),
            Self::ImagePull { reason, .. } => {
                format!("Why can't {what} pull its image ({reason})?")
            }
            Self::Config { reason, .. } => {
                format!("Why can't {what} create its container ({reason})?")
            }
            Self::Failed { reason, exit, .. } => {
                let exit = exit.map(|it| format!(", exit {it}")).unwrap_or_default();
                format!("Why did {what} fail ({reason}{exit})?")
            }
            Self::Pending => format!("Why is {what} stuck in Pending?"),
            Self::Stuck => {
                format!("Why is the rollout of {what} stuck (ProgressDeadlineExceeded)?")
            }
            Self::Unavailable { available, wanted } => {
                format!("Why is {what} unavailable ({available} of {wanted} replicas available)?")
            }
        }
    }
}

/// What the code means that a container ended with. `None` for 0, and for one that only the
/// program knows.
pub(super) fn exit(code: i64, reason: Option<&str>) -> Option<String> {
    Some(match code {
        1 => "a general error: the program itself exited with 1 (its log says why)".into(),
        2 => "a usage error: a shell builtin misused, or the program refused its arguments".into(),
        126 => "the command couldn't be run (not executable, or a permission)".into(),
        127 => "a command wasn't found (the image's entrypoint, or one its script ran)".into(),
        137 if reason == Some("OOMKilled") => "SIGKILL (128 + 9) from the kernel's OOM killer: \
                                               the container went over its memory limit"
            .into(),
        137 => "SIGKILL (128 + 9), not marked OOMKilled: something killed it — the kubelet \
                after a failed liveness probe, or a stop past terminationGracePeriodSeconds, or \
                the node short of memory"
            .into(),
        139 => "SIGSEGV (128 + 11): it crashed, a segmentation fault".into(),
        143 => "SIGTERM (128 + 15): it was asked to stop — a failed liveness probe, the pod \
                deleted or rolled — and exited on the signal"
            .into(),
        129..=159 => {
            let number = code - 128;
            let name = SIGNALS.iter().find(|it| it.0 == number);
            let name = name.map(|it| format!(" (SIG{})", it.1)).unwrap_or_default();
            format!("killed by signal {number}{name}")
        }
        255 => "exit status out of range (often exit(-1)), or a runtime error before the \
                program ran"
            .into(),
        _ => return None,
    })
}

const SIGNALS: [(i64, &str); 15] = [
    (1, "HUP"),
    (2, "INT"),
    (3, "QUIT"),
    (4, "ILL"),
    (5, "TRAP"),
    (6, "ABRT"),
    (7, "BUS"),
    (8, "FPE"),
    (10, "USR1"),
    (12, "USR2"),
    (13, "PIPE"),
    (14, "ALRM"),
    (24, "XCPU"),
    (25, "XFSZ"),
    (31, "SYS"),
];
