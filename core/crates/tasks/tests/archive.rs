//! What is asked before a task is put away, and where it is put again.

use std::path::Path;

use jiff::Timestamp;
use overterm_tasks::Task;
use overterm_tasks::archive::{Facts, message, place};

fn facts() -> Facts {
    Facts { name: "shop-a".to_owned(), branch: Some("feat/a".to_owned()), ..Facts::default() }
}

#[test]
fn nothing_that_isnt_committed_is_lost_unasked() {
    let clean = facts();
    assert_eq!((clean.refusal(false), clean.commit_box()), (None, None));
    assert_eq!(clean.title(), "Archive “shop-a”?");
    assert_eq!(
        clean.detail(),
        "Removes its worktree. Its branch feat/a is kept, and the task stays on the board as \
         archived, to restore later."
    );
    let changed = Facts {
        uncommitted: 2,
        command: Some("make down".to_owned()),
        frees: Some("Frees 1 GB.".to_owned()),
        ..facts()
    };
    assert_eq!(changed.refusal(true), None);
    let refused = changed.refusal(false).unwrap();
    assert!(refused.contains("2 files not committed") && refused.contains("lost"), "{refused}");
    assert_eq!(changed.commit_box().unwrap(), "Commit its 2 files to feat/a first");
    let detail = changed.detail();
    let parts =
        [" Frees 1 GB. First “make down” runs in a tab of it. It has 2 files", "tick the box"];
    assert!(parts.iter().all(|part| detail.contains(part)), "{detail}");
    let one = Facts { uncommitted: 1, ..facts() };
    assert_eq!(one.commit_box().unwrap(), "Commit its 1 file to feat/a first");
}

#[test]
fn the_main_checkout_and_one_on_no_branch_stay() {
    let main = Facts { is_main: true, ..facts() };
    let on_none = Facts { branch: None, uncommitted: 1, ..facts() };
    for facts in [main, on_none.clone()] {
        assert!(facts.refusal(true).is_some() && facts.refusal(false).is_some());
    }
    assert_eq!(on_none.commit_box(), None);
}

#[test]
fn the_commit_says_what_was_asked() {
    let mut task = Task::new("/r/a", "/r", "feat/a", Timestamp::UNIX_EPOCH);
    assert!(message(Some(&task)).starts_with("Work in progress: feat/a\n\n"));
    task.text = "Kupon ekle\nsepette".to_owned();
    assert!(message(Some(&task)).starts_with("Work in progress: Kupon ekle\n\nArchived by"));
    assert_eq!(message(None), "Work in progress, archived by Overterm");
}

#[test]
fn it_is_put_where_it_was_or_beside_it() {
    let before = Path::new("/r/shop-a");
    let taken = |names: &'static [&'static str]| {
        move |path: &Path| names.contains(&path.file_name().unwrap().to_str().unwrap())
    };
    let place = |names| place(before, taken(names)).unwrap();
    assert_eq!(place(&[]), before);
    assert_eq!(place(&["shop-a"]), Path::new("/r/shop-a-2"));
    assert_eq!(place(&["shop-a", "shop-a-2", "shop-a-3"]), Path::new("/r/shop-a-4"));
    assert_eq!(overterm_tasks::archive::place(before, |_| true), None);
}
