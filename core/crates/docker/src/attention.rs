//! What is wrong with a container, as far as its list row and its inspect
//! say: what the list paints red, and what Ask Why asks about; and whose
//! checkout a project run in a folder is. Swift's `DockerAttention.Trouble`,
//! `trouble(of:detail:)`, `belongs` and `closeness`.

use crate::detail::ContainerDetail;
use crate::models::{ContainerState, ContainerSummary};

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    OutOfMemory,
    /// Its last exit, when known.
    Restarting(Option<i64>),
    Dead,
    Exited(i64),
    Unhealthy,
    /// Created, and the engine said why it couldn't start it.
    DidNotStart(String),
}

impl Trouble {
    /// As an alert says it: `ran out of memory`, `exited (137)`.
    pub fn detail(&self) -> String {
        match self {
            Trouble::OutOfMemory => "ran out of memory".into(),
            Trouble::Restarting(_) => "keeps restarting".into(),
            Trouble::Dead => "is dead".into(),
            Trouble::Exited(code) => format!("exited ({code})"),
            Trouble::Unhealthy => "is unhealthy".into(),
            Trouble::DidNotStart(_) => "didn't start".into(),
        }
    }

    /// The question an agent is started with.
    pub fn question(&self, name: &str) -> String {
        match self {
            Trouble::OutOfMemory => format!("Why did {name} run out of memory?"),
            Trouble::Restarting(_) => format!("Why does {name} keep restarting?"),
            Trouble::Dead => format!("Why is {name} dead?"),
            Trouble::Exited(code) => format!("Why did {name} exit with code {code}?"),
            Trouble::Unhealthy => format!("Why is {name} unhealthy?"),
            Trouble::DidNotStart(_) => format!("Why didn't {name} start?"),
        }
    }
}

/// The first that holds, in this order: out of memory (only inspect says
/// it), restarting, dead, exited non-zero, unhealthy while it runs, created
/// with the engine's error. `detail` is used only when it is this
/// container's.
pub fn trouble(container: &ContainerSummary, detail: Option<&ContainerDetail>) -> Option<Trouble> {
    let detail = detail.filter(|it| it.id == container.id);
    if detail.and_then(|it| it.state.oom_killed) == Some(true) {
        return Some(Trouble::OutOfMemory);
    }
    let detail_exit = detail.and_then(|it| it.state.exit_code);
    match container.container_state() {
        ContainerState::Restarting => {
            Some(Trouble::Restarting(restarting_exit(&container.status).or(detail_exit)))
        }
        ContainerState::Dead => Some(Trouble::Dead),
        ContainerState::Exited => {
            let code = container.exit_code().or(detail_exit)?;
            (code != 0).then_some(Trouble::Exited(code))
        }
        ContainerState::Running if container.health_status().as_deref() == Some("unhealthy") => {
            Some(Trouble::Unhealthy)
        }
        ContainerState::Created => {
            let error = detail.and_then(|it| it.state.error.as_deref()).map(str::trim);
            error.filter(|it| !it.is_empty()).map(|it| Trouble::DidNotStart(it.to_owned()))
        }
        _ => None,
    }
}

/// `Restarting (1) 5 seconds ago` → 1, as moby writes it.
pub fn restarting_exit(status: &str) -> Option<i64> {
    let rest = status.strip_prefix("Restarting (")?;
    let close = rest.find(')')?;
    crate::compose::swift_int(&rest[..close])
}

/// Whether a project run in `working_dir` is the checkout's — run in it, or
/// the checkout is a folder of it.
pub fn belongs(working_dir: &str, checkout: &str) -> bool {
    if checkout.chars().count() <= 1 || working_dir.chars().count() <= 1 {
        return false;
    }
    working_dir == checkout
        || working_dir.strip_prefix(checkout).is_some_and(|it| it.starts_with('/'))
        || checkout.strip_prefix(working_dir).is_some_and(|it| it.starts_with('/'))
}

/// How closely a tab's checkout matches a project run in `working_dir`,
/// lower first: the folder itself, a checkout inside it, then a repository
/// holding it, the nearest first. A folder above it that is no repository
/// holds every project there is: None.
pub fn closeness(checkout: &str, working_dir: &str, is_repository: bool) -> Option<i64> {
    if !belongs(working_dir, checkout) {
        return None;
    }
    if checkout == working_dir {
        return Some(0);
    }
    if checkout.strip_prefix(working_dir).is_some_and(|it| it.starts_with('/')) {
        return Some(1);
    }
    if !is_repository {
        return None;
    }
    let parts = |path: &str| path.split('/').filter(|it| !it.is_empty()).count() as i64;
    Some(1 + parts(working_dir) - parts(checkout))
}
