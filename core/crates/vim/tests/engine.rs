//! What neither Vim nor the Swift engine was asked: endings and letters of
//! several bytes, what others do to the text, and counts beyond reason.

mod pane;

use std::time::{Duration, Instant};

use overterm_text::{Change, Kind};
use overterm_vim::{Do, Key, Memory, Mode, Scroll, Vim};
use pane::Editor;

/// The text and cursor, the keys, and the text and cursor after them.
fn check(cases: &[(&str, &str, &str)]) {
    for (text, keys, after) in cases {
        let mut editor = Editor::new(text);
        editor.keys(keys);
        assert_eq!(editor.shown(), *after, "{text:?} + {keys}");
    }
}

#[test]
fn an_ending_is_not_a_letter() {
    check(&[
        ("|one\r\ntwo", "$", "on|e\r\ntwo"),
        ("|one\r\ntwo", "9l", "on|e\r\ntwo"),
        ("on|e\r\ntwo", "x", "o|n\r\ntwo"),
        ("o|ne\r\ntwo", "D", "|o\r\ntwo"),
        ("|one\r\ntwo\r\n", "dd", "|two\r\n"),
        ("one\r\n|two", "dd", "|one"),
        ("one\r\ntw|o", "0d<bs>", "one|two"),
        ("|one\r\ntwo", "Axy<esc>", "onex|y\r\ntwo"),
        ("|one\r\ntwo", "J", "one| two"),
        ("|one\r\ntwo", "ox<esc>", "one\r\n|x\r\ntwo"),
        ("one\r\n|two", "Ox<esc>", "one\r\n|x\r\ntwo"),
        ("|one\r\ntwo", "yyp", "one\r\n|one\r\ntwo"),
        ("one\r\n|two", "yyp", "one\r\ntwo\r\n|two"),
        ("o|ne\r\ntwo", "vjd", "o|o"),
        ("o|ne\r\ntwo", "v$d", "o|two"),
        ("o|ne two\r\nx", "wr<cr>", "one \r\n|wo\r\nx"),
        ("|one\r\n\r\ntwo", "dap", "|two"),
        // `\n` is what this pattern finds.
        ("a|b\r\n\r\ncd", "d/[^bcd]$<cr>", "|a\r\n\r\ncd"),
        ("|one\r\n\r\ntwo", "}", "one\r\n|\r\ntwo"),
        ("|one\r\ntwo", ":%s/$/x/<cr>", "onex\r\n|twox"),
        ("{\r\n  |a\r\n}", "di{", "{\r\n|}"),
        ("|one\r\ntwo", "/two<cr>", "one\r\n|two"),
        // By itself it ends nothing.
        ("a|\rb\nc", "x", "a|b\nc"),
        ("|a\rb\nc", "$", "a\r|b\nc"),
    ]);
}

/// A text from elsewhere has its own endings, and takes this one's.
#[test]
fn what_is_put_has_the_texts_endings() {
    let mut editor = Editor::new("|a\r\nb");
    editor.clipboard = Some("x\ny".into());
    editor.keys("P");
    assert_eq!(editor.shown(), "|x\r\nya\r\nb");
    let mut editor = Editor::new("|a\nb");
    editor.clipboard = Some("x\r\ny\r\n".into());
    editor.keys("P");
    assert_eq!(editor.shown(), "|x\ny\na\nb");
}

/// Some clipboards give `\n` back as `\r\n`: lines are still lines.
#[test]
fn lines_are_known_from_the_clipboard() {
    let mut editor = Editor::new("|a\nb");
    editor.keys("yy");
    assert_eq!(editor.clipboard.as_deref(), Some("a\n"));
    editor.clipboard = Some("a\r\n".into());
    editor.keys("jp");
    assert_eq!(editor.shown(), "a\nb\n|a");
}

#[test]
fn a_letter_is_what_a_person_sees() {
    check(&[
        ("|👩‍👩‍👧x", "l", "👩‍👩‍👧|x"),
        ("|👩‍👩‍👧x", "x", "|x"),
        ("👩‍👩‍👧|x", "X", "|x"),
        ("|a👩‍👩‍👧b", "$h", "a|👩‍👩‍👧b"),
        ("|🇹🇷🇫🇷", "2x", "|"),
        ("|e\u{301}a", "x", "|a"),
        ("|e\u{301}a", "~", "E\u{301}|a"),
        ("|e\u{301}a", "rx", "|xa"),
        ("|ae\u{301}", "fe", "|ae\u{301}"),
        ("|ae\u{301}", "fe\u{301}", "a|e\u{301}"),
        ("|abc", "r👩‍👩‍👧", "|👩‍👩‍👧bc"),
        ("|abc", "3r👍🏽", "👍🏽👍🏽|👍🏽"),
        ("|a👍🏽b", "Rx👍🏽<esc>", "x|👍🏽b"),
        ("|ab", "R👍🏽<bs>c<esc>", "|cb"),
        ("👍🏽 |👍🏽", "vbd", "|"),
        ("|Iı İi", "guu", "|iı ii"),
        ("|iğüşöç", "gUU", "|IĞÜŞÖÇ"),
    ]);
}

/// An input method gives a word at once; it is keys all the same.
#[test]
fn what_an_input_method_commits() {
    assert_eq!(
        Key::typed("dé\r\n"),
        [Key::Letter("d".into()), Key::Letter("é".into()), Key::Enter]
    );
    check(&[
        ("|一二三", "f三", "一二|三"),
        ("|x", "/ğ<cr>", "|x"),
        ("a|一", "i漢字<esc>", "a漢|字一"),
    ]);
}

#[test]
fn keys_that_are_the_panes() {
    let mut editor = Editor::new("|abc");
    assert!(!editor.key(&Key::Escape), "it has nothing to end");
    assert!(!editor.key(&Key::Control('s')));
    assert!(editor.key(&Key::Letter("Q".into())), "no command, but no text either");
    editor.keys("2");
    assert!(editor.key(&Key::Escape), "the count");
    editor.keys("d");
    assert!(editor.key(&Key::Control('s')), "half a command takes the next key");
    editor.keys("i");
    for key in [Key::Enter, Key::Tab, Key::Backspace, Key::Left, Key::Control('w')] {
        assert!(!editor.key(&key), "{key}");
        assert_eq!(editor.vim.mode(), Mode::Insert);
    }
}

/// What a pane types around the letters is typed again too.
#[test]
fn again_types_what_the_pane_did() {
    let mut editor = Editor::new("|x\ny");
    editor.keys("ia(");
    // The pane closes the bracket, and types over it.
    let at = editor.selection.start;
    editor.edit(vec![Change::new(at..at, ")")], Kind::Typing);
    editor.selection = at..at;
    editor.keys("b<esc>j0.");
    assert_eq!(editor.shown(), "a(b)x\na(b|)y");
    editor.keys("u");
    assert_eq!(editor.shown(), "a(b)x\n|y");
    editor.keys("u");
    assert_eq!(editor.shown(), "|x\ny");
}

#[test]
fn an_insert_is_one_step_with_its_command() {
    let mut editor = Editor::new("one |two three");
    editor.keys("cwx y<cr>z<bs>w<esc>");
    assert_eq!(editor.shown(), "one x y\n|w three");
    editor.keys("u");
    assert_eq!(editor.shown(), "one |two three");
    editor.keys("<c-r>");
    assert_eq!(editor.buffer.text(), "one x y\nw three");
    assert!(editor.buffer.redo().is_none());
    assert!(editor.buffer.undo().is_some());
    assert!(editor.buffer.undo().is_none(), "one step");
}

/// The caret put elsewhere by a click: what comes then is another insert.
#[test]
fn a_click_in_insert_mode() {
    let mut editor = Editor::new("|ab cd");
    editor.keys("ix");
    editor.select(4..4, false);
    editor.keys("y<esc>");
    assert_eq!(editor.shown(), "xab |ycd");
    editor.keys("u");
    assert_eq!(editor.buffer.text(), "xab cd");
    editor.keys("u");
    assert_eq!(editor.buffer.text(), "ab cd");
    editor.keys("$.");
    assert_eq!(editor.shown(), "ab c|yd");
}

#[test]
fn a_click_ends_a_line_being_typed() {
    let mut editor = Editor::new("|ab cd");
    editor.keys(":w");
    editor.select(5..5, false);
    assert_eq!((editor.vim.mode(), editor.shown().as_str()), (Mode::Normal, "ab c|d"));
    assert_eq!(editor.vim.command_line(), None);
}

/// `{̧` is a letter, and so is an Arabic number sign with the `{` after it.
#[test]
fn brackets_that_are_part_of_a_letter() {
    check(&[
        ("x{\u{327}a|b}y", "di{", "x{\u{327}|}y"),
        ("x{\u{327}a|b}y", "da{", "x|y"),
        ("x{\u{327}a|b}y", "vi{d", "x{\u{327}|}y"),
        ("x\u{600}{a|b}y", "da{", "x|y"),
        ("\"\u{327}a|b\" c", "di\"", "\"\u{327}|\" c"),
    ]);
}

/// Backspace gives back what was typed over, but not over another's text.
#[test]
fn others_type_in_replace_mode() {
    let mut editor = Editor::new("|abc");
    editor.keys("Rxy");
    editor.edit(vec![Change::new(2..2, "ß")], Kind::Command);
    editor.keys("<bs>");
    assert_eq!(editor.shown(), "xy|ßc");
}

/// The pane types at each caret, and the engine's is one of them.
#[test]
fn several_carets_type_at_once() {
    let mut editor = Editor::new("\n|");
    editor.keys("i");
    for letter in ["ş", "ğ", "â"] {
        let end = editor.buffer.text().len();
        let first = (end - 1) / 2;
        let changes = vec![Change::new(first..first, letter), Change::new(end..end, letter)];
        editor.edit(changes, Kind::Typing);
    }
    editor.keys("<esc>");
    assert_eq!(editor.buffer.text(), "şğâ\nşğâ");
    editor.keys(".");
    assert_eq!(editor.buffer.text(), "şğâ\nşğşğââ");
}

/// Backspace took back the only thing that was typed: there is no step.
#[test]
fn an_insert_of_nothing_is_no_step() {
    let mut editor = Editor::new("|ab");
    editor.keys("x");
    editor.keys("Rz<bs><esc>u");
    assert_eq!(editor.shown(), "|ab");
}

#[test]
fn a_drag_is_a_visual_selection() {
    let mut editor = Editor::new("|abc def");
    editor.select(4..6, true);
    assert_eq!((editor.vim.mode(), editor.vim.visual_cursor()), (Mode::Visual, Some(4)));
    editor.keys("h");
    assert_eq!((editor.selection.clone(), editor.reversed), (3..6, true));
    editor.keys("d");
    assert_eq!(editor.shown(), "abc|f");
    editor.select(1..2, false);
    editor.select(2..2, false);
    assert_eq!(editor.vim.mode(), Mode::Normal);
    // Past the last letter is the last letter; with a key half typed, it's gone.
    editor.keys("d");
    editor.select(4..4, false);
    assert_eq!((editor.shown().as_str(), editor.vim.pending().as_str()), ("abc|f", ""));
}

/// Another program wrote the file, or another pane typed in it.
#[test]
fn others_change_the_text() {
    let mut editor = Editor::new("one\ntw|o\nthree");
    editor.keys("majvb");
    editor.edit(vec![Change::new(0..0, "zero\n")], Kind::Command);
    editor.keys("<esc>`a");
    assert_eq!(editor.shown(), "zero\none\ntw|o\nthree");
    editor.edit(vec![Change::new(0..editor.buffer.text().len(), "new")], Kind::Command);
    editor.keys("`a");
    assert_eq!(editor.buffer.text(), "new");
    editor.keys("x.u");
    let _ = editor.shown();
}

#[test]
fn a_mark_undone_with_its_line_is_back() {
    check(&[
        ("one\nt|wo\nthree", "maddk`a", "|one\nthree"),
        ("one\nt|wo\nthree", "maddugg`a", "one\nt|wo\nthree"),
        ("one\nt|wo\nthree", "makJ`a", "one t|wo\nthree"),
    ]);
}

#[test]
fn a_text_that_may_not_change() {
    let mut editor = Editor::new("|one two");
    editor.read_only = true;
    for keys in ["x", "dw", "ix", "p", "u", "<c-r>", ".", "J", ">>", "Rx", ":s/o/x/<cr>"] {
        editor.keys(keys);
        assert_eq!(editor.buffer.text(), "one two", "{keys}");
        assert_eq!(editor.vim.mode(), Mode::Normal, "{keys}");
    }
    assert!(!editor.vim.status().is_empty());
    editor.keys("wyw");
    assert_eq!((editor.shown().as_str(), editor.clipboard.as_deref()), ("one |two", Some("two")));
}

#[test]
fn what_one_pane_knows_another_does() {
    let memory = Memory::default();
    let mut first = Editor::new("|one two");
    let mut second = Editor::new("|a two b");
    first.vim = Vim::new(memory.clone());
    second.vim = Vim::new(memory);
    first.keys("\"ayw/two<cr>");
    second.keys("nx.\"aP");
    assert_eq!(second.shown(), "a one| o b");
    first.keys(".");
    assert_eq!(first.shown(), "one one| two", "the last change is the other's");
    // A mark is a text's.
    first.keys("ma");
    second.keys("`a");
    assert_eq!(second.vim.status(), "Mark not set");
}

#[test]
fn a_key_may_be_pressed_on_another_thread() {
    let mut here = Editor::new("|a a\na");
    here.keys(":%s/a/b/g");
    let mut there = Editor::new("");
    (there.vim, there.buffer) = (here.vim.clone(), here.buffer.clone());
    let pressed = std::thread::spawn(move || {
        there.keys("<cr>");
        there
    });
    assert_eq!(pressed.join().expect("pressed").shown(), "b b\n|b");
    // Nothing of it is here until it is taken over.
    assert_eq!((here.shown(), here.vim.status()), ("|a a\na".into(), ":%s/a/b/g".into()));
}

#[test]
fn a_search_marks_its_matches() {
    let mut editor = Editor::new("|one two one");
    editor.keys("*");
    let found = |asked: &[Do]| {
        asked
            .iter()
            .any(|ask| matches!(ask, Do::Highlight(Some(query)) if query.text.contains("one")))
    };
    assert!(found(&editor.asked), "{:?}", editor.asked);
    editor.asked.clear();
    editor.keys(":noh<cr>");
    assert_eq!(editor.asked, [Do::Highlight(None)]);
    // The next one brings them back.
    editor.asked.clear();
    editor.keys("n");
    assert!(found(&editor.asked), "{:?}", editor.asked);
}

#[test]
fn the_screen_goes_with_the_cursor() {
    let mut editor = Editor::new(&"line\n".repeat(100));
    editor.screen = Some(0..20);
    editor.keys("<c-d>");
    assert_eq!(editor.asked, [Do::Scroll(Scroll::Lines(10))]);
    assert_eq!(editor.cursor(), 50);
    editor.screen = Some(10..30);
    editor.asked.clear();
    editor.keys("3<c-e>");
    assert_eq!(editor.asked, [Do::Scroll(Scroll::Lines(3))]);
    assert_eq!(editor.cursor(), 13 * 5, "its line has gone up");
}

/// Each is answered at once, and none fills the memory: nothing is put in
/// that would make the text longer than one may be.
#[test]
fn a_count_beyond_reason() {
    let many = "99999999999999999999";
    for keys in [
        "l",
        "h",
        "j",
        "k",
        "w",
        "b",
        "e",
        "ge",
        "W",
        "}",
        "{",
        "G",
        "gg",
        "%",
        "$",
        "|",
        "fa",
        ";",
        "n",
        "x",
        "X",
        "~",
        "J",
        "gJ",
        "rx",
        "dd",
        "dw",
        "daw",
        "di(",
        "cwx<esc>",
        "p",
        "P",
        "ix<esc>",
        "ox<esc>",
        "ix<bs><bs>y<esc>",
        "Rxy<esc>",
        ">>",
        "<<",
        "u",
        "<c-r>",
        ".",
        "yy",
        "yl",
        "gUw",
        "<c-d>",
        "<c-f>",
        "<c-e>",
        "vjd",
        "vapd",
        ":s/a/b/<cr>",
    ] {
        let mut editor = Editor::new("one two\n  (a |b) c\n\nthree\nfour");
        editor.keys("ylia<esc>");
        let start = Instant::now();
        editor.keys(many);
        editor.keys(keys);
        editor.keys("<esc>");
        assert!(start.elapsed() < Duration::from_secs(5), "{keys}: {:?}", start.elapsed());
        assert!(editor.buffer.text().len() < 1000, "{keys}");
    }
    // As many as there is room for are typed.
    check(&[("|a", "40ix<esc>39X", "|xa"), ("|a", "20A hi<esc>0d20w", "|hi")]);
}
