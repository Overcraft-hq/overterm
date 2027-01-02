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
    assert!(document.save_as(folder.path().join("b"), true).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"caf\xE9");

    let mut console = Document::without_file("select 1");
    set(&mut console, "select 2");
    assert!(!console.is_unsaved());
    assert!(console.save().is_err());
    assert!(console.save_as(folder.path().join("c"), false).is_err());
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
    // Nobody was asked about the one that is there.
    let taken = document.save_as(&copy, false).unwrap().run();
    assert!(matches!(taken, Err(SaveError::Taken)));
    holds(&copy, "there already");
    assert_eq!(document.file().unwrap().path(), path);
    assert!(document.is_unsaved());

    let saved = document.save_as(&copy, true).unwrap().run().unwrap();
    document.saved(saved);
    assert_eq!(document.file().unwrap().path(), copy);
    assert!(!document.is_unsaved());
    holds(&copy, "\u{FEFF}two\r\n");
    holds(&path, "\u{FEFF}one\r\n");
    // Undone, it is another text than that file's.
    document.buffer_mut().undo().unwrap();
    assert!(document.is_unsaved());
    save(&mut document).unwrap();
    holds(&copy, "\u{FEFF}one\r\n");

    // A folder isn't replaced, whatever was said, and none is made.
    for (name, replaces) in [("d", true), ("d", false), ("none/e", true)] {
        fs::create_dir_all(folder.path().join("d")).unwrap();
        let saved = document.save_as(folder.path().join(name), replaces).unwrap().run();
        assert!(matches!(saved, Err(SaveError::Io(_))), "{name}");
    }
    assert!(!folder.path().join("none").exists());
    assert_eq!(document.file().unwrap().path(), copy);
}

fn names(folder: &Path) -> Vec<String> {
    let name = |one: std::io::Result<fs::DirEntry>| one.unwrap().file_name().into_string().unwrap();
    let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(name).collect();
    names.sort();
    names
}

/// Where the disk knows only one file by both it is that file, renamed; else it
/// is another one.
#[test]
fn a_name_that_differs_only_in_capitals() {
    let folder = folder();
    let (path, other) = (folder.path().join("a.txt"), folder.path().join("A.TXT"));
    fs::write(&path, "one").unwrap();
    let is_one = other.exists();
    let mut document = Document::open(&path).unwrap();
    set(&mut document, "two");
    // Never asked about: it is its own file, or there is none.
    let saved = document.save_as(&other, false).unwrap().run().unwrap();
    document.saved(saved);
    holds(&other, "two");
    assert_eq!(document.file().unwrap().path(), other);
    assert!(matches!(look(&mut document), Outcome::Nothing));
    if is_one {
        assert_eq!(names(folder.path()), ["A.TXT"]);
    } else {
        assert_eq!(names(folder.path()), ["A.TXT", "a.txt"]);
        holds(&path, "one");
    }
    // As someone else has changed it, it is that they are asked about.
    set(&mut document, "three");
    fs::write(&other, "theirs").unwrap();
    let saved = document.save_as(folder.path().join("a.TXT"), false).unwrap().run();
    if is_one {
        assert!(matches!(saved, Err(SaveError::Conflict(_))));
        assert_eq!(names(folder.path()), ["A.TXT"]);
        holds(&other, "theirs");
    }
}

/// A link to the file is the file; one to another file is that one.
#[cfg(unix)]
#[test]
fn a_link_is_what_it_leads_to() {
    use std::os::unix::fs::symlink;
    let folder = folder();
    let at = |name: &str| folder.path().join(name);
    fs::write(at("a"), "one").unwrap();
    fs::write(at("b"), "theirs").unwrap();
    fs::hard_link(at("a"), at("hard")).unwrap();
    symlink("a", at("to a")).unwrap();
    symlink("b", at("to b")).unwrap();
    let mut document = Document::open(at("a")).unwrap();
    set(&mut document, "two");
    let saved = document.save_as(at("to a"), false).unwrap().run().unwrap();
    document.saved(saved);
    assert_eq!(document.file().unwrap().path(), at("to a"));
    holds(&at("a"), "two");
    assert!(at("to a").is_symlink());
    // The same bytes by another name, which a rename over one of them parts.
    holds(&at("hard"), "one");

    for (replaces, holds_then) in [(false, "theirs"), (true, "two")] {
        let saved = document.save_as(at("to b"), replaces).unwrap().run();
        assert_eq!(saved.is_ok(), replaces);
        holds(&at("b"), holds_then);
        assert!(at("to b").is_symlink());
    }
}

/// Said, and nothing is lost: neither what is there nor what is here.
#[cfg(unix)]
#[test]
fn a_folder_without_rights() {
    use std::os::unix::fs::PermissionsExt;
    let folder = folder();
    let shut = folder.path().join("shut");
    fs::create_dir(&shut).unwrap();
    fs::write(shut.join("there"), "theirs").unwrap();
    fs::write(folder.path().join("a"), "one").unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o555)).unwrap();
    // To the one user who may do everything it isn't shut.
    let is_shut = fs::write(shut.join("probe"), "").is_err();
    let mut document = Document::open(folder.path().join("a")).unwrap();
    set(&mut document, "two");
    let tried = [("new", false), ("there", true)]
        .map(|(name, replaces)| document.save_as(shut.join(name), replaces).unwrap().run());
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    if !is_shut {
        return;
    }
    assert!(tried.iter().all(|one| matches!(one, Err(SaveError::Io(_)))), "{tried:?}");
    assert_eq!(names(&shut), ["there"]);
    holds(&shut.join("there"), "theirs");
    assert!(document.is_unsaved());
    assert_eq!(document.file().unwrap().path(), folder.path().join("a"));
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
    let saved = document.save_as(at("dangling"), false).unwrap().run().unwrap();
    document.saved(saved);
    assert!(fs::symlink_metadata(at("dangling")).unwrap().is_symlink());
    fs::write(at("plain"), "").unwrap();
    assert_eq!(mode("new"), mode("plain"));

    symlink("round", at("round")).unwrap();
    assert!(document.save_as(at("round"), false).unwrap().run().is_err());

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

/// Rights, streams and those who have a file open: what a save on Windows has
/// to see to by itself.
#[cfg(windows)]
mod on_windows {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::process::Command;
    use std::time::{Duration, SystemTime};

    use super::*;

    const HIDDEN: u32 = 2;
    /// What a handle leaves others to do.
    const READ: u32 = 1;
    const WRITE: u32 = 2;
    const DELETE: u32 = 4;

    fn icacls(path: &Path, arguments: &[&str]) -> String {
        let system = std::env::var_os("SystemRoot").unwrap();
        let program = Path::new(&system).join("System32").join("icacls.exe");
        let done = Command::new(program).arg(path).args(arguments).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stdout));
        String::from_utf8_lossy(&done.stdout).replace(path.to_str().unwrap(), "")
    }

    fn rights(path: &Path) -> String {
        icacls(path, &[])
    }

    fn owner(path: &Path) -> String {
        let mut dir = Command::new("cmd");
        let listed = dir.args(["/d", "/c", "dir", "/q", "/a"]).arg(path).output().unwrap().stdout;
        let name = path.file_name().unwrap().to_str().unwrap();
        let listed = String::from_utf8_lossy(&listed).into_owned();
        let line = listed.lines().find(|line| line.trim_end().ends_with(name)).unwrap();
        // The day, the hour, the size, whose it is and the name.
        line.trim_end().trim_end_matches(name).split_whitespace().skip(3).collect()
    }

    /// Only for whoever made it: nothing of its folder's.
    fn make_private(path: &Path) {
        icacls(path, &["/inheritance:r", "/grant:r", "*S-1-3-4:F"]);
    }

    /// So old that the system alone says nobody changed it.
    fn settled(path: &Path, text: &str) -> Document {
        fs::write(path, text).unwrap();
        let old = SystemTime::now() - Duration::from_secs(60);
        File::options().write(true).open(path).unwrap().set_modified(old).unwrap();
        Document::open(path).unwrap()
    }

    fn names(folder: &tempfile::TempDir) -> Vec<String> {
        let entries = fs::read_dir(folder.path()).unwrap();
        entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    }

    #[test]
    fn a_file_keeps_its_rights_its_streams_and_when_it_was_made() {
        let folder = folder();
        let path = folder.path().join("a.txt");
        let note = folder.path().join("a.txt:note");
        File::options().write(true).create_new(true).attributes(HIDDEN).open(&path).unwrap();
        // `fs::write` would want to make it again, which isn't done to a hidden one.
        let mut stream = File::options().write(true).create_new(true).open(&note).unwrap();
        stream.write_all(b"of its own").unwrap();
        drop(stream);
        let made = fs::metadata(&path).unwrap().creation_time();
        let folders = rights(&path);
        let mut document = Document::open(&path).unwrap();
        for (text, is_private) in [("one", false), ("two", true)] {
            if is_private {
                make_private(&path);
                assert_ne!(rights(&path), folders);
            }
            let before = rights(&path);
            set(&mut document, text);
            save(&mut document).unwrap();
            holds(&path, text);
            assert_eq!(rights(&path), before);
            holds(&note, "of its own");
            let about = fs::metadata(&path).unwrap();
            assert_eq!(about.creation_time(), made);
            assert_eq!(about.file_attributes() & HIDDEN, HIDDEN);
            assert_eq!(names(&folder), ["a.txt"]);
        }
    }

    /// What an administrator makes is all of theirs, unless it is given.
    #[test]
    fn a_file_stays_whose_it_was() {
        let folder = folder();
        let path = folder.path().join("a.txt");
        let mut document = settled(&path, "one");
        let me = Command::new("whoami").output().unwrap().stdout;
        icacls(&path, &["/setowner", String::from_utf8_lossy(&me).trim()]);
        make_private(&path);
        let before = (owner(&path), rights(&path));
        set(&mut document, "two");
        save(&mut document).unwrap();
        holds(&path, "two");
        assert_eq!((owner(&path), rights(&path)), before);
        assert_eq!(names(&folder), ["a.txt"]);
    }

    /// The system works a file's list out anew when another takes its place.
    /// Some of these would be open to everybody then, whom the folder lets in.
    #[test]
    fn a_files_rights_are_the_same_to_the_letter() {
        let all = folder();
        let elsewhere = all.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        words::set(&elsewhere, "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;OW)");
        let own = "(A;OICI;FA;;;SY)(A;OICI;FA;;;OW)";
        let everybody = "(A;OICI;FR;;;WD)";
        // `AI` is the word that what a folder hands on is marked as such, and
        // `AR` is what it takes to set that.
        for (count, folder) in [
            format!("D:P{own}"),
            format!("D:P{own}{everybody}"),
            format!("D:PARAI{own}{everybody}"),
            format!("D:ARAI{own}{everybody}"),
        ]
        .iter()
        .enumerate()
        {
            let place = all.path().join(count.to_string());
            fs::create_dir(&place).unwrap();
            words::set(&place, folder);
            for (count, list) in [
                // As it was made, and as it was made elsewhere.
                None,
                Some("moved"),
                Some("D:P(A;;FA;;;OW)"),
                Some("D:PARAI(A;;FA;;;OW)"),
                Some("D:(A;;FA;;;OW)"),
                Some("D:ARAI(A;;FA;;;OW)"),
                // More than the folder's.
                Some("D:(A;;FA;;;SY)(A;;FA;;;OW)(A;;FR;;;WD)(A;;FR;;;AU)"),
                Some("D:ARAI(A;;FR;;;AU)(A;ID;FA;;;SY)(A;ID;FA;;;OW)(A;ID;FR;;;WD)"),
                // Not everybody.
                Some("D:ARAI(D;;FW;;;AN)(A;ID;FA;;;SY)(A;ID;FA;;;OW)(A;ID;FR;;;WD)"),
            ]
            .into_iter()
            .enumerate()
            {
                let path = place.join(format!("{count}.txt"));
                let first = if list == Some("moved") { elsewhere.join("a") } else { path.clone() };
                fs::write(&first, "one").unwrap();
                fs::rename(&first, &path).unwrap();
                if let Some(list) = list.filter(|list| *list != "moved") {
                    words::set(&path, list);
                }
                let before = words::of(&path);
                let mut document = Document::open(&path).unwrap();
                set(&mut document, "two");
                save(&mut document).unwrap();
                holds(&path, "two");
                assert_eq!(words::of(&path), before, "{list:?} in {folder}");
                fs::remove_file(&path).unwrap();
                assert_eq!(fs::read_dir(&place).unwrap().count(), 0);
            }
        }
    }

    /// Rights in the system's own short text, none of them left out and none
    /// worked out anew.
    mod words {
        #![allow(unsafe_code, reason = "rights as text have no safe wrapper")]

        use std::os::windows::ffi::OsStrExt;
        use std::path::Path;

        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW,
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::{
            DACL_SECURITY_INFORMATION, GetFileSecurityW, PSECURITY_DESCRIPTOR, SetFileSecurityW,
        };
        use windows::core::{HSTRING, PCWSTR, PWSTR};

        fn wide(path: &Path) -> Vec<u16> {
            path.as_os_str().encode_wide().chain([0]).collect()
        }

        pub fn set(path: &Path, rights: &str) {
            let name = wide(path);
            let mut kept = PSECURITY_DESCRIPTOR::default();
            // SAFETY: the texts end with a zero, and what is answered is freed
            // after its use.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    &HSTRING::from(rights),
                    SDDL_REVISION_1,
                    &raw mut kept,
                    None,
                )
                .unwrap();
                let set = SetFileSecurityW(PCWSTR(name.as_ptr()), DACL_SECURITY_INFORMATION, kept);
                LocalFree(Some(HLOCAL(kept.0)));
                set.unwrap();
            }
        }

        pub fn of(path: &Path) -> String {
            let name = wide(path);
            let mut kept = [0_u64; 256];
            let into = PSECURITY_DESCRIPTOR(kept.as_mut_ptr().cast());
            let mut text = PWSTR::null();
            // SAFETY: the name ends with a zero, there is as much room as is
            // said, and the text is freed after it was read.
            unsafe {
                let room = size_of_val(&kept) as u32;
                let what = DACL_SECURITY_INFORMATION;
                GetFileSecurityW(PCWSTR(name.as_ptr()), what.0, Some(into), room, &mut 0).unwrap();
                ConvertSecurityDescriptorToStringSecurityDescriptorW(
                    into,
                    SDDL_REVISION_1,
                    what,
                    &raw mut text,
                    None,
                )
                .unwrap();
                let rights = text.to_string().unwrap();
                LocalFree(Some(HLOCAL(text.0.cast())));
                rights
            }
        }
    }

    #[test]
    fn a_file_others_have_open_is_saved_if_they_allow_any_way_to() {
        let folder = folder();
        for sharing in 0..8 {
            let path = folder.path().join(format!("{sharing}.txt"));
            let mut document = settled(&path, "one");
            make_private(&path);
            let before = rights(&path);
            let mut held = File::options().read(true).share_mode(sharing).open(&path).unwrap();
            // Longer than it was, and shorter.
            for text in ["two and more", "3"] {
                set(&mut document, text);
                let saved = save(&mut document);
                // Then the one they have is no longer the one in its place.
                let in_its_place = sharing & DELETE != 0;
                if in_its_place || sharing & WRITE != 0 && (sharing & READ != 0 || text != "3") {
                    assert!(saved.is_ok(), "{sharing}: {saved:?}");
                } else {
                    assert!(matches!(saved, Err(SaveError::Io(_))), "{sharing}: {saved:?}");
                }
            }
            let mut seen = String::new();
            held.read_to_string(&mut seen).unwrap();
            drop(held);
            let (theirs, now) = match sharing {
                // Theirs is the old one still.
                sharing if sharing & DELETE != 0 => ("one", "3"),
                sharing if sharing & (READ | WRITE) == READ | WRITE => ("3", "3"),
                // Ours was written a moment ago, and that it is still ours
                // can't be read.
                sharing if sharing & WRITE != 0 => ("two and more", "two and more"),
                _ => ("one", "one"),
            };
            assert_eq!(seen, theirs, "{sharing}");
            holds(&path, now);
            assert_eq!(rights(&path), before, "{sharing}");
        }
        assert_eq!(names(&folder).len(), 8, "{:?}", names(&folder));
    }

    #[test]
    fn a_file_somebody_has_locked_stays_as_it_was() {
        let folder = folder();
        let path = folder.path().join("a.txt");
        let mut document = settled(&path, "one");
        let theirs =
            File::options().read(true).write(true).share_mode(READ | WRITE).open(&path).unwrap();
        theirs.lock().unwrap();
        set(&mut document, "two and more");
        assert!(matches!(save(&mut document), Err(SaveError::Io(_))));
        theirs.unlock().unwrap();
        holds(&path, "one");
        assert_eq!(names(&folder), ["a.txt"]);
        save(&mut document).unwrap();
        holds(&path, "two and more");
    }

    #[test]
    fn a_long_path_is_saved_too() {
        let folder = folder();
        let deep = (0..6).fold(folder.path().canonicalize().unwrap(), |path, _| {
            path.join("a folder with a long name ".repeat(2).trim_end())
        });
        fs::create_dir_all(&deep).unwrap();
        // As it is written elsewhere, without the long form's beginning.
        let path = deep.join("a.txt").to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
        assert!(path.len() > 260);
        fs::write(&path, "one").unwrap();
        let mut document = Document::open(&path).unwrap();
        set(&mut document, "two");
        save(&mut document).unwrap();
        holds(Path::new(&path), "two");
        assert_eq!(fs::read_dir(&deep).unwrap().count(), 1);
    }
}
