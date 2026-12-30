//! The app's one pull request list a repository (`overterm_github::lists`): Overgit's
//! section, the CI mark on a tab and the agents' git tools ask the same, so gh is asked
//! once a minute for a repository, whoever wants it.

use std::sync::LazyLock;

use overterm_github::lists::PullLists;

static LISTS: LazyLock<PullLists> = LazyLock::new(PullLists::default);

/// The lists: every clone is the same.
pub fn lists() -> PullLists {
    LISTS.clone()
}
