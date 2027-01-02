//! Git's and GitHub's tools (`overterm_agent_tools::git`): a pane's checkout, and what
//! the agents working in a checkout said of themselves.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use overterm_agents::told::Line;
use overterm_bridge::Feature;
use overterm_git::program::Git;
use overterm_github::program::Gh;
use overterm_terminal::Launch;

use super::Known;

impl overterm_agent_tools::git::GitHost for Known {
    fn checkout(&self, pane: &str) -> Option<PathBuf> {
        overterm_terraform_agents::Host::checkout(self, pane)
    }

    fn lines(&self, checkout: &Path) -> Vec<Line> {
        let said: Vec<(Arc<str>, Line)> = self
            .panes()
            .iter()
            .filter_map(|(name, pane)| Some((name.clone(), pane.line.clone()?)))
            .collect();
        let same = |it: &Path| std::fs::canonicalize(it).is_ok_and(|it| it == checkout);
        let mut lines: Vec<Line> = said
            .into_iter()
            .filter(|(name, _)| {
                overterm_terraform_agents::Host::checkout(self, name).is_some_and(|it| same(&it))
            })
            .map(|it| it.1)
            .collect();
        lines.sort_by_key(|it| std::cmp::Reverse(it.since));
        lines
    }

    fn shares_names(&self) -> bool {
        self.set().worktree_names
    }
}

pub(super) fn feature(known: &Arc<Known>, launch: &Launch) -> Feature {
    let (environment, on) = (launch.platform.environment(), known.clone());
    let git = Git::new(&launch.processes, &environment);
    let gh = Gh::find(&launch.processes, &environment);
    let lists = crate::pulls::lists();
    overterm_agent_tools::git::feature(known.clone(), git, gh, lists, move || on.set().git)
}
