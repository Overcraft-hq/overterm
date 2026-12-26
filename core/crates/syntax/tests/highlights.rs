//! What tokens are painted as, and that a tree kept up with edits says what a
//! new one would.

use std::path::Path;

use overterm_syntax::{Language, Span, Syntax, paint};
use overterm_text::position::lines;
use overterm_text::{Buffer, Cancel, Change, Edit, Kind, Rope};
use proptest::prelude::*;
use proptest::sample::Index;

fn settle(syntax: &mut Syntax) {
    while let Some(parse) = syntax.parse() {
        syntax.finish(parse.run());
    }
}

fn spans(syntax: &Syntax, text: &Rope) -> Vec<Span> {
    let tree = syntax.tree().expect("parsed");
    tree.highlights(0..lines(text), &Cancel::default())
}

struct Read {
    text: String,
    spans: Vec<Span>,
}

fn read(name: &str, text: &str) -> Read {
    let rope = Rope::from_str(text);
    let language = Language::of_file(Path::new(name), "").expect("a language");
    let mut syntax = Syntax::new(language, &rope);
    settle(&mut syntax);
    Read { text: text.to_owned(), spans: spans(&syntax, &rope) }
}

impl Read {
    /// What a token ends up painted as: the last span over it.
    #[track_caller]
    fn is(&self, token: &str, name: &str) {
        let all: Vec<_> =
            self.spans.iter().map(|span| (&self.text[span.range.clone()], span.name)).collect();
        let last = all.iter().rfind(|(text, _)| *text == token);
        assert!(last.is_some_and(|(_, is)| is.starts_with(name)), "{token} in {all:#?}");
    }

    #[track_caller]
    fn has(&self, token: &str, name: &str) {
        let found = self
            .spans
            .iter()
            .any(|span| &self.text[span.range.clone()] == token && span.name.starts_with(name));
        assert!(found, "{token} is no {name}");
    }
}

#[test]
fn swift() {
    let read = read(
        "a.swift",
        "// note\nfunc greet(name: String) -> Int {\n    return \"hi \\(name)\".count + 42\n}\n",
    );
    read.is("// note", "comment");
    read.is("func", "keyword");
    read.is("greet", "function");
    read.is("String", "type");
    read.is("42", "constant.numeric");
    read.is("return", "keyword");
}

#[test]
fn go_and_typescript() {
    let go =
        read("main.go", "package main\n\nimport \"fmt\"\n\nfunc main() { fmt.Println(\"x\") }\n");
    go.is("package", "keyword");
    go.is("\"fmt\"", "string");
    let ts = read("a.ts", "const x: number = 1;\ninterface A { b: string }\n");
    ts.is("const", "keyword");
    ts.is("interface", "keyword");
    ts.is("number", "type");
}

/// Markdown is two grammars, the blocks and the text inside each; and a
/// fence's code is its own language.
#[test]
fn markdown_and_what_is_in_it() {
    let read = read(
        "README.md",
        "# Title\n\nSome **bold** and [a link](https://x.dev).\n\n```swift\nlet a = 1\n```\n\n> ```sh\n> if true; then\n> fi\n> ```\n",
    );
    read.has("# Title\n", "markup.heading");
    read.has("**bold**", "markup.bold");
    read.has("https://x.dev", "markup.link.url");
    read.is("let", "keyword");
    // The `> ` between a quoted fence's lines isn't the shell's.
    read.is("if", "keyword");
    read.is("fi", "keyword");
}

#[test]
fn terraform() {
    let read = read(
        "main.tf",
        "# acme\nresource \"terraform_data\" \"acme\" {\n  input = var.acme_name\n  count = 2\n  enabled = true\n}\n",
    );
    read.is("# acme", "comment");
    read.is("terraform_data", "string");
    read.is("var", "variable.builtin");
    read.is("2", "constant.numeric");
    read.is("true", "constant");
}

#[test]
fn php_and_the_html_around_it() {
    let read = read(
        "index.php",
        "<p>Hi</p>\n<?php\nfunction hello(string $name): string {\n    return \"Hi \" . $name; // greet\n}\n",
    );
    read.is("function", "keyword");
    read.is("hello", "function");
    read.is("// greet", "comment");
    read.is("\"Hi \"", "string");
    read.is("p", "tag");
}

/// A word of each language, so that a grammar that links but reads nothing is
/// found.
#[test]
fn every_language_colours_something() {
    let samples = [
        ("a.rs", "fn main() { let şey = \"日本\"; }", "fn", "keyword"),
        ("a.py", "def f():\n    return None\n", "def", "keyword"),
        ("a.js", "const a = () => 1;", "const", "keyword"),
        ("a.tsx", "const a = <b>hi</b>;", "const", "keyword"),
        ("a.json", "{\"a\": true}", "true", "constant"),
        ("a.sh", "if true; then echo hi; fi", "then", "keyword"),
        ("a.c", "int main(void) { return 0; }", "return", "keyword"),
        ("a.cpp", "class A { public: int b; };", "class", "keyword"),
        ("a.yaml", "a: 1 # note\n", "# note", "comment"),
        ("a.toml", "a = 1 # note\n", "# note", "comment"),
        ("a.zig", "const a = 1; // note\n", "const", "keyword"),
        ("a.sql", "SELECT a FROM b;", "SELECT", "keyword"),
        ("a.html", "<p class=\"a\">hi</p>", "p", "tag"),
        ("a.css", "/* note */ p { color: red; }", "/* note */", "comment"),
        ("Dockerfile", "FROM scratch\n", "FROM", "keyword"),
        ("Makefile", "# note\nall:\n\techo hi\n", "# note", "comment"),
        ("a.lua", "local a = 1", "local", "keyword"),
        ("a.rb", "def a\n  nil\nend\n", "def", "keyword"),
        ("A.java", "class A { int b; }", "class", "keyword"),
        ("a.kt", "fun main() { val a = 1 }", "fun", "keyword"),
        ("a.diff", "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\n", "+y", "diff.plus"),
    ];
    for (file, text, token, name) in samples {
        read(file, text).is(token, name);
    }
}

#[test]
fn only_the_lines_asked_for() {
    let text = Rope::from_str(&"let a = 1\n".repeat(1000));
    let mut syntax = Syntax::new(Language::named("swift").expect("known"), &text);
    settle(&mut syntax);
    let tree = syntax.tree().expect("parsed");
    let found = tree.highlights(500..502, &Cancel::default());
    assert!(!found.is_empty());
    assert!(found.iter().all(|span| span.range.start >= 5000 && span.range.end <= 5020));
    // Past the end there is nothing, and nothing breaks.
    assert!(tree.highlights(2000..3000, &Cancel::default()).is_empty());
    let stopped = Cancel::default();
    stopped.cancel();
    assert!(tree.highlights(0..1001, &stopped).len() < 1000);
}

/// Until the new text is parsed, what was known moves with the edit.
#[test]
fn what_was_known_moves_with_an_edit() {
    let mut buffer = Buffer::new("let a = 1\nlet b = 2\n");
    let mut syntax = Syntax::new(Language::named("swift").expect("known"), buffer.text());
    settle(&mut syntax);
    let edit = |buffer: &mut Buffer, syntax: &mut Syntax, at: usize, new: &str| {
        let applied = buffer
            .edit(Edit::carrying(vec![Change::new(at..at, new)], &[]), Kind::Typing, &[])
            .expect("of this text");
        syntax.edit(buffer.text(), &applied.splices);
    };
    edit(&mut buffer, &mut syntax, 0, "\n\n");
    let moved = spans(&syntax, buffer.text());
    assert!(moved.iter().any(|span| span.range == (12..15) && span.name.starts_with("keyword")));

    // One that comes while a parse is under way isn't lost.
    let parse = syntax.parse().expect("edited");
    assert!(syntax.parse().is_none(), "one at a time");
    edit(&mut buffer, &mut syntax, 12, "// note ");
    assert!(syntax.finish(parse.run()));
    let parse = syntax.parse().expect("edited since");
    assert!(syntax.finish(parse.run()));
    assert!(syntax.parse().is_none());
    let now = spans(&syntax, buffer.text());
    assert!(now.iter().any(|span| span.range == (12..29) && span.name.starts_with("comment")));

    // Nor is another text's parse taken for this one's.
    edit(&mut buffer, &mut syntax, 0, "x");
    let old = syntax.parse().expect("edited");
    syntax.reset(Language::named("json").expect("known"), &Rope::from_str("[1]"));
    let new = syntax.parse().expect("new");
    assert!(!syntax.finish(old.run()) && syntax.tree().is_none());
    assert!(syntax.finish(new.run()));
}

#[test]
fn a_text_too_large_stays_plain() {
    let large = Rope::from_str(&" ".repeat(overterm_syntax::MAX_BYTES + 1));
    let mut syntax = Syntax::new(Language::named("json").expect("known"), &large);
    assert!(syntax.parse().is_none() && syntax.is_plain() && syntax.tree().is_none());
}

#[test]
fn a_style_a_place() {
    let span = |range, name| Span { range, name };
    let spans = [
        span(0..20, "string"),
        span(5..10, "unknown"),
        span(5..8, "escape"),
        span(8..10, "escape"),
        span(15..30, "comment"),
    ];
    let style = |name: &'static str| (name != "unknown").then_some(name);
    assert_eq!(
        paint(&spans, 2..25, style),
        [(2..5, "string"), (5..10, "escape"), (10..15, "string"), (15..25, "comment")]
    );
    assert!(paint(&spans, 40..50, style).is_empty());
    assert!(paint(&spans, 3..3, style).is_empty());
}

fn piece() -> impl Strategy<Value = String> {
    const PIECES: &[&str] = &[
        "let ",
        "a",
        " = ",
        "1",
        "\n",
        "\"",
        "ş",
        "日本",
        "😀",
        "{",
        "}",
        "(",
        ")",
        "//",
        "/*",
        "*/",
        "`",
        "```swift\n",
        "```\n",
        "# ",
        "**",
        "<p>",
        "</p>",
        "<script>",
        "</script>",
        "<?php ",
        "?>",
        " ",
        "func ",
        "\r\n",
        "> ",
        // Whole ones, so that some texts have no mistake in them.
        "let a = 1\n",
        "func b() { \"ş\" }\n",
        "/* 日本 */\n",
        "<?php $a = \"😀\"; ?>\n",
        "<p>a</p>\n",
        "a: [1, b]\n",
    ];
    proptest::collection::vec(proptest::sample::select(PIECES), 0..12)
        .prop_map(|pieces| pieces.concat())
}

/// What texts are made of that have no mistake however they are put together.
const WHOLE: &[(&str, &[&str])] = &[
    (
        "swift",
        &[
            "let a = 1\n",
            "func b(_ c: Int) -> String {\n    \"ş \\(c)\"\n}\n",
            "/* 日本\n */\n",
            "// 😀\r\n",
            "struct D {\n    var e: [Int] = []\n}\n",
            "\n",
        ],
    ),
    (
        "html",
        &[
            "<p>a</p>\n",
            "<ul>\n  <li class=\"ş\">😀</li>\n</ul>\n",
            "<script>let a = \"日本\";</script>\n",
            "<style>p { color: red }</style>\n",
            "<!-- b\n -->\n",
            "\r\n",
        ],
    ),
    (
        "php",
        &["<?php $a = \"😀\"; ?>\n", "<p>ş</p>\n", "<?php\nfunction b($c) { return $c; }\n?>\n"],
    ),
];

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..Default::default() })]

    /// An edited tree, parsed again, is the tree of the text it is now; and
    /// one asked before that says only places that are there.
    ///
    /// Of a text with mistakes in it tree-sitter itself may make another tree
    /// than from the start: how it goes on after one depends on what it had.
    #[test]
    fn an_edited_tree_is_a_new_ones(
        language in proptest::sample::select(&["swift", "markdown", "php", "html", "yaml"][..]),
        first in proptest::collection::vec(piece(), 0..8),
        edits in proptest::collection::vec(
            (any::<Index>(), any::<Index>(), piece(), any::<bool>()), 1..8),
    ) {
        let language = Language::named(language).unwrap();
        let mut buffer = Buffer::new(first.concat().as_str());
        let mut syntax = Syntax::new(language, buffer.text());
        settle(&mut syntax);
        for (one, other, new, undo) in edits {
            let text = buffer.text();
            let place = |index: Index| overterm_text::position::clamp(text, index.index(text.len() + 1));
            let (one, other) = (place(one), place(other));
            let change = Change::new(one.min(other)..one.max(other), new);
            let applied =
                buffer.edit(Edit::carrying(vec![change], &[]), Kind::Command, &[]).unwrap();
            syntax.edit(buffer.text(), &applied.splices);
            if undo && let Some(applied) = buffer.undo() {
                syntax.edit(buffer.text(), &applied.splices);
            }
            let whole = buffer.text().to_string();
            for span in spans(&syntax, buffer.text()) {
                prop_assert!(whole.get(span.range.clone()).is_some());
            }
            settle(&mut syntax);
            let mut fresh = Syntax::new(language, buffer.text());
            settle(&mut fresh);
            let tree = fresh.tree().unwrap().to_sexp();
            if ["(ERROR", "(MISSING"].iter().any(|mistake| tree.contains(mistake)) {
                continue;
            }
            prop_assert_eq!(syntax.tree().unwrap().to_sexp(), tree);
            prop_assert_eq!(spans(&syntax, buffer.text()), spans(&fresh, buffer.text()));
        }
    }

    /// The same where every text is without a mistake, which those above
    /// seldom are.
    #[test]
    fn an_edited_tree_without_mistakes_is_a_new_ones(
        (language, pieces) in proptest::sample::select(WHOLE),
        first in proptest::collection::vec(any::<Index>(), 1..12),
        edits in proptest::collection::vec(
            (any::<Index>(), any::<Index>(), proptest::collection::vec(any::<Index>(), 0..4)),
            1..8,
        ),
    ) {
        let language = Language::named(language).unwrap();
        let of = |picked: Vec<Index>| picked.into_iter().map(|one| *one.get(pieces));
        let mut parts: Vec<&str> = of(first).collect();
        let mut buffer = Buffer::new(parts.concat().as_str());
        let mut syntax = Syntax::new(language, buffer.text());
        settle(&mut syntax);
        for (one, other, new) in edits {
            let (one, other) = (one.index(parts.len() + 1), other.index(parts.len() + 1));
            let range = one.min(other)..one.max(other);
            let place = |part: usize| parts[..part].concat().len();
            let new: Vec<&str> = of(new).collect();
            let change = Change::new(place(range.start)..place(range.end), new.concat());
            parts.splice(range, new);
            let applied =
                buffer.edit(Edit::carrying(vec![change], &[]), Kind::Command, &[]).unwrap();
            syntax.edit(buffer.text(), &applied.splices);
            settle(&mut syntax);
            let mut fresh = Syntax::new(language, buffer.text());
            settle(&mut fresh);
            let tree = fresh.tree().unwrap().to_sexp();
            prop_assert!(!tree.contains("(ERROR") && !tree.contains("(MISSING"), "{tree}");
            prop_assert_eq!(syntax.tree().unwrap().to_sexp(), tree);
            prop_assert_eq!(spans(&syntax, buffer.text()), spans(&fresh, buffer.text()));
        }
    }

    #[test]
    fn painting_is_painting_over(
        spans in proptest::collection::vec((0usize..60, 0usize..20, 0usize..5), 0..30),
        from in 0usize..60, length in 0usize..60,
    ) {
        const NAMES: [&str; 5] = ["a", "b", "c", "d", "none"];
        let spans: Vec<_> = spans.into_iter()
            .map(|(start, length, name)| Span { range: start..start + length, name: NAMES[name] })
            .collect();
        let style = |name: &'static str| (name != "none").then_some(name);
        let mut plain = [None; 80];
        for span in &spans {
            if let Some(style) = style(span.name) {
                plain[span.range.clone()].fill(Some(style));
            }
        }
        let mut painted = [None; 80];
        let runs = paint(&spans, from..from + length.min(80 - from), style);
        for (index, (range, style)) in runs.iter().enumerate() {
            prop_assert!(!range.is_empty() && painted[range.clone()].iter().all(Option::is_none));
            prop_assert!(index == 0 || runs[index - 1].0.end <= range.start);
            painted[range.clone()].fill(Some(*style));
        }
        let end = from + length.min(80 - from);
        prop_assert_eq!(&painted[from..end], &plain[from..end]);
    }
}
