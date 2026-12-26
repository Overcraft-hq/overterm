//! The commands, by the Swift app's own cases (EditCommandsTests.swift).
//! Selections are written in: `|` a caret, `«…»` a selection.

#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]

use overterm_text::commands::{self as cmd, CommentStyle, Direction, Occurrences};
use overterm_text::{Buffer, Edit, IndentStyle, Kind, LineEnding, Rope, Selection, position};

const FOUR: IndentStyle = IndentStyle::Spaces(4);

fn parse(marked: &str) -> (Rope, Vec<Selection>) {
    let mut text = String::new();
    let mut selections = Vec::new();
    let mut open = 0;
    for char in marked.chars() {
        match char {
            '|' => selections.push(text.len()..text.len()),
            '«' => open = text.len(),
            '»' => selections.push(open..text.len()),
            _ => text.push(char),
        }
    }
    (Rope::from_str(&text), selections)
}

fn render(text: &Rope, selections: &[Selection]) -> String {
    let mut text = text.to_string();
    let mut selections = selections.to_vec();
    selections.sort_by_key(|one| std::cmp::Reverse(one.start));
    for one in selections {
        if one.is_empty() {
            text.insert(one.start, '|');
        } else {
            text.insert(one.end, '»');
            text.insert(one.start, '«');
        }
    }
    text
}

/// Through a buffer, as the editor does it: so the edit is one it takes, and
/// undo brings back what was there.
#[track_caller]
fn check(before: &str, after: &str, command: impl Fn(&Rope, &[Selection]) -> Option<Edit>) {
    let (text, selections) = parse(before);
    let edit = command(&text, &selections).expect("an edit");
    let mut buffer = Buffer::new(text);
    let applied = buffer.edit(edit, Kind::Command, &selections).expect("of this text");
    assert_eq!(render(buffer.text(), &applied.selections), after, "from {before:?}");
    if let Some(back) = buffer.undo() {
        assert_eq!(render(buffer.text(), &back.selections), before);
    }
}

#[track_caller]
fn nothing(before: &str, command: impl Fn(&Rope, &[Selection]) -> Option<Edit>) {
    let (text, selections) = parse(before);
    assert_eq!(command(&text, &selections), None, "for {before:?}");
}

#[test]
fn return_indents() {
    let cases = [
        ("    foo|", "    foo\n    |", None),
        ("a|  | b", "a\n|\n|b", None),
        ("if x {|", "if x {\n    |", None),
        ("if x {   |", "if x {   \n    |", None),
        ("func a() {|}", "func a() {\n    |\n}", None),
        ("  call(|)", "  call(\n      |\n  )", None),
        ("[|]", "[\n    |\n]", None),
        ("{| }", "{\n    |\n}", None),
        ("def f():|", "def f():\n    |", Some("python")),
        ("key:|", "key:\n    |", Some("yaml")),
        ("key:|", "key:\n|", Some("swift")),
        ("for x in y; do|", "for x in y; do\n    |", Some("bash")),
        ("if a then|", "if a then\n    |", Some("lua")),
        ("undo|", "undo\n|", Some("bash")),
        ("foo|   bar", "foo\n|bar", None),
        ("a«bc»d", "a\n|d", None),
        ("    |", "\n    |", None),
        ("  |  x", "\n  |x", None),
        ("|", "\n|", None),
        ("😀 {|}", "😀 {\n    |\n}", None),
        ("x {|\r\ny", "x {\r\n    |\r\ny", None),
        ("a|\nb|", "a\n|\nb\n|", None),
    ];
    for (before, after, language) in cases {
        check(before, after, |text, at| Some(cmd::newline(text, at, FOUR, language)));
    }
    check("\tif x {|}", "\tif x {\n\t\t|\n\t}", |text, at| {
        Some(cmd::newline(text, at, IndentStyle::Tabs, None))
    });
}

#[test]
fn a_line_below_and_above() {
    let below = |text: &Rope, at: &[Selection]| Some(cmd::insert_line_below(text, at, FOUR, None));
    let above = |text: &Rope, at: &[Selection]| Some(cmd::insert_line_above(text, at));
    check("fo|o {\nbar", "foo {\n    |\nbar", below);
    check("  a|b", "  ab\n  |", below);
    check("a|b|\nc|", "ab\n|\nc\n|", below);
    check("a|\r\nb", "a\r\n|\r\nb", below);
    check("    fo|o", "    |\n    foo", above);
    check("x\n  «y»", "x\n  |\n  y", above);
    check("a|\r\nb", "|\r\na\r\nb", above);
}

fn typed(
    char: char,
    language: Option<&'static str>,
) -> impl Fn(&Rope, &[Selection]) -> Option<Edit> {
    move |text, at| cmd::type_character(text, at, char, language)
}

#[test]
fn typing_opens_pairs() {
    let swift = Some("swift");
    check("foo|", "foo(|)", typed('(', swift));
    check("foo| bar", "foo(|) bar", typed('(', swift));
    check("a(|)", "a((|))", typed('(', swift));
    check("a|;", "a[|];", typed('[', swift));
    check("x = |", "x = {|}", typed('{', swift));
    check("x = |", "x = \"|\"", typed('"', swift));
    check("x = |", "x = '|'", typed('\'', Some("python")));
    check("a |", "a `|`", typed('`', Some("markdown")));
    check("😀|", "😀\"|\"", typed('"', swift));
    check("a|\nb|", "a(|)\nb(|)", typed('(', swift));
    check("a|b\nc|", "a(|b\nc(|)", typed('(', swift));
    // Before a word an opener is just itself; and an apostrophe, a suffix, a
    // lifetime are no quotes.
    nothing("|bar", typed('(', swift));
    nothing("`|", typed('`', Some("markdown")));
    nothing("abc|", typed('"', swift));
    nothing("ş|", typed('"', swift));
    nothing("it|", typed('\'', Some("python")));
    nothing(" |", typed('\'', None));
    nothing(" |", typed('\'', Some("markdown")));
    nothing("<|", typed('\'', Some("rust")));
    nothing("a|", typed('x', swift));
    nothing("a|", typed('ş', swift));
}

#[test]
fn typing_around_a_selection_wraps_it_and_a_closer_steps_over() {
    let swift = Some("swift");
    check("«abc»", "(«abc»)", typed('(', swift));
    check("x «a😀» y", "x \"«a😀»\" y", typed('"', swift));
    check("«a» «b»", "[«a»] [«b»]", typed('[', swift));
    nothing("«abc»", typed(')', swift));

    check("foo(|)", "foo()|", typed(')', swift));
    check("[a, b|]", "[a, b]|", typed(']', swift));
    check("\"abc|\"", "\"abc\"|", typed('"', swift));
    check("f(|)\ng(|)", "f()|\ng()|", typed(')', swift));
    nothing("foo(bar(|)", typed(')', swift));
    nothing("a|", typed(')', swift));
}

#[test]
fn backspace_and_delete() {
    let pair = |text: &Rope, at: &[Selection]| cmd::delete_pair(text, at);
    check("(|)", "|", pair);
    check("x\"|\"", "x|", pair);
    check("a[|]b", "a|b", pair);
    check("a(|)\nb|", "a|\n|", pair);
    check("😀|\n(|)", "|\n|", pair);
    check("«ab»\n{|}", "|\n|", pair);
    nothing("a|", pair);
    nothing("(|x)", pair);

    let back = |text: &Rope, at: &[Selection]| Some(cmd::delete_character(text, at, Direction::Up));
    let forward =
        |text: &Rope, at: &[Selection]| Some(cmd::delete_character(text, at, Direction::Down));
    check("ab|c", "a|c", back);
    check("ab|c", "ab|", forward);
    check("|a", "|a", back);
    check("x👩‍👩‍👧|y", "x|y", back);
    check("x|🇹🇷y", "x|y", forward);
    // Decomposed, as macOS writes names: one character to a person.
    check("s\u{327}|", "|", back);
    check("a|b|", "|", back);
}

#[test]
fn a_word_or_the_rest_of_a_line_goes() {
    let word = |direction| {
        move |text: &Rope, at: &[Selection]| Some(cmd::delete_word(text, at, direction))
    };
    let (back, forward) = (Direction::Up, Direction::Down);
    check("let şey_1|;", "let |;", word(back));
    check("a.b  |", "a.|", word(back));
    check("f(x)->|y", "f(x|y", word(back));
    check("a\n|b", "a|b", word(back));
    check("a\r\n|b", "a|b", word(back));
    check("a\n  |b", "a\n|b", word(back));
    check("|", "|", word(back));
    check("ab| c|", "| |", word(back));
    check("«a b» c", "| c", word(back));
    check("x s\u{327}e\u{301}|", "x |", word(back));
    check("x👩‍👩‍👧|", "x|", word(back));
    check("a|  bc.d", "a|.d", word(forward));
    check("a|\r\nb", "a|b", word(forward));
    check("a|  \nb", "a|\nb", word(forward));
    check("a|👩‍👩‍👧b", "a|b", word(forward));
    check("a|", "a|", word(forward));

    let edge = |direction| {
        move |text: &Rope, at: &[Selection]| Some(cmd::delete_to_line_edge(text, at, direction))
    };
    check("x\n  ab|c", "x\n|c", edge(back));
    check("x\r\n|c", "x|c", edge(back));
    check("x| y\r\nz", "x|\r\nz", edge(forward));
    check("x|\r\nz", "x|z", edge(forward));
    check("x| y\nz| w", "x|\nz|", edge(forward));
}

fn comment(style: CommentStyle) -> impl Fn(&Rope, &[Selection]) -> Option<Edit> {
    move |text, at| cmd::toggle_comment(text, at, style)
}

#[test]
fn comments_toggle() {
    let line = || comment(CommentStyle::Line("//"));
    check("fo|o", "// fo|o", line());
    check("|foo", "// |foo", line());
    check("// fo|o", "fo|o", line());
    check("//fo|o", "fo|o", line());
    check("    a|\n", "    // a|\n", line());
    check("    // a|\n", "    a|\n", line());
    check("«  a\n    b\n»c", "«  // a\n  //   b\n»c", line());
    check("«// a\nb»", "«// // a\n// b»", line());
    check("«a\n\nb»", "«// a\n\n// b»", line());
    check("«// a\n\n  // b»", "«a\n\n  b»", line());
    check("|", "// |", line());
    check("a|\nb\nc|", "// a|\nb\n// c|", line());
    check("a|\r\nb", "// a|\r\nb", line());
    check("şey 😀|", "// şey 😀|", line());
    check("x = 1 # y|", "# x = 1 # y|", comment(CommentStyle::Line("#")));
    check("# x|", "x|", comment(CommentStyle::Line("#")));

    let html = || comment(CommentStyle::Block("<!--", "-->"));
    check("  <p>|</p>", "  <!-- <p>|</p> -->", html());
    check("  <!-- <p>|</p> -->", "  <p>|</p>", html());
    check("<!--x|-->", "x|", html());
    check("|", "<!-- | -->", html());
    check("«a\nb»", "«<!-- a -->\n<!-- b -->»", html());
    let css = || comment(CommentStyle::Block("/*", "*/"));
    check("a {}|", "/* a {}| */", css());
    check("/* a {} */|", "a {}|", css());
}

#[test]
fn indentation() {
    let indent = |text: &Rope, at: &[Selection]| cmd::indent(text, at, FOUR);
    let outdent = |text: &Rope, at: &[Selection]| cmd::outdent(text, at, FOUR, 4);
    let tab = |text: &Rope, at: &[Selection]| Some(cmd::insert_tab(text, at, FOUR, 4));
    check("a|", "    a|", indent);
    check("«a\nb»", "«    a\n    b»", indent);
    check("«a\n\nb»", "«    a\n\n    b»", indent);
    check("|", "    |", indent);
    check("\ta|", "\t\ta|", |text, at| cmd::indent(text, at, IndentStyle::Tabs));
    check("    a|", "a|", outdent);
    check("  a|", "a|", outdent);
    check("      a|", "  a|", outdent);
    check("\t\ta|", "\ta|", outdent);
    check("  |  a", "|a", outdent);
    check("«    a\n  b\nc»", "«a\nb\nc»", outdent);
    nothing("a|", outdent);
    check("|", "    |", tab);
    check("a|", "a   |", tab);
    check("\t|", "\t    |", tab);
    check("a«b»c", "a   |c", tab);
    check("«a\nb»", "«    a\n    b»", tab);
    check("a|", "a\t|", |text, at| Some(cmd::insert_tab(text, at, IndentStyle::Tabs, 4)));
}

#[test]
fn lines_move() {
    let up = |text: &Rope, at: &[Selection]| cmd::move_lines(text, at, Direction::Up);
    let down = |text: &Rope, at: &[Selection]| cmd::move_lines(text, at, Direction::Down);
    check("a\nb|\nc", "b|\na\nc", up);
    check("a\nb|\nc", "a\nc\nb|", down);
    nothing("a|\nb", up);
    nothing("a\nb|", down);
    nothing("|", up);
    check("a\nb\nc|\n", "a\nb\n\nc|", down);
    check("a\n«b\nc»\nd", "«b\nc»\na\nd", up);
    check("a\n«b\nc»\nd", "a\nd\n«b\nc»", down);
    check("a\n«b\n»c\nd", "a\nc\n«b\n»d", down);
    check("a\r\nb|", "b|\r\na", up);
    check("a\nb|\nc|\nd", "b|\nc|\na\nd", up);
    check("a\nb|\nc|\nd", "a\nd\nb|\nc|", down);
    check("a|\nb\nc|", "a|\nc|\nb", up);
    check("şey\n😀|x", "😀|x\nşey", up);
    // The last line has no ending to select.
    check("«a\n»b", "b\n«a»", down);
    // Nor is it the same ending where it goes.
    check("«a\n»ş\r\n😀", "ş\n«a\r\n»😀", down);
}

#[test]
fn lines_double_go_and_join() {
    let down =
        |text: &Rope, at: &[Selection]| Some(cmd::duplicate_lines(text, at, Direction::Down));
    let up = |text: &Rope, at: &[Selection]| Some(cmd::duplicate_lines(text, at, Direction::Up));
    check("a|b\nc", "ab\na|b\nc", down);
    check("a|b\nc", "a|b\nab\nc", up);
    check("x\nab|", "x\nab\nab|", down);
    check("ab|\r\nc", "ab\r\nab|\r\nc", down);
    check("c\r\nab|", "c\r\nab\r\nab|", down);
    check("«a\nb»\nc", "a\nb\n«a\nb»\nc", down);
    check("a|\nb|", "a\na|\nb\nb|", down);
    check("|", "\n|", down);

    let delete = |text: &Rope, at: &[Selection]| Some(cmd::delete_lines(text, at));
    check("a\nb|c\nd", "a\nd|", delete);
    check("a\nbc|", "a|", delete);
    check("only|", "|", delete);
    check("ab|\n", "|", delete);
    check("a|\nb\nc|\nd", "b|\nd|", delete);
    check("«a\nb»\nc", "|c", delete);
    check("a\r\nb|\r\nc", "a\r\nc|", delete);
    // The same number of characters along, whatever their bytes.
    check("şş|\nabcd", "ab|cd", delete);
    check("a😀|\n😀😀", "😀😀|", delete);

    let join = |text: &Rope, at: &[Selection]| cmd::join_lines(text, at);
    check("a|\n  b", "a| b", join);
    check("a  |  \n   b", "a| b", join);
    check("a|\n\nb", "a|\nb", join);
    check("«a\nb\nc»", "«a b c»", join);
    check("a|\r\nb", "a| b", join);
    // Swift's changes overlap here, and over an empty line it glues the two.
    check("«a\n   \nb»", "«a b»", join);
    check("«a\n\nb»", "«a b»", join);
    check("x|\n}\ny|\nz", "x| }\ny| z", join);
    check("şey|\n😀", "şey| 😀", join);
    nothing("a\nb|", join);
}

#[test]
fn whole_lines_are_selected() {
    let expand = |before: &str| {
        let (text, selections) = parse(before);
        render(&text, &cmd::expand_to_lines(&text, &selections))
    };
    assert_eq!(expand("a|b\ncd"), "«ab\n»cd");
    assert_eq!(expand("«ab\n»cd"), "«ab\ncd»");
    assert_eq!(expand("ab\nc|d"), "ab\n«cd»");
    assert_eq!(expand("ab\n«cd»"), "ab\n«cd»");
    assert_eq!(expand("a|b\nc|d\ne"), "«ab\ncd\n»e");
    let (text, selections) = parse("a«b\nc»d");
    assert_eq!(render(&text, &cmd::select_lines(&text, &selections)), "«ab\ncd»");
    let (text, selections) = parse("«ab\n»cd");
    assert_eq!(render(&text, &cmd::select_lines(&text, &selections)), "«ab\n»cd");
}

#[test]
fn occurrences_are_added_and_wrap() {
    let next = |marked: &str, whole_word| {
        let (text, selections) = parse(marked);
        cmd::select_next_occurrence(&text, &selections, whole_word)
            .map(|Occurrences { selections, whole_word }| (render(&text, &selections), whole_word))
    };
    let some = |text: &str, whole_word| Some((text.to_owned(), whole_word));
    assert_eq!(next("foo b|ar foo bar", false), some("foo «bar» foo bar", true));
    assert_eq!(next("foo «bar» foo bar", true), some("foo «bar» foo «bar»", true));
    assert_eq!(next("foo «bar» foo «bar»", true), None);
    assert_eq!(next("x bar «bar»", true), some("x «bar» «bar»", true));
    assert_eq!(next("bar «bar» x bar", true), some("bar «bar» x «bar»", true));
    assert_eq!(next("foo foobar «foo»", true), some("«foo» foobar «foo»", true));
    assert_eq!(next("«foo» foobar", false), some("«foo» «foo»bar", false));
    assert_eq!(next("«Foo» foo Foo", false), some("«Foo» foo «Foo»", false));
    assert_eq!(next("a | b", false), None);
    assert_eq!(next("|şey şey", false), some("«şey» şey", true));
    assert_eq!(next("«şey» şey", true), some("«şey» «şey»", true));
    assert_eq!(next("😀«ab» ab", false), some("😀«ab» «ab»", false));

    let all = |marked: &str| {
        let (text, selections) = parse(marked);
        cmd::select_all_occurrences(&text, &selections, false)
            .map(|found| render(&text, &found.selections))
    };
    assert_eq!(all("a |foo b foo foofoo").as_deref(), Some("a «foo» b «foo» foofoo"));
    assert_eq!(all("«oo» foo").as_deref(), Some("«oo» f«oo»"));
    assert_eq!(all(" | "), None);

    // Those that lie across the pieces a large text is read in.
    let far = format!("{}needle", "ş".repeat(32_766)).repeat(4);
    let text = Rope::from_str(&far);
    let at = far.find("needle").expect("there");
    let found = cmd::select_all_occurrences(&text, &[at..at + 6], false).expect("found");
    let places: Vec<_> = far.match_indices("needle").map(|(at, _)| at..at + 6).collect();
    assert_eq!(found.selections, places);
}

#[test]
fn brackets_match() {
    let find = |text: &str, at| cmd::matching_bracket(&Rope::from_str(text), at, |_| false);
    assert_eq!(find("f(a[b]c)", 2), Some((1, 7)));
    assert_eq!(find("f(a[b]c)", 1), Some((1, 7)));
    assert_eq!(find("f(a[b]c)", 8), Some((7, 1)));
    assert_eq!(find("f(a[b]c)", 6), Some((5, 3)));
    assert_eq!(find("abc", 0), None);
    assert_eq!(find("(abc", 1), None);
    assert_eq!(find("{😀[😀]}", 0), Some((0, "{😀[😀]".len())));
    let quoted = Rope::from_str("(\")\")");
    let in_string = |at| (1..=3).contains(&at);
    assert_eq!(cmd::matching_bracket(&quoted, 0, in_string), Some((0, 4)));
    assert_eq!(cmd::matching_bracket(&quoted, 3, in_string), None);
    let far = format!("({})", "x".repeat(cmd::MAX_BRACKET_SCAN + 10));
    assert_eq!(find(&far, 1), None);
    assert_eq!(find(&far, far.len()), None);
    let near = format!("({})", "x".repeat(50_000));
    assert_eq!(find(&near, near.len()), Some((near.len() - 1, 0)));
}

#[test]
fn guides_go_through_blank_lines() {
    let text = "a {\n    b {\n        c\n\n        d\n\n    }\n\n}\n\tx";
    let text = Rope::from_str(text);
    let guides = |lines| cmd::indent_guides(&text, lines, 4, 4);
    assert_eq!(guides(0..position::lines(&text)), [0, 1, 2, 2, 2, 1, 1, 0, 0, 1]);
    assert_eq!(guides(3..4), [2]);
    assert_eq!(guides(7..9), [0, 0]);
    assert_eq!(guides(8..20), [0, 1]);
    let two = Rope::from_str("a\n  b\n    c\r\n\r\n  d");
    assert_eq!(cmd::indent_guides(&two, 0..5, 2, 4), [0, 1, 2, 1, 1]);
}

#[test]
fn the_files_own_indentation_is_found() {
    let cases = [
        ("a {\n  b {\n    c\n  }\n}\n", None, IndentStyle::Spaces(2)),
        ("def f():\n    if x:\n        y\n    z\n", Some("python"), FOUR),
        ("func a() {\n\tb()\n\tif c {\n\t\td()\n\t}\n}\n", Some("swift"), IndentStyle::Tabs),
        ("a:\n   b:\n      c\n", Some("yaml"), IndentStyle::Spaces(3)),
        ("/**\n * Doc\n * more\n */\nfunc a() {\n    b\n}\n", Some("swift"), FOUR),
        ("", None, FOUR),
        ("", Some("go"), IndentStyle::Tabs),
        ("all:\nbuild\n", Some("make"), IndentStyle::Tabs),
        ("no indentation\nat all\n", Some("swift"), FOUR),
        ("a\n  b\n    c\n      d\n  e\n    f\n", None, IndentStyle::Spaces(2)),
    ];
    for (text, language, style) in cases {
        assert_eq!(IndentStyle::detect(&Rope::from_str(text), language), style, "{text:?}");
    }
    assert_eq!(IndentStyle::Tabs.width(8), 8);
}

#[test]
fn line_endings() {
    let of = |text: &str| LineEnding::of(&Rope::from_str(text)).map(LineEnding::name);
    assert_eq!(of("a\nb\n"), Some("LF"));
    assert_eq!(of("a\r\nb\r\n"), Some("CRLF"));
    assert_eq!(of("a\r\nb\n"), Some("Mixed"));
    assert_eq!(of("one line"), None);
    assert_eq!(of("\n"), Some("LF"));
    let new = |text: &str| LineEnding::for_new_lines(&Rope::from_str(text));
    assert_eq!((new("a\r\nb\n"), new("a\nb\r\n"), new("a")), ("\r\n", "\n", "\n"));
}
