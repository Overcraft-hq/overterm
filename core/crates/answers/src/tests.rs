//! The reader's own rules, over files of the tests' own.

use std::fs;

use serde_json::json;

use super::*;

fn made(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a folder");
    fs::create_dir_all(dir.path().join("area")).expect("the area");
    for (name, text) in files {
        fs::write(dir.path().join("area").join(name), text).expect("a file");
    }
    dir
}

const CASES: &str = "{\"answer\":\"A\",\"input\":{\"word\":\"a\"}}\n{\"answer\":\"B\",\"input\":{\"word\":\"b\"}}\n";

fn upper(input: &Value) -> Value {
    json!(text(input, "word").to_uppercase())
}

#[test]
fn the_same_answers_pass() {
    let dir = made(&[("words.jsonl", CASES)]);
    let answers = load_from(dir.path(), "area", "words").expect("read");
    assert_eq!(answers.cases().len(), 2);
    assert_eq!(answers.cases()[1].line, 2);
    assert_eq!(answers.compare(upper), Ok(0));
}

#[test]
fn a_changed_answer_is_said_with_its_line_and_both_answers() {
    let dir = made(&[("words.jsonl", &CASES.replace("\"B\"", "\"b!\""))]);
    let answers = load_from(dir.path(), "area", "words").expect("read");
    let report = answers.compare(upper).expect_err("Swift now says b!");
    assert!(report.contains("1 of 2 cases"), "{report}");
    assert!(report.contains("line 2"), "{report}");
    assert!(report.contains("swift: \"b!\"") && report.contains("rust:  \"B\""), "{report}");
}

#[test]
fn a_written_difference_is_held_to_what_it_says() {
    let differs = "{\"input\":{\"word\":\"b\"},\"rust\":\"B\",\"why\":\"Rust says it louder\"}\n";
    let dir = made(&[
        ("words.jsonl", &CASES.replace("\"B\"", "\"b\"")),
        ("words.differs.jsonl", differs),
    ]);
    let answers = load_from(dir.path(), "area", "words").expect("read");
    assert_eq!(answers.compare(upper), Ok(1));
    let report =
        answers.compare(|input| json!(text(input, "word").repeat(2))).expect_err("neither");
    assert!(report.contains("neither Swift's answer nor the difference's"), "{report}");
}

#[test]
fn a_difference_that_is_none_any_more_fails() {
    let differs = "{\"input\":{\"word\":\"b\"},\"rust\":\"x\",\"why\":\"once\"}\n";
    let dir = made(&[("words.jsonl", CASES), ("words.differs.jsonl", differs)]);
    let report =
        load_from(dir.path(), "area", "words").expect("read").compare(upper).expect_err("stale");
    assert!(report.contains("Rust now answers as Swift"), "{report}");
}

/// Built with the app, JSON keeps the order of an object's names as written.
#[test]
fn a_question_is_the_same_in_another_order() {
    let cases = "{\"input\":{\"a\":1,\"b\":2},\"answer\":\"x\"}\n";
    let differs = "{\"input\":{\"b\":2,\"a\":1},\"rust\":\"y\",\"why\":\"meant\"}\n";
    let dir = made(&[("words.jsonl", cases), ("words.differs.jsonl", differs)]);
    let answers = load_from(dir.path(), "area", "words").expect("read");
    assert_eq!(answers.compare(|_| json!("y")), Ok(1));
    let twice = "{\"input\":{\"b\":2,\"a\":1},\"answer\":\"x\"}\n";
    let dir = made(&[("words.jsonl", &format!("{cases}{twice}"))]);
    assert!(load_from(dir.path(), "area", "words").expect_err("twice").contains("asked twice"));
}

#[test]
fn a_difference_for_a_question_no_longer_asked_fails() {
    let differs = "{\"input\":{\"word\":\"z\"},\"rust\":\"Z\",\"why\":\"once\"}\n";
    let dir = made(&[("words.jsonl", CASES), ("words.differs.jsonl", differs)]);
    let report =
        load_from(dir.path(), "area", "words").expect("read").compare(upper).expect_err("stale");
    assert!(report.contains("no longer asks"), "{report}");
}

#[test]
fn a_difference_says_why() {
    let differs = "{\"input\":{\"word\":\"b\"},\"rust\":\"B\",\"why\":\" \"}\n";
    let dir = made(&[("words.jsonl", CASES), ("words.differs.jsonl", differs)]);
    assert!(load_from(dir.path(), "area", "words").expect_err("no reason").contains("says why"));
}

#[test]
fn a_bad_file_is_said_plainly() {
    let dir = made(&[
        ("twice.jsonl", "{\"answer\":1,\"input\":1}\n{\"answer\":2,\"input\":1}\n"),
        ("broken.jsonl", "{\n"),
    ]);
    assert!(load_from(dir.path(), "area", "twice").expect_err("twice").contains("asked twice"));
    assert!(
        load_from(dir.path(), "area", "broken").expect_err("broken").contains("broken.jsonl:1")
    );
    assert!(
        load_from(dir.path(), "area", "missing")
            .expect_err("missing")
            .contains("OVERTERM_ANSWERS=write")
    );
    assert!(load_from(dir.path(), "../area", "x").expect_err("a path").contains("lowercase"));
}

#[test]
fn garbling_is_the_same_for_a_seed_and_always_text() {
    for seed in 0..500 {
        let once = garble("kubectl --context=prod get pods -n web", seed);
        assert_eq!(once, garble("kubectl --context=prod get pods -n web", seed));
    }
    let different = (0..50).map(|seed| garble("abc def", seed)).collect::<HashSet<_>>();
    assert!(different.len() > 25, "{different:?}");
    assert!((0..200).all(|seed| garble("", seed).len() < 200));
}

#[test]
fn a_reader_that_falls_over_is_said_with_its_input() {
    let dir = made(&[("words.jsonl", CASES)]);
    let answers = load_from(dir.path(), "area", "words").expect("read");
    answers.survives("word", 50, |text| text.len());
    let fell = panic::catch_unwind(AssertUnwindSafe(|| {
        answers.survives("word", 200, |text| assert!(!text.contains('\''), "a quote"));
    }));
    let message = *fell.expect_err("a quote comes").downcast::<String>().expect("a message");
    assert!(
        message.contains("garbled inputs made the reader panic") && message.contains("seed"),
        "{message}"
    );
}

#[test]
fn the_checkouts_answers_are_found() {
    assert!(
        super::folder().join("shell-line").join("lines.jsonl").is_file(),
        "{}",
        super::folder().display()
    );
}
