//! What is asked about the note in front.

use gpui::TestAppContext;
use overterm_agents::brief::With;
use overterm_window::Panel as _;

use super::stage::{Stage, put, stage};
use crate::panel::NotesPanel;

impl Stage {
    fn opens(&mut self, path: &str) {
        let file = self.top().join(path);
        self.window(|it, window, cx| it.open_file(&file, window, cx));
    }

    /// As the menu does.
    fn runs(&mut self, command: &'static str) {
        let panel = NotesPanel(self.panel(|_, _, cx| cx.entity()));
        self.window(|_, window, cx| panel.run(command, window, cx));
    }

    fn failed(&mut self) -> Option<String> {
        self.panel(|it, _, _| it.failed.take())
    }

    /// All that was handed to the window for an agent since: what it is, and what would go.
    fn asked(&mut self) -> Vec<(String, String)> {
        let briefs = std::mem::take(&mut *self.briefs.borrow_mut());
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

    *stage.selected.borrow_mut() = "one\n".into();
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
