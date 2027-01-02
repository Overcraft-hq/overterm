//! Completion in a real pane: from the text's words, and from the tests'
//! server (`serving.rs`).

use gpui::{App, Entity, Task, TestAppContext, VisualTestContext};
use overterm_lsp::{Completion, Hover};
use serde_json::{Value, json};

use super::serving::{Bench, until};
use super::{of_text, select, shown};
use crate::{EditorPane, Options, VimMemory};

pub(super) fn list(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.run_until_parked();
    pane.update(cx, |pane, cx| {
        let is_shown = pane.completes(cx);
        pane.completing.as_ref().filter(|_| is_shown).map_or(Vec::new(), |list| list.texts())
    })
}

/// A server that gives these, whatever it is asked about.
fn answering(completion: &Value) -> Bench {
    Bench::answering(|_| json!({"textDocument/completion": completion}))
}

/// `|` in `marked` is the caret.
pub(super) fn put(pane: &Entity<EditorPane>, marked: &str, cx: &mut VisualTestContext) {
    let caret = marked.find('|').unwrap();
    let text = marked.replacen('|', "", 1);
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_text(text, window, cx)));
    select(pane, &[caret..caret], cx);
}

#[gpui::test]
fn from_the_words_of_the_text(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("alpha alphabet beta\n", Options::default(), cx);
    put(&pane, "alpha alphabet beta\n|", cx);
    cx.simulate_input("a");
    assert_eq!(list(&pane, cx), [""; 0], "one letter is no word yet");
    cx.simulate_input("l");
    assert_eq!(list(&pane, cx), [">abc|alpha|", "abc|alphabet|"]);
    // Round the ends, and the caret stays.
    cx.simulate_keystrokes("down");
    assert_eq!(list(&pane, cx), ["abc|alpha|", ">abc|alphabet|"]);
    cx.simulate_keystrokes("down up down");
    assert_eq!(list(&pane, cx), [">abc|alpha|", "abc|alphabet|"]);
    cx.simulate_input("phab");
    assert_eq!(list(&pane, cx), [">abc|alphabet|"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(shown(&pane, cx), "alpha alphabet beta\nalphabet|");
    assert_eq!(list(&pane, cx), [""; 0]);
    // One step of its own.
    cx.dispatch_action(gpui_base::input::Undo);
    assert_eq!(shown(&pane, cx), "alpha alphabet beta\nalphab|");
    // Backspace goes back to more of them; past the word there is nothing.
    cx.simulate_keystrokes("ctrl-space backspace backspace");
    assert_eq!(list(&pane, cx), [">abc|alpha|", "abc|alphabet|"]);
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(list(&pane, cx), [""; 0]);
    assert_eq!(shown(&pane, cx), "alpha alphabet beta\nalph\n|");
}

#[gpui::test]
fn what_closes_the_list(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("", Options::default(), cx);
    let open = |cx: &mut VisualTestContext| {
        put(&pane, "alpha beta\n| b", cx);
        cx.simulate_input("al");
        assert_eq!(list(&pane, cx), [">abc|alpha|"]);
    };
    open(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!((list(&pane, cx).len(), shown(&pane, cx)), (0, "alpha beta\nal| b".into()));
    open(cx);
    cx.simulate_input(" ");
    assert_eq!(list(&pane, cx), [""; 0]);
    open(cx);
    cx.simulate_keystrokes("right right");
    assert_eq!(list(&pane, cx), [""; 0]);
    open(cx);
    select(&pane, &[12..12, 14..14], cx);
    assert_eq!(list(&pane, cx), [""; 0]);
    // Several carets have none.
    cx.simulate_input("al");
    assert_eq!(list(&pane, cx), [""; 0]);
    open(cx);
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.find(window, cx)));
    cx.simulate_input("al");
    assert_eq!(list(&pane, cx), [""; 0]);
}

#[gpui::test]
fn only_when_asked_for(cx: &mut TestAppContext) {
    let options = Options { completions: false, ..Options::default() };
    let (pane, cx) = of_text("", options, cx);
    put(&pane, "alpha\n|", cx);
    cx.simulate_input("alp");
    assert_eq!(list(&pane, cx), [""; 0]);
    cx.simulate_keystrokes("ctrl-space");
    assert_eq!(list(&pane, cx), [">abc|alpha|"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "alpha\nalpha|");
    // Nor in a text that isn't written to.
    pane.update(cx, |pane, cx| pane.set_read_only(true, cx));
    cx.simulate_keystrokes("ctrl-space");
    assert_eq!(list(&pane, cx), [""; 0]);
}

#[gpui::test]
fn a_method_with_its_import(cx: &mut TestAppContext) {
    let range = json!({"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 2}});
    let above = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}});
    let bench = answering(&json!([
        {"label": "Printf", "kind": 3, "detail": "func(…)", "sortText": "2",
         "insertTextFormat": 2,
         "textEdit": {"range": range, "newText": "Printf(${1:format}, $2)$0"},
         "additionalTextEdits": [{"range": above, "newText": "import \"fmt\"\n"}]},
        {"label": "Print", "kind": 3, "sortText": "1", "documentation": "Prints."},
        {"label": "Errorf", "kind": 3, "sortText": "0"},
    ]));
    let (pane, cx) = bench.open("a.go", "", bench.options(), cx);
    put(&pane, "x\ny| Printer Print", cx);
    cx.simulate_input(".");
    // As the server has them in order, and no words with nothing typed.
    let all = [">fn|Errorf|", "fn|Print|", "fn|Printf|func(…)"];
    until("a list", cx, |cx| list(&pane, cx) == all);
    // The word that is there too is the server's.
    cx.simulate_input("pr");
    let found = [">fn|Print|", "fn|Printf|func(…)", "abc|Printer|"];
    assert_eq!(list(&pane, cx), found);
    cx.simulate_keystrokes("down enter");
    assert_eq!(shown(&pane, cx), "import \"fmt\"\nx\ny.Printf(format, )| Printer Print");
    cx.dispatch_action(gpui_base::input::Undo);
    assert_eq!(shown(&pane, cx), "x\ny.pr| Printer Print");
    // Back at the dot there is a letter less, and no list of everything.
    cx.simulate_keystrokes("backspace backspace");
    assert_eq!(list(&pane, cx), [""; 0]);
}

#[gpui::test]
fn an_incomplete_list_is_asked_for_again(cx: &mut TestAppContext) {
    let bench = answering(&json!({"isIncomplete": true, "items": [{"label": "alpha"}]}));
    let (pane, cx) = bench.open("a.go", "", bench.options(), cx);
    cx.simulate_input("al");
    until("a list", cx, |cx| list(&pane, cx) == [">•|alpha|"]);
    assert_eq!(bench.told("textDocument/completion"), 1);
    cx.simulate_input("p");
    // The old one stays until the new one is here.
    assert_eq!(list(&pane, cx), [">•|alpha|"]);
    until("asked again", cx, |_| bench.told("textDocument/completion") == 2);
}

/// Whether the answer is here before the next key or after it.
#[gpui::test]
fn what_is_typed_while_it_is_asked(cx: &mut TestAppContext) {
    let word = json!({"start": {"line": 0, "character": 2}, "end": {"line": 0, "character": 4}});
    let edit = json!({"range": word, "newText": "alphabet"});
    let bench = answering(&json!([{"label": "alphabet", "textEdit": edit}]));
    let (pane, cx) = bench.open("a.go", "", bench.options(), cx);
    for rest in ["", "p", "pha"] {
        put(&pane, "( | )", cx);
        for key in ["a", "l"].into_iter().chain((!rest.is_empty()).then_some(rest)) {
            cx.update(|window, cx| {
                pane.update(cx, |pane, cx| pane.type_text(None, key, window, cx));
            });
        }
        until("a list", cx, |cx| list(&pane, cx) == [">•|alphabet|"]);
        cx.simulate_keystrokes("tab");
        assert_eq!(shown(&pane, cx), "( alphabet| )");
    }
}

#[gpui::test]
fn in_vims_insert_mode(cx: &mut TestAppContext) {
    let options = Options { vim: Some(VimMemory::default()), ..Options::default() };
    let (pane, cx) = of_text("alpha alphabet\n", options, cx);
    cx.simulate_keystrokes("j");
    cx.simulate_input("ial");
    assert_eq!(list(&pane, cx), [">abc|alpha|", "abc|alphabet|"]);
    cx.simulate_keystrokes("ctrl-n");
    assert_eq!(list(&pane, cx), ["abc|alpha|", ">abc|alphabet|"]);
    cx.simulate_keystrokes("ctrl-p ctrl-p enter");
    assert_eq!(shown(&pane, cx), "alpha alphabet\nalphabet|");
    cx.simulate_input(" al");
    assert_eq!(list(&pane, cx).len(), 2);
    // Esc closes the list, and the next one is Vim's.
    let mode = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.vim_mode());
    cx.simulate_keystrokes("escape");
    assert_eq!((list(&pane, cx).len(), mode(cx)), (0, Some(crate::VimMode::Insert)));
    cx.simulate_keystrokes("ctrl-space");
    assert_eq!(list(&pane, cx).len(), 2);
    cx.simulate_keystrokes("ctrl-[");
    assert_eq!((list(&pane, cx).len(), mode(cx)), (0, Some(crate::VimMode::Insert)));
    cx.simulate_keystrokes("escape");
    assert_eq!(mode(cx), Some(crate::VimMode::Normal));
    // A letter is a command now.
    cx.simulate_keystrokes("ctrl-space");
    assert_eq!(list(&pane, cx), [""; 0]);
    // `.` types again what came of it.
    cx.simulate_keystrokes("0 shift-d i a l");
    assert_eq!(list(&pane, cx).len(), 2);
    cx.simulate_keystrokes("tab escape");
    assert_eq!(shown(&pane, cx), "alpha alphabet\nalph|a");
    cx.simulate_keystrokes(".");
    assert_eq!(shown(&pane, cx), "alpha alphabet\nalphalph|aa");
}

/// Knows one word, and says of each letter where it is.
struct One;

impl crate::Knows for One {
    fn offers(&self, text: &crate::Rope, caret: usize, _: &mut App) -> Task<Vec<Completion>> {
        let ends = text.to_string()[..caret].ends_with("re");
        let one = Completion {
            text: "replicas: ".into(),
            label: "replicas".into(),
            replaces: Some(caret - 2..caret),
            ..Completion::default()
        };
        Task::ready(ends.then_some(one).into_iter().collect())
    }

    fn says(&self, _: &crate::Rope, at: usize, by_key: bool, _: &mut App) -> Task<Option<Hover>> {
        let markdown = format!("The letter {at}, asked {by_key}");
        Task::ready(Some(Hover { markdown, range: None }))
    }
}

#[gpui::test]
fn somebody_who_knows_the_words_stands_in_for_a_server(cx: &mut TestAppContext) {
    let knower = Some(crate::Knower(std::rc::Rc::new(One)));
    let (pane, cx) = of_text("", Options { knower, ..Options::default() }, cx);
    put(&pane, "a: 1\n|", cx);
    cx.simulate_input("re");
    assert_eq!(list(&pane, cx), [">•|replicas|"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(shown(&pane, cx), "a: 1\nreplicas: |");
    pane.update_in(cx, |pane, window, cx| {
        pane.show_hover(&crate::keys::ShowHover, window, cx);
    });
    cx.run_until_parked();
    let said = pane.read_with(cx, |pane, _| pane.hovered().unwrap());
    assert!(said.ends_with(": The letter 15, asked true"), "{said}");
}

/// An embedder's source that only offers: the columns of a table after its `.`, and
/// elsewhere the words that begin as the word at the caret does, asked at each letter.
struct Columns {
    asked: std::rc::Rc<std::cell::Cell<usize>>,
}

impl crate::Knows for Columns {
    fn offers(&self, text: &crate::Rope, caret: usize, _: &mut App) -> Task<Vec<Completion>> {
        self.asked.set(self.asked.get() + 1);
        let before = text.to_string()[..caret].to_string();
        let word = before.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
        let item = |label: &str, kind: u8, detail: &str| Completion {
            text: label.into(),
            label: label.into(),
            kind: Some(kind),
            detail: Some(detail.into()),
            ..Completion::default()
        };
        let items = if before[..before.len() - word.len()].ends_with("orders.") {
            vec![item("id", 5, "orders · int"), item("total", 5, "orders · numeric")]
        } else {
            let all = [item("orders", 7, "public"), item("ORDER", 14, "")];
            let lower = word.to_lowercase();
            all.into_iter().filter(|it| it.label.to_lowercase().starts_with(&lower)).collect()
        };
        Task::ready(items)
    }

    fn opens(&self, typed: char) -> bool {
        typed == '.'
    }

    fn is_incomplete(&self) -> bool {
        true
    }
}

#[gpui::test]
fn an_embedders_source_is_merged_with_the_words(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("", Options::default(), cx);
    put(&pane, "ordinal\n|", cx);
    cx.simulate_input("or");
    assert_eq!(list(&pane, cx), [">abc|ordinal|"], "no source yet: the words");
    cx.simulate_keystrokes("escape");

    // Set later, as a console's catalog comes.
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let source = crate::Knower(std::rc::Rc::new(Columns { asked: asked.clone() }));
    pane.update(cx, |pane, cx| pane.set_knower(Some(source), cx));
    put(&pane, "ordinal\n|", cx);
    cx.simulate_input("or");
    // Its own rank over the words, as a server's does; the text's word beside them.
    assert_eq!(list(&pane, cx), [">T|orders|public", "kw|ORDER|", "abc|ordinal|"]);
    let once = asked.get();
    cx.simulate_input("d");
    assert_eq!(list(&pane, cx), [">T|orders|public", "kw|ORDER|", "abc|ordinal|"]);
    assert!(asked.get() > once, "asked again at each letter");
    cx.simulate_input("ers");
    assert_eq!(list(&pane, cx), [">T|orders|public"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(shown(&pane, cx), "ordinal\norders|");

    // Its `.` opens the list with nothing typed.
    cx.simulate_input(".");
    assert_eq!(list(&pane, cx), [">fld|id|orders · int", "fld|total|orders · numeric"]);
    cx.simulate_input("t");
    assert_eq!(list(&pane, cx), [">fld|total|orders · numeric"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "ordinal\norders.total|");

    // It says nothing of a letter, and taken away it offers nothing.
    pane.update_in(cx, |pane, window, cx| {
        pane.show_hover(&crate::keys::ShowHover, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(pane.read_with(cx, |pane, _| pane.hovered()), None);
    pane.update(cx, |pane, cx| pane.set_knower(None, cx));
    put(&pane, "ordinal\n|", cx);
    cx.simulate_input("or");
    assert_eq!(list(&pane, cx), [">abc|ordinal|"]);
}
