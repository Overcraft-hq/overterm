//! What a key takes in a text of 50 MB, in release:
//! `cargo test --release -p overterm-vim --test long -- --ignored --nocapture`.

mod pane;

use std::time::{Duration, Instant};

use overterm_text::Buffer;
use pane::Editor;

const LONG: usize = 50 << 20;

fn lines() -> String {
    let mut text = String::with_capacity(LONG + 200);
    let mut number = 0;
    while text.len() < LONG {
        number += 1;
        text.push_str(&format!(
            "fn line_{number}(a: usize) {{\n    let s = \"şu {number}\";\n}}\n\n"
        ));
    }
    text + "needle\n"
}

/// One key or command at each place, the engine's part alone; the longest.
fn time(editor: &mut Editor, places: &[usize], keys: &str) -> Duration {
    let one = |editor: &mut Editor, at: usize| {
        editor.select(at..at, false);
        editor.spent = Duration::ZERO;
        editor.keys(keys);
        let spent = editor.spent;
        editor.keys("<esc><esc>");
        while editor.buffer.undo().is_some() {}
        spent
    };
    places.iter().map(|at| one(editor, *at)).max().unwrap_or_default()
}

#[test]
#[ignore = "takes a minute, in release"]
fn keys_in_a_long_text() {
    let near = [
        "h",
        "j",
        "k",
        "w",
        "b",
        "e",
        "}",
        "{",
        "0",
        "$",
        "^",
        "gg",
        "G",
        "fs",
        "%",
        "x",
        "X",
        "dd",
        "3dd",
        "dw",
        "daw",
        "di{",
        "da\"",
        "dap",
        "cwnew<esc>",
        "onew<esc>",
        "ix<esc>",
        "p",
        "yyp",
        "J",
        "~",
        ">>",
        "rz",
        "vjjd",
        "Vjd",
        "gUap",
        ":w<cr>",
        ":100000<cr>",
        "ma",
        "<c-d>",
        "H",
        "M",
        "*",
        "/let<cr>",
        "d/let<cr>",
        "x.",
        "xu",
        "u",
    ];
    let far =
        ["/needle<cr>", "?needle<cr>", "/nothing here<cr>", "yG", "dG", ":%s/usize/isize/g<cr>"];
    let text = lines();
    let mut editor = Editor::new("");
    editor.buffer = Buffer::new(text.as_str());
    editor.screen = Some(1000..1060);
    editor.clipboard = Some("a line\n".into());
    // The start, the middle and near the end, each inside a word of a line.
    let places =
        [0, LONG / 2, LONG - 200].map(|at| text[at..].find("let").expect("a line") + at + 1);
    let start = Instant::now();
    let took: Vec<_> = near.iter().map(|keys| (*keys, time(&mut editor, &places, keys))).collect();
    for keys in far {
        println!("{keys:>28} {:>10.1?}", time(&mut editor, &places, keys));
    }
    let mut sorted = took.clone();
    sorted.sort_by_key(|(_, took)| std::cmp::Reverse(*took));
    println!("all others, the longest first, of {:.1?}:", start.elapsed());
    for (keys, took) in &sorted[..12] {
        println!("{keys:>28} {took:>10.1?}");
    }
    for (keys, took) in took {
        assert!(took < Duration::from_millis(5), "{keys} took {took:?}");
    }
}

/// A text of one line, as a minified file is. What asks for a column has to
/// count from the line's start.
#[test]
#[ignore = "takes a minute, in release"]
fn keys_in_a_long_line() {
    let text = "let s = f(a, \"b\"); ".repeat(LONG / 19);
    let mut editor = Editor::new("");
    editor.buffer = Buffer::new(text.as_str());
    editor.clipboard = Some("a".into());
    let places = [9, LONG / 2, LONG - 200];
    for keys in [
        "l", "w", "b", "x", "ix<esc>", "fa", "dw", "p", "~", "j", "0", "$", "di\"", "di(", "dd",
        ".",
    ] {
        println!("{keys:>28} {:>10.1?}", time(&mut editor, &places, keys));
    }
}
