//! A repository's pull requests, one list for the whole app (Swift's
//! `WorktreeModel.pullRequests`): Overgit's Pull Requests section, the CI
//! mark on a tab and the agents' git tools all read it, so gh is asked once
//! a minute for a repository however many of them want it.
//!
//! The list is every open one, then the newest of all for the merged (as
//! Swift asks: the newest 60 alone left out every open pull request older
//! than the last 60 merged). A failed read keeps the list there was; what
//! gh said stands only while there is none.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use overterm_platform::process::{Cancel, Runner};

use crate::program::{self, Gh};
use crate::pull_request::{LIST_FIELDS, Summary};

/// How long a list answers again without gh.
pub const AGE: Duration = Duration::from_secs(60);
/// Open pull requests asked for at most — more than a repository has open.
pub const MOST_OPEN: usize = 500;
/// The newest of every state, for those merged.
pub const RECENT: usize = 60;

/// `gh pr list` of every open one.
pub fn open_arguments() -> Vec<String> {
    let most = MOST_OPEN.to_string();
    ["pr", "list", "--state", "open", "--limit", &most, "--json", LIST_FIELDS]
        .map(str::to_owned)
        .to_vec()
}

/// `gh pr list` of the newest, whatever their state.
pub fn recent_arguments() -> Vec<String> {
    let most = RECENT.to_string();
    ["pr", "list", "--state", "all", "--limit", &most, "--json", LIST_FIELDS]
        .map(str::to_owned)
        .to_vec()
}

/// What a repository's list says now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// Newest first: the open ones, and the newest of the others.
    pub list: Vec<Summary>,
    /// Why there is none: only while there is none.
    pub why: Option<String>,
    /// It was read from gh by this ask, not kept from an earlier one.
    pub is_fresh: bool,
}

impl Listed {
    /// The pull request to show per head branch.
    pub fn by_branch(&self) -> BTreeMap<String, Summary> {
        Summary::by_branch(&self.list)
    }

    /// Those still open or a draft, newest first.
    pub fn open(&self) -> Vec<Summary> {
        self.list.iter().filter(|it| it.state.is_live()).cloned().collect()
    }
}

#[derive(Default)]
struct Kept {
    lists: HashMap<PathBuf, (Instant, Vec<Summary>)>,
    failures: HashMap<PathBuf, String>,
}

/// The lists by repository, shared: clones are the same.
#[derive(Clone, Default)]
pub struct PullLists(Arc<Mutex<Kept>>);

impl std::fmt::Debug for PullLists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PullLists")
    }
}

/// A repository as the lists know it: the folder git keeps its objects in,
/// links followed — every worktree of one repository has the same.
pub fn key(common_dir: &Path) -> PathBuf {
    std::fs::canonicalize(common_dir).unwrap_or_else(|_| common_dir.to_owned())
}

impl PullLists {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The list read less than [`AGE`] ago.
    pub fn fresh(&self, repository: &Path) -> Option<Listed> {
        let kept = self.kept();
        let (at, list) = kept.lists.get(repository)?;
        (at.elapsed() < AGE).then(|| Listed { list: list.clone(), why: None, is_fresh: false })
    }

    /// The list there is, however old; none before the first read.
    pub fn last(&self, repository: &Path) -> Option<Vec<Summary>> {
        self.kept().lists.get(repository).map(|it| it.1.clone())
    }

    /// What gh answered to the two asks, kept: the list, or why there is none.
    pub fn keep(
        &self,
        repository: &Path,
        read: Result<(Vec<Summary>, Vec<Summary>), String>,
    ) -> Listed {
        let mut kept = self.kept();
        let is_fresh = read.is_ok();
        match read {
            Ok((open, recent)) => {
                let list = Summary::merged(&open, &recent);
                kept.lists.insert(repository.to_owned(), (Instant::now(), list));
                kept.failures.remove(repository);
            }
            Err(why) if !kept.lists.contains_key(repository) => {
                kept.failures.insert(repository.to_owned(), why);
            }
            Err(_) => {}
        }
        Listed {
            list: kept.lists.get(repository).map(|it| it.1.clone()).unwrap_or_default(),
            why: kept.failures.get(repository).cloned(),
            is_fresh,
        }
    }

    /// The list, read on this thread where the kept one is older than [`AGE`]
    /// or `force` says so. `top`: a checkout of it, where gh runs.
    pub fn read(
        &self,
        gh: Option<&Gh>,
        top: &Path,
        repository: &Path,
        force: bool,
        cancel: &Cancel,
    ) -> Listed {
        if !force && let Some(it) = self.fresh(repository) {
            return it;
        }
        let read = match gh {
            None => Err(program::GhError::NotInstalled.to_string()),
            Some(gh) => {
                let one = |arguments: Vec<String>| -> Result<Vec<Summary>, String> {
                    let said = gh.run(top, &arguments, cancel).map_err(|it| it.to_string())?;
                    Summary::parse_list(said.as_bytes()).map_err(|it| it.to_string())
                };
                one(open_arguments()).and_then(|open| Ok((open, one(recent_arguments())?)))
            }
        };
        self.keep(repository, read)
    }

    /// The same on `runner`'s threads, awaited.
    pub async fn read_on(
        &self,
        gh: Option<&Gh>,
        runner: &Runner,
        top: &Path,
        repository: &Path,
        force: bool,
    ) -> Listed {
        if !force && let Some(it) = self.fresh(repository) {
            return it;
        }
        let Some(gh) = gh else {
            return self.keep(repository, Err(program::GhError::NotInstalled.to_string()));
        };
        let one = async |arguments: Vec<String>| -> Result<Vec<Summary>, String> {
            let said = program::answer(gh.start(runner, top, &arguments).await)
                .map_err(|it| it.to_string())?;
            Summary::parse_list(said.as_bytes()).map_err(|it| it.to_string())
        };
        let read = match one(open_arguments()).await {
            Ok(open) => one(recent_arguments()).await.map(|recent| (open, recent)),
            Err(why) => Err(why),
        };
        self.keep(repository, read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pull_request::State;

    fn pull(number: i64, branch: &str, state: State) -> Summary {
        Summary::new(number, "A change", branch, state)
    }

    #[test]
    fn a_list_is_kept_a_minute_and_a_failure_stands_only_while_there_is_none() {
        let lists = PullLists::default();
        let shop = Path::new("/shop/.git");
        assert_eq!(lists.fresh(shop), None);
        let failed = lists.keep(shop, Err("gh: not logged in".into()));
        assert_eq!(failed.why.as_deref(), Some("gh: not logged in"));
        assert!(failed.list.is_empty());
        let open = vec![pull(9, "fix", State::Open), pull(8, "draft", State::Draft)];
        let recent = vec![pull(9, "fix", State::Open), pull(7, "old", State::Merged)];
        let read = lists.keep(shop, Ok((open, recent)));
        assert!(read.is_fresh);
        assert_eq!(read.why, None);
        assert_eq!(read.list.iter().map(|it| it.number).collect::<Vec<_>>(), [9, 8, 7]);
        assert_eq!(read.open().len(), 2);
        assert_eq!(read.by_branch().len(), 3);
        let again = lists.fresh(shop).expect("kept");
        assert!(!again.is_fresh);
        assert_eq!(again.list, read.list);
        // A failed read later keeps the list, and says nothing of it.
        let failed = lists.keep(shop, Err("timed out".into()));
        assert_eq!((failed.why, failed.list.len()), (None, 3));
        // Another repository has its own.
        assert_eq!(lists.fresh(Path::new("/cart/.git")), None);
        // The clone is the same lists.
        assert!(lists.clone().fresh(shop).is_some());
    }

    #[test]
    fn without_gh_it_says_so() {
        let lists = PullLists::default();
        let read = lists.read(None, Path::new("/"), Path::new("/x/.git"), false, &Cancel::new());
        assert!(read.list.is_empty());
        assert!(read.why.is_some());
    }
}
