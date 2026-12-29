//! A note of a vault being written: its lists go on, and what the vault has is
//! offered.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, ClipboardItem, Entity, Task, TestAppContext, VisualTestContext};
use jiff::ZonedDateTime;
use overterm_notes::completion::Completion;
use overterm_notes::index::Index;
use overterm_notes::live::To;
use overterm_notes::mention::Mention;
use overterm_notes::obsidian::Settings;
use overterm_notes::vault::Facts;
use overterm_syntax::Language;
use overterm_text::Rope;

use super::changes::dispatch;
use super::completing::{list, put};
use super::folding::hidden;
use super::{of_text, select, shown};
use crate::{EditorEvent, EditorPane, NoteHelp, Offer, Options};

const UNDO: &str = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
const PASTE: &str = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };

struct Vault(Index);

impl NoteHelp for Vault {
    fn offer(&self, wanted: &Completion, _: &mut App) -> Offer {
        let now = ZonedDateTime::now();
        Offer::Known(wanted.candidates(&self.0, "Idea.md", &Settings::default(), &now))
    }

    fn glance(&self, to: &To, _: &Rope, _: &mut App) -> Option<Task<Option<String>>> {
        match to {
            To::Address(_) => None,
            to => Some(Task::ready(Some(format!("{to:?}")))),
        }
    }
}

/// One that is read the first time it is asked.
struct Unread(std::cell::Cell<bool>, Vault);

impl NoteHelp for Unread {
    fn offer(&self, wanted: &Completion, cx: &mut App) -> Offer {
        match self.0.replace(true) {
            true => self.1.offer(wanted, cx),
            false => Offer::Reading(Task::ready(())),
        }
    }
}

fn vault() -> Vault {
    let mut index = Index::default();
    index.set("Work/Plan.md", "# Goals\n# Go on\n#work #work/now\n", Facts::default());
    index.set("Idea.md", "---\nstatus: open\n---\n#work\n", Facts::default());
    Vault(index)
}

fn markdown(cx: &mut TestAppContext) -> (Entity<EditorPane>, &mut VisualTestContext) {
    let options = Options { language: Language::named("markdown"), ..Options::default() };
    of_text("", options, cx)
}

fn note(cx: &mut TestAppContext) -> (Entity<EditorPane>, &mut VisualTestContext) {
    let (pane, cx) = markdown(cx);
    pane.update(cx, |pane, cx| pane.set_note(Some(Rc::new(vault())), cx));
    (pane, cx)
}

#[gpui::test]
fn return_goes_on_with_a_list(cx: &mut TestAppContext) {
    let (pane, cx) = note(cx);
    for (before, after) in [
        ("- one|", "- one\n- |"),
        ("9. nine|", "9. nine\n10. |"),
        ("- [x] done|", "- [x] done\n- [ ] |"),
        ("> said|", "> said\n> |"),
        ("- one\n- |", "- one\n|"),
        ("plain|", "plain\n|"),
    ] {
        put(&pane, before, cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(shown(&pane, cx), after);
    }
    // Of no vault it is Markdown like any.
    pane.update(cx, |pane, cx| pane.set_note(None, cx));
    put(&pane, "9. nine|", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "9. nine\n|");
}

#[gpui::test]
fn a_link_is_offered_and_closed(cx: &mut TestAppContext) {
    let (pane, cx) = note(cx);
    put(&pane, "see |", cx);
    cx.simulate_input("[[");
    assert_eq!(list(&pane, cx).len(), 2, "the vault's notes, with nothing typed");
    cx.simulate_input("pl");
    assert_eq!(list(&pane, cx), [">[[|Plan|Work"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "see [[Plan]]|");
    assert_eq!(list(&pane, cx), [""; 0]);
    cx.simulate_keystrokes(UNDO);
    assert_eq!(shown(&pane, cx), "see [[pl|]]");

    put(&pane, "see |", cx);
    cx.simulate_input("[[Plan#");
    assert_eq!(list(&pane, cx), [">#|Goals|#", "#|Go on|#"]);
    cx.simulate_keystrokes("down tab");
    assert_eq!(shown(&pane, cx), "see [[Plan#Go on]]|");
}

#[gpui::test]
fn tags_properties_and_commands_are_offered(cx: &mut TestAppContext) {
    let (pane, cx) = note(cx);
    put(&pane, "about |", cx);
    cx.simulate_input("#w");
    assert_eq!(list(&pane, cx), [">tag|work|2", "tag|work/now|1"]);
    // Going back over it keeps to what is typed then.
    cx.simulate_input("ork/");
    assert_eq!(list(&pane, cx), [">tag|work/now|1"]);
    cx.simulate_keystrokes("backspace");
    assert_eq!(list(&pane, cx).len(), 2);
    cx.simulate_keystrokes("escape");
    assert_eq!(list(&pane, cx), [""; 0]);

    put(&pane, "---\n|\n---\n", cx);
    cx.simulate_input("st");
    assert_eq!(list(&pane, cx), [">key|status|1"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "---\nstatus: |\n---\n");

    put(&pane, "one\n|", cx);
    cx.simulate_input("/tod");
    assert_eq!(list(&pane, cx)[0], ">/|Task|- [ ]");
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "one\n- [ ] |");
}

/// Prose has no list of its own words, which would take the Return that ends a line.
#[gpui::test]
fn a_notes_words_are_not_offered(cx: &mut TestAppContext) {
    let (pane, cx) = note(cx);
    put(&pane, "alphabet |", cx);
    cx.simulate_input("alp");
    assert_eq!(list(&pane, cx), [""; 0]);
    cx.simulate_keystrokes("ctrl-space");
    assert_eq!(list(&pane, cx), [""; 0]);
}

#[gpui::test]
fn what_is_still_read_is_offered_then(cx: &mut TestAppContext) {
    let (pane, cx) = markdown(cx);
    pane.update(cx, |pane, cx| {
        pane.set_note(Some(Rc::new(Unread(Default::default(), vault()))), cx);
    });
    cx.simulate_input("[[pl");
    assert_eq!(list(&pane, cx), [">[[|Plan|Work"]);
}

#[gpui::test]
fn markdowns_keys(cx: &mut TestAppContext) {
    let (pane, cx) = markdown(cx);
    put(&pane, "one two|", cx);
    select(&pane, &[4..7], cx);
    dispatch("editor.markdownBold", cx);
    assert_eq!(shown(&pane, cx), "one **«two»**");
    dispatch("editor.markdownItalic", cx);
    assert_eq!(shown(&pane, cx), "one **_«two»_**");
    dispatch("editor.markdownItalic", cx);
    dispatch("editor.markdownBold", cx);
    assert_eq!(shown(&pane, cx), "one «two»");
    dispatch("editor.markdownToggleTask", cx);
    dispatch("editor.markdownToggleTask", cx);
    assert_eq!(shown(&pane, cx), "- [x] one «two»");
}

#[gpui::test]
fn an_address_over_words_is_a_link(cx: &mut TestAppContext) {
    let (pane, cx) = note(cx);
    let address = "https://example.com/a";
    cx.write_to_clipboard(ClipboardItem::new_string(address.to_owned()));
    put(&pane, "see this|", cx);
    select(&pane, &[4..8], cx);
    cx.simulate_keystrokes(PASTE);
    assert_eq!(shown(&pane, cx), format!("see [this]({address})|"));
    put(&pane, "see |", cx);
    cx.simulate_keystrokes(PASTE);
    assert_eq!(shown(&pane, cx), format!("see {address}|"));
}

/// What a link goes to is said where the pointer rests, and the keys that go to a
/// definition follow it.
#[gpui::test]
fn a_link_is_told_of_and_followed(cx: &mut TestAppContext) {
    let (pane, cx) = note(cx);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let hears = heard.clone();
    cx.update(|_, cx| {
        let hear = move |_, event: &EditorEvent, _: &mut App| {
            if let EditorEvent::Follow(to) = event {
                hears.borrow_mut().push(to.clone());
            }
        };
        cx.subscribe(&pane, hear).detach();
    });
    let plan = To::Note { target: "Plan".into(), anchor: None, is_markdown: false };
    let code = To::Code(Mention::parse("src/a.rs:42").unwrap());
    for (text, named, to) in
        [("see [[Pl|an]] it", "[[Plan]]", plan), ("in `src/a.|rs:42`", "src/a.rs:42", code)]
    {
        put(&pane, text, cx);
        dispatch("editor.showHover", cx);
        let hovered = pane.read_with(cx, |pane, _| pane.hovered());
        assert_eq!(hovered, Some(format!("{named}: {to:?}")));
        dispatch("editor.goToDefinition", cx);
        assert_eq!(heard.borrow_mut().pop(), Some(to));
    }
    put(&pane, "pro|se", cx);
    dispatch("editor.goToDefinition", cx);
    assert!(heard.borrow().is_empty());
}

/// A heading's arrow and the folding keys take what is under it, in Live Preview too; a
/// change above leaves it so.
#[gpui::test]
fn a_heading_folds_what_is_under_it(cx: &mut TestAppContext) {
    let (pane, cx) = note(cx);
    let text = "so\n# A\none\n## B\ntwo|\n# C\nthree";
    for is_live in [false, true] {
        cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.set_live_preview(is_live, window, cx));
        });
        put(&pane, text, cx);
        dispatch("editor.fold", cx);
        assert_eq!(hidden(&pane, cx), [4], "live: {is_live}");
        dispatch("editor.fold", cx);
        assert_eq!(hidden(&pane, cx), [2, 3, 4]);
        select(&pane, &[0..0], cx);
        cx.simulate_input("x");
        cx.simulate_keystrokes("enter");
        assert_eq!(hidden(&pane, cx), [3, 4, 5]);
        dispatch("editor.unfoldAll", cx);
        assert!(hidden(&pane, cx).is_empty());
        put(&pane, text, cx);
        dispatch("editor.foldAll", cx);
        assert_eq!(hidden(&pane, cx), [2, 3, 4, 6]);
        dispatch("editor.unfoldAll", cx);
    }
    pane.update(cx, |pane, cx| pane.set_note(None, cx));
    dispatch("editor.foldAll", cx);
    assert!(hidden(&pane, cx).is_empty(), "a text of no vault folds as any other");
}
