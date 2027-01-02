//! What is asked about the note in front.

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use overterm_agents::brief::With;
use overterm_git::review::Source;
use overterm_window::Panel as _;

use super::stage::{Stage, put, stage, unchosen, wishes};
use crate::drawn::{Format, Picture};
use crate::panel::NotesPanel;

impl Stage {
    pub fn opens(&mut self, path: &str) {
        let file = self.top().join(path);
        self.window(|it, window, cx| it.open_file(&file, window, cx));
    }

    /// As the menu does.
    pub fn runs(&mut self, command: &'static str) {
        let panel = NotesPanel(self.panel(|_, _, cx| cx.entity()));
        self.window(|_, window, cx| panel.run(command, window, cx));
    }

    pub fn failed(&mut self) -> Option<String> {
        self.panel(|it, _, _| it.failed.take())
    }

    /// All that was handed to the window for an agent since: what it is, and what would go.
    fn asked(&mut self) -> Vec<(String, String)> {
        let briefs = std::mem::take(&mut *self.handed.briefs.borrow_mut());
        let all = briefs.into_iter();
        all.map(|it| (it.prompt("", With::default()).text, it.subject))
            .map(|it| (it.1, it.0))
            .collect()
    }
}

#[gpui::test]
fn an_agent_is_handed_the_note_as_it_is_open(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Ideas/Plan.md", "one\ntwo\n"), ("Empty.md", "\n")]);
    stage.type_in("Empty.md", "\n \n");
    stage.runs("notes.askAgent");
    assert_eq!(stage.failed().unwrap(), "“Empty” is empty.");

    stage.opens("Ideas/Plan.md");
    // Nothing goes by being open.
    assert_eq!(stage.asked(), []);
    let head = "From my note “Ideas/Plan.md”:\n\n";
    stage.runs("notes.askAgent");
    assert_eq!(stage.asked(), [("the note “Plan”".into(), format!("{head}one\ntwo"))]);

    // As it was typed, not as it is on the disk; what looks like a key never.
    let file = stage.top().join("Ideas/Plan.md").canonicalize().unwrap();
    let typed = "one\npassword: hunter22hunter\n";
    stage.open.borrow_mut().insert(file, typed.into());
    stage.runs("notes.askAgent");
    let asked = stage.asked();
    assert!(asked[0].1.starts_with(&format!("{head}one\npassword: ")), "{asked:?}");
    assert!(!asked[0].1.contains("hunter22"), "{asked:?}");

    *stage.handed.selected.borrow_mut() = "one\n".into();
    stage.runs("notes.askAgent");
    assert_eq!(stage.asked(), [("1 selected line of “Plan”".into(), format!("{head}one"))]);
}

/// Of a long one the start goes, with whose it is.
#[gpui::test]
fn a_long_note_is_cut_at_its_end(cx: &mut TestAppContext) {
    let long = "a line of a long note\n".repeat(1000);
    let mut stage = stage(cx, &[("Long.md", &long)]);
    stage.opens("Long.md");
    stage.runs("notes.askAgent");
    let asked = stage.asked();
    assert!(asked[0].1.starts_with("From my note “Long.md”:\n\na line"), "{asked:?}");
    assert!(asked[0].1.len() < long.len() / 2);
}

#[gpui::test]
fn only_a_note_of_a_vault_is_asked_about(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "one\n")]);
    let elsewhere = tempfile::tempdir().unwrap();
    put(elsewhere.path(), "Plan.md", "not a note\n");
    let file = elsewhere.path().join("Plan.md");
    stage.window(|it, window, cx| it.open_file(&file, window, cx));
    stage.runs("notes.askAgent");
    assert_eq!(stage.asked(), []);
    assert!(stage.failed().unwrap().starts_with("Open a note first"));
}

/// Over the last five commits of it, in a vault that is a folder of the repository.
#[gpui::test]
fn a_notes_history_is_its_last_commits(cx: &mut TestAppContext) {
    let mut stage = unchosen(cx, &[("vault/Ideas/Plan.md", "0\n"), ("vault/New.md", "")]);
    let top = stage.top().to_owned();
    let commit = |stage: &Stage, message: &str| {
        stage.git(&top, &["add", "vault/Ideas"]);
        stage.git(&top, &["commit", "--quiet", "--allow-empty", "--message", message]);
    };
    stage.hub.clone().update(&mut stage.cx, |it, cx| it.set(wishes(&top.join("vault")), cx));

    // No repository, then one with nothing in it, then a note that isn't in it.
    let says = |stage: &mut Stage, path: &str, start: &str| {
        stage.opens(path);
        stage.runs("notes.gitHistory");
        stage.until("it is said", |it| it.panel(|it, _, _| it.failed.is_some()));
        let said = stage.failed().unwrap();
        assert!(said.starts_with(start), "{said}");
        assert!(stage.handed.reviews.borrow().is_empty());
    };
    says(&mut stage, "vault/Ideas/Plan.md", "“Plan” isn’t in a git repository");
    stage.git(&top, &["init", "--quiet"]);
    says(&mut stage, "vault/Ideas/Plan.md", "“Plan” isn’t committed yet");
    commit(&stage, "first");
    says(&mut stage, "vault/New.md", "“New” isn’t committed yet");

    let reviewed = |stage: &mut Stage| {
        stage.opens("vault/Ideas/Plan.md");
        stage.runs("notes.gitHistory");
        stage.until("it is reviewed", |it| !it.handed.reviews.borrow().is_empty());
        let (root, source) = stage.handed.reviews.borrow_mut().pop().unwrap();
        assert_eq!(real(&root), real(&top));
        let Source::Paths { base, head, paths } = source else { panic!("{source:?}") };
        assert_eq!(paths, ["vault/Ideas/Plan.md"]);
        (base, head)
    };
    let empty = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    let (base, first) = reviewed(&mut stage);
    assert_eq!(base, empty);
    for at in 1..=5 {
        put(&top, "vault/Ideas/Plan.md", &format!("{at}\n"));
        commit(&stage, "changed");
        commit(&stage, "of another file");
    }
    let (base, head) = reviewed(&mut stage);
    // The sixth is left out: it begins after the first.
    assert_eq!(base, first);
    assert_ne!(head, first);
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap()
}

/// From its reading view, where there is one; and nothing but a note.
#[gpui::test]
fn the_note_in_front_is_printed(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "one\n"), ("All.base", "views: []\n")]);
    stage.opens("All.base");
    stage.runs("notes.print");
    assert!(stage.failed().unwrap().starts_with("Open a note first"));
    stage.opens("Plan.md");
    stage.runs("notes.print");
    if !overterm_webview::WebView::is_supported() {
        assert!(stage.failed().unwrap().contains("on a Mac only"));
        return assert!(stage.handed.prints.borrow().is_empty());
    }
    assert_eq!(*stage.handed.prints.borrow(), [None]);

    // Into a file, once the person said which.
    let to = stage.top().join("Mine.pdf");
    stage.runs("notes.exportPDF");
    stage.cx.simulate_new_path_selection(|_| Some(to.clone()));
    stage.cx.run_until_parked();
    assert_eq!(*stage.handed.prints.borrow(), [None, Some(to)]);
    stage.runs("notes.exportPDF");
    stage.cx.simulate_new_path_selection(|_| None);
    stage.cx.run_until_parked();
    assert_eq!(stage.handed.prints.borrow().len(), 2);
}

/// Onto the clipboard, or into the file that the person says; and nothing but a drawing.
#[gpui::test]
fn the_drawing_in_front_is_made_into_a_picture(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "one\n"), ("Art.excalidraw", "{}")]);
    stage.opens("Plan.md");
    stage.runs("notes.copyDrawingPNG");
    assert!(stage.failed().unwrap().starts_with("Open a drawing first"));
    stage.opens("Art.excalidraw");
    stage.runs("notes.copyDrawingPNG");
    if !overterm_webview::WebView::is_supported() {
        assert!(stage.failed().unwrap().contains("on a Mac only"));
        return assert!(stage.handed.pictures.borrow().is_empty());
    }
    stage.runs("notes.copyDrawingSVG");
    let to = stage.top().join("Mine.svg");
    stage.runs("notes.exportDrawing");
    stage.cx.simulate_new_path_selection(|_| Some(to.clone()));
    stage.cx.run_until_parked();
    let clipboard = [Format::Png, Format::Svg].map(Picture::Clipboard);
    let wanted = [&clipboard[..], &[Picture::File(to)]].concat();
    assert_eq!(*stage.handed.pictures.borrow(), wanted);
    // A drawing's packed text isn't what an agent is asked about.
    stage.runs("notes.askAgent");
    assert!(stage.failed().unwrap().starts_with("Open a note first"));
}

/// The panel is told nothing of the tabs while it isn't on screen.
#[gpui::test]
fn what_is_in_front_counts_with_the_panel_away(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("One.md", "one\n"), ("Two.md", "two\n")]);
    stage.opens("One.md");
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    assert!(!stage.panel(|it, _, _| it.is_shown()));
    stage.opens("Two.md");
    stage.runs("notes.askAgent");
    assert_eq!(stage.asked(), [("the note “Two”".into(), "From my note “Two.md”:\n\ntwo".into())]);
}
