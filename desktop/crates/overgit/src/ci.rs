//! CI gone red on a branch a tab has open (Swift's GIT-G5): the tab marked,
//! its words the failed checks, the mark taken away once CI is green again.
//! From the pull request list the panel reads anyway — never a gh call of its
//! own — each read against the last one's (`overterm_github::ci::Failure::change`).
//! A read with nothing in common with the last — the first, or another
//! repository's — sets a baseline: CI already red when the list is first read
//! isn't news. Only what gh could read: a failed list leaves every mark.

use std::collections::{BTreeMap, HashMap};

use gpui::{App, Context, EntityId};
use overterm_agents::attention::{Mark, Source};
use overterm_github::ci::{Change, Failure};
use overterm_github::pull_request::Summary;
use overterm_layout::TabId;
use overterm_window::Workspace;

use crate::panel::OvergitPanel;

/// The last list, and the failures that mark tabs.
#[derive(Default)]
pub(crate) struct CiWatch {
    /// The repository read, and its pull requests by branch.
    seen: Option<(String, BTreeMap<String, Summary>)>,
    pub standing: HashMap<TabId, Failure>,
}

/// What a tab is told: a mark with these words, or none any more.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Told {
    Failed(TabId, String),
    Over(TabId),
}

impl CiWatch {
    /// `tabs`: each tab's id and branch, of the repository the list is of;
    /// `others`: the tabs of the window that aren't — on another
    /// repository, or none.
    pub fn read(
        &mut self,
        repository: &str,
        list: &[Summary],
        tabs: &[(TabId, Option<String>)],
        others: &[TabId],
    ) -> Vec<Told> {
        let now = Summary::by_branch(list);
        let before = match self.seen.take() {
            Some((it, before)) if it == repository => Some(before),
            _ => None,
        };
        self.seen = Some((repository.to_owned(), now.clone()));
        let Some(before) = before.filter(|it| it.keys().any(|key| now.contains_key(key))) else {
            return Vec::new();
        };
        let mut told = Vec::new();
        let recover = |id: TabId, standing: &mut HashMap<TabId, Failure>| {
            standing.remove(&id).map(|_| Told::Over(id))
        };
        for id in others {
            told.extend(recover(*id, &mut self.standing));
        }
        for (id, branch) in tabs {
            let Some(branch) = branch else {
                told.extend(recover(*id, &mut self.standing));
                continue;
            };
            let standing = self.standing.get(id);
            match Failure::change(before.get(branch), now.get(branch), standing) {
                Change::None => {}
                Change::Failed(failure) => {
                    told.push(Told::Failed(*id, overterm_agents::shown::line(&failure.note())));
                    self.standing.insert(*id, failure);
                }
                Change::Rerunning(failure) => {
                    self.standing.insert(*id, failure);
                }
                Change::Recovered => told.extend(recover(*id, &mut self.standing)),
            }
        }
        told
    }
}

impl OvergitPanel {
    /// The list just read, told to the window's tabs.
    pub(crate) fn tell_ci(&mut self, list: &[Summary], cx: &mut Context<Self>) {
        let Some(front) = self.front.clone() else { return };
        let Some(workspace) = self.workspace.upgrade() else { return };
        let (tabs, others, repository) = {
            let workspace = workspace.read(cx);
            let checkout = |tab| workspace.checkout(tab);
            let all = workspace.tabs().iter();
            let repository = all
                .clone()
                .filter_map(checkout)
                .find(|it| it.top == front)
                .and_then(|it| it.repository.clone());
            let Some(repository) = repository else { return };
            let (mut tabs, mut others) = (Vec::new(), Vec::new());
            for tab in all {
                match checkout(tab) {
                    Some(it) if it.repository.as_deref() == Some(&repository) => {
                        tabs.push((tab.id, it.branch.clone()));
                    }
                    _ => others.push(tab.id),
                }
            }
            (tabs, others, repository)
        };
        let told = self.ci.read(&repository, list, &tabs, &others);
        if !told.is_empty() {
            tell(workspace.entity_id(), told, cx);
        }
    }
}

/// Marks the tabs, or takes their marks away, in the window that is this workspace's.
fn tell(workspace: EntityId, told: Vec<Told>, cx: &mut App) {
    let handle = overterm_window::windows(cx)
        .into_iter()
        .find(|it| it.entity(cx).is_ok_and(|it| it.entity_id() == workspace));
    let Some(handle) = handle else { return };
    let _ = handle.update(cx, |window: &mut Workspace, own, cx| {
        for told in told {
            let (Told::Failed(id, _) | Told::Over(id)) = &told;
            let Some(pane) = window.tabs().get(*id).map(|it| it.focused) else { continue };
            match &told {
                Told::Failed(_, words) => {
                    window.tell(pane, Source::Checks, Mark::Failed, words, own, cx);
                }
                Told::Over(_) => window.tell_no_more(pane, Source::Checks, cx),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use overterm_github::pull_request::{Check, CheckState, CheckSummary, State};

    use super::*;

    fn pull(branch: &str, head: &str, failing: &[&str], pending: usize) -> Summary {
        let mut it = Summary::new(7, "Faster prices", branch, State::Open);
        it.head_oid = Some(head.to_owned());
        let failing: Vec<Check> = failing
            .iter()
            .map(|name| Check {
                name: (*name).to_owned(),
                state: CheckState::Failure,
                url: None,
                workflow: None,
            })
            .collect();
        it.checks = CheckSummary { failed: failing.len(), pending, failing, ..Default::default() };
        it
    }

    #[test]
    fn red_marks_the_tabs_on_its_branch_and_green_takes_it_away() {
        let (fix, main, elsewhere) = (TabId::new(), TabId::new(), TabId::new());
        let tabs = [(fix, Some("fix".to_owned())), (main, Some("main".to_owned()))];
        let mut watch = CiWatch::default();
        // The first list is a baseline: red already isn't news.
        let red = [pull("fix", "a", &["Lint"], 0)];
        assert_eq!(watch.read("shop", &red, &tabs, &[elsewhere]), []);
        let green = [pull("fix", "b", &[], 0)];
        assert_eq!(watch.read("shop", &green, &tabs, &[elsewhere]), []);
        let red = [pull("fix", "c", &["Lint", "Test"], 0)];
        assert_eq!(
            watch.read("shop", &red, &tabs, &[elsewhere]),
            [Told::Failed(fix, "CI failed: Lint and 1 more".into())]
        );
        assert_eq!(watch.read("shop", &red, &tabs, &[elsewhere]), [], "the same red once");
        // A push: running again keeps the mark, then green takes it.
        let going = [pull("fix", "d", &[], 1)];
        assert_eq!(watch.read("shop", &going, &tabs, &[elsewhere]), []);
        assert!(watch.standing[&fix].rerunning);
        let green = [pull("fix", "d", &[], 0)];
        assert_eq!(watch.read("shop", &green, &tabs, &[elsewhere]), [Told::Over(fix)]);
        assert!(watch.standing.is_empty());
    }

    #[test]
    fn another_repository_is_a_baseline_and_a_tab_that_left_loses_its_mark() {
        let fix = TabId::new();
        let mut watch = CiWatch::default();
        let on_fix = [(fix, Some("fix".to_owned()))];
        watch.read("shop", &[pull("fix", "a", &[], 0)], &on_fix, &[]);
        let red = [pull("fix", "b", &["Lint"], 0)];
        assert_eq!(watch.read("shop", &red, &on_fix, &[]).len(), 1);
        // Another repository's list says nothing of this one's tabs.
        assert_eq!(watch.read("cart", &red, &[], &[fix]), []);
        // Back, the tab is no longer on the repository: its mark goes.
        watch.read("shop", &red, &[], &[fix]);
        assert_eq!(watch.read("shop", &red, &[], &[fix]), [Told::Over(fix)]);
    }
}
