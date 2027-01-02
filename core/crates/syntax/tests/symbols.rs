//! What is defined in a text, language by language.

use std::path::Path;

use overterm_syntax::{Language, Syntax};
use overterm_text::{Cancel, Rope};

/// Each as "kind name", further in the deeper it is, and the first and last
/// line of all of it.
fn symbols(file: &str, text: &str) -> Vec<String> {
    let rope = Rope::from_str(text);
    let language = Language::of_file(Path::new(file), "").expect("a language");
    let mut syntax = Syntax::new(language, &rope);
    while let Some(parse) = syntax.parse() {
        syntax.finish(parse.run());
    }
    let symbols = syntax.tree().expect("parsed").symbols(&Cancel::default());
    let line = |at: usize| text[..at].matches('\n').count() + 1;
    let words = symbols.iter().map(|one| {
        assert_eq!(text[one.name_range.clone()], one.name);
        assert!(one.range.start <= one.name_range.start && one.name_range.end <= one.range.end);
        let (first, last) = (line(one.range.start), line(one.range.end));
        format!("{}{} {} {first}-{last}", "  ".repeat(one.depth), one.kind, one.name)
    });
    words.collect()
}

#[test]
fn helix_says_it() {
    let text = "// One.\n// More.\nfunc One() {\n}\n\ntype Two struct {\n\tn int\n}\n\nfunc (t Two) three() { One() }\n";
    assert_eq!(symbols("a.go", text), ["function One 3-4", "type Two 6-8", "method three 10-10"]);
    let text =
        "class A:\n    def b(self):\n        def c():\n            pass\n\ndef d():\n    A()\n";
    let expected = ["class A 1-4", "  function b 2-4", "    function c 3-4", "function d 6-7"];
    assert_eq!(symbols("a.py", text), expected);
    let text = "module M\n  # Says so.\n  class A::B\n    def c?\n    end\n  end\nend\n";
    assert_eq!(symbols("a.rb", text), ["module M 1-7", "  class B 3-6", "    method c? 4-5"]);
    let text = "<p>\n<?php\nclass A {\n  function b() { c(); }\n}\nfunction c() {}\n";
    assert_eq!(symbols("a.php", text), ["class A 3-5", "  function b 4-4", "function c 6-6"]);
}

/// TypeScript's own definitions, and those it has from JavaScript.
#[test]
fn scripts() {
    let text = "/** One. */\nfunction one() {\n  const two = () => {}\n}\nclass A {\n  three() {}\n}\n\
        const four = 4\n";
    let expected = ["function one 2-4", "  function two 3-3", "class A 5-7", "  method three 6-6"];
    assert_eq!(symbols("a.js", text), expected);
    assert_eq!(symbols("a.ts", text), expected);
    assert_eq!(symbols("a.tsx", text), expected);
    let text = "interface I {\n  a(): void\n}\nabstract class B {\n  abstract c(): void\n}\n";
    let expected = ["interface I 1-3", "  method a 2-2", "class B 4-6", "  method c 5-5"];
    assert_eq!(symbols("a.ts", text), expected);
}

/// Where Helix has none, those who wrote the grammar have some.
#[test]
fn the_grammars_authors_say_it() {
    let text = "struct A;\nenum B {}\ntrait C {\n    fn d() {}\n}\nimpl C for A {\n    fn d() {}\n}\n\
        mod e {\n    fn f() {}\n}\nmacro_rules! g {\n    () => {};\n}\n";
    let expected = [
        "struct A 1-1",
        "enum B 2-2",
        "interface C 3-5",
        "  method d 4-4",
        "method d 7-7",
        "module e 9-11",
        "  method f 10-10",
        "macro g 12-14",
    ];
    assert_eq!(symbols("a.rs", text), expected);
    let text = "struct A {\n    let b = 1\n    init() {\n    }\n    func c() {}\n}\nenum D {}\n\
        class E {}\nprotocol F {}\nextension A {\n    func g() {}\n}\nfunc h() {}\n";
    let expected = [
        "struct A 1-6",
        "  property b 2-2",
        "  method init 3-4",
        "  method c 5-5",
        "enum D 7-7",
        "class E 8-8",
        "interface F 9-9",
        "method g 11-11",
        "function h 13-13",
    ];
    assert_eq!(symbols("a.swift", text), expected);
    let text = "class A {\n  void b() {}\n  interface C {}\n}\n";
    assert_eq!(symbols("A.java", text), ["class A 1-4", "  method b 2-2", "  interface C 3-3"]);
    let text = "struct A {\n  int b() {\n    return 1;\n  }\n};\nint *c(int d) {\n  return 0;\n}\n\
        void A::e() {\n}\n";
    let expected = ["struct A 1-5", "  function b 2-4", "function c 6-8", "method e 9-10"];
    assert_eq!(symbols("a.cpp", text), expected);
    let text = "local function a()\nend\nfunction M.b()\nend\nfunction M:c()\nend\n";
    assert_eq!(symbols("a.lua", text), ["function a 1-2", "function b 3-4", "method c 5-6"]);
}

#[test]
fn nobody_says_it() {
    assert_eq!(symbols("a.json", "{\"a\": 1}"), [""; 0]);
    let knows = |id: &str| Language::named(id).expect("known").has_symbols();
    assert!(knows("rust") && !knows("json") && !knows("markdown"));
}

#[test]
fn a_text_in_the_middle_of_being_written() {
    assert_eq!(symbols("a.rs", ""), [""; 0]);
    let found = symbols("a.rs", "fn ü(\n\nfn b() {}\nstruct İ {");
    assert_eq!(found, ["function ü 1-3", "struct İ 4-4"]);
}

#[test]
#[ignore = "run by hand, in release"]
fn measure() {
    for (file, one) in [
        ("a.rs", "/// A.\nfn name() {\n    call(1);\n}\n\n"),
        ("a.ts", "// A.\n// B.\nfunction name() {\n  call(1)\n}\n\n"),
        ("a.swift", "    /// A.\n    func name() {\n        call(1)\n    }\n\n"),
        ("a.cpp", "// A.\nvoid name() {\n  call(1);\n}\n\n"),
    ] {
        let text = Rope::from_str(&one.repeat(4_000_000 / one.len()));
        let mut syntax = Syntax::new(Language::of_file(Path::new(file), "").unwrap(), &text);
        let parse = syntax.parse().unwrap();
        syntax.finish(parse.run());
        let begun = std::time::Instant::now();
        let count = syntax.tree().expect("parsed").symbols(&Cancel::default()).len();
        println!("{file}, {} bytes: {count} in {:?}", text.len(), begun.elapsed());
    }
}
