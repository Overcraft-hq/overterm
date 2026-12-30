//! CI gone red on a branch a tab has open (Swift's GIT-G5): the tab marked,
//! its words the failed checks, the mark taken away once CI is green again.
//! From the app's one pull request list (`overterm_github::lists`, Swift's
//! `WorktreeModel`) — read every minute while the window is in front for the
//! repository of its tab in front, whether or not Overgit or its Pull
//! Requests section shows, and never twice a minute: Overgit, the agents'
//! tools and this ask the same list. Each read against the last one's
//! (`overterm_github::ci::Failure::change`). A read with nothing in common
//! with the last — the first, or another repository's — sets a baseline: CI
//! already red when the list is first read isn't news. Only what gh could
//! read: a failed list leaves every mark.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AppContext as _, Context, EntityId, Task, WeakEntity, Window};
use overterm_agents::attention::{Mark, Source};
use overterm_agents::brief::Brief;
use overterm_field::here;
use overterm_github::ci::{self, Change, Failure};
use overterm_github::lists::{self, Listed, PullLists};
use overterm_github::pull_request::Summary;
use overterm_layout::TabId;
use overterm_window::Workspace;

use crate::read::Reader;

/// How often the list is asked for: as often as it may be read again.
pub const EVERY: Duration = lists::AGE;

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

/// The window's watch over its tabs' CI: the list read every minute while the
/// window is in front, and whatever Overgit read of it meanwhile.
pub(crate) struct CiPoll {
    workspace: WeakEntity<Workspace>,
    reader: Option<Reader>,
    pub(crate) lists: PullLists,
    /// Every window reads, not only the one in front: a run without a person.
    is_isolated: bool,
    pub(crate) watch: CiWatch,
    /// The checkout of the tab in front when last looked.
    front: Option<PathBuf>,
    reading: Option<Task<()>>,
    _ticks: Option<Task<()>>,
    _following: Option<gpui::Subscription>,
}

impl CiPoll {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        reader: Option<Reader>,
        lists: PullLists,
        is_isolated: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let ticks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    return;
                }
            }
        });
        // Another tab in front, in another checkout: its list now, if one is kept.
        let following = workspace.upgrade().map(|it| {
            cx.observe(&it, |this: &mut Self, _, cx| {
                if this.front_checkout(cx).map(|it| it.0) != this.front {
                    this.poll(cx);
                }
            })
        });
        Self {
            workspace,
            reader,
            lists,
            is_isolated,
            watch: CiWatch::default(),
            front: None,
            reading: None,
            _ticks: Some(ticks),
            _following: following,
        }
    }

    /// The failure that marks a tab, while it does.
    pub fn failure(&self, tab: TabId) -> Option<&Failure> {
        self.watch.standing.get(&tab)
    }

    /// The tab in front's checkout and its repository's name.
    fn front_checkout(&self, cx: &App) -> Option<(PathBuf, String)> {
        let workspace = self.workspace.upgrade()?;
        let workspace = workspace.read(cx);
        let checkout = workspace.checkout(workspace.tabs().selected()?)?;
        Some((checkout.top.clone(), checkout.repository.clone()?))
    }

    /// The list read — from what the app keeps, where that is under a minute old — and told.
    pub fn poll(&mut self, cx: &mut Context<Self>) {
        let in_front = self.is_isolated || cx.active_window().is_some();
        let Some(reader) = self.reader.clone().filter(|_| in_front) else { return };
        let Some((top, _)) = self.front_checkout(cx) else {
            self.front = None;
            return;
        };
        self.front = Some(top.clone());
        if self.reading.is_some() {
            return;
        }
        let lists = self.lists.clone();
        let read = cx.background_spawn(async move {
            let repository = reader.repository(&top).await?;
            Some(reader.pull_list(&lists, &top, &repository, false).await)
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                if let Some(read) = read {
                    let front = this.front.clone();
                    this.heard(front.as_deref(), &read, cx);
                }
            });
        }));
    }

    /// Ask an Agent to Fix It (Swift's FLOW-N2): what failed on `tab`'s branch, the failed
    /// steps' log tails (bounded, masked), the workflow files and the commit, handed to Ask an
    /// Agent's sheet over the window — typed by it into the agent the person picks, never sent.
    pub fn ask_to_fix(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(failure) = self.failure(tab).cloned() else { return };
        let Some(reader) = self.reader.clone() else { return };
        let workspace = self.workspace.clone();
        let top = workspace.upgrade().and_then(|it| {
            let it = it.read(cx);
            it.tabs().get(tab).and_then(|tab| it.checkout(tab)).map(|it| it.top.clone())
        });
        let Some(top) = top else { return };
        let (folder, asked) = (top.clone(), failure.clone());
        let read = cx.background_spawn(async move {
            let mut logs = Vec::new();
            for check in asked.failing.iter().take(ci::BRIEF_CHECKS) {
                logs.push(reader.ci_brief_log(&top, check).await);
            }
            ci::brief(&asked, &logs)
        });
        cx.spawn_in(window, async move |_, cx| {
            let text = read.await;
            let brief = Brief {
                subject: failure.note(),
                text,
                question: format!("Fix CI on #{}", failure.number),
                is_made: true,
                folder: Some(folder),
                ..Brief::default()
            };
            here::update(&workspace, cx, |it, window, cx| it.ask_agent(brief, window, cx));
        })
        .detach();
    }

    /// A list read of `checkout`'s repository, here or by Overgit, told to the window's tabs.
    pub fn heard(&mut self, checkout: Option<&Path>, read: &Listed, cx: &mut Context<Self>) {
        // Only what gh could read: no list leaves every mark.
        if read.why.is_some() {
            return;
        }
        let Some(checkout) = checkout else { return };
        let Some(workspace) = self.workspace.upgrade() else { return };
        let (tabs, others, repository) = {
            let workspace = workspace.read(cx);
            let checkout_of = |tab| workspace.checkout(tab);
            let all = workspace.tabs().iter();
            let repository = all
                .clone()
                .filter_map(checkout_of)
                .find(|it| it.top == checkout)
                .and_then(|it| it.repository.clone());
            let Some(repository) = repository else { return };
            let (mut tabs, mut others) = (Vec::new(), Vec::new());
            for tab in all {
                match checkout_of(tab) {
                    Some(it) if it.repository.as_deref() == Some(&repository) => {
                        tabs.push((tab.id, it.branch.clone()));
                    }
                    _ => others.push(tab.id),
                }
            }
            (tabs, others, repository)
        };
        let told = self.watch.read(&repository, &read.list, &tabs, &others);
        if !told.is_empty() {
            tell(workspace.entity_id(), told, cx);
            cx.notify();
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
