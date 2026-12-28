use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::disk::{create, duplicate, list, rename};

struct Desk {
    _folder: tempfile::TempDir,
    top: PathBuf,
}

impl Desk {
    fn new(names: &[&str]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let top = folder.path().canonicalize().unwrap();
        for name in names {
            let path = top.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            if name.ends_with('/') {
                fs::create_dir_all(path).unwrap();
            } else {
                fs::write(path, "").unwrap();
            }
        }
        Self { _folder: folder, top }
    }

    fn names(&self, folder: &str) -> Vec<String> {
        let listing = list(&self.top.join(folder));
        listing.entries.unwrap().iter().map(|it| it.name.to_string()).collect()
    }
}

#[test]
fn folders_first_and_names_as_a_person_orders_them() {
    let desk = Desk::new(&[
        "b/x",
        "A/x",
        "10.txt",
        "9.txt",
        "Zebra",
        "apple",
        "çilek",
        "cherry",
        "dama",
        "a01",
        "a1",
        "a2",
        ".git/HEAD",
        ".DS_Store",
        ".env",
        "İnci",
        "ılık",
        "ink",
    ]);
    assert_eq!(
        desk.names(""),
        [
            "A", "b", ".env", "9.txt", "10.txt", "a01", "a1", "a2", "apple", "cherry", "çilek",
            "dama", "ılık", "İnci", "ink", "Zebra"
        ]
    );
}

#[test]
fn a_folder_that_cant_be_read_says_why() {
    let desk = Desk::new(&["file"]);
    let why = |name: &str| list(&desk.top.join(name)).entries.unwrap_err();
    for why in [why("nowhere"), why("file")] {
        assert!(why.ends_with('.') && !why.contains("os error"), "{why}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_what_it_leads_to() {
    use std::os::unix::fs::symlink;
    let desk = Desk::new(&["shared/x", "real"]);
    symlink("shared", desk.top.join("folder")).unwrap();
    symlink(desk.top.join("real"), desk.top.join("file")).unwrap();
    symlink("nowhere", desk.top.join("broken")).unwrap();
    // One that leads to itself leads nowhere.
    symlink("loop", desk.top.join("loop")).unwrap();
    let entries = list(&desk.top).entries.unwrap();
    let of = |name: &str| {
        let entry = entries.iter().find(|it| &*it.name == name).unwrap();
        let link = entry.link.as_ref().map(|it| (it.to.to_string(), it.is_broken));
        (entry.is_folder, link)
    };
    assert_eq!(of("folder"), (true, Some(("shared".into(), false))));
    assert_eq!(of("file"), (false, Some((desk.top.join("real").to_string_lossy().into(), false))));
    assert_eq!(of("broken"), (false, Some(("nowhere".into(), true))));
    assert_eq!(of("loop"), (false, Some(("loop".into(), true))));
    assert_eq!(of("real"), (false, None));
    assert_eq!(desk.names("folder"), ["x"]);
}

#[test]
fn something_new_takes_nothings_place() {
    let desk = Desk::new(&["there", "folder/x"]);
    let made = |name: &str, is_folder| create(&desk.top, name, is_folder);
    let file = made(" new.txt ", false).unwrap();
    assert_eq!((file.path, file.is_folder), (desk.top.join("new.txt"), false));
    let deep = made("a/b/c.txt", false).unwrap();
    assert!(deep.path.is_file() && deep.path.ends_with("a/b/c.txt"));
    for (name, is_folder) in [("one/", false), ("two", true), ("deep/er", true)] {
        let made = made(name, is_folder).unwrap();
        assert!(made.is_folder && made.path.is_dir(), "{name}");
    }
    for (name, why) in [
        ("there", "“there” is already there."),
        ("folder", "“folder” is already there."),
        ("folder/x", "“x” is already there."),
        ("there/x", "“there” isn't a folder."),
        ("folder/x/y/z", "“x” isn't a folder."),
        ("  ", "A name, please."),
        ("../out", "The name can't leave this folder."),
        ("a/../../out", "The name can't leave this folder."),
        ("/etc/out", "The name can't leave this folder."),
        ("a\0b", "The name can't leave this folder."),
    ] {
        assert_eq!(made(name, false).unwrap_err(), why, "{name:?}");
    }
    assert_eq!(made("folder", true).unwrap_err(), "“folder” is already there.");
    assert_eq!(made("there/x", true).unwrap_err(), "“there” isn't a folder.");
}

#[test]
fn another_name_is_nobody_elses() {
    let desk = Desk::new(&["one", "two", "folder/x"]);
    let rename = |name: &str, to: &str| rename(&desk.top.join(name), to);
    assert_eq!(rename("one", "two").unwrap_err(), "“two” is already there.");
    assert_eq!(rename("one", "folder/one").unwrap_err(), "The name can't leave this folder.");
    assert_eq!(rename("one", "..").unwrap_err(), "The name can't leave this folder.");
    assert_eq!(rename("one", "three").unwrap(), desk.top.join("three"));
    // Also where the disk takes the two for one.
    assert_eq!(rename("three", "Three").unwrap(), desk.top.join("Three"));
    assert_eq!(desk.names(""), ["folder", "Three", "two"]);
    assert_eq!(rename("folder", "shelf").unwrap(), desk.top.join("shelf"));
    assert!(rename("nowhere", "somewhere").is_err());
}

#[test]
fn a_copy_has_the_first_name_that_is_free() {
    let desk = Desk::new(&["a.txt", "a copy 3.txt", ".env", "v1.2/x", "copy", "b copy2"]);
    let copy = |name: &str| {
        let copy = duplicate(&desk.top.join(name), &AtomicBool::new(false)).unwrap();
        copy.file_name().unwrap().to_str().unwrap().to_owned()
    };
    assert_eq!(copy("a.txt"), "a copy.txt");
    assert_eq!(copy("a.txt"), "a copy 2.txt");
    // Not `a copy copy`; the third is there already.
    assert_eq!(copy("a copy.txt"), "a copy 4.txt");
    assert_eq!(copy("a copy 4.txt"), "a copy 5.txt");
    assert_eq!(copy(".env"), ".env copy");
    assert_eq!(copy("v1.2"), "v1.2 copy");
    assert_eq!(desk.names("v1.2 copy"), ["x"]);
    assert_eq!(copy("copy"), "copy copy");
    assert_eq!(copy("b copy2"), "b copy2 copy");
    let gone = duplicate(&desk.top.join("none"), &AtomicBool::new(false));
    assert!(gone.unwrap_err().ends_with('.'));
}

#[test]
fn half_a_copy_says_so() {
    let desk = Desk::new(&["a/x"]);
    let stopped = duplicate(&desk.top.join("a"), &AtomicBool::new(true));
    assert_eq!(stopped, Err("“a copy” isn't whole: it was stopped.".into()));
}

/// A link and what it leads to are two things, and so are two names of one file.
#[cfg(unix)]
#[test]
fn a_link_doesnt_take_the_place_of_its_file() {
    let desk = Desk::new(&["file"]);
    let at = |name: &str| desk.top.join(name);
    fs::write(at("file"), "what is in it").unwrap();
    std::os::unix::fs::symlink("file", at("link")).unwrap();
    fs::hard_link(at("file"), at("twin")).unwrap();
    for name in ["link", "twin"] {
        assert_eq!(rename(&at(name), "file").unwrap_err(), "“file” is already there.", "{name}");
        assert!(at(name).symlink_metadata().is_ok());
    }
    assert_eq!(fs::read_to_string(at("file")).unwrap(), "what is in it");
    assert_eq!(rename(&at("link"), "Link").unwrap(), at("Link"));
}
