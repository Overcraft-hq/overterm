//! A file that isn't there yet.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::changes::{dispatch, press};
use super::disk::{Files, look};
use super::{of_file, shown};
use crate::EditorPane;
use crate::missing::NoText;
use crate::pane::Stage;

fn why(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<NoText> {
    pane.read_with(cx, |pane, _| match &pane.stage {
        Stage::Not(why) => Some(why.clone()),
        Stage::Reading | Stage::Ready => None,
    })
}

#[gpui::test]
fn it_is_made_when_that_is_asked_for(cx: &mut TestAppContext) {
    for by_key in [false, true] {
        let files = Files::new();
        let path = files.folder.path().join("a.rs");
        let (pane, cx) = of_file(&path, &files.platform, cx);
        assert_eq!(why(&pane, cx), Some(NoText::Missing));
        // Neither being there nor a letter or a save makes it.
        cx.simulate_input("x");
        dispatch("file.save", cx);
        look(&pane, cx);
        assert!(!path.exists());
        match by_key {
            true => cx.simulate_keystrokes("enter"),
            false => press("make-file", cx),
        }
        cx.run_until_parked();
        assert_eq!((why(&pane, cx), &*shown(&pane, cx)), (None, "|"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        // It is a file like any other.
        pane.read_with(cx, |pane, _| {
            assert_eq!(pane.language().map(|one| one.id), Some("rust"));
            assert!(!pane.is_unsaved());
        });
        cx.simulate_input("fn");
        dispatch("file.save", cx);
        assert_eq!(fs::read_to_string(&path).unwrap(), "fn");
    }
}

/// Somebody else makes it, as a build does or git: it opens where it was to.
#[gpui::test]
fn it_opens_when_it_is_there(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.folder.path().join("a");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    pane.update(cx, |pane, cx| pane.go_when_read(|_| vec![4..7], cx));
    fs::write(&path, "one\ntwo\n").unwrap();
    look(&pane, cx);
    assert_eq!(shown(&pane, cx), "one\n«two»\n");
    // By then it is there, whoever pressed the button last.
    let path = files.folder.path().join("b");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    fs::write(&path, "theirs\n").unwrap();
    press("make-file", cx);
    assert_eq!(shown(&pane, cx), "|theirs\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs\n");
}

#[gpui::test]
fn not_without_its_folder(cx: &mut TestAppContext) {
    let files = Files::new();
    let folder = files.folder.path().join("folder");
    let (pane, cx) = of_file(&folder.join("a"), &files.platform, cx);
    assert_eq!(why(&pane, cx), Some(NoText::NoFolder));
    assert!(cx.debug_bounds("make-file").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!folder.exists());
    fs::create_dir(&folder).unwrap();
    look(&pane, cx);
    assert_eq!(why(&pane, cx), Some(NoText::Missing));
    press("make-file", cx);
    assert_eq!((why(&pane, cx), folder.join("a").exists()), (None, true));
}

#[cfg(unix)]
#[gpui::test]
fn a_link_that_leads_nowhere(cx: &mut TestAppContext) {
    let files = Files::new();
    let (link, behind) = (files.folder.path().join("link"), files.folder.path().join("a"));
    std::os::unix::fs::symlink(&behind, &link).unwrap();
    let (pane, cx) = of_file(&link, &files.platform, cx);
    assert_eq!(why(&pane, cx), Some(NoText::LeadsNowhere));
    assert!(cx.debug_bounds("make-file").is_none());
    fs::write(&behind, "one\n").unwrap();
    look(&pane, cx);
    assert_eq!((why(&pane, cx), &*shown(&pane, cx)), (None, "|one\n"));
}

/// Why it couldn't be made is said, and it can be tried again.
#[cfg(unix)]
#[gpui::test]
fn in_a_folder_without_rights(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let files = Files::new();
    let folder = files.folder.path().join("closed");
    fs::create_dir(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    // The machine's administrator may.
    let may = fs::write(folder.join("probe"), "").is_ok();
    let (pane, cx) = of_file(&folder.join("a"), &files.platform, cx);
    if !may {
        press("make-file", cx);
        assert_eq!(why(&pane, cx), Some(NoText::Missing));
        let said = super::changes::said(&pane, cx).unwrap();
        assert!(said.contains("denied"), "{said}");
    }
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    press("make-file", cx);
    assert_eq!((why(&pane, cx), folder.join("a").exists()), (None, true));
}
