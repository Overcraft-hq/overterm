//! A vault's files, each test's in a folder of its own.

mod support;

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use overterm_notes::access::{Access, Plain};
use overterm_notes::index::{Index, Update};
use overterm_notes::obsidian::{self, NewNotePlace, Settings};
use overterm_notes::parser;
use overterm_notes::rename::Rename;
use overterm_notes::scope::{self, Scope};
use overterm_notes::vault::{Item, Kind, Problem, Vault, name_problem};
use overterm_platform::{App, Folder, Platform};
use tempfile::TempDir;

fn folder() -> TempDir {
    tempfile::Builder::new().prefix("overterm-vault-").tempdir().unwrap()
}

fn put(folder: &TempDir, path: &str, contents: impl AsRef<[u8]>) {
    let place = folder.path().join(path);
    fs::create_dir_all(place.parent().unwrap()).unwrap();
    fs::write(place, contents).unwrap();
}

fn titles(item: &Item) -> Vec<&str> {
    item.children.iter().map(Item::title).collect()
}

fn names_of(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<String> =
        entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// Whether this disk takes `A` and `a` for one name.
fn ignores_case(folder: &TempDir) -> bool {
    put(folder, "Case.tmp", "");
    let ignores = folder.path().join("case.TMP").exists();
    fs::remove_file(folder.path().join("Case.tmp")).unwrap();
    ignores
}

// Obsidian's settings

#[test]
fn obsidians_settings_are_read() {
    let dir = folder();
    put(
        &dir,
        ".obsidian/app.json",
        r#"{"attachmentFolderPath": "./assets", "newFileLocation": "folder", "newFileFolderPath": "Inbox",
            "useMarkdownLinks": true, "userIgnoreFilters": ["Archive/", "/^Old.*[0-9]$/", "[", "/"]}"#,
    );
    put(
        &dir,
        ".obsidian/daily-notes.json",
        r#"{"folder": "Daily", "format": "YYYY/MM/DD", "template": "Templates/Day"}"#,
    );
    put(&dir, ".obsidian/templates.json", r#"{"folder": "Templates", "dateFormat": ""}"#);
    let vault = Vault::new(dir.path());
    let settings = vault.settings();
    assert_eq!(settings.new_note_place, NewNotePlace::Folder);
    assert!(settings.markdown_links);
    assert_eq!((&*settings.daily_folder, &*settings.daily_format), ("Daily", "YYYY/MM/DD"));
    assert_eq!(
        (&*settings.templates_folder, &*settings.template_date_format),
        ("Templates", "YYYY-MM-DD")
    );
    assert_eq!(vault.folder_for_attachment("Projects/Plan.md"), "Projects/assets");
    assert_eq!(vault.folder_for_new_note(Some("Projects/Plan.md")), "Inbox");
    assert!(vault.is_excluded("Archive/Old.md") && !vault.is_excluded("Archives/Old.md"));
    assert!(vault.is_excluded("Older 3") && !vault.is_excluded("Older"), "an expression");
    assert!(Vault::is_hidden(".obsidian/app.json") && Vault::is_hidden("a/.trash/b.md"));
    assert!(!Vault::is_hidden("Archive/Old.md") && !Vault::is_hidden("a/.b.md.icloud"));
}

#[test]
fn a_vault_without_obsidian_has_its_defaults() {
    let dir = folder();
    let vault = Vault::new(dir.path());
    assert_eq!(*vault.settings(), Settings::default());
    assert_eq!(vault.folder_for_attachment("a/b.md"), "");
    put(&dir, ".obsidian/app.json", "{not json");
    assert_eq!(*Vault::new(dir.path()).settings(), Settings::default());
}

#[test]
fn obsidians_list_of_vaults_is_read() {
    let dir = folder();
    put(&dir, "vaults/One/.obsidian/app.json", "{}");
    put(&dir, "vaults/Two/a.md", "");
    let list = serde_json::json!({"vaults": {
        "a": {"path": dir.path().join("vaults/One"), "ts": 2},
        "b": {"path": dir.path().join("Gone"), "ts": 3},
        "c": {"path": dir.path().join("vaults/Two"), "ts": 4.5},
        "d": {"ts": 9},
    }});
    put(&dir, "obsidian.json", list.to_string());
    let known = obsidian::known_vaults(&dir.path().join("obsidian.json"));
    let names: Vec<_> = known.iter().map(|it| it.file_name().unwrap().to_owned()).collect();
    assert_eq!(names, ["Two", "One"]);
    assert_eq!(obsidian::known_vaults(&dir.path().join("none.json")).len(), 0);
}

/// An isolated run knows nobody's vault, and no run looks for one by itself.
#[test]
fn a_vault_is_one_that_the_settings_name() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    assert_eq!(obsidian::vault_list(&platform), None);
    assert_eq!(obsidian::root(&platform, "  "), None);
    let home = platform.folders().path(Folder::Home);
    assert_eq!(obsidian::root(&platform, "~/Notes"), Some(home.join("Notes")));
    assert_eq!(obsidian::root(&platform, "~"), Some(home.to_owned()));
    assert_eq!(obsidian::root(&platform, "~mine"), Some("~mine".into()));
}

/// The home is made up, as every isolated run's is.
#[test]
#[cfg(target_os = "macos")]
fn the_folder_in_icloud_is_made_only_when_asked() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let home = platform.folders().path(Folder::Home);
    let folder = obsidian::in_icloud(&platform).unwrap();
    assert!(folder.starts_with(home));
    // Without iCloud Drive nothing is made in its place.
    assert!(obsidian::make_in_icloud(&platform).unwrap_err().contains("iCloud Drive isn’t on"));
    assert_eq!(fs::read_dir(home).unwrap().count(), 0);

    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    assert_eq!(obsidian::make_in_icloud(&platform).as_ref(), Ok(&folder));
    // One that is there is taken as it is.
    fs::write(folder.join("Plan.md"), "kept").unwrap();
    assert_eq!(obsidian::make_in_icloud(&platform).as_ref(), Ok(&folder));
    assert_eq!(fs::read_to_string(folder.join("Plan.md")).unwrap(), "kept");
    fs::remove_dir_all(&folder).unwrap();
    fs::write(&folder, "a file").unwrap();
    assert!(obsidian::make_in_icloud(&platform).unwrap_err().contains("couldn’t be made"));
}

// The tree

#[test]
fn the_tree_is_in_obsidians_order_with_placeholders_by_their_names() {
    let dir = folder();
    for path in ["b.md", "Note 10.md", "Note 2.md", "Zeta/inner.md", "Alpha/x.md", "image.png"] {
        put(&dir, path, "");
    }
    put(&dir, ".obsidian/app.json", "{}");
    put(&dir, ".Evicted.md.icloud", "");
    let vault = Vault::new(dir.path());
    let tree = vault.tree().root;
    assert_eq!(titles(&tree), ["Alpha", "Zeta", "b", "Evicted", "image.png", "Note 2", "Note 10"]);
    let evicted = tree.children.iter().find(|item| item.title() == "Evicted").unwrap();
    assert!(evicted.facts.is_away && evicted.facts.size.is_none());
    assert_eq!((evicted.kind, &*evicted.path), (Kind::Note, "Evicted.md"));
    assert_eq!(tree.notes().len(), 6);
    assert_eq!(vault.item("Evicted.md").as_ref(), Some(evicted));
    assert_eq!(vault.item("Zeta").unwrap().files()[0].path, "Zeta/inner.md");
    assert!(vault.item("none.md").is_none() && vault.item(".obsidian").is_none());
    assert!(vault.exists("Evicted.md") && !vault.exists("evicted"));
    assert_eq!(vault.read_if_here("Evicted.md"), None);
}

#[test]
fn a_tree_is_filtered_by_name() {
    let dir = folder();
    for path in ["Work/Plan.md", "Work/Other.md", "Çay/a.md", "Çay/b.md", "x.md"] {
        put(&dir, path, "");
    }
    let tree = Vault::new(dir.path()).tree().root;
    let found = tree.filtered("plan").unwrap();
    assert_eq!((titles(&found), titles(&found.children[0])), (vec!["Work"], vec!["Plan"]));
    assert_eq!(titles(&tree.filtered("cay").unwrap().children[0]), ["a", "b"], "a folder, whole");
    assert_eq!(tree.filtered("nothing"), None);
}

/// Excluded notes are out of the panel but still what links mean, as in
/// Obsidian: a click on such a link must not make a second note.
#[test]
fn excluded_notes_are_not_shown_and_still_found() {
    let dir = folder();
    put(&dir, ".obsidian/app.json", r#"{"userIgnoreFilters": ["Archive/"]}"#);
    put(&dir, "Archive/Old.md", "old");
    put(&dir, "A.md", "[[Old]]");
    let vault = Vault::new(dir.path());
    let tree = vault.tree().root;
    assert_eq!(titles(&tree.shown()), ["A"]);
    let mut index = Index::default();
    index.take(Update::of_tree(&vault, &tree, &index.known()));
    assert_eq!(index.linking("Archive/Old.md").collect::<Vec<_>>(), ["A.md"]);
}

/// Obsidian's documentation: a linked folder has to be out of the vault, and
/// away from what any other leads to; a loop never.
#[cfg(unix)]
#[test]
fn links_on_the_disk_are_followed_as_obsidian_follows_them() {
    use std::os::unix::fs::symlink;
    let dir = folder();
    let outside = folder();
    put(&outside, "Shared/Deep/note.md", "[[Home]]");
    put(&outside, "alone.md", "alone");
    put(&dir, "Home.md", "");
    put(&dir, "Sub/a.md", "");
    let link = |to: &Path, name: &str| symlink(to, dir.path().join(name)).unwrap();
    link(&outside.path().join("Shared"), "Elsewhere");
    link(&outside.path().join("Shared/Deep"), "Twice");
    link(&dir.path().join("Sub"), "Inside");
    link(dir.path(), "Sub/Loop");
    link(dir.path().parent().unwrap(), "Around");
    link(&outside.path().join("alone.md"), "File.md");
    link(&outside.path().join("gone.md"), "Broken.md");
    let vault = Vault::new(dir.path());
    let tree = vault.tree().root;
    let paths: Vec<&str> = tree.files().iter().map(|item| &*item.path).collect();
    let once = ["Elsewhere/Deep/note.md", "Twice/note.md"];
    assert_eq!(paths.iter().filter(|path| once.contains(path)).count(), 1, "{paths:?}");
    let others: Vec<_> = paths.into_iter().filter(|path| !once.contains(path)).collect();
    assert_eq!(others, ["Sub/a.md", "File.md", "Home.md"]);
    // A link that is written through stays a link.
    vault.write("File.md", "alone", "changed").unwrap();
    assert!(fs::symlink_metadata(dir.path().join("File.md")).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(outside.path().join("alone.md")).unwrap(), "changed");
    // Obsidian's folder by another name is still its folder.
    put(&dir, ".obsidian/app.json", "{}");
    link(&dir.path().join(".obsidian"), "Settings");
    assert!(matches!(vault.write("Settings/app.json", "{}", ""), Err(Problem::Obsidians)));
}

/// A name that isn't Unicode is no link's, and is left alone.
#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_not_unicode_is_told_apart() {
    use std::os::unix::ffi::OsStrExt;
    let dir = folder();
    put(&dir, "a.md", "");
    let bad = std::ffi::OsStr::from_bytes(b"caf\xe9.md");
    fs::write(dir.path().join(bad), "").unwrap();
    let tree = Vault::new(dir.path()).tree();
    assert_eq!(titles(&tree.root), ["a"]);
    assert_eq!(tree.unnamed, [dir.path().join(bad)]);
}

// Paths

#[test]
fn only_a_path_of_the_vault_has_a_place() {
    let dir = folder();
    let vault = Vault::new(dir.path());
    assert_eq!(vault.place("").unwrap(), dir.path());
    assert_eq!(vault.place("a/b.md").unwrap(), dir.path().join("a").join("b.md"));
    for path in ["../x.md", "a/../../x.md", "a/./b", "/etc/hosts", "a//b", ".", "a\0b"] {
        assert!(matches!(vault.place(path), Err(Problem::Outside(_))), "{path:?}");
        assert!(vault.add(path, b"").is_err(), "{path:?}");
    }
    #[cfg(windows)]
    for path in ["a\\b.md", "C:x.md", "C:/x.md"] {
        assert!(vault.place(path).is_err(), "{path}");
    }
    assert_eq!(vault.path_of(&dir.path().join("a").join("b.md")).as_deref(), Some("a/b.md"));
    assert_eq!(vault.path_of(dir.path()).as_deref(), Some(""));
    assert_eq!(vault.path_of(dir.path().parent().unwrap()), None);
    // By the folder's other name: macOS' temporary folder is a link.
    let resolved = dir.path().canonicalize().unwrap();
    assert_eq!(vault.path_of(&resolved.join("new.md")).as_deref(), Some("new.md"));
}

#[test]
fn nothing_is_written_in_obsidians_folder() {
    let dir = folder();
    put(&dir, ".obsidian/app.json", "{}");
    put(&dir, "a.md", "a");
    let vault = Vault::new(dir.path());
    let app = ".obsidian/app.json";
    let refused = [
        vault.write(app, "{}", "").unwrap_err(),
        vault.add(".obsidian/new.md", b"").unwrap_err(),
        vault.add(".OBSIDIAN/new.md", b"").unwrap_err(),
        vault.add(".obsidian./new.md", b"").unwrap_err(),
        vault.add_folder(".obsidian/x").unwrap_err(),
        vault.rename("a.md", ".obsidian/a.md").unwrap_err(),
        vault.rename(".obsidian", "settings").unwrap_err(),
        vault.edit::<()>(app, |_| Ok(String::new())).unwrap_err(),
        vault
            .put_away(".obsidian", &Platform::isolated(App::OVERTERM).unwrap().trash())
            .unwrap_err(),
    ];
    assert!(refused.iter().all(|problem| matches!(problem, Problem::Obsidians)), "{refused:?}");
    assert!(!vault.may_write(app) && vault.may_write("a.md") && !vault.may_write(""));
    assert_eq!(names_of(&dir.path().join(".obsidian")), ["app.json"]);
    assert_eq!(fs::read_to_string(dir.path().join(app)).unwrap(), "{}");
}

// Reading and writing

#[test]
fn a_note_is_made_read_written_and_moved() {
    let dir = folder();
    let vault = Vault::new(dir.path().join("Vault"));
    vault.add("Deep/Note.md", b"# Hi\n").unwrap();
    assert_eq!(vault.read("Deep/Note.md").unwrap(), "# Hi\n");
    vault.write("Deep/Note.md", "# Hi\n", "# Ho\n").unwrap();
    vault.rename("Deep/Note.md", "Other/Moved.md").unwrap();
    assert_eq!(vault.read("Other/Moved.md").unwrap(), "# Ho\n");
    assert!(vault.read("Deep/Note.md").unwrap_err().is_not_found());
    assert_eq!(names_of(vault.root()), ["Deep", "Other"], "nothing of ours is left");
    assert_eq!(names_of(&vault.root().join("Other")), ["Moved.md"]);
}

#[test]
fn nothing_there_is_written_over() {
    let dir = folder();
    put(&dir, "Note.md", "keep me");
    put(&dir, ".Evicted.md.icloud", "");
    put(&dir, "Other.md", "other");
    let vault = Vault::new(dir.path());
    for path in ["Note.md", "Evicted.md"] {
        assert!(matches!(vault.add(path, b"x"), Err(Problem::Taken(_))), "{path}");
        assert!(matches!(vault.rename("Other.md", path), Err(Problem::Taken(_))), "{path}");
    }
    assert_eq!(vault.read("Note.md").unwrap(), "keep me");
    vault.add("Sub/New.md", b"").unwrap();
    assert_eq!(vault.read("Sub/New.md").unwrap(), "");
    assert!(vault.rename("Sub", "Sub/Deeper").is_err(), "into itself");
}

#[test]
fn a_change_of_case_only_is_the_same_file() {
    let dir = folder();
    put(&dir, "plan.md", "p");
    let vault = Vault::new(dir.path());
    vault.rename("plan.md", "Plan.md").unwrap();
    assert_eq!(names_of(dir.path()), ["Plan.md"]);
    let ignores = ignores_case(&dir);
    assert_eq!(vault.is_same_file("Plan.md", "plan.md"), ignores);
    assert!(vault.is_same_file("Plan.md", "Plan.md") && !vault.is_same_file("a.md", "a.md"));
    // Neither links nor the other computers would tell them apart.
    let refused = "There is a note named “PLAN” here already.";
    assert_eq!(vault.new_note("PLAN", "").unwrap_err().to_string(), refused);
}

/// macOS gave names with their accents apart, and links have them together.
#[test]
fn a_name_is_found_however_its_accents_are_written() {
    let dir = folder();
    put(&dir, "Cafe\u{301}.md", "[[Menü]]");
    put(&dir, "Menu\u{308}.md", "[[Café]]");
    let vault = Vault::new(dir.path());
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    let paths: Vec<String> = index.notes().map(str::to_owned).collect();
    assert_eq!(index.linking(&paths[0]).collect::<Vec<_>>(), [&*paths[1]]);
    assert_eq!(index.linking(&paths[1]).collect::<Vec<_>>(), [&*paths[0]]);
    assert_eq!(vault.read(&paths[0]).unwrap(), "[[Menü]]");
    assert!(vault.new_note("Café", "").is_err());
}

#[test]
fn an_encoding_and_a_byte_order_mark_are_kept() {
    let dir = folder();
    put(&dir, "latin.md", b"caf\xe9 [[Plan]]\r\n");
    put(&dir, "marked.md", "\u{feff}çay [[Plan]]");
    let utf16 = |text: &str| {
        let units = std::iter::once(0xfeff).chain(text.encode_utf16());
        units.flat_map(u16::to_le_bytes).collect::<Vec<u8>>()
    };
    put(&dir, "wide.md", utf16("çay [[Plan]]"));
    put(&dir, "Plan.md", "");
    put(&dir, "binary.md", b"\x00\x01\x02\xff[[Plan]]\x00\x00");
    let vault = Vault::new(dir.path());
    assert_eq!(vault.read("latin.md").unwrap(), "café [[Plan]]\r\n");
    assert!(matches!(vault.read("binary.md"), Err(Problem::NotText(_))));
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    let rename = Rename::new(&index, "Plan.md", "Road.md", vault.settings().link_format);
    assert_eq!(rename.sources().collect::<Vec<_>>(), ["latin.md", "marked.md", "wide.md"]);
    let done = rename.run(&vault, &[]).unwrap();
    let written: Vec<_> = done.written.iter().map(|it| &*it.path).collect();
    assert_eq!(written, ["marked.md", "wide.md"]);
    // Read by a guess at its encoding, which is not a way to write it.
    assert!(matches!(&*done.failed, [(path, Problem::NotText(_))] if path == "latin.md"));
    let bytes = |name: &str| fs::read(dir.path().join(name)).unwrap();
    assert_eq!(bytes("latin.md"), b"caf\xe9 [[Plan]]\r\n");
    assert_eq!(bytes("marked.md"), "\u{feff}çay [[Road]]".as_bytes());
    assert_eq!(bytes("wide.md"), utf16("çay [[Road]]"));
    assert_eq!(bytes("binary.md"), b"\x00\x01\x02\xff[[Plan]]\x00\x00");
}

#[test]
fn what_another_program_wrote_is_not_lost() {
    let dir = folder();
    put(&dir, "a.md", "one");
    let vault = Vault::new(dir.path());
    let read = vault.read("a.md").unwrap();
    put(&dir, "a.md", "two");
    let refused = vault.write("a.md", &read, "mine").unwrap_err();
    assert!(matches!(refused, Problem::Changed(_)));
    assert_eq!(refused.to_string(), "“a” changed on disk since it was read.");
    assert_eq!(vault.read("a.md").unwrap(), "two");
    // What an edit refuses isn't written either.
    let answer = vault.edit("a.md", |text| Err::<String, _>(text.len())).unwrap();
    assert_eq!(answer, Err(3));
    assert_eq!(vault.edit::<()>("a.md", |it| Ok(it.to_owned() + "!")).unwrap().unwrap().1, "two!");
    fs::remove_file(dir.path().join("a.md")).unwrap();
    assert!(vault.write("a.md", "two!", "back").unwrap_err().is_not_found());
}

/// Another program writes between Overterm's reading a file and writing it.
#[derive(Debug, Default)]
struct Meddling(AtomicBool);

impl Access for Meddling {
    fn read(&self, path: &Path, work: &mut dyn FnMut(&Path)) -> io::Result<()> {
        work(path);
        Ok(())
    }

    fn write(&self, path: &Path, work: &mut dyn FnMut(&Path)) -> io::Result<()> {
        if self.0.swap(false, Ordering::Relaxed) {
            fs::write(path, "theirs [[Plan]]")?;
        }
        work(path);
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path, work: &mut dyn FnMut(&Path, &Path)) -> io::Result<()> {
        if self.0.swap(false, Ordering::Relaxed) {
            fs::write(to, "theirs")?;
        }
        work(from, to);
        Ok(())
    }

    fn fetch(&self, _: &Path) -> io::Result<()> {
        Err(io::Error::other("no cloud"))
    }
}

#[test]
fn a_write_in_between_is_seen() {
    let dir = folder();
    put(&dir, "a.md", "one");
    put(&dir, "Plan.md", "");
    let access = Arc::new(Meddling::default());
    let vault = Vault::with_access(dir.path(), access.clone());
    access.0.store(true, Ordering::Relaxed);
    assert!(matches!(vault.write("a.md", "one", "mine"), Err(Problem::Changed(_))));
    assert_eq!(vault.read("a.md").unwrap(), "theirs [[Plan]]");
    // A new note isn't put over one that came meanwhile.
    access.0.store(true, Ordering::Relaxed);
    assert!(matches!(vault.add("new.md", b"mine"), Err(Problem::Taken(_))));
    assert_eq!(vault.read("new.md").unwrap(), "theirs [[Plan]]");
    // A rename writes the links of the note as it is, not as it was indexed.
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    vault.write("a.md", "theirs [[Plan]]", "[[Plan]] since").unwrap();
    let rename = Rename::new(&index, "Plan.md", "Road.md", vault.settings().link_format);
    let done = rename.run(&vault, &["new.md"]).unwrap();
    assert_eq!(done.written.len(), 1);
    assert_eq!(
        (&*done.written[0].before, &*done.written[0].after),
        ("[[Plan]] since", "[[Road]] since")
    );
    assert_eq!(vault.read("new.md").unwrap(), "theirs [[Plan]]", "the editor's to change");
    // Nor is it moved over one that came while it waited.
    access.0.store(true, Ordering::Relaxed);
    assert!(matches!(vault.rename("Road.md", "Way.md"), Err(Problem::Taken(_))));
    assert_eq!([vault.read("Road.md").unwrap(), vault.read("Way.md").unwrap()], ["", "theirs"]);
}

#[test]
fn a_rename_that_cannot_be_leaves_everything() {
    let dir = folder();
    put(&dir, "Plan.md", "p");
    put(&dir, "Taken.md", "t");
    put(&dir, "A.md", "[[Plan]]");
    put(&dir, "Locked.md", "[[Plan]]");
    let vault = Vault::new(dir.path());
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    let format = vault.settings().link_format;
    assert!(Rename::new(&index, "Plan.md", "Taken.md", format).run(&vault, &[]).is_err());
    assert_eq!(vault.read("A.md").unwrap(), "[[Plan]]");
    // One note that can't be written doesn't hold the others back.
    let locked = dir.path().join("Locked.md");
    let mut permissions = fs::metadata(&locked).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&locked, permissions).unwrap();
    let done = Rename::new(&index, "Plan.md", "New/Road.md", format).run(&vault, &[]).unwrap();
    assert_eq!(done.written.iter().map(|it| &*it.path).collect::<Vec<_>>(), ["A.md"]);
    assert_eq!(done.failed.len(), 1);
    assert_eq!(done.failed[0].0, "Locked.md");
    index.take(Update::of(&vault, &["Plan.md", "New", "A.md"], &index.known()));
    assert_eq!(index.linking("New/Road.md").collect::<Vec<_>>(), ["A.md"]);
}

/// A placeholder is asked for and waited for; without a cloud it is said.
#[test]
fn a_note_that_is_away_is_said_to_be() {
    let dir = folder();
    put(&dir, ".Away.md.icloud", "");
    let vault = Vault::with_access(dir.path(), Arc::new(Plain));
    assert!(vault.read("Away.md").is_err());
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    assert_eq!(index.notes().collect::<Vec<_>>(), ["Away.md"]);
    assert!(index.facts("Away.md").unwrap().is_away);
}

#[test]
fn a_file_goes_to_the_trash() {
    let dir = folder();
    put(&dir, "a.md", "a");
    let vault = Vault::new(dir.path());
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let place = vault.put_away("a.md", &platform.trash()).unwrap();
    assert_eq!(fs::read_to_string(place).unwrap(), "a");
    assert!(!vault.exists("a.md"));
}

// Names

#[test]
fn a_new_note_has_a_name_that_links_can_say() {
    let dir = folder();
    put(&dir, "Work/Plan.md", "");
    let vault = Vault::new(dir.path());
    assert_eq!(vault.new_note(" Idea ", "").unwrap(), "Idea.md");
    assert_eq!(vault.new_note("Idea.md", "Work").unwrap(), "Work/Idea.md");
    assert!(vault.new_note("plan", "Work").is_err());
    let refused = |name| name_problem(name, false);
    for name in [
        "", "  ", ".hidden", "a/b", "a\\b", "a:b", "what?", "a#b", "a^b", "a|b", "[a]", "a\nb",
        "<a>", "a*", "\"a\"",
    ] {
        assert!(refused(name).is_some(), "{name:?}");
    }
    for name in ["Plan", "v1.2", "çay ☕", "a & b", "CON"] {
        assert_eq!(refused(name), None, "{name}");
    }
    assert_eq!(refused("what?").unwrap(), "A note's name can't have “?” in it.");
}

#[test]
fn windows_keeps_some_names() {
    for name in ["CON", "nul", "Aux", "com1", "LPT9", "COM¹", "con.notes", "NUL ", "conin$"] {
        assert!(name_problem(name, true).is_some(), "{name}");
    }
    for name in ["Console", "COM0", "COM10", "LPT", "Nullable", "a.con"] {
        assert_eq!(name_problem(name, true), None, "{name}");
    }
}

// The index over files

#[test]
fn an_index_reads_only_what_changed() {
    let dir = folder();
    put(&dir, "One.md", "[[Two]]");
    put(&dir, "Sub/Two.md", "#tag");
    put(&dir, ".Three.md.icloud", "");
    put(&dir, "img.png", "");
    let vault = Vault::new(dir.path());
    let mut index = Index::default();
    assert!(index.take(Update::all(&vault, &index.known())));
    assert_eq!(index.notes().collect::<Vec<_>>(), ["One.md", "Sub/Two.md", "Three.md"]);
    assert!(index.facts("Three.md").unwrap().is_away);
    assert_eq!(index.linking("Sub/Two.md").collect::<Vec<_>>(), ["One.md"]);
    assert!(!index.take(Update::all(&vault, &index.known())), "nothing changed");
    // One whose date and size are as they were is kept, not read again.
    let facts = *index.facts("One.md").unwrap();
    index.set("One.md", "kept", facts);
    index.take(Update::all(&vault, &index.known()));
    assert_eq!(index.linking("Sub/Two.md").count(), 0);
    // Then what a watcher tells of: changed, new, moved, gone.
    put(&dir, "One.md", "[[Two]] and more");
    put(&dir, "Sub/New.md", "[[One]]");
    assert!(index.take(Update::of(&vault, &["One.md", "Sub/New.md"], &index.known())));
    assert_eq!(index.linking("One.md").collect::<Vec<_>>(), ["Sub/New.md"]);
    fs::rename(dir.path().join("Sub"), dir.path().join("Moved")).unwrap();
    index.take(Update::of(&vault, &["Sub", "Moved"], &index.known()));
    assert_eq!(index.linking("Moved/Two.md").collect::<Vec<_>>(), ["One.md"]);
    assert_eq!(index.files().filter(|(path, _)| path.starts_with("Sub/")).count(), 0);
    fs::remove_dir_all(dir.path().join("Moved")).unwrap();
    index.take(Update::all(&vault, &index.known()));
    assert_eq!(index.unresolved().keys().collect::<Vec<_>>(), [&"Two"]);
}

/// The canvas's cards are links from it: their paths from the vault's folder.
#[test]
fn a_canvass_cards_are_backlinks_of_their_notes() {
    let dir = folder();
    let canvas = include_str!("../../../../Tests/OvertermTests/Fixtures/canvas/release.canvas");
    put(&dir, "Projects/Plan.md", "# Plan\n\n## Risks\n\nNone.\n");
    put(&dir, "Plan.md", "a note of the same name at the root");
    put(&dir, "Welcome.md", "Hello. ^intro\n");
    put(&dir, "Boards/release.canvas", canvas);
    let vault = Vault::new(dir.path());
    let mut index = Index::default();
    index.take(Update::all(&vault, &index.known()));
    let sources = |path: &str| {
        index.backlinks(path).iter().map(|it| it.source.to_owned()).collect::<Vec<_>>()
    };
    let board = "Boards/release.canvas";
    assert_eq!(sources("Projects/Plan.md"), [board, board], "two cards show it");
    assert_eq!(&*index.backlinks("Projects/Plan.md")[0].link.context, "Card: Plan");
    assert_eq!(sources("Welcome.md"), [board]);
    assert_eq!(index.backlinks("Welcome.md")[0].link.block.as_deref(), Some("intro"));
    assert_eq!(sources("Plan.md"), [board], "a text card's link is a note's");
    assert_eq!(index.unresolved()["Nowhere"][0].source, board);
    assert!(index.note(board).is_none() && !index.notes().any(|path| path == board));
    // It is written by nobody here, and said to be broken.
    let rename = Rename::new(&index, "Projects/Plan.md", "Road.md", vault.settings().link_format);
    assert_eq!((rename.sources().count(), rename.canvases().collect::<Vec<_>>()), (0, vec![board]));
}

/// The Mac's coordinator, on a folder no cloud has.
#[cfg(target_os = "macos")]
#[test]
fn coordinated_access_hands_over_the_file() {
    let dir = folder();
    put(&dir, "çay & #1.md", "one");
    let access = overterm_notes::access::system();
    let place = dir.path().join("çay & #1.md");
    let mut read = String::new();
    access.read(&place, &mut |place| read = fs::read_to_string(place).unwrap()).unwrap();
    access.write(&place, &mut |place| fs::write(place, "two").unwrap()).unwrap();
    let to = dir.path().join("moved.md");
    access.rename(&place, &to, &mut |from, to| fs::rename(from, to).unwrap()).unwrap();
    assert_eq!((&*read, &*fs::read_to_string(to).unwrap()), ("one", "two"));
    assert!(access.fetch(&dir.path().join("none.md")).is_err());
}

// Which notes agents may reach

#[test]
fn a_scope_is_folders_made_plain() {
    let scope =
        Scope::new(&[" /Work/ ", "work", "./Branches/.", "", "../Private", "Work/../Private"]);
    assert_eq!(scope, Scope::Folders(vec!["Work".to_owned(), "Branches".to_owned()]));
    assert_eq!(Scope::new(&["*"]), Scope::Everything);
    assert_eq!(Scope::new(&["Work", "/"]), Scope::Everything);
    assert_eq!(Scope::new::<&str>(&[]), Scope::Folders(vec![]));
}

#[test]
fn a_scope_is_kept_to_as_written() {
    let dir = folder();
    put(&dir, "Work/Plan.md", "");
    let ignores = ignores_case(&dir);
    let vault = Vault::new(dir.path());
    let work = Scope::new(&["Work"]);
    for (path, is_allowed) in [
        ("Work/Plan.md", true),
        ("/Work//Plan.md", true),
        ("Work/New/Spec.md", true),
        ("work/Plan.md", ignores),
        ("Workshop/Plan.md", false),
        ("Work/../Private/Diary.md", false),
        ("Work/..", false),
        ("Private/Diary.md", false),
        ("", false),
    ] {
        assert_eq!(work.allows(path, &vault), is_allowed, "{path}");
    }
    assert!(!Scope::new::<&str>(&[]).allows("Work/Plan.md", &vault));
    assert!(Scope::Everything.allows("Anything/at/all.md", &vault));
    assert!(!Scope::Everything.allows("../outside.md", &vault));
    #[cfg(windows)]
    assert!(!work.allows("Work\\..\\Private\\Diary.md", &vault));
}

#[cfg(unix)]
#[test]
fn a_scope_follows_links_before_it_allows() {
    use std::os::unix::fs::symlink;
    let (dir, outside) = (folder(), folder());
    put(&dir, "Work/Deep/Spec.md", "");
    put(&dir, "Private/Diary.md", "");
    put(&outside, "Elsewhere.md", "");
    symlink(dir.path().join("Private/Diary.md"), dir.path().join("Work/Linked.md")).unwrap();
    symlink(dir.path().join("Private"), dir.path().join("Work/Back")).unwrap();
    symlink(outside.path().join("none"), dir.path().join("Work/Broken")).unwrap();
    symlink(outside.path(), dir.path().join("Shared")).unwrap();
    let vault = Vault::new(dir.path());
    let work = Scope::new(&["Work"]);
    for (path, is_allowed) in [
        ("Work/Deep/Spec.md", true),
        // What isn't there yet goes by the folder it will be in.
        ("Work/New/x", true),
        ("Work/Linked.md", false),
        ("Work/Back/Diary.md", false),
        ("Work/Back/New/x", false),
        ("Work/Broken", false),
        ("Work/Broken/x", false),
    ] {
        assert_eq!(work.allows(path, &vault), is_allowed, "{path}");
    }
    // The folder that was opened may itself be a link: it is the one named.
    assert!(Scope::new(&["Shared"]).allows("Shared/Elsewhere.md", &vault));
}

#[test]
fn a_note_keeps_itself_from_agents() {
    for (text, is_withheld) in [
        ("---\nagents: false\n---\n", true),
        ("---\nAgents: \"No\"\n---\n", true),
        ("---\nagents: off\n---\n", true),
        ("---\nagents: true\n---\n", false),
        ("---\n---\nagents: false", false),
        ("# Plan", false),
        // Not YAML: what it says of agents can't be known.
        ("---\nmade: {{date}} x\nagents: false\n---\n", true),
    ] {
        assert_eq!(scope::is_withheld(&parser::parse(text)), is_withheld, "{text}");
    }
}
