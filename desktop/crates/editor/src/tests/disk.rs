//! A file opened, saved, and changed by someone else.

use std::fs;
use std::path::PathBuf;

use futures::FutureExt as _;
use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_platform::Platform;
use overterm_text::Resolution;

use super::{APP, of_file, shown};
use crate::EditorPane;
use crate::disk::Notice;

struct Files {
    platform: Platform,
    folder: tempfile::TempDir,
}

impl Files {
    fn new() -> Self {
        Self { platform: Platform::isolated(APP).unwrap(), folder: tempfile::tempdir().unwrap() }
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.folder.path().join(name);
        fs::write(&path, text).unwrap();
        path
    }
}

fn save(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> bool {
    let saved = cx.update(|window, cx| pane.update(cx, |pane, cx| pane.save(window, cx)));
    cx.run_until_parked();
    saved.now_or_never().expect("run to its end")
}

/// As when the watcher tells of a change, or the window is gone back to.
fn look(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.look_at_file(window, cx)));
    cx.run_until_parked();
}

fn asks(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> &'static str {
    pane.read_with(cx, |pane, _| match pane.asks() {
        None => "nothing",
        Some(Notice::Conflict { .. }) => "conflict",
        Some(Notice::Gone) => "gone",
        Some(Notice::NotSaved(_)) => "not saved",
        Some(Notice::NotRead(_)) => "not read",
    })
}

fn unsaved(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> bool {
    pane.read_with(cx, |pane, _| pane.is_unsaved())
}

#[gpui::test]
fn opened_edited_and_saved(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a.rs", "fn a() {}\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    assert_eq!(pane.read_with(cx, |pane, _| pane.language().map(|one| one.id)), Some("rust"));
    assert!(!unsaved(&pane, cx));
    cx.simulate_input("// ş");
    assert!(unsaved(&pane, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" });
    assert_eq!(fs::read_to_string(&path).unwrap(), "// şfn a() {}\n");
    assert!(!unsaved(&pane, cx));
    // Its own save is nobody else's change.
    look(&pane, cx);
    assert_eq!((asks(&pane, cx), &*shown(&pane, cx)), ("nothing", "// ş|fn a() {}\n"));
}

#[gpui::test]
fn someone_elses_change_comes_in_quietly(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a", "one\ntwo\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    super::select(&pane, &[5..5], cx);
    files.write("a", "zero\none\ntwo\n");
    look(&pane, cx);
    assert_eq!(shown(&pane, cx), "zero\none\nt|wo\n");
    assert!(!unsaved(&pane, cx));
    assert_eq!(asks(&pane, cx), "nothing");
    // It can be taken back, and is then an edit of ours.
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" });
    assert_eq!(shown(&pane, cx), "one\nt|wo\n");
    assert!(unsaved(&pane, cx));
}

#[gpui::test]
fn nothing_unsaved_is_written_over(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a", "one\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    cx.simulate_input("x");
    files.write("a", "theirs\n");
    look(&pane, cx);
    assert_eq!((asks(&pane, cx), &*shown(&pane, cx)), ("conflict", "x|one\n"));
    // Saving asks again, and writes nothing.
    assert!(!save(&pane, cx));
    assert_eq!(asks(&pane, cx), "conflict");
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs\n");
    let resolve = |resolution, cx: &mut VisualTestContext| {
        cx.update(|window, cx| pane.update(cx, |pane, cx| pane.resolve(resolution, window, cx)));
        cx.run_until_parked();
    };
    // Found in saving: keeping ours is saving it.
    resolve(Resolution::KeepMine, cx);
    assert_eq!(fs::read_to_string(&path).unwrap(), "xone\n");
    assert_eq!((asks(&pane, cx), unsaved(&pane, cx)), ("nothing", false));
    // Theirs: ours is an undo away.
    cx.simulate_input("y");
    files.write("a", "theirs\n");
    look(&pane, cx);
    resolve(Resolution::TakeTheirs, cx);
    assert_eq!(pane.read_with(cx, |pane, _| pane.text().to_string()), "theirs\n");
    assert!(!unsaved(&pane, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" });
    assert_eq!(pane.read_with(cx, |pane, _| pane.text().to_string()), "xyone\n");
}

#[gpui::test]
fn a_file_that_is_gone_is_kept_here(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a", "one\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    fs::remove_file(&path).unwrap();
    look(&pane, cx);
    assert_eq!((asks(&pane, cx), unsaved(&pane, cx)), ("gone", true));
    assert_eq!(shown(&pane, cx), "|one\n");
    assert!(save(&pane, cx));
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
    assert_eq!((asks(&pane, cx), unsaved(&pane, cx)), ("nothing", false));
}

#[cfg(unix)]
#[gpui::test]
fn what_cannot_be_written_stays_unsaved(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let files = Files::new();
    let path = files.write("a", "one\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    cx.simulate_input("x");
    assert!(!save(&pane, cx));
    assert_eq!((asks(&pane, cx), unsaved(&pane, cx)), ("not saved", true));
    assert_eq!(shown(&pane, cx), "x|one\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(save(&pane, cx));
    assert_eq!((asks(&pane, cx), unsaved(&pane, cx)), ("nothing", false));
}

#[gpui::test]
fn closing_asks_when_something_would_be_lost(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a", "one\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    let ask = |cx: &mut VisualTestContext| {
        let answer = cx.update(|window, cx| pane.update(cx, |pane, cx| pane.may_close(window, cx)));
        cx.run_until_parked();
        answer
    };
    let nothing = ask(cx);
    assert!(!cx.has_pending_prompt() && nothing.now_or_never() == Some(true));
    cx.simulate_input("x");
    for (answer, closes, held) in
        [("Cancel", false, "one\n"), ("Don’t Save", true, "one\n"), ("Save", true, "xone\n")]
    {
        let asked = ask(cx);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        assert_eq!(asked.now_or_never(), Some(closes), "{answer}");
        assert_eq!(fs::read_to_string(&path).unwrap(), held, "{answer}");
    }
}

#[gpui::test]
fn closing_right_after_saving_asks_nothing(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a", "one\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    cx.simulate_input("x");
    let may = cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.save(window, cx).detach();
            pane.may_close(window, cx)
        })
    });
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(may.now_or_never(), Some(true));
    assert_eq!(fs::read_to_string(&path).unwrap(), "xone\n");
}

#[gpui::test]
fn what_is_no_text_says_so(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.folder.path().join("a.bin");
    fs::write(&path, [0, 159, 146, 150, 0]).unwrap();
    let (pane, cx) = of_file(&path, &files.platform, cx);
    cx.simulate_input("x");
    assert!(!save(&pane, cx));
    assert_eq!(shown(&pane, cx), "|");
    assert_eq!(fs::read(&path).unwrap(), [0, 159, 146, 150, 0]);
}

/// Through the system's own watching, where there is any.
#[gpui::test]
async fn a_change_is_heard_of(cx: &mut TestAppContext) {
    if cfg!(windows) {
        return;
    }
    let files = Files::new();
    let path = files.write("a", "one\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut count = 0;
    while pane.read_with(cx, |pane, _| *pane.text() == "one\n") {
        assert!(std::time::Instant::now() < until, "not heard of");
        // Again and again: when the watching begins is the system's to say.
        count += 1;
        files.write("a", &format!("two {count}\n"));
        std::thread::sleep(std::time::Duration::from_millis(500));
        cx.run_until_parked();
    }
}
