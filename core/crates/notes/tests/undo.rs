//! What Overterm wrote into closed notes, put back.

use std::fs;
use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use overterm_notes::index::{Index, Update};
use overterm_notes::obsidian::LinkFormat;
use overterm_notes::rename::Rename;
use overterm_notes::undo::{Done, Kept, Written};
#[cfg(unix)]
use overterm_notes::vault::Problem;
use overterm_notes::vault::Vault;
use tempfile::TempDir;

fn now() -> Timestamp {
    "2026-12-07T10:00:00Z".parse().unwrap()
}

/// A vault with these notes, and where what was done to them is kept.
fn vault(files: &[(&str, &str)]) -> (TempDir, Vault, Kept) {
    let dir = tempfile::Builder::new().prefix("overterm-undo-").tempdir().unwrap();
    let root = dir.path().join("vault");
    fs::create_dir(&root).unwrap();
    for (path, text) in files {
        let place = root.join(path);
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, text).unwrap();
    }
    let (vault, kept) = (Vault::new(&root), Kept::new(&dir.path().join("kept/changes")));
    (dir, vault, kept)
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    let mut names: Vec<String> =
        entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn a_note_is_put_back_while_it_says_what_was_written() {
    let (_dir, vault, kept) = vault(&[("Plan.md", "- [x] a")]);
    let written = vec![Written::new("Plan.md", "- [ ] a", "- [x] a")];
    let done = Done::new("Ticked a task in “Plan”", &vault, now(), written);
    assert_eq!(done.refusal(&vault), None);
    kept.keep(&done, now()).unwrap();

    fs::write(vault.root().join("Plan.md"), "- [x] a\nmore").unwrap();
    let last = kept.last(now()).unwrap();
    let refusal = "“Plan” changed after Overterm wrote it: putting it back would lose that.";
    assert_eq!(last.refusal(&vault).as_deref(), Some(refusal));
    let refused = kept.put_back(&last, &vault, now()).unwrap_err();
    assert_eq!(refused.to_string(), refusal);
    fs::remove_file(vault.root().join("Plan.md")).unwrap();
    assert_eq!(last.refusal(&vault).as_deref(), Some("“Plan” isn't there any more."));

    fs::write(vault.root().join("Plan.md"), "- [x] a").unwrap();
    kept.put_back(&last, &vault, now()).unwrap();
    assert_eq!(vault.read("Plan.md").unwrap(), "- [ ] a");
    assert_eq!(kept.last(now()), None);
}

#[test]
fn a_rename_is_put_back_with_its_links() {
    let (_dir, vault, kept) = vault(&[
        ("Old/Plan.md", "See [[Old/Spec]]"),
        ("Old/Spec.md", ""),
        ("Top.md", "[[Old/Plan]]"),
    ]);
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    let rename = Rename::new(&index, "Old", "New", LinkFormat::Shortest);
    let renamed = rename.run(&vault, &[]).unwrap();
    let written: Vec<Written> = renamed.written.iter().map(Written::from).collect();
    assert_eq!(written.len(), 2);
    let done = Done::new("Moved Old to New", &vault, now(), written).moving("Old", "New");
    kept.keep(&done, now()).unwrap();
    assert_eq!(vault.read("Top.md").unwrap(), "[[Plan]]");

    let last = kept.last(now()).unwrap();
    assert_eq!((&last.written, &last.moved, &last.root), (&done.written, &done.moved, &done.root));
    kept.put_back(&last, &vault, now()).unwrap();
    assert_eq!(vault.read("Old/Plan.md").unwrap(), "See [[Old/Spec]]");
    assert_eq!(vault.read("Top.md").unwrap(), "[[Old/Plan]]");
    assert_eq!((names(&vault.root().join("New")), kept.last(now())), (vec![], None));
}

#[test]
fn a_move_is_undone_while_its_old_place_is_free() {
    let (_dir, vault, _) = vault(&[("Work/Plan.md", "a")]);
    let moved = |from, to| Done::new("Moved", &vault, now(), vec![]).moving(from, to);
    let done = moved("Plan.md", "Work/Plan.md");
    assert_eq!(done.refusal(&vault), None);
    fs::write(vault.root().join("Plan.md"), "b").unwrap();
    let taken = "Something is at the old place of “Plan” now.";
    assert_eq!(done.refusal(&vault).as_deref(), Some(taken));
    fs::remove_file(vault.root().join("Work/Plan.md")).unwrap();
    let gone = "“Plan” isn't where Overterm moved it any more.";
    assert_eq!(done.refusal(&vault).as_deref(), Some(gone));
    // A new case alone, on a disk to which both names are one file.
    assert_eq!(moved("plan.md", "Plan.md").refusal(&vault), None);
}

/// Stopped on the way, what is left is kept where it is by now.
#[cfg(unix)]
#[test]
fn what_is_left_can_be_put_back_later() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, vault, kept) = vault(&[("New/a.md", "a1"), ("In/b.md", "b1"), ("New/c.md", "c1")]);
    let written = vec![
        Written::new("New/a.md", "a0", "a1"),
        Written::new("In/b.md", "b0", "b1"),
        Written::new("New/c.md", "c0", "c1"),
    ];
    let done = Done::new("Moved", &vault, now(), written).moving("Old", "New");
    kept.keep(&done, now()).unwrap();
    let last = kept.last(now()).unwrap();
    // A folder in which nothing can be written.
    let mode = |mode| {
        let permissions = fs::Permissions::from_mode(mode);
        fs::set_permissions(vault.root().join("In"), permissions).unwrap();
    };
    mode(0o500);
    let is_root = fs::write(vault.root().join("In/x"), "").is_ok();
    let stopped = kept.put_back(&last, &vault, now());
    mode(0o700);
    if is_root {
        return;
    }
    assert!(matches!(stopped, Err(Problem::Io { .. })), "{stopped:?}");
    assert_eq!(vault.read("Old/a.md").unwrap(), "a0");
    let left = kept.last(now()).unwrap();
    let paths: Vec<&str> = left.written.iter().map(|it| &*it.path).collect();
    assert_eq!((paths, &left.moved, &*left.label), (vec!["In/b.md", "Old/c.md"], &None, "Moved"));
    kept.put_back(&left, &vault, now()).unwrap();
    assert_eq!(vault.read("In/b.md").unwrap(), "b0");
    assert_eq!((vault.read("Old/c.md").unwrap(), kept.last(now())), ("c0".to_owned(), None));
}

#[test]
fn the_question_says_what_and_when() {
    let (_dir, vault, _) = vault(&[]);
    let ago = |seconds| now() - SignedDuration::from_secs(seconds);
    let note = |path: &str| Written::new(path, "", "x");
    let one = Done::new("Added to “2026-12-07”", &vault, ago(300), vec![note("2026-12-07.md")]);
    assert_eq!(
        one.question(now()),
        "Added to “2026-12-07”, 5 min ago.\nIts note goes back to what it said before: 2026-12-07."
    );
    let notes = (0..10).map(|number| note(&format!("Work/{number}.md"))).collect();
    let many = Done::new("Moved Plan to Work", &vault, ago(7_200), notes);
    assert_eq!(
        many.moving("Plan.md", "Work/Plan.md").question(now()),
        "Moved Plan to Work, 2 h ago.\nMoved back to Plan.md.\n\
         These notes go back to what they said before: 0, 1, 2, 3, 4, 5, 6, 7 and 2 more."
    );
    for (seconds, said) in [(-5, "just now"), (59, "just now"), (200_000, "2 d ago")] {
        let done = Done::new("x", &vault, ago(seconds), vec![]);
        assert_eq!(done.question(now()), format!("x, {said}."));
    }
}

#[test]
fn the_newest_are_kept_for_a_week() {
    let (dir, vault, kept) = vault(&[]);
    let folder = dir.path().join("kept/changes");
    let done = |label: &str, at| Done::new(label, &vault, at, vec![Written::new("a.md", "b", "a")]);
    assert_eq!((kept.last(now()), folder.exists()), (None, false));
    // Nothing was done: nothing is kept.
    kept.keep(&Done::new("none", &vault, now(), vec![]), now()).unwrap();
    assert!(!folder.exists());

    for number in 0..Kept::MOST + 3 {
        // Two in each moment.
        let at = now() + SignedDuration::from_secs(number as i64 / 2);
        kept.keep(&done(&number.to_string(), at), now()).unwrap();
    }
    assert_eq!((kept.last(now()).unwrap().label, names(&folder).len()), ("22".to_owned(), 20));
    #[cfg(unix)]
    for (place, mode) in [(folder.clone(), 0o700), (folder.join(&names(&folder)[0]), 0o600)] {
        let about = fs::metadata(place).unwrap();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o777, mode);
    }
    kept.forget(&kept.last(now()).unwrap());
    assert_eq!(kept.last(now()).unwrap().label, "21");

    // One that can't be read isn't the last.
    fs::write(folder.join("9999999999999-000.json"), "{}").unwrap();
    assert_eq!(kept.last(now()).unwrap().label, "21");
    fs::remove_file(folder.join("9999999999999-000.json")).unwrap();
    // A week later they go, with nothing written and nothing asked.
    let old = now() - SignedDuration::from_hours(8 * 24);
    fs::write(folder.join(format!("{}-000.json", old.as_millisecond())), "{}").unwrap();
    kept.sweep(now());
    assert_eq!(names(&folder).len(), 19);
    kept.sweep(now() + Kept::LONGEST + SignedDuration::from_secs(5));
    assert_eq!(names(&folder).len(), 12);

    kept.forget_all().unwrap();
    assert!(!folder.exists());
    kept.forget_all().unwrap();
}
