//! Files: written as they were read, never over someone else's change.
//! After the Swift app's EditorDocumentTests.

#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]

use std::fs;
use std::path::Path;

use overterm_text::{
    Change, Disk, Document, Edit, Encoding, Kind, OpenError, Outcome, Resolution, SaveError,
};

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().expect("a folder")
}

fn set(document: &mut Document, text: &str) {
    let all = 0..document.buffer().text().len();
    let edit = Edit { changes: vec![Change::new(all, text)], selections: vec![] };
    document.buffer_mut().edit(edit, Kind::Command, &[]).unwrap();
}

fn save(document: &mut Document) -> Result<(), SaveError> {
    let saved = document.save()?.run()?;
    document.saved(saved);
    Ok(())
}

fn look(document: &mut Document) -> Outcome {
    let disk = document.file().unwrap().clone().look().unwrap();
    document.looked(disk, &[])
}

fn holds(path: &Path, text: &str) {
    assert_eq!(fs::read_to_string(path).unwrap(), text);
}

#[test]
fn opened_edited_and_saved() {
    let folder = folder();
    let path = folder.path().join("a.swift");
    fs::write(&path, "let x = 1\n").unwrap();
    let mut document = Document::open(&path).unwrap();
    assert!(!document.is_unsaved());
    set(&mut document, "let x = 2\n");
    assert!(document.is_unsaved());
    let on_its_way = document.save().unwrap();
    // Typed while it is written: still unsaved after.
    set(&mut document, "let x = 3\n");
    document.saved(on_its_way.run().unwrap());
    holds(&path, "let x = 2\n");
    assert!(document.is_unsaved());
    // Our own save is nobody's change, however often a watcher tells of it.
    assert!(matches!(look(&mut document), Outcome::Nothing));
    document.buffer_mut().undo();
    assert!(!document.is_unsaved());
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1, "nothing left beside it");
}

#[test]
fn what_is_no_text_is_said_and_never_written() {
    let folder = folder();
    let path = folder.path().join("a");
    fs::write(&path, [0x89, 0x50, 0x4E, 0x47, 0, 1]).unwrap();
    assert!(matches!(Document::open(&path), Err(OpenError::Binary)));
    // UTF-16 without its mark, and one with half a character.
    fs::write(&path, [0x61, 0, 0x62, 0]).unwrap();
    assert!(matches!(Document::open(&path), Err(OpenError::Binary)));
    fs::write(&path, [0xFF, 0xFE, 0x61, 0, 0x3D, 0xD8]).unwrap();
    assert!(matches!(Document::open(&path), Err(OpenError::Binary)));
    assert!(matches!(Document::open(folder.path()), Err(OpenError::NotAFile)));
    assert!(matches!(Document::open(folder.path().join("none")), Err(OpenError::Io(_))));

    fs::write(&path, b"caf\xE9").unwrap();
    let mut document = Document::open(&path).unwrap();
    assert_eq!(*document.buffer().text(), "café");
    assert_eq!(document.encoding(), Encoding::Latin1);
    assert!(document.read_only().is_some());
    set(&mut document, "cafe");
    assert!(matches!(save(&mut document), Err(SaveError::ReadOnly(_))));
    assert!(document.save_as(folder.path().join("b")).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"caf\xE9");

    let mut console = Document::without_file("select 1");
    set(&mut console, "select 2");
    assert!(!console.is_unsaved());
    assert!(console.save().is_err() && console.save_as(folder.path().join("c")).is_err());
}

#[test]
fn someone_elses_change_is_asked_about() {
    let folder = folder();
    let path = folder.path().join("a.txt");
    fs::write(&path, "mine\n").unwrap();
    let mut document = Document::open(&path).unwrap();
    set(&mut document, "edited\n");
    fs::write(&path, "their\n").unwrap();
    let Err(SaveError::Conflict(conflict)) = save(&mut document) else { panic!("asked") };
    holds(&path, "their\n");
    assert_eq!(*conflict.theirs(), "their\n");
    assert!(document.is_unsaved());

    // Kept ours; but what comes after the answer is asked about again.
    document.resolve(&conflict, Resolution::KeepMine, &[]);
    fs::write(&path, "newer\n").unwrap();
    let Err(SaveError::Conflict(conflict)) = save(&mut document) else { panic!("asked again") };
    document.resolve(&conflict, Resolution::KeepMine, &[]);
    assert!(document.is_unsaved());
    save(&mut document).unwrap();
    holds(&path, "edited\n");

    set(&mut document, "more\n");
    fs::write(&path, "theirs\n").unwrap();
    let Outcome::Ask(conflict) = look(&mut document) else { panic!("asked") };
    document.resolve(&conflict, Resolution::TakeTheirs, &[]);
    assert_eq!(*document.buffer().text(), "theirs\n");
    assert!(!document.is_unsaved());
    document.buffer_mut().undo();
    assert_eq!(*document.buffer().text(), "more\n", "ours is an undo away");
    save(&mut document).unwrap();
    holds(&path, "more\n");
}

#[test]
fn with_nothing_unsaved_the_file_is_followed() {
    let folder = folder();
    let path = folder.path().join("a.txt");
    fs::write(&path, "one").unwrap();
    let mut document = Document::open(&path).unwrap();
    // The same length, the same moment: only its bytes tell.
    fs::write(&path, "two").unwrap();
    assert!(matches!(look(&mut document), Outcome::Reloaded(_)));
    assert_eq!(*document.buffer().text(), "two");
    assert!(!document.is_unsaved());
    // The same bytes again are no change, even with an edit here.
    set(&mut document, "three");
    fs::write(&path, "two").unwrap();
    assert!(matches!(look(&mut document), Outcome::Nothing));
    // And what became the same in both places is nothing to ask.
    fs::write(&path, "three").unwrap();
    assert!(matches!(look(&mut document), Outcome::Reloaded(_)));
    assert!(!document.is_unsaved());

    fs::remove_file(&path).unwrap();
    assert!(matches!(look(&mut document), Outcome::Lost));
    assert!(document.is_unsaved(), "the text is nowhere else");
    save(&mut document).unwrap();
    holds(&path, "three");
    // Something that is no text took its place: it stays.
    fs::write(&path, [0, 1]).unwrap();
    set(&mut document, "four");
    assert!(matches!(save(&mut document), Err(SaveError::NotText)));
    assert_eq!(fs::read(&path).unwrap(), [0, 1]);
}

#[test]
fn a_settled_file_is_told_by_the_system_alone() {
    let folder = folder();
    let path = folder.path().join("a.txt");
    fs::write(&path, "one").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let touch = |time| fs::File::options().write(true).open(&path).unwrap().set_modified(time);
    touch(old).unwrap();
    let mut document = Document::open(&path).unwrap();
    assert!(matches!(look(&mut document), Outcome::Nothing));
    touch(old + std::time::Duration::from_secs(9)).unwrap();
    assert!(matches!(look(&mut document), Outcome::Nothing), "touched, not changed");
    // An older file put in its place is a change as well.
    fs::write(&path, "two").unwrap();
    touch(old - std::time::Duration::from_secs(9)).unwrap();
    assert!(matches!(look(&mut document), Outcome::Reloaded(_)));
}

#[test]
fn another_file_in_its_place_is_seen_even_of_the_same_length_and_time() {
    let folder = folder();
    let (path, other) = (folder.path().join("a.txt"), folder.path().join("b.txt"));
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let write = |path: &Path, text| {
        fs::write(path, text).unwrap();
        fs::File::options().write(true).open(path).unwrap().set_modified(old).unwrap();
    };
    write(&path, "one");
    let mut document = Document::open(&path).unwrap();
    // As an archive unpacked, or a copy that keeps the times.
    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&other, "two");
    fs::rename(&other, &path).unwrap();
    assert!(matches!(look(&mut document), Outcome::Reloaded(_)));
}

#[test]
fn save_as_goes_to_the_new_file_and_follows_it() {
    let folder = folder();
    let (path, copy) = (folder.path().join("a.txt"), folder.path().join("b.md"));
    fs::write(&path, "\u{FEFF}one\r\n").unwrap();
    fs::write(&copy, "there already").unwrap();
    let mut document = Document::open(&path).unwrap();
    set(&mut document, "two\r\n");
    let saved = document.save_as(&copy).unwrap().run().unwrap();
    document.saved(saved);
    assert_eq!(document.file().unwrap().path(), copy);
    assert!(!document.is_unsaved());
    holds(&copy, "\u{FEFF}two\r\n");
    holds(&path, "\u{FEFF}one\r\n");
}

#[test]
fn a_read_only_file_is_not_replaced() {
    let folder = folder();
    let path = folder.path().join("a.txt");
    fs::write(&path, "one").unwrap();
    let mut document = Document::open(&path).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).unwrap();
    set(&mut document, "two");
    assert!(matches!(save(&mut document), Err(SaveError::Io(_))));
    holds(&path, "one");
    // For Windows to remove the folder.
    #[allow(clippy::permissions_set_readonly_false, reason = "a test's own file")]
    permissions.set_readonly(false);
    fs::set_permissions(&path, permissions).unwrap();
}

#[cfg(unix)]
#[test]
fn permissions_and_links_stay_and_a_pipe_is_not_waited_for() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = folder();
    let at = |name: &str| folder.path().join(name);
    fs::write(at("real.sh"), "one\n").unwrap();
    fs::set_permissions(at("real.sh"), fs::Permissions::from_mode(0o751)).unwrap();
    symlink("real.sh", at("link")).unwrap();
    symlink(at("link"), at("link to it")).unwrap();
    let mut document = Document::open(at("link to it")).unwrap();
    set(&mut document, "two\n");
    save(&mut document).unwrap();
    assert_eq!(fs::read_link(at("link")).unwrap(), Path::new("real.sh"));
    assert_eq!(fs::read_link(at("link to it")).unwrap(), at("link"));
    holds(&at("real.sh"), "two\n");
    let mode = |name| fs::metadata(at(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode("real.sh"), 0o751);

    // A link to nothing: the file it names is made, as any new file is.
    symlink("new", at("dangling")).unwrap();
    let saved = document.save_as(at("dangling")).unwrap().run().unwrap();
    document.saved(saved);
    assert!(fs::symlink_metadata(at("dangling")).unwrap().is_symlink());
    fs::write(at("plain"), "").unwrap();
    assert_eq!(mode("new"), mode("plain"));

    symlink("round", at("round")).unwrap();
    assert!(document.save_as(at("round")).unwrap().run().is_err());

    let pipe = at("pipe");
    // Opened as a file is, it would wait for a writer for good.
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.is_ok_and(|made| made.success()));
    assert!(matches!(Document::open(&pipe), Err(OpenError::NotAFile)));
}

#[test]
fn looking_changes_nothing() {
    let folder = folder();
    let path = folder.path().join("a.txt");
    fs::write(&path, "one").unwrap();
    let document = Document::open(&path).unwrap();
    fs::write(&path, "two").unwrap();
    let file = document.file().unwrap();
    assert!(matches!(file.look(), Ok(Disk::Changed(_))));
    assert!(matches!(file.look(), Ok(Disk::Changed(_))));
}
