//! The checkouts that the page knows: those of the tabs of every window, and
//! the other worktrees of their repositories, as git lists them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::App;
use overterm_activity::agent::Agent;
use overterm_activity::context::Context;
use overterm_disk::checkout::{Checkout, made_by};
use overterm_disk::system::{Computer, Files as _};
use overterm_git::merged::{self, Reason};
use overterm_git::program::Git;
use overterm_git::worktree;
use overterm_layout::TabId;
use overterm_platform::process::Cancel;

/// A tab that is in a checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OfTab {
    pub id: TabId,
    pub title: String,
    pub group: Option<String>,
    /// As the window knows it.
    pub top: PathBuf,
    pub branch: Option<String>,
    pub agent: Option<&'static str>,
    pub is_running: bool,
}

/// What a list of checkouts says of a tab that is in one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InIt<'a> {
    pub title: &'a str,
    pub group: Option<&'a str>,
    pub top: &'a Path,
    pub branch: Option<&'a str>,
    /// The agent that works in it.
    pub agent: Option<&'static str>,
    pub is_running: bool,
}

impl OfTab {
    pub fn in_it(&self) -> InIt<'_> {
        InIt {
            title: &self.title,
            group: self.group.as_deref(),
            top: &self.top,
            branch: self.branch.as_deref(),
            agent: self.agent,
            is_running: self.is_running,
        }
    }
}

/// What the windows say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tabs {
    pub all: Vec<OfTab>,
    /// Some tab's checkout isn't known yet: the list may miss it.
    pub is_waiting: bool,
}

/// Of all windows. None of them may be at work meanwhile. `context` knows their agents.
pub(crate) fn tabs(context: &Context, cx: &App) -> Tabs {
    let agent = |id: TabId| context.tabs.iter().find(|it| it.id.0 == id.number())?.agent;
    let mut tabs = Tabs::default();
    for window in overterm_window::windows(cx) {
        let Ok(it) = window.read(cx) else { continue };
        let busy: HashSet<_> = it
            .runs_since()
            .filter(|(_, since)| since.is_some())
            .map(|(terminal, _)| terminal.entity_id())
            .collect();
        let running: HashSet<TabId> = it
            .terminals()
            .filter(|(_, terminal)| busy.contains(&terminal.entity_id()))
            .map(|(tab, _)| tab)
            .collect();
        for tab in it.tabs().iter() {
            let Some(checkout) = it.checkout(tab) else {
                tabs.is_waiting |= tab.directory.is_some() && !it.knows_checkout(tab);
                continue;
            };
            tabs.all.push(OfTab {
                id: tab.id,
                title: tab.title().to_owned(),
                group: it.tabs().group_of(tab.id).map(|it| it.name.clone()),
                top: checkout.top.clone(),
                branch: checkout.branch.clone(),
                agent: agent(tab.id).map(Agent::name),
                is_running: running.contains(&tab.id),
            });
        }
    }
    tabs
}

/// A worktree as git lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tree {
    path: PathBuf,
    branch: Option<String>,
    is_main: bool,
    /// Why its branch counts as merged.
    merged: Option<String>,
}

/// What the disk and git say of the tabs' checkouts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Listed {
    /// Each checkout's folder without a link on the way to it, and its
    /// repository's.
    tops: HashMap<PathBuf, (PathBuf, PathBuf)>,
    /// By their repository.
    trees: BTreeMap<PathBuf, Vec<Tree>>,
}

fn real(path: &Path) -> Option<PathBuf> {
    Computer.real(path).ok()
}

/// Asks git for each repository once, and for one with worktrees which of them are merged. For a thread that may wait.
pub(crate) fn listed(tops: &[PathBuf], git: Option<&Git>) -> Listed {
    let mut listed = Listed::default();
    for top in tops {
        let Some(path) = real(top) else { continue };
        let is_in = |trees: &[Tree]| trees.iter().any(|it| it.path == path);
        if let Some((repository, _)) = listed.trees.iter().find(|(_, trees)| is_in(trees)) {
            listed.tops.insert(top.clone(), (path, repository.clone()));
            continue;
        }
        let arguments = ["worktree", "list", "--porcelain"];
        let said = git.and_then(|it| it.run(&path, &arguments, &Cancel::new()).ok());
        let all = said.map(|it| worktree::parse(&it.text)).unwrap_or_default();
        let repository = all.iter().find(|it| it.main);
        let repository = repository.and_then(|it| real(Path::new(&it.path)));
        let merged = match git {
            Some(git) if all.len() > 1 => merged::find(git, &path, &all, &Cancel::new()),
            _ => BTreeMap::new(),
        };
        // One whose folder is gone takes no room, and a bare one has no files.
        let trees = all.iter().filter(|it| !it.bare && !it.prunable).filter_map(|it| {
            let path = real(Path::new(&it.path))?;
            let merged = it.branch.as_ref().and_then(|it| merged.get(it)).map(Reason::to_string);
            let merged = merged.filter(|_| !it.main);
            Some(Tree { path, branch: it.branch.clone(), is_main: it.main, merged })
        });
        let trees: Vec<Tree> = trees.collect();
        let repository = repository.unwrap_or_else(|| path.clone());
        if !trees.is_empty() {
            listed.trees.insert(repository.clone(), trees);
        }
        listed.tops.insert(top.clone(), (path, repository));
    }
    listed
}

impl Listed {
    /// The checkout that a tab is in, by the name the page knows it by.
    pub fn path_of(&self, top: &Path) -> Option<&PathBuf> {
        self.tops.get(top).map(|(path, _)| path)
    }

    /// Every checkout with its tabs, in the order of their paths.
    pub fn checkouts<'a>(&self, tabs: impl IntoIterator<Item = InIt<'a>>) -> Arc<[Checkout]> {
        let mut all: BTreeMap<PathBuf, Checkout> = BTreeMap::new();
        let new = |path: &Path, repository: &Path| Checkout {
            path: path.to_owned(),
            repository: repository.to_owned(),
            agent: made_by(path).map(str::to_owned),
            ..Checkout::default()
        };
        for (repository, trees) in &self.trees {
            for tree in trees {
                let (branch, is_main) = (tree.branch.clone(), tree.is_main);
                let merged = tree.merged.clone();
                let it = Checkout { branch, is_main, merged, ..new(&tree.path, repository) };
                all.insert(tree.path.clone(), it);
            }
        }
        for tab in tabs {
            let Some((path, repository)) = self.tops.get(tab.top) else { continue };
            let it = all.entry(path.clone()).or_insert_with(|| new(path, repository));
            // The window's is newer than git's list, which said of the other whether that
            // one is merged.
            if it.branch.as_deref() != tab.branch {
                it.branch = tab.branch.map(str::to_owned);
                it.merged = None;
            }
            if let Some(agent) = tab.agent {
                it.agent = Some(agent.to_owned());
            }
            it.tabs.push(tab.title.to_owned());
            it.is_running |= tab.is_running;
            if let Some(group) = tab.group
                && !it.tab_groups.iter().any(|it| it == group)
            {
                it.tab_groups.push(group.to_owned());
            }
        }
        all.into_values().collect()
    }
}
