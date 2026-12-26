//! Any keys on any text, with clicks and others' edits between them: nothing
//! panics, the cursor is always on a letter, and undo gives the first text
//! back.

mod pane;

use overterm_text::{Change, Kind, position};
use overterm_vim::Mode;
use pane::Editor;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use unicode_segmentation::UnicodeSegmentation;

/// Longer than this, by `yGP` and counts, there is nothing more to learn.
const LONG: usize = 1 << 16;

fn text() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        5 => "[a-c ]{0,6}",
        3 => Just("\n".to_owned()),
        2 => Just("\r\n".to_owned()),
        1 => Just("\r".to_owned()),
        2 => "[şİıIğß日本語한ア😀½]{1,3}",
        1 => Just("👩‍👩‍👧".to_owned()),
        1 => Just("s\u{327}".to_owned()),
        // One that has nothing to be over.
        1 => Just("\u{301}".to_owned()),
        3 => "[(){}\\[\\]\"'\\\\\t;,.]{1,3}",
        1 => Just("\n\n".to_owned()),
        1 => Just("\n    a (b\n  )\n".to_owned()),
    ];
    proptest::collection::vec(part, 0..16).prop_map(|parts| parts.concat())
}

#[derive(Debug, Clone)]
enum Step {
    Keys(String),
    Click(Index),
    Drag(Index, Index, bool),
    /// Someone else's.
    Edit(Index, Index, String),
}

const MOTIONS: &[&str] = &[
    "h",
    "j",
    "k",
    "l",
    "w",
    "b",
    "e",
    "ge",
    "W",
    "B",
    "E",
    "gE",
    "0",
    "^",
    "$",
    "_",
    "g_",
    "|",
    "G",
    "gg",
    "{",
    "}",
    "%",
    "fa",
    "F ",
    "tş",
    "T(",
    ";",
    ",",
    "n",
    "N",
    "*",
    "#",
    "H",
    "M",
    "L",
    "+",
    "-",
    "``",
    "'a",
    "`a",
    "`<",
    "`>",
    "/a<cr>",
    "?b<cr>",
    "/[^a]$<cr>",
    "/x*<cr>",
    " ",
    "<bs>",
    "<cr>",
    "iw",
    "aw",
    "iW",
    "aW",
    "i(",
    "a(",
    "i{",
    "a}",
    "i\"",
    "a'",
    "ip",
    "ap",
    "<c-d>",
    "<c-u>",
    "<c-f>",
    "<c-b>",
    "<left>",
    "<down>",
    "<home>",
    "<end>",
];
const COMMANDS: &[&str] = &[
    "x",
    "X",
    "D",
    "C",
    "S",
    "s",
    "p",
    "P",
    "J",
    "gJ",
    "~",
    "rş",
    "r<cr>",
    "r<tab>",
    "u",
    "u",
    "<c-r>",
    ".",
    ".",
    "dd",
    "yy",
    "cc",
    ">>",
    "<<",
    "gUU",
    "guu",
    "g~~",
    "Y",
    "v",
    "V",
    "v",
    "gv",
    "o",
    "i",
    "a",
    "I",
    "A",
    "o",
    "O",
    "R",
    "ma",
    "<esc>",
    "<esc>",
    "<esc>",
    "<esc>",
    "zz",
    "\"a",
    "\"A",
    "\"_",
    ":s/a/xy/<cr>",
    ":%s/[ab]*/<\\0>\\n/g<cr>",
    ":%s/^//<cr>",
    ":2<cr>",
    ":$<cr>",
    ":.,$s/$/;/<cr>",
    "<c-e>",
    "<c-y>",
    "q",
    ":",
    "<cr>",
];
const TYPED: &[&str] =
    &["ş", "👩‍👩‍👧", "\u{327}", "(", "<cr>", "<tab>", "<bs>", "<bs>", "<del>", "<left>", "a b", " "];

fn keys() -> impl Strategy<Value = String> {
    let text = |keys: &'static [&'static str]| select(keys).prop_map(str::to_owned);
    prop_oneof![
        6 => text(MOTIONS),
        6 => text(COMMANDS),
        3 => text(&["d", "c", "y", "gu", "gU", "g~", ">", "<"]),
        2 => text(&["2", "3", "7", "40"]),
        3 => text(TYPED),
        1 => "[ -;=-~]",
    ]
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        30 => keys().prop_map(Step::Keys),
        1 => any::<Index>().prop_map(Step::Click),
        1 => any::<(Index, Index, bool)>().prop_map(|(a, b, back)| Step::Drag(a, b, back)),
        1 => (any::<Index>(), any::<Index>(), text()).prop_map(|(a, b, new)| Step::Edit(a, b, new)),
    ]
}

/// The starts of the letters, and the text's end. A letter ends at `\n` and
/// before `\r\n`, which is no letter either.
fn places(text: &str) -> Vec<usize> {
    text.grapheme_indices(true).map(|(at, _)| at).chain([text.len()]).collect()
}

fn check(editor: &Editor) {
    let text = editor.buffer.text().to_string();
    let selection = &editor.selection;
    if matches!(editor.vim.mode(), Mode::Insert | Mode::Replace) {
        // A letter typed before what joins it is not a whole one yet.
        assert!(text.is_char_boundary(selection.start) && text.is_char_boundary(selection.end));
        return;
    }
    let places = places(&text);
    let is_place = |at: usize| places.binary_search(&at).is_ok();
    assert!(selection.start <= selection.end, "{selection:?}");
    assert!(is_place(selection.start) && is_place(selection.end), "{selection:?} of {text:?}");
    assert!(is_place(editor.cursor()));
    if editor.vim.mode() == Mode::Normal {
        assert!(selection.is_empty(), "{selection:?}");
        let at = selection.start;
        let is_end =
            at == text.len() || text[at..].starts_with(['\n']) || text[at..].starts_with("\r\n");
        let is_start = at == 0 || text[..at].ends_with('\n');
        assert!(is_start || !is_end, "{at} is past the last letter of a line of {text:?}");
    }
}

fn run(first: &str, steps: Vec<Step>, at: Index) {
    let mut editor = Editor::new("");
    editor.buffer = overterm_text::Buffer::new(first);
    editor.screen = Some(0..5);
    editor.indents = true;
    let place = |editor: &Editor, index: Index| {
        let places = places(&editor.buffer.text().to_string());
        places[index.index(places.len())]
    };
    let at = place(&editor, at);
    editor.select(at..at, false);
    check(&editor);
    for step in steps {
        if editor.buffer.text().len() > LONG {
            break;
        }
        match step {
            Step::Keys(keys) => {
                editor.keys(&keys);
                check(&editor);
            }
            Step::Click(at) => {
                let at = place(&editor, at);
                editor.select(at..at, false);
                check(&editor);
            }
            Step::Drag(from, to, reversed) => {
                let (from, to) = (place(&editor, from), place(&editor, to));
                editor.select(from.min(to)..from.max(to), reversed);
            }
            Step::Edit(from, to, new) => {
                let (from, to) = (place(&editor, from), place(&editor, to));
                let changes = vec![Change::new(from.min(to)..from.max(to), new)];
                editor.edit(changes, Kind::Command);
            }
        }
    }
    editor.keys("<esc><esc>");
    let last = editor.buffer.text().clone();
    let mut steps = 0;
    while let Some(applied) = editor.buffer.undo() {
        steps += 1;
        editor.vim.followed(&editor.buffer, &applied.splices);
        let at = editor.vim.undone(&editor.buffer, &applied, false);
        assert!(at.end <= editor.buffer.text().len());
        assert_eq!(position::letter_at(editor.buffer.text(), at.start), at.start);
    }
    assert_eq!(editor.buffer.text(), first);
    for _ in 0..steps {
        let applied = editor.buffer.redo().expect("as many as were undone");
        editor.vim.followed(&editor.buffer, &applied.splices);
        editor.vim.undone(&editor.buffer, &applied, true);
    }
    assert_eq!(*editor.buffer.text(), last);
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..Default::default() })]

    #[test]
    fn any_keys_on_any_text(
        first in text(),
        steps in proptest::collection::vec(step(), 1..60),
        at in any::<Index>(),
    ) {
        run(&first, steps, at);
    }
}
