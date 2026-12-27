//! Vim's keys in a real pane, pressed in a window nobody sees. What each does
//! is the engine's, and tested there; that the pane does it is what its cases
//! show here.

#[path = "../../../../../core/crates/vim/tests/pane/mod.rs"]
mod model;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, Keystroke, Modifiers, TestAppContext, VisualTestContext};
use overterm_platform::Platform;
use overterm_text::{IndentStyle, position};
use overterm_vim::Key;
use proptest::prelude::*;
use proptest::sample::{Index, select as select_of};
use serde_json::Value;

use super::{APP, LEAVE_THE_TEXT, of_file, of_text, select, take_all_back};
use crate::{Command, EditorEvent, EditorPane, Look, Options, Place, VimMemory, VimMode};
use model::read;

const ENGINE: &str = include_str!("../../../../../core/crates/vim/tests/cases/engine.json");
const VIM: &str = include_str!("../../../../../core/crates/vim/tests/cases/vim.json");

fn on() -> Options {
    Options { vim: Some(VimMemory::default()), ..Options::default() }
}

fn stroke(key: &Key) -> Keystroke {
    let named = |name: &str| Keystroke { key: name.into(), ..Keystroke::default() };
    match key {
        Key::Letter(letter) => {
            let lower = letter.to_lowercase();
            let modifiers = Modifiers { shift: lower != *letter, ..Modifiers::default() };
            let key = if letter == " " { "space".into() } else { lower };
            Keystroke { modifiers, key, key_char: Some(letter.clone()) }
        }
        Key::Control(char) => {
            let modifiers = Modifiers { control: true, ..Modifiers::default() };
            Keystroke { modifiers, ..named(&char.to_string()) }
        }
        Key::Escape => named("escape"),
        Key::Enter => named("enter"),
        Key::Backspace => named("backspace"),
        Key::Delete => named("delete"),
        key => named(key.to_string().trim_matches(['<', '>'])),
    }
}

/// Presses `keys`, written as Vim writes them.
fn press(keys: &str, cx: &mut VisualTestContext) {
    for key in read(keys) {
        cx.update(|window, cx| window.dispatch_keystroke(stroke(&key), cx));
        cx.run_until_parked();
    }
}

/// The text with `|` at Vim's cursor, and the view's the same.
fn shown(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, cx| {
        assert_eq!(pane.view.read(cx).text(), pane.text(), "the view and the buffer");
        let mut text = pane.text().to_string();
        let selection = pane.selections(cx)[0].clone();
        text.insert(pane.engine().visual_cursor().unwrap_or(selection.start), '|');
        text
    })
}

/// A text with the cursor at its `|`.
fn at_cursor<'a>(
    text: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
    let at = text.find('|').expect("a cursor");
    let (pane, cx) = of_text(&text.replacen('|', "", 1), on(), cx);
    pane.update(cx, |pane, cx| pane.select(&[at..at], cx));
    cx.run_until_parked();
    (pane, cx)
}

fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_else(|| panic!("no {name} in {value}"))
}

/// All of a file's cases, each in a text of its own in one pane.
fn cases(json: &str, cx: &mut TestAppContext) {
    let cases: Value = serde_json::from_str(json).expect("the cases are JSON");
    let (pane, cx) = of_text("", on(), cx);
    let (mut wrong, mut count) = (Vec::new(), 0);
    for group in list(&cases, "groups") {
        for case in list(group, "cases") {
            let before = text(case, "text");
            let at = before.find('|').expect("a cursor");
            let copied = group["clipboard"].as_str().or(cases["clipboard"].as_str());
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                copied.unwrap_or_default().into(),
            ));
            pane.update_in(cx, |pane, window, cx| {
                pane.start(&before.replacen('|', "", 1), window, cx);
                // Not what this text shows: the cases are of this one.
                pane.indent = IndentStyle::Spaces(4);
                pane.select(&[at..at], cx);
            });
            cx.run_until_parked();
            press(text(case, "keys"), cx);
            count += 1;
            let mut after = text(case, "after").to_owned();
            let mut copied = case["copied"].as_str();
            if text(case, "keys").contains("a(d<esc>") {
                // Typed in insert mode, a bracket brings its other half.
                after = after.replace("(|d)", "(|d))");
            }
            if text(case, "keys") == "vl<c-c>x" && !cfg!(target_os = "macos") {
                // There `^C` copies what is selected and, like `y`, goes to
                // where that begins; on a Mac it only leaves visual mode.
                (after, copied) = ("|bc def".to_owned(), Some("a"));
            }
            let shown = shown(&pane, cx);
            let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
            let clipboard = clipboard.unwrap_or_default();
            let is_copied = copied.is_none_or(|copied| copied == clipboard);
            if shown != after || !is_copied {
                wrong.push(format!("{}: {case}, got {shown:?}, {clipboard:?}", group["name"]));
            }
        }
    }
    assert!(count > 100, "only {count} cases");
    assert!(wrong.is_empty(), "{} of {count} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[gpui::test]
fn the_engines_cases(cx: &mut TestAppContext) {
    cases(ENGINE, cx);
}

#[gpui::test]
fn what_vim_answered(cx: &mut TestAppContext) {
    cases(VIM, cx);
}

/// Those that go on after an answer; what the app is asked for is told as
/// events, and where the text is scrolled to is tested by itself.
#[gpui::test]
fn the_engines_sessions(cx: &mut TestAppContext) {
    let cases: Value = serde_json::from_str(ENGINE).expect("the cases are JSON");
    let (pane, cx) = of_text("", on(), cx);
    let sessions = list(&cases, "sessions");
    assert!(!sessions.is_empty());
    for session in sessions {
        let before = text(session, "text");
        let at = before.find('|').expect("a cursor");
        pane.update_in(cx, |pane, window, cx| {
            pane.start(&before.replacen('|', "", 1), window, cx);
            pane.indent = IndentStyle::Spaces(4);
            pane.select(&[at..at], cx);
        });
        cx.run_until_parked();
        for step in list(session, "steps") {
            let about = format!("{}: {step}", session["name"]);
            if let Some(copied) = step["copy"].as_str() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copied.into()));
            }
            if let Some([start, end]) = step["select"].as_array().map(Vec::as_slice) {
                let place = |at: &Value| at.as_u64().expect("a place") as usize;
                select(&pane, &[place(start)..place(end)], cx);
            }
            let mut statuses = Vec::new();
            for key in read(step["keys"].as_str().unwrap_or_default()) {
                let status = |pane: &EditorPane, _: &gpui::App| pane.engine().status();
                let before = pane.read_with(cx, status);
                press(&key.to_string(), cx);
                let after = pane.read_with(cx, status);
                if after != before {
                    statuses.push(after);
                }
            }
            for (name, wanted) in step.as_object().expect("a step") {
                let engine = |pane: &EditorPane, _: &gpui::App| {
                    let engine = pane.engine();
                    (engine.status(), engine.pending(), format!("{:?}", engine.mode()))
                };
                let (status, pending, mode) = pane.read_with(cx, engine);
                let is: Value = match name.as_str() {
                    // The cursor of a pane that folds is on the line that
                    // stays; see `blocks_are_folded`.
                    "after" if text(session, "name") == "testFoldCommands" => wanted.clone(),
                    "after" => shown(&pane, cx).into(),
                    "mode" => mode.to_lowercase().into(),
                    "status" => status.into(),
                    "statuses" => statuses.clone().into(),
                    "pending" => pending.into(),
                    "clipboard" => cx.read_from_clipboard().and_then(|item| item.text()).into(),
                    "selection" => pane.read_with(cx, |pane, cx| {
                        let one = pane.selections(cx)[0].clone();
                        vec![one.start, one.end].into()
                    }),
                    _ => continue,
                };
                let wanted = match wanted.as_str() {
                    Some(words) if name == "mode" => words.replace(' ', "").into(),
                    _ => wanted.clone(),
                };
                assert_eq!(is, wanted, "{name} of {about}");
            }
        }
    }
}

fn is_hidden(pane: &Entity<EditorPane>, line: usize, cx: &mut VisualTestContext) -> bool {
    pane.read_with(cx, |pane, cx| pane.view.read(cx).display_map().is_buffer_line_hidden(line))
}

fn said(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<&'static str> {
    pane.read_with(cx, |pane, _| pane.said())
}

fn dispatch(id: &str, cx: &mut VisualTestContext) {
    let command = Command::all().iter().find(|one| one.id == id).expect("a command");
    cx.update(|window, cx| window.dispatch_action(command.action(), cx));
    cx.run_until_parked();
}

/// What the pane tells whoever embeds it.
fn told(
    pane: &Entity<EditorPane>,
    cx: &mut VisualTestContext,
) -> (Rc<RefCell<Vec<EditorEvent>>>, gpui::Subscription) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let kept = events.clone();
    let telling = cx.update(|_, cx| {
        cx.subscribe(pane, move |_, event: &EditorEvent, _| kept.borrow_mut().push(event.clone()))
    });
    (events, telling)
}

#[gpui::test]
fn blocks_are_folded(cx: &mut TestAppContext) {
    let text = "fn a() {\n    if b {\n        |c\n        d\n    }\n}\n\nfn e() {\n    f\n}\n";
    let (pane, cx) = at_cursor(text, cx);
    let hidden = |pane: &Entity<EditorPane>, cx: &mut VisualTestContext| {
        (0..10).filter(|line| is_hidden(pane, *line, cx)).collect::<Vec<_>>()
    };
    // The nearest one around the cursor, which goes to the line that stays.
    press("za", cx);
    assert_eq!(hidden(&pane, cx), [2, 3]);
    assert!(shown(&pane, cx).contains("|if b") || shown(&pane, cx).contains("\n|    if b"));
    // Then the one around that.
    press("zc", cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4]);
    assert!(shown(&pane, cx).starts_with('|'));
    // Down is over it, into the next line there is.
    press("zo", cx);
    assert_eq!(hidden(&pane, cx), [2, 3]);
    press("zM", cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
    // Whoever goes into one opens it.
    press("/d<cr>", cx);
    assert!(!is_hidden(&pane, 3, cx), "{:?}", hidden(&pane, cx));
    press("zR", cx);
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    press("Go<esc>zc", cx);
    assert_eq!(said(&pane, cx), Some("No fold here"));
    // Typing before one leaves it folded.
    press("ggjzcggOx<esc>", cx);
    assert_eq!(hidden(&pane, cx), [3, 4]);
    // Without Vim there is no way to open them.
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_vim(None, window, cx)));
    cx.run_until_parked();
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
}

#[gpui::test]
fn on_and_off_again(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one two\n", Options::default(), cx);
    let set = |memory: Option<VimMemory>, cx: &mut VisualTestContext| {
        cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_vim(memory, window, cx)));
        cx.run_until_parked();
    };
    let mode = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.vim_mode());
    press("x", cx);
    assert_eq!(super::shown(&pane, cx), "x|one two\n");
    assert_eq!(mode(cx), None);
    set(Some(VimMemory::default()), cx);
    assert_eq!(mode(cx), Some(VimMode::Normal));
    press("dw", cx);
    assert_eq!(shown(&pane, cx), "x|two\n");
    press("i", cx);
    press("y", cx);
    assert_eq!(super::shown(&pane, cx), "xy|two\n");
    set(None, cx);
    press("dw", cx);
    assert_eq!(super::shown(&pane, cx), "xydw|two\n");
    // At a line's end there is no letter to be on.
    select(&pane, &[7..7], cx);
    set(Some(VimMemory::default()), cx);
    assert_eq!(shown(&pane, cx), "xydwtw|o\n");
}

#[gpui::test]
fn what_is_remembered_is_the_apps(cx: &mut TestAppContext) {
    let memory = VimMemory::default();
    let options = Options { vim: Some(memory.clone()), ..Options::default() };
    let (first, cx) = of_text("one two\n", options.clone(), cx);
    press("\"adw", cx);
    assert_eq!(shown(&first, cx), "|two\n");
    let second = cx.update(|window, cx| {
        use gpui::{AppContext as _, Focusable as _};
        let look = Look::default();
        let pane = cx.new(|cx| EditorPane::with_text("three\n", options, look, window, cx));
        let root = pane.clone();
        window.replace_root(cx, |_, _| super::Shown(root));
        window.focus(&pane.focus_handle(cx), cx);
        pane
    });
    cx.run_until_parked();
    press("\"aP.", cx);
    assert_eq!(shown(&second, cx), "oneone|  three\n");
}

/// The mouse selects as ever, and Vim goes on from there.
#[gpui::test]
fn what_is_selected_elsewhere_is_visual(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|one two three\n", cx);
    let mode = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.vim_mode());
    select(&pane, &[4..7], cx);
    assert_eq!(mode(cx), Some(VimMode::Visual));
    press("d", cx);
    assert_eq!(shown(&pane, cx), "one | three\n");
    select(&pane, &[4..9], cx);
    select(&pane, &[2..2], cx);
    assert_eq!(mode(cx), Some(VimMode::Normal));
    // Past the last letter there is nothing to be on.
    select(&pane, &[10..10], cx);
    assert_eq!(shown(&pane, cx), "one  thre|e\n");
    // The pane's own commands go on, and Vim after them.
    dispatch("editor.selectEverything", cx);
    assert_eq!(mode(cx), Some(VimMode::Visual));
    press("U<esc>", cx);
    assert_eq!(pane.read_with(cx, |pane, _| pane.text().to_string()), "ONE  THREE\n");
}

#[gpui::test]
fn a_shortcut_of_both_is_vims_but_what_copies(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|one two\n    three\n", cx);
    let mode = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.vim_mode());
    let copied = |cx: &mut VisualTestContext| cx.read_from_clipboard().and_then(|it| it.text());
    // No find bar for `^F`, and no indentation taken off for `^[`.
    press("<c-f>", cx);
    assert!(pane.read_with(cx, |pane, _| pane.search.is_none()));
    press("G0<c-[>", cx);
    assert!(pane.read_with(cx, |pane, _| pane.text().to_string()).contains("    three"));
    press("i<c-[>", cx);
    assert_eq!(mode(cx), Some(VimMode::Normal));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    press("ggve<c-c>", cx);
    assert_eq!(mode(cx), Some(VimMode::Normal));
    let is_mac = cfg!(target_os = "macos");
    assert_eq!(copied(cx).as_deref(), Some(if is_mac { "before" } else { "one" }));
    // Selected with the mouse while something is being typed.
    press("i", cx);
    select(&pane, &[4..7], cx);
    press("<c-c>", cx);
    if is_mac {
        assert_ne!(mode(cx), Some(VimMode::Insert));
        cx.simulate_keystrokes("cmd-c");
    } else {
        assert_eq!(copied(cx).as_deref(), Some("two"));
        assert_eq!(mode(cx), Some(VimMode::Insert));
    }
}

/// Keys as the systems tell them: of a Turkish Q, with Option or AltGr, with a
/// modifier that is the app's.
#[gpui::test]
fn a_layouts_letters(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|a ş b [c] ş\n", cx);
    let key = |key: &str, char: Option<&str>, modifiers: Modifiers| Keystroke {
        modifiers,
        key: key.into(),
        key_char: char.map(str::to_owned),
    };
    let press_one = |stroke: Keystroke, cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.dispatch_keystroke(stroke, cx));
        cx.run_until_parked();
    };
    let plain = Modifiers::default();
    press_one(key("f", Some("f"), plain), cx);
    press_one(key("ş", Some("ş"), plain), cx);
    assert_eq!(shown(&pane, cx), "a |ş b [c] ş\n");
    if cfg!(target_os = "macos") {
        press_one(key("f", Some("f"), plain), cx);
        press_one(key("8", Some("["), Modifiers { alt: true, ..plain }), cx);
        assert_eq!(shown(&pane, cx), "a ş b |[c] ş\n");
    }
    // The app's own.
    press_one(key("x", None, Modifiers { platform: true, ..plain }), cx);
    press_one(key("x", None, Modifiers { control: true, alt: true, ..plain }), cx);
    let text = pane.read_with(cx, |pane, _| pane.text().to_string());
    assert!(text.contains("[c]"), "{text}");
}

#[gpui::test]
fn an_input_method_composes_only_what_is_typed(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|a â b\n", cx);
    let compose = |text: &str, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            pane.update(cx, |pane, cx| {
                pane.compose(None, text, Some(text.len()..text.len()), window, cx);
            });
        });
        cx.run_until_parked();
    };
    let commit = |text: &str, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.type_text(None, text, window, cx));
        });
        cx.run_until_parked();
    };
    // A dead key and its letter, looked for.
    press("f", cx);
    compose("^", cx);
    assert_eq!(shown(&pane, cx), "|a â b\n");
    commit("â", cx);
    assert_eq!(shown(&pane, cx), "a |â b\n");
    assert_eq!(pane.read_with(cx, |pane, _| pane.composed_command().map(str::to_owned)), None);
    // As commands: the letters of a Korean keyboard are none, and are no text.
    compose("ㅎ", cx);
    commit("하", cx);
    assert_eq!(shown(&pane, cx), "a |â b\n");
    // From where an insert begins it is text.
    commit("ihe", cx);
    assert_eq!(super::shown(&pane, cx), "a he|â b\n");
    compose("にほ", cx);
    assert!(pane.read_with(cx, |pane, cx| pane.view.read(cx).is_composing()));
    press("<esc>", cx);
    assert_eq!(shown(&pane, cx), "a heに|ほâ b\n");
}

#[gpui::test]
fn undo_is_one_history(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("one |two three\n", cx);
    let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
    press("dwix<esc>", cx);
    assert_eq!(shown(&pane, cx), "one |xthree\n");
    cx.simulate_keystrokes(undo);
    assert_eq!(shown(&pane, cx), "one |three\n");
    press("u", cx);
    assert_eq!(shown(&pane, cx), "one |two three\n");
    press("u", cx);
    assert_eq!(said(&pane, cx), Some("Nothing to undo"));
    dispatch("editor.selectEverything", cx);
    dispatch("editor.selectEverything", cx);
    press("<c-r><esc>", cx);
    press("2<c-r>", cx);
    assert_eq!(pane.read_with(cx, |pane, _| pane.text().to_string()), "one xthree\n");
    assert!(pane.read_with(cx, |pane, _| pane.document.buffer().is_edited()));
    press("9u", cx);
    assert!(pane.read_with(cx, |pane, _| !pane.document.buffer().is_edited()));
    // And with Vim's keys off, after they were on.
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_vim(None, window, cx)));
    let text = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.text().to_string());
    let before = text(cx);
    cx.simulate_input("y");
    assert_ne!(text(cx), before);
    cx.simulate_keystrokes(undo);
    assert_eq!(text(cx), before);
}

#[gpui::test]
fn only_read(cx: &mut TestAppContext) {
    let options = Options { read_only: true, ..on() };
    let (pane, cx) = of_text("one two\n", options, cx);
    press("wdwx", cx);
    assert_eq!(shown(&pane, cx), "one |two\n");
    press("ix<esc>", cx);
    assert_eq!(shown(&pane, cx), "one |two\n");
    press("yiw0/two<cr>", cx);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("two"));
    assert_eq!(shown(&pane, cx), "one |two\n");
}

#[gpui::test]
fn files_are_saved_and_the_app_is_asked(cx: &mut TestAppContext) {
    let files = tempfile::tempdir().unwrap();
    let file = files.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let platform = Platform::isolated(APP).unwrap();
    let (pane, cx) = of_file(&file, &platform, cx);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.set_vim(Some(VimMemory::default()), window, cx));
    });
    let (events, _telling) = told(&pane, cx);
    press("x:wq<cr>", cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ne\n");
    press(":wa<cr>:q<cr>:q!<cr>:qa<cr>:qa!<cr>", cx);
    let asked = |event: &EditorEvent| {
        let is = matches!(
            event,
            EditorEvent::SaveAll
                | EditorEvent::Saved
                | EditorEvent::Close { .. }
                | EditorEvent::CloseAll { .. }
        );
        is.then(|| event.clone())
    };
    let asked: Vec<_> = events.borrow().iter().filter_map(asked).collect();
    assert_eq!(
        asked,
        [
            EditorEvent::Saved,
            EditorEvent::Close { discard: false },
            EditorEvent::SaveAll,
            EditorEvent::Close { discard: false },
            EditorEvent::Close { discard: true },
            EditorEvent::CloseAll { discard: false },
            EditorEvent::CloseAll { discard: true },
        ]
    );
}

#[gpui::test]
fn a_text_without_a_file_says_so(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|a\n", cx);
    press(":w<cr>", cx);
    assert_eq!(said(&pane, cx), Some("This text has no file"));
    press("l", cx);
    assert_eq!(said(&pane, cx), None);
}

#[gpui::test]
fn what_is_pasted_goes_into_the_line_at_the_foot(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|one two\n", cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("two\n".into()));
    press("/", cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    cx.run_until_parked();
    press("<cr>", cx);
    assert_eq!(shown(&pane, cx), "one |two\n");
    // Arrows and the others move nothing under it.
    press(":<left><up><home>", cx);
    assert_eq!(shown(&pane, cx), "one |two\n");
}

/// A key's work is waited for by the clock of the test, which is a random one:
/// it comes in time, or late and beside the interface. Either way the text is
/// the same, whatever was pressed meanwhile.
#[gpui::test(iterations = 12)]
fn keys_wait_for_one_that_takes_long(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|a b a b\nc a\n", cx);
    pane.update(cx, |pane, _| pane.always_press_beside());
    let mut keys = read(":%s/a/x/g<cr>ggwi");
    keys.extend(Key::typed("ş(1"));
    keys.extend(read("<esc>uu/c<cr>A!<esc>."));
    // Nobody waits for one before the next.
    for key in keys {
        cx.update(|window, cx| window.dispatch_keystroke(stroke(&key), cx));
    }
    cx.run_until_parked();
    assert_eq!(shown(&pane, cx), "a b a b\nc a!|!\n");
    assert!(!pane.read_with(cx, |pane, _| pane.is_beside()));
}

#[gpui::test(iterations = 12)]
fn one_that_takes_long_can_be_stopped(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|a b a b\n", cx);
    pane.update(cx, |pane, _| pane.always_press_beside());
    for key in read(":%s/a/x/g<cr>") {
        cx.update(|window, cx| window.dispatch_keystroke(stroke(&key), cx));
    }
    let is_late = pane.read_with(cx, |pane, _| pane.is_beside());
    if is_late {
        assert!(!pane.read_with(cx, |pane, _| pane.can_edit()));
        for key in read("x<esc>") {
            cx.update(|window, cx| window.dispatch_keystroke(stroke(&key), cx));
        }
    }
    cx.run_until_parked();
    let after = if is_late { "|a b a b\n" } else { "|x b x b\n" };
    assert_eq!(shown(&pane, cx), after);
    assert_eq!(pane.read_with(cx, |pane, _| pane.vim_mode()), Some(VimMode::Normal));
}

/// Meanwhile the pane's owner gave it another text.
#[gpui::test(iterations = 12)]
fn what_was_pressed_on_another_text_is_let_go(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|a b a b\n", cx);
    pane.update(cx, |pane, _| pane.always_press_beside());
    for key in read(":%s/a/x/g<cr>") {
        cx.update(|window, cx| window.dispatch_keystroke(stroke(&key), cx));
    }
    let is_late = pane.read_with(cx, |pane, _| pane.is_beside());
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_text("a c a\n", window, cx)));
    cx.run_until_parked();
    assert_eq!(pane.read_with(cx, |pane, _| pane.text().to_string()), "a c a\n");
    if is_late {
        assert!(said(&pane, cx).is_some_and(|said| said.starts_with("The text changed")));
    }
}

/// Lines of ten letters, and the first and last that are wholly seen.
fn seen(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> std::ops::Range<usize> {
    pane.read_with(cx, |pane, cx| {
        let view = pane.view.read(cx);
        let line = f32::from(view.line_height().expect("drawn"));
        let top = -view.scroll_y_f64() as f32;
        let seen = f32::from(view.input_bounds().size.height);
        let first = (top / line - 0.05).ceil() as usize;
        first..((top + seen) / line + 0.05).floor() as usize
    })
}

/// For a failure to say more than the line it saw.
fn measures(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, cx| {
        let view = pane.view.read(cx);
        let (line, seen) = (view.line_height(), view.input_bounds().size.height);
        let rows = view.display_map().display_row_count();
        format!("at {}, a line {line:?}, {seen} seen of {rows} rows", view.scroll_y_f64())
    })
}

#[gpui::test]
fn it_scrolls(cx: &mut TestAppContext) {
    let text: String = (0..400).map(|line| format!("line {line:04}\n")).collect();
    let (pane, cx) = of_text(&text, on(), cx);
    let line = |cx: &mut VisualTestContext| {
        let at = pane.read_with(cx, |pane, cx| pane.selections(cx)[0].start);
        at / 10
    };
    let count = seen(&pane, cx).len();
    assert!(count > 10, "{count} lines are seen");
    press("200gg", cx);
    assert_eq!(line(cx), 199);
    press("zt", cx);
    assert_eq!(seen(&pane, cx).start, 199, "{}", measures(&pane, cx));
    press("zb", cx);
    assert_eq!(seen(&pane, cx).end, 200, "{}", measures(&pane, cx));
    press("zz", cx);
    let around = seen(&pane, cx);
    assert!((around.start + around.end).abs_diff(399) <= 2, "{around:?}");
    // The first, last and middle ones of the screen.
    press("H", cx);
    assert_eq!(line(cx), around.start);
    press("L", cx);
    assert_eq!(line(cx), around.end - 1);
    assert_eq!(seen(&pane, cx), around, "it moved");
    press("M", cx);
    assert!(around.contains(&line(cx)));
    // By lines, the cursor stays where it is as long as it can.
    press("zz", cx);
    let (before, at) = (seen(&pane, cx), line(cx));
    press("3<c-e>", cx);
    assert_eq!((seen(&pane, cx).start, line(cx)), (before.start + 3, at));
    press("<c-y>", cx);
    assert_eq!((seen(&pane, cx).start, line(cx)), (before.start + 2, at));
    // By half screens and whole ones, the cursor with them.
    press("<c-d>", cx);
    assert!(line(cx) > at + count / 3 && seen(&pane, cx).contains(&line(cx)));
    press("<c-u>", cx);
    assert_eq!(line(cx), at);
    press("<c-f>", cx);
    assert!(line(cx) >= at + count / 2 && seen(&pane, cx).contains(&line(cx)));
    press("<c-b>G", cx);
    assert!(seen(&pane, cx).contains(&(line(cx))));
    press("gg", cx);
    assert_eq!(seen(&pane, cx).start, 0);
}

#[gpui::test]
fn what_was_found_is_marked_until_told(cx: &mut TestAppContext) {
    let (pane, cx) = at_cursor("|a b a b\n", cx);
    let is_marked = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.highlights());
    press("/b<cr>", cx);
    assert_eq!(is_marked(cx), Some(2));
    press("x", cx);
    assert_eq!(is_marked(cx), Some(1));
    press(":noh<cr>", cx);
    assert_eq!(is_marked(cx), None);
    press("n", cx);
    assert_eq!(is_marked(cx), Some(1));
}

const KEYS: &str = "\
    h j k l w b e ge 0 ^ $ gg G { } % fa T( ; , n N * # H M L ma `a /a<cr> ?b<cr> iw a( ip \
    <c-d> <c-u> <c-f> <c-b> <left> <down> <home> <end> x X D s p P J ~ rş u u <c-r> . . dd yy \
    cc >> << gUU v V gv o i a I A o O R <esc> <esc> <esc> <esc> <esc> :s/a/xy/<cr> \
    :%s/[ab]*/<\\0>\\n/g<cr> :2<cr> <c-e> <c-y> zt zb za zc zo zM zR : q <cr> d c y gu > < 2 7 ş \
    👩‍👩‍👧 ( <tab> <bs> <del> a<space>b <space>";

fn a_text() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        5 => "[a-c ]{0,6}",
        3 => Just("\n".to_owned()),
        2 => Just("\r\n".to_owned()),
        2 => "[şİığß日本한😀]{1,3}",
        1 => Just("👩‍👩‍👧".to_owned()),
        1 => Just("s\u{327}".to_owned()),
        3 => "[(){}\\[\\]\"\t;,.]{1,3}",
        2 => Just("\n    a (b\n        c\n  )\n".to_owned()),
    ];
    proptest::collection::vec(part, 0..16).prop_map(|parts| parts.concat())
}

#[derive(Debug, Clone)]
enum Step {
    Keys(String),
    /// Of the pane's own.
    Command(&'static str),
    Undo,
    Click(Index, Index),
    Drag(Index, Index),
    Outside(String),
    Compose(String),
    Commit(String),
    OnAndOff,
}

fn step() -> impl Strategy<Value = Step> {
    let keys = select_of(KEYS.split(' ').map(str::to_owned).collect::<Vec<_>>());
    // Those of the parts around the text take the keyboard.
    let commands = Command::all().iter().filter(|command| command.place != Place::Editor);
    let commands: Vec<_> =
        commands.map(|command| command.id).filter(|id| !LEAVE_THE_TEXT.contains(id)).collect();
    prop_oneof![
        40 => keys.prop_map(Step::Keys),
        3 => select_of(commands).prop_map(Step::Command),
        2 => Just(Step::Undo),
        1 => any::<(Index, Index)>().prop_map(|(x, y)| Step::Click(x, y)),
        1 => any::<(Index, Index)>().prop_map(|(a, b)| Step::Drag(a, b)),
        1 => a_text().prop_map(Step::Outside),
        1 => "[^aにほ]{0,2}".prop_map(Step::Compose),
        2 => "[aâdşかi]{0,2}".prop_map(Step::Commit),
        1 => Just(Step::OnAndOff),
    ]
}

fn take(step: &Step, pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    // Where Vim has no use for it, in insert mode say, `^F` opens the find bar
    // (not on a Mac), which takes the keyboard. Each step is the text's.
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.take_keyboard(window, cx)));
    match step {
        Step::Keys(keys) => press(keys, cx),
        Step::Command(id) => dispatch(id, cx),
        Step::Undo => cx.dispatch_action(gpui_base::input::Undo),
        Step::Click(x, y) => {
            let at = |index: &Index, size: usize| gpui::px(index.index(size) as f32);
            cx.simulate_click(gpui::point(at(x, 400), at(y, 300)), Modifiers::default());
        }
        Step::Drag(a, b) => {
            let text = pane.read_with(cx, |pane, _| pane.text().clone());
            let place = |at: &Index| position::letter_at(&text, at.index(text.len() + 1));
            let (a, b) = (place(a), place(b));
            select(pane, &[a.min(b)..a.max(b)], cx);
        }
        Step::Outside(text) => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.set_text(text.as_str(), window, cx));
        }),
        Step::Compose(text) => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.compose(None, text, None, window, cx));
        }),
        Step::Commit(text) => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.type_text(None, text, window, cx));
        }),
        Step::OnAndOff => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| {
                let memory = pane.vim_mode().is_none().then(VimMemory::default);
                pane.set_vim(memory, window, cx);
            });
        }),
    }
    cx.run_until_parked();
}

/// The view shows what the buffer has, the cursor of a command is on a letter
/// and not in a fold, and what Vim believes selected is.
#[track_caller]
fn agree(pane: &Entity<EditorPane>, cx: &mut VisualTestContext, after: &Step) {
    pane.read_with(cx, |pane, cx| {
        let view = pane.view.read(cx);
        assert_eq!(view.text(), pane.text(), "after {after:?}");
        let text = pane.text();
        // The active one is first, and Vim's.
        let places: Vec<_> = pane.standing(cx).into_iter().map(|(place, _)| place).collect();
        for one in &places {
            assert_eq!(position::clamp(text, one.start), one.start, "after {after:?}");
            assert_eq!(position::clamp(text, one.end), one.end, "after {after:?}");
        }
        let Some(mode) = pane.vim_mode() else { return };
        let map = view.display_map();
        let cursor = pane.cursor(cx);
        let line = position::line(text, cursor);
        assert!(!map.is_buffer_line_hidden(line), "in a fold after {after:?}");
        match mode {
            VimMode::Normal => {
                let at = places[0].start;
                assert!(places.iter().all(std::ops::Range::is_empty), "{places:?} after {after:?}");
                let rest = text.slice(at..).to_string();
                let is_end = rest.is_empty() || rest.starts_with('\n') || rest.starts_with("\r\n");
                let is_start = at == position::line_start(text, line);
                assert!(is_start || !is_end, "past a line's end after {after:?}");
            }
            VimMode::Visual | VimMode::VisualLine => {
                // Up and down go by the width of a character here, and so into
                // a letter of several.
                let start = position::letter_at(text, places[0].start);
                let is_in = (start..places[0].end).contains(&cursor) || text.len() == cursor;
                assert!(is_in, "{cursor} is not in {places:?} of {text:?} after {after:?}");
            }
            _ => {}
        }
    });
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: super::random::cases(),
        failure_persistence: None,
        ..Default::default()
    })]

    #[test]
    fn whatever_is_pressed_it_is_the_same_text(
        first in a_text(),
        steps in proptest::collection::vec(step(), 1..60),
        beside in any::<bool>(),
    ) {
        let mut cx = TestAppContext::single();
        {
            let (pane, cx) = of_text(&first, on(), &mut cx);
            if beside {
                pane.update(cx, |pane, _| pane.always_press_beside());
            }
            for step in &steps {
                if pane.read_with(cx, |pane, _| pane.text().len()) > 1 << 14 {
                    break;
                }
                take(step, &pane, cx);
                agree(&pane, cx, step);
            }
            cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_vim(None, window, cx)));
            take_all_back(&pane, cx, |cx| {
                take(&Step::Undo, &pane, cx);
                agree(&pane, cx, &Step::Undo);
            });
            pane.read_with(cx, |pane, _| assert_eq!(*pane.text(), first.as_str()));
        }
        cx.quit();
    }
}
