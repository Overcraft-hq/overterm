//! What a note says, and the YAML in it.

mod support;

use overterm_notes::parser::{self, Note};
use overterm_notes::yaml::{self, Value};
use proptest::prelude::*;
use support::{assert_holds, cases, note_json, value_json};

#[test]
fn every_case_is_read_as_it_says() {
    for case in cases("parser.json") {
        let (name, text) = (case["name"].as_str().unwrap(), case["text"].as_str().unwrap());
        let note = parser::parse(text);
        if let Some(expected) = case.get("note") {
            assert_holds(expected, &note_json(text, &note), name);
        }
        for (anchor, line) in case["lines_of"].as_object().into_iter().flatten() {
            let found = note.line_of(anchor).map(|line| line as u64);
            assert_eq!(found, line.as_u64(), "{name}: {anchor}");
        }
    }
}

#[test]
fn every_yaml_is_read_as_it_says() {
    for case in cases("yaml.json") {
        let (name, text) = (case["name"].as_str().unwrap(), case["yaml"].as_str().unwrap());
        match yaml::parse(text) {
            Ok(value) => {
                assert!(case.get("value").is_some(), "{name}: read as {value:?}");
                assert_eq!(
                    serde_json::to_string(&value_json(&value)).unwrap(),
                    serde_json::to_string(&case["value"]).unwrap(),
                    "{name}"
                );
            }
            Err(error) => assert_eq!(case["error"], true, "{name}: {error}"),
        }
    }
}

#[test]
fn a_value_is_shown_as_people_write_it() {
    let shown = |text: &str| yaml::parse(text).unwrap().to_string();
    assert_eq!(shown("5.0"), "5");
    assert_eq!(shown("-0.0"), "0");
    assert_eq!(shown("2.50"), "2.5");
    assert_eq!(shown("[a, 1, true, [[Plan]]]"), "a, 1, true, Plan");
    assert_eq!(shown("{a: x, b: }"), r#"{"a": "x", "b": null}"#);
    assert_eq!(yaml::parse("a, ,b").unwrap().strings(), ["a", "b"]);
}

/// Text that could take a reader's time, its stack or its memory.
#[test]
fn a_text_made_to_hurt_does_not() {
    let started = std::time::Instant::now();
    let deep = "[".repeat(200_000);
    assert!(yaml::parse(&deep).is_err());
    assert!(yaml::parse(&"- ".repeat(200_000)).is_err());
    let stairs: String = (0..2_000).map(|depth| " ".repeat(depth) + "a:\n").collect();
    assert!(yaml::parse(&stairs).is_err());
    let mut laughs = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x]\n");
    for level in 1..12 {
        let before = format!("*a{}, ", level - 1).repeat(9);
        laughs += &format!("a{level}: &a{level} [{before}]\n");
    }
    assert!(yaml::parse(&laughs).is_err());
    for unit in ["[", "[[", "`", "``` ` ", "](", "#", "> ", "[a](", "[[a", "*", "![", "\\", "- ["] {
        let long = unit.repeat(200_000 / unit.len());
        parser::parse(&long);
        parser::parse(&format!("---\n{long}\n---\n"));
        parser::parse(&format!("---\na: {long}"));
    }
    // A run of each length, none with its like.
    let runs: String = (1..1_500).map(|length| "`".repeat(length) + " ").collect();
    parser::parse(&runs);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

fn check(text: &str) -> Note {
    let note = parser::parse(text);
    // Panics for a range outside the text, or in the middle of a character.
    note_json(text, &note);
    for code in &note.code {
        assert!(text.get(code.clone()).is_some());
    }
    assert!(note.code.windows(2).all(|pair| pair[0].end <= pair[1].start));
    assert!(note.links.windows(2).all(|pair| pair[0].range.start < pair[1].range.start));
    for task in &note.tasks {
        assert_eq!(text[task.status_range.clone()], task.status.to_string());
    }
    if let Some(front) = &note.front_matter {
        assert!(front.yaml.end <= front.range.end && text.get(front.yaml.clone()).is_some());
    }
    note
}

/// Pieces of notes, in any order: closer to what breaks a reader than noise.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        prop::sample::select(vec![
            "---",
            "\n",
            "\r\n",
            "\n\n",
            "...",
            "# ",
            "## ",
            "[[",
            "]]",
            "![[",
            "|",
            "\\|",
            "#",
            "^",
            "#^",
            "[",
            "]",
            "](",
            "(",
            ")",
            "<",
            ">",
            "> ",
            "`",
            "``",
            "```",
            "~~~",
            "- ",
            "- [ ] ",
            "- [x] ",
            "1. ",
            ": ",
            "- a",
            "a: ",
            "  ",
            "\t",
            "\"",
            "'",
            "{",
            "}",
            ",",
            "&a",
            "*a",
            "|-\n",
            ">+\n",
            "!",
            "%20",
            "%",
            "é",
            "e\u{301}",
            "👩‍👩‍👧",
            "🔥",
            "\u{2028}",
            "\u{feff}",
            " ",
            "tags: ",
            "Plan",
            "\\",
            "::",
            "<<: ",
            "http://",
            " ^id",
            "ı",
            "İ",
        ])
        .prop_map(str::to_owned),
        any::<char>().prop_map(String::from),
    ];
    prop::collection::vec(piece, 0..60).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn no_text_breaks_the_parser(text in pieces()) {
        check(&text);
        check(&format!("---\n{text}\n---\n{text}"));
        let _ = yaml::parse(&text);
    }

    /// What was read is the same value when it is written as JSON and read again.
    #[test]
    fn a_mapping_shown_is_yaml_again(text in pieces()) {
        if let Ok(value @ Value::Map(_)) = yaml::parse(&text) {
            let again = yaml::parse(&value.to_string());
            prop_assert_eq!(again.map(|it| it.to_string()), Ok(value.to_string()));
        }
    }
}
