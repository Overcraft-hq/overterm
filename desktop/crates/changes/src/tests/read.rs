//! git itself, in repositories of the tests' own.

use futures::executor::block_on;
use overterm_git::status::Kind;

use super::{Home, git_in, numbered};
use crate::card::{Action, Side};
use crate::read::{Failure, line_count};
use crate::scope::{Comparison, Scope};

#[test]
fn what_is_uncommitted_is_counted() {
    let home = Home::new();
    home.write("shop/src/prices.rs", &numbered(1..=22).replace("line 3\n", "LINE 3\n"));
    home.write("shop/notes.txt", "one\ntwo\nthree");
    home.write("shop/picture.png", "\u{0}\u{1}\u{2}");
    home.git(&["add", "src/prices.rs"]);
    let read = block_on(home.reader().read(&home.shop(), false, false)).unwrap();
    let said: Vec<_> = read
        .files
        .iter()
        .map(|it| (it.path.as_str(), it.kind, it.added, it.removed, it.staged))
        .collect();
    assert_eq!(
        said,
        [
            ("notes.txt", Kind::Untracked, Some(3), Some(0), false),
            ("picture.png", Kind::Untracked, None, None, false),
            ("src/prices.rs", Kind::Modified, Some(3), Some(1), true),
        ]
    );
    assert_eq!((read.branch.as_deref(), read.head.is_some()), (Some("main"), true));
    // Not asked for the branch: nothing of it is read.
    assert_eq!((read.comparison, read.branch_files.len()), (Comparison::NoBase, 0));
}

#[test]
fn a_folder_in_no_repository_says_so() {
    let home = Home::new();
    let elsewhere = home.path("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let reader = home.reader();
    assert_eq!(block_on(reader.read(&elsewhere, true, false)), Err(Failure::NotARepository));
    assert!(!block_on(reader.is_work_tree(&elsewhere)));
    assert!(block_on(reader.is_work_tree(&home.shop())));
}

#[test]
fn before_the_first_commit_the_empty_tree_is_the_base() {
    let home = Home::new();
    let fresh = home.path("fresh");
    git_in(&fresh, &home.platform, &["init", "--quiet", "--initial-branch=main"]);
    home.write("fresh/a.txt", "a\nb\n");
    git_in(&fresh, &home.platform, &["add", "a.txt"]);
    let read = block_on(home.reader().read(&fresh, true, false)).unwrap();
    assert_eq!((read.files[0].kind, read.files[0].added), (Kind::Added, Some(2)));
    assert_eq!((read.head, read.comparison), (None, Comparison::NoCommits));
}

#[test]
fn a_branch_is_compared_with_where_it_left_main() {
    let home = Home::new();
    let read = block_on(home.reader().read(&home.shop(), true, false)).unwrap();
    assert_eq!(read.comparison, Comparison::OnBase("main".into()));
    assert_eq!(read.shown_scope(Scope::Branch), Scope::Uncommitted);
    home.git(&["checkout", "--quiet", "-b", "fix/prices"]);
    home.write("shop/src/prices.rs", &numbered(1..=21));
    home.git(&["commit", "--quiet", "--all", "--message=eleven"]);
    home.write("shop/src/tax.rs", "x\n");
    let read = block_on(home.reader().read(&home.shop(), true, false)).unwrap();
    let Comparison::Since { base, .. } = &read.comparison else { panic!("{:?}", read.comparison) };
    assert_eq!(base, "main");
    let branch: Vec<_> = read.branch_files.iter().map(|it| (it.path.as_str(), it.added)).collect();
    assert_eq!(branch, [("src/prices.rs", Some(1)), ("src/tax.rs", Some(1))]);
    assert_eq!(read.commits.iter().map(|it| it.subject.as_str()).collect::<Vec<_>>(), ["eleven"]);
    assert_eq!(read.shown(Scope::Branch).len(), 2);
    assert_eq!(read.shown(Scope::Uncommitted).len(), 1);
}

#[test]
fn a_card_stages_a_hunk_and_picked_lines() {
    let home = Home::new();
    let reader = home.reader();
    let shop = home.shop();
    home.write(
        "shop/src/prices.rs",
        &numbered(1..=20)
            .replace("line 2\n", "LINE 2\n")
            .replace("line 15\n", "LINE 15\nline 15.5\n"),
    );
    let read = block_on(reader.read(&shop, false, false)).unwrap();
    let card = block_on(reader.card(&shop, &read.files[0], None, 100));
    assert_eq!(card.hunks.len(), 2, "{:#?}", card.lines);
    let (first, hunk) = card.hunks.iter().next().map(|(id, it)| (*id, it.clone())).unwrap();
    block_on(reader.apply(&shop, &hunk, Action::Stage)).unwrap();
    assert!(home.git(&["diff", "--cached"]).contains("+LINE 2"));
    // Staged now: the card says which part is.
    let read = block_on(reader.read(&shop, false, false)).unwrap();
    let card = block_on(reader.card(&shop, &read.files[0], None, 100));
    let sides: Vec<Side> = card.hunks.values().map(|it| it.side).collect();
    assert_eq!(sides, [Side::Staged, Side::Unstaged]);
    assert!(card.unstaged_from.is_some() && first != usize::MAX);
    // One line of the other hunk alone.
    let id = card.lines.iter().find(|it| it.text == "line 15.5").unwrap().id;
    let mut picks = crate::card::Picks::default();
    card.pick(&mut picks, id, false);
    let lines = card.picked_hunk(&picks, Action::Stage).unwrap();
    block_on(reader.apply(&shop, &lines, Action::Stage)).unwrap();
    let staged = home.git(&["diff", "--cached"]);
    assert!(staged.contains("+line 15.5") && !staged.contains("+LINE 15"), "{staged}");
    // Taken back out of the index, the file keeps it.
    let read = block_on(reader.read(&shop, false, false)).unwrap();
    let card = block_on(reader.card(&shop, &read.files[0], None, 100));
    let staged: Vec<_> =
        card.hunks.values().filter(|it| it.side == Side::Staged).cloned().collect();
    assert_eq!(staged.len(), 2);
    for hunk in staged.iter().rev() {
        block_on(reader.apply(&shop, hunk, Action::Unstage)).unwrap();
    }
    assert_eq!(home.git(&["diff", "--cached"]), "");
    assert!(home.read("shop/src/prices.rs").contains("line 15.5"));
    // Discarded, the file loses it.
    let card = block_on(reader.card(&shop, &read.files[0], None, 100));
    let unstaged = card.hunks.values().next().unwrap().clone();
    block_on(reader.apply(&shop, &unstaged, Action::Discard)).unwrap();
    assert!(!home.read("shop/src/prices.rs").contains("LINE 2"));
}

#[test]
fn a_name_with_brackets_is_that_name_alone() {
    let home = Home::new();
    home.write("shop/page[1].txt", "a\n");
    home.write("shop/page1.txt", "b\n");
    home.git(&["add", "--all"]);
    home.git(&["commit", "--quiet", "--message=pages"]);
    home.write("shop/page[1].txt", "A\n");
    home.write("shop/page1.txt", "B\n");
    let reader = home.reader();
    let read = block_on(reader.read(&home.shop(), false, false)).unwrap();
    let file = read.files.iter().find(|it| it.path == "page[1].txt").unwrap();
    let card = block_on(reader.card(&home.shop(), file, None, 100));
    let patch = &card.hunks.values().next().unwrap().patch;
    assert!(patch.contains("+A") && !patch.contains("+B"), "{patch}");
}

#[test]
fn an_untracked_card_is_its_whole_file() {
    let home = Home::new();
    home.write("shop/new.rs", "a\nb\n");
    let reader = home.reader();
    let read = block_on(reader.read(&home.shop(), false, false)).unwrap();
    let card = block_on(reader.card(&home.shop(), &read.files[0], None, 100));
    let added: Vec<&str> = card
        .lines
        .iter()
        .filter(|it| !it.text.is_empty() && it.new.is_some())
        .map(|it| it.text.as_str())
        .collect();
    assert_eq!(added, ["a", "b"]);
    let hunk = card.hunks.values().next().unwrap().clone();
    block_on(reader.apply(&home.shop(), &hunk, Action::Stage)).unwrap();
    assert!(home.git(&["status", "--porcelain"]).contains("A  new.rs"));
}

#[test]
fn lines_are_counted_in_small_text_files_only() {
    let home = Home::new();
    home.write("a", "");
    home.write("b", "one");
    home.write("c", "one\ntwo\n");
    home.write("d", "one\u{0}");
    assert_eq!(
        ["a", "b", "c", "d"].map(|it| line_count(&home.path(it))),
        [Some(0), Some(1), Some(2), None]
    );
    std::fs::write(home.path("e"), vec![b'a'; (1 << 20) + 1]).unwrap();
    assert_eq!(line_count(&home.path("e")), None);
    assert_eq!(line_count(&home.path("nothing")), None);
}

#[test]
fn a_worktrees_git_folders_are_outside_it() {
    let home = Home::new();
    let reader = home.reader();
    assert!(block_on(reader.outside(&home.shop())).is_empty());
    let other = home.path("other");
    home.git(&["worktree", "add", "--quiet", "-b", "other", other.to_str().unwrap()]);
    let outside = block_on(reader.outside(&other));
    assert_eq!(outside.len(), 2, "{outside:?}");
    assert!(
        outside.iter().all(|it| it.starts_with(home.shop().canonicalize().unwrap().join(".git")))
    );
}
