//! The board, as a person finds it in the morning.

use jiff::Timestamp;
use overterm_layout::Mark;
use overterm_tasks::board::{Column, Row, Tab, Worktree, rows};
use overterm_tasks::{Archived, PullRequest, PullRequestState, Task};

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

fn task(name: &str, text: &str, second: i64) -> Task {
    let mut task =
        Task::new(format!("/r/shop-{name}"), "/r/shop", format!("feat/{name}"), at(second));
    task.text = text.to_owned();
    task
}

fn tab(id: u8, folder: &str, mark: Mark, is_working: bool) -> Tab<u8> {
    Tab { id, folder: folder.into(), mark, is_working }
}

fn pull_request(number: u64, state: PullRequestState) -> Option<PullRequest> {
    Some(PullRequest { number, state })
}

#[test]
fn each_worktree_has_a_row_in_its_column() {
    let mut reviewed = task("a", "Old\nbut open", 1);
    reviewed.pull_request = pull_request(7, PullRequestState::Merged);
    let mut archived = task("b", "Put away", 9);
    archived.archived = Some(Archived { at: at(10), head: None, is_committed: false });
    archived.pull_request = pull_request(3, PullRequestState::Open);
    let tasks = [
        reviewed,
        archived,
        // In the folder that the archived one had.
        task("b", "New", 2),
        task("c", "", 3),
        task("d", "Works", 4),
        task("e", "Later", 5),
    ];
    let by_hand = |path: &str, branch: Option<&str>| Worktree {
        path: path.into(),
        branch: branch.map(str::to_owned),
        pull_request: None,
    };
    let mut open = by_hand("/r/shop-a", Some("feat/a"));
    open.pull_request = pull_request(7, PullRequestState::Open);
    let worktrees = [open, by_hand("/r/x", Some("mine")), by_hand("/r/shop-c/nested", None)];
    let tabs = [
        tab(1, "/r/shop-b", Mark::None, true),
        tab(2, "/r/shop-b/src", Mark::Waiting, false),
        tab(3, "/r/shop-d", Mark::Done, true),
        tab(4, "/r/shop-c/nested/src", Mark::Done, false),
        tab(5, "/r/shop", Mark::Waiting, false),
    ];
    let rows = rows(&tasks, &worktrees, &tabs);
    let said: Vec<_> =
        rows.iter().map(|row| (row.title, row.column, row.tab.copied(), row.tabs)).collect();
    assert_eq!(
        said,
        [
            ("New", Column::NeedsYou, Some(2), 2),
            ("Works", Column::Working, Some(3), 1),
            ("Old", Column::InReview, None, 0),
            ("nested", Column::Open, Some(4), 1),
            ("Later", Column::NoTab, None, 0),
            ("feat/c", Column::NoTab, None, 0),
            ("mine", Column::NoTab, None, 0),
            ("Put away", Column::Archived, None, 0),
        ]
    );
    let number = |row: &Row<'_, u8>| row.pull_request.map(|it| it.number);
    assert_eq!((number(&rows[2]), number(&rows[7])), (Some(7), Some(3)));
    assert_eq!(rows.iter().filter(|row| row.task.is_none()).count(), 2);
    assert_eq!(Column::ALL.map(Column::title)[..2], ["Needs You", "Working"]);
    assert!(Column::ALL.is_sorted());
}

#[test]
fn what_a_tab_says_comes_before_its_pull_request() {
    let column = |tab: Option<(Mark, bool)>, state: Option<PullRequestState>| {
        let mut task = task("a", "", 0);
        task.pull_request = state.and_then(|state| pull_request(1, state));
        let tabs: Vec<_> = tab.map(|(mark, works)| its_tab(mark, works)).into_iter().collect();
        rows(&[task], &[], &tabs)[0].column
    };
    use PullRequestState::{Closed, Draft, Merged, Open};
    assert_eq!(column(Some((Mark::Waiting, true)), Some(Merged)), Column::NeedsYou);
    assert_eq!(column(Some((Mark::Failed, false)), None), Column::NeedsYou);
    assert_eq!(column(Some((Mark::None, true)), Some(Merged)), Column::Working);
    assert_eq!(column(Some((Mark::Done, false)), Some(Draft)), Column::InReview);
    assert_eq!(column(None, Some(Open)), Column::InReview);
    assert_eq!(column(Some((Mark::None, false)), Some(Closed)), Column::Done);
    assert_eq!(column(None, Some(Merged)), Column::Done);
    assert_eq!(column(Some((Mark::Done, false)), None), Column::Open);
    assert_eq!(column(None, None), Column::NoTab);
}

fn its_tab(mark: Mark, is_working: bool) -> Tab<u8> {
    tab(0, "/r/shop-a", mark, is_working)
}
