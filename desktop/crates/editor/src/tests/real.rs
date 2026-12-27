//! A real server in a real pane, where it is installed: `OVERTERM_LSP_TESTS=1
//! cargo test -p overterm-editor real`. As in the core's tests of them,
//! nothing is downloaded, and its home folder is a temporary one.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_lsp::Status;
use serde_json::json;

use super::serving::{Bench, until};
use super::{select, take_all_back};
use crate::{EditorEvent, EditorPane};

fn has(pane: &Entity<EditorPane>, words: &str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.text().to_string().contains(words))
}

fn select_at(pane: &Entity<EditorPane>, words: &str, cx: &mut VisualTestContext) {
    let at = pane.read_with(cx, |pane, _| pane.text().to_string().find(words)).unwrap();
    select(pane, &[at..at], cx);
}

#[gpui::test]
fn clangd(cx: &mut TestAppContext) {
    if std::env::var_os("OVERTERM_LSP_TESTS").is_none() {
        return;
    }
    let bench = Bench::with_installed();
    bench.write("add.h", "/// Adds.\nint add(int first, int second);\n");
    let source = "#include \"add.h\"\nint add(int a, int b) { return a + b; }\n";
    let source = bench.write("add.cpp", source);
    let folder = source.parent().unwrap().canonicalize().unwrap();
    let command = |name: &str| json!({"directory": folder, "file": name, "arguments": ["c++", "-std=c++17", "-c", name]});
    let commands = json!([command("main.cpp"), command("add.cpp")]);
    bench.write("compile_commands.json", &commands.to_string());
    let text = "#include \"add.h\"\nint main() {\n  /* 🎉 */ return add(1, 2);\n}\n";
    let (pane, cx) = bench.open_only("main.cpp", text, bench.options(), cx);
    let status = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, _| pane.service.server.as_ref().map(|server| server.status()))
    };
    until("it is there or isn't", cx, |cx| {
        matches!(status(cx), Some(Status::Running | Status::Missing))
    });
    if status(cx) == Some(Status::Missing) {
        eprintln!("no clangd here");
        return;
    }
    let hovered = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.hovered());

    // What is wrong, and what a word is.
    select_at(&pane, "add(", cx);
    cx.simulate_input("un");
    until("undeclared", cx, |cx| pane.read_with(cx, |pane, _| pane.problem_count().is_some()));
    cx.simulate_keystrokes("f8");
    assert!(hovered(cx).unwrap().contains("undeclared"), "{:?}", hovered(cx));
    cx.simulate_keystrokes("escape right right backspace backspace");
    until("clean", cx, |cx| pane.read_with(cx, |pane, _| pane.problem_count().is_none()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "alt-f1" } else { "ctrl-f1" });
    until("what it is", cx, |cx| hovered(cx).is_some_and(|text| text.contains("Adds.")));
    println!("{}", hovered(cx).unwrap());

    // Completed, with what it takes over it.
    select_at(&pane, "return", cx);
    cx.simulate_input("ad");
    let listed = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, cx| {
            pane.completes(cx);
            pane.completing.as_ref().map(crate::completion::Completing::texts).unwrap_or_default()
        })
    };
    until("offered", cx, |cx| listed(cx).iter().any(|row| row.contains("int first")));
    println!("{}", listed(cx).join("\n"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let line = "  /* 🎉 */ add";
    until("put in", cx, |cx| has(&pane, line, cx));
    let has_its = has(&pane, "*/ add(", cx);
    cx.simulate_input(if has_its { "1," } else { "(1," });
    let signature = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.signature());
    until("the second", cx, |cx| signature(cx).is_some_and(|text| text.contains("<int second>")));
    println!("{}", signature(cx).unwrap());
    let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
    take_all_back(&pane, cx, |cx| cx.simulate_keystrokes(undo));
    assert!(!pane.read_with(cx, |pane, _| pane.is_unsaved()));

    // Into the other files.
    let gone = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let kept = gone.clone();
    cx.update(|_, cx| {
        let told = cx.subscribe(&pane, move |_, event: &EditorEvent, _| {
            if let EditorEvent::GoTo(location) = event {
                kept.borrow_mut().push(location.file().to_owned());
            }
        });
        told.detach();
    });
    select_at(&pane, "add(", cx);
    cx.simulate_keystrokes("f12");
    until("a definition", cx, |_| gone.borrow().len() == 1);
    println!("{:?}", gone.borrow());

    // It knows of the other files once it has read them.
    let in_all = "3 places in 3 files";
    until("all of them", cx, |cx| {
        select_at(&pane, "add(", cx);
        cx.simulate_keystrokes("f2");
        cx.simulate_input("sum");
        cx.simulate_keystrokes("enter");
        until("an answer", cx, |cx| {
            let is_done = |pane: &EditorPane| pane.renames().is_none() && pane.said.is_some();
            cx.has_pending_prompt() || pane.read_with(cx, |pane, _| is_done(pane))
        });
        let asked = cx.pending_prompt();
        if asked.as_ref().is_some_and(|(_, about)| about.starts_with(in_all)) {
            return true;
        }
        if asked.is_some() {
            cx.simulate_prompt_answer("Cancel");
        } else {
            // In this file alone it was done.
            cx.simulate_keystrokes(undo);
        }
        false
    });
    println!("{:?}", cx.pending_prompt());
    cx.simulate_prompt_answer("Rename");
    let renamed = "/* 🎉 */ return sum(1, 2);";
    until("renamed", cx, |cx| has(&pane, renamed, cx));
    until("written", cx, |_| fs::read_to_string(&source).unwrap().contains("int sum(int a"));

    // And in its shape.
    select_at(&pane, "return", cx);
    cx.simulate_input("     ");
    cx.simulate_keystrokes(if cfg!(target_os = "linux") { "ctrl-shift-i" } else { "shift-alt-f" });
    until("formatted", cx, |cx| has(&pane, renamed, cx));
}
