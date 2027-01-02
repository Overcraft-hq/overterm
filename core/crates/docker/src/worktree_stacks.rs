//! The repository's worktrees' stacks side by side (Swift's
//! `DockerWorktreeStacks`, DOCK-N1): each worktree's compose project —
//! running or not, its ports (moved for it or the files'), each service's
//! image — from what the engine's list already holds; nothing read for it.
//! Pure.

use std::collections::BTreeMap;

use crate::compose::{ComposeProject, ProjectStatus};
use crate::stats::PublishedPort;

/// A worktree of the repository the panel's checkout is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    /// Its branch, else its folder's name.
    pub name: String,
}

/// How a row's dot is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Good,
    Pending,
    Idle,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub worktree: Worktree,
    /// Its project, the first by name when it has several; None: none made.
    pub project: Option<ComposeProject>,
    pub others: usize,
    /// `running`, `2 of 3 running`, `stopped`, `no stack`.
    pub state: String,
    pub kind: Kind,
    pub ports: Vec<String>,
    /// Ports of its own (Up on Free Ports).
    pub moved: bool,
    /// `web: shop-web`, a service each.
    pub images: Vec<String>,
    pub current: bool,
}

/// Whether `path` is `folder` or inside it.
fn within(folder: &str, path: &str) -> bool {
    let root = folder.strip_suffix('/').unwrap_or(folder);
    path == root || path.strip_prefix(root).is_some_and(|it| it.starts_with('/'))
}

/// One row a worktree, the checkout's first; a project belongs to the
/// deepest worktree holding it (a worktree inside the main one's folder
/// isn't the main one's). A worktree with no stack is a row too, so Up is
/// offered. `moved`: whether a project runs on ports of its own.
pub fn rows(
    worktrees: &[Worktree],
    projects: &[ComposeProject],
    current: Option<&str>,
    remote_host: Option<&str>,
    moved: impl Fn(&ComposeProject) -> bool,
) -> Vec<Row> {
    let owner = |project: &ComposeProject| -> Option<usize> {
        let places: Vec<&str> = project
            .working_dir
            .iter()
            .map(String::as_str)
            .chain(project.config_files.iter().map(String::as_str))
            .collect();
        let mut best: Option<usize> = None;
        for (index, worktree) in worktrees.iter().enumerate() {
            let holds = places.iter().any(|place| within(&worktree.path, place));
            if holds && best.is_none_or(|it| worktrees[it].path.len() < worktree.path.len()) {
                best = Some(index);
            }
        }
        best
    };
    let mut by_worktree: BTreeMap<usize, Vec<&ComposeProject>> = BTreeMap::new();
    for project in projects.iter().filter(|it| !it.planned) {
        if let Some(index) = owner(project) {
            by_worktree.entry(index).or_default().push(project);
        }
    }
    let current = current.map(|it| it.strip_suffix('/').unwrap_or(it));
    let rows = worktrees.iter().enumerate().map(|(index, worktree)| {
        let mut mine = by_worktree.remove(&index).unwrap_or_default();
        mine.sort_by(|a, b| a.name.cmp(&b.name));
        let is_current = Some(worktree.path.strip_suffix('/').unwrap_or(&worktree.path)) == current;
        let Some(project) = mine.first() else {
            return Row {
                worktree: worktree.clone(),
                project: None,
                others: 0,
                state: "no stack".into(),
                kind: Kind::Idle,
                ports: Vec::new(),
                moved: false,
                images: Vec::new(),
                current: is_current,
            };
        };
        let lasting: Vec<_> =
            project.containers().into_iter().filter(|it| !it.is_one_off()).collect();
        let (state, kind) = match project.status() {
            ProjectStatus::Running => ("running".to_owned(), Kind::Good),
            ProjectStatus::Partial => {
                (format!("{} of {} running", project.running(), lasting.len()), Kind::Pending)
            }
            ProjectStatus::Stopped => ("stopped".to_owned(), Kind::Idle),
        };
        let mut ports: Vec<String> = Vec::new();
        for container in &lasting {
            let published =
                PublishedPort::of(container.ports.as_deref().unwrap_or_default(), remote_host);
            for port in published {
                let said = format!("{}→{}", port.host_port, port.container_port);
                if !ports.contains(&said) {
                    ports.push(said);
                }
            }
        }
        let images = project
            .services
            .iter()
            .filter_map(|service| {
                let container = service.containers.iter().find(|it| !it.is_one_off())?;
                Some(format!("{}: {}", service.name, container.image))
            })
            .collect();
        Row {
            worktree: worktree.clone(),
            project: Some((*project).clone()),
            others: mine.len() - 1,
            state,
            kind: if project.failing().is_empty() { kind } else { Kind::Failed },
            ports,
            moved: moved(project),
            images,
            current: is_current,
        }
    });
    let (mut first, rest): (Vec<Row>, Vec<Row>) = rows.partition(|it| it.current);
    first.extend(rest);
    first
}
