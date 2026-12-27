//! `validate -json` and where its findings stand, on what Terraform 1.17.1 wrote of
//! made-up files.

mod common;

use overterm_terraform::diagnostic::{Diagnostic, Error, Position, Severity, Validation};
use proptest::prelude::*;

use crate::common::{SECRETS, assert_kept_back};

const INVALID: &str = r#"{
  "format_version": "1.0",
  "valid": false,
  "error_count": 1,
  "warning_count": 0,
  "diagnostics": [
    {
      "severity": "error",
      "summary": "Reference to undeclared input variable",
      "detail": "An input variable with the name \"acme_nme\" has not been declared.",
      "range": {
        "filename": "main.tf",
        "start": { "line": 7, "column": 11, "byte": 113 },
        "end": { "line": 7, "column": 23, "byte": 125 }
      },
      "snippet": {
        "context": "resource \"terraform_data\" \"acme\"",
        "code": "  input = var.acme_nme",
        "start_line": 7,
        "highlight_start_offset": 10,
        "highlight_end_offset": 22,
        "values": [{ "traversal": "var.acme", "statement": "is \"acme-hunter2-SECRET\"" }]
      }
    }
  ]
}"#;

fn read(json: &str) -> Validation {
    Validation::read(json.as_bytes()).unwrap_or_else(|error| panic!("{error}: {json}"))
}

/// One of these alone.
fn found(diagnostic: &str) -> Validation {
    read(&format!(r#"{{"format_version":"1.0","valid":false,"diagnostics":[{diagnostic}]}}"#))
}

#[test]
fn a_finding_is_kept_without_the_values_beside_its_code() {
    let validation = read(INVALID);
    assert!(!validation.is_valid && !validation.asks_for_init());
    assert_eq!((validation.count(Severity::Error), validation.count(Severity::Warning)), (1, 0));
    let expected = Diagnostic {
        severity: Severity::Error,
        summary: "Reference to undeclared input variable".into(),
        detail: "An input variable with the name \"acme_nme\" has not been declared.".into(),
        file: Some("main.tf".into()),
        start: Some(Position { line: 7, column: 11 }),
        end: Some(Position { line: 7, column: 23 }),
        code: Some("  input = var.acme_nme".into()),
        address: None,
        own: None,
    };
    assert_eq!(validation.diagnostics, [expected]);
    assert_kept_back(&format!("{validation:?}"), &SECRETS);
}

#[test]
fn a_credential_in_its_words_is_masked() {
    for (from, to) in [
        ("has not been", "is postgres://acme:acme-hunter2-SECRET@db.example/acme and has not been"),
        ("  input = var.acme_nme", r#"  password = \"acme-hunter2-SECRET\""#),
        ("main.tf", "https://acme:acme-hunter2-SECRET@git.example/x.tf"),
    ] {
        assert!(INVALID.contains(from));
        assert_kept_back(&format!("{:?}", read(&INVALID.replace(from, to))), &SECRETS);
    }
}

#[test]
fn what_init_would_mend_is_told_from_a_mistake() {
    for said in [
        r#"{"severity":"error","summary":"Missing required provider","detail":""}"#,
        r#"{"severity":"error","summary":"Module not installed","detail":"Not yet installed."}"#,
        r#"{"severity":"error","summary":"New","detail":"Run it by:\n  terraform init"}"#,
        r#"{"severity":"error","summary":"New","detail":"Run it by:\n  tofu init"}"#,
    ] {
        assert!(found(said).asks_for_init(), "{said}");
    }
    let warning = found(r#"{"severity":"warning","summary":"Module not installed","detail":""}"#);
    assert!(!warning.asks_for_init());
    assert_eq!(warning.count(Severity::Warning), 1);
    assert_eq!(warning.diagnostics[0].said(), "Module not installed");
    // A word of a later version's isn't taken for less than an error.
    assert_eq!(found(r#"{"severity":"fatal"}"#).count(Severity::Error), 1);
}

#[test]
fn one_that_cannot_be_read_is_counted_and_the_others_stay() {
    let validation = found(r#"{"severity":"error","summary":"a"},7,null,{"summary":["b"]}"#);
    assert_eq!((validation.diagnostics.len(), validation.unread), (2, 2));
    assert_eq!(validation.diagnostics[1].summary, "");
    assert!(read(r#"{"format_version":"1.0","valid":true,"diagnostics":null}"#).is_valid);
    assert!(read(r#"{"valid":true}"#).is_valid, "Terraform 1.0 had no number for it");
}

#[test]
fn another_format_is_refused_and_nothing_of_it_quoted() {
    let error = |json: &str| Validation::read(json.as_bytes()).unwrap_err();
    assert_eq!(
        error(r#"{"format_version":"2.0","valid":true}"#),
        Error::Format(Some("2.0".into()))
    );
    assert!(read(r#"{"format_version":"1.3","valid":true}"#).is_valid, "one that only adds");
    for json in [
        "panic: acme-hunter2-SECRET",
        "{}",
        r#"{"valid":"acme-hunter2-SECRET"}"#,
        r#"{"valid":true,"diagnostics":"acme-hunter2-SECRET"}"#,
        r#"{"format_version":"acme-hunter2-SECRET","valid":true}"#,
    ] {
        let error = error(json);
        assert_kept_back(&format!("{error} {error:?}"), &SECRETS);
    }
}

fn at(start: (usize, usize), end: Option<(usize, usize)>) -> Diagnostic {
    let position = |(line, column)| Position { line, column };
    Diagnostic {
        severity: Severity::Error,
        summary: String::new(),
        detail: String::new(),
        file: None,
        start: Some(position(start)),
        end: end.map(position),
        code: None,
        address: None,
        own: None,
    }
}

#[test]
fn a_column_is_a_character_as_a_person_counts() {
    let marked = |text: &str, start, end| text[at(start, end).range_in(text).unwrap()].to_owned();
    let text = "variable \"acme\" {}\n\nresource \"a\" \"b\" {\n  input = var.acme_nme\n}\n";
    assert_eq!(marked(text, (4, 11), Some((4, 23))), "var.acme_nme");
    // One character each: of four bytes, of two parts, of three people.
    for before in ["🌍", "e\u{301}", "👩‍👩‍👧"] {
        let text = format!("locals {{\r\n  a = \"{before}é\" + var.acme\r\n}}\r\n");
        assert_eq!(marked(&text, (2, 14), Some((2, 22))), "var.acme", "{before}");
        assert_eq!(marked(&text, (2, 8), None), before, "without an end, one character");
        assert_eq!(marked(&text, (2, 400), None), "\r\n", "not past its line");
    }
    assert_eq!(at((40, 3), None).range_in(text), Some(text.len()..text.len()));
    assert_eq!(at((1, 1), None).range_in(""), Some(0..0));
    assert_eq!(marked(text, (1, 9), Some((1, 2))), " ", "an end before its start is none");
    let nowhere = Diagnostic { start: None, ..at((1, 1), None) };
    assert_eq!(nowhere.range_in(text), None);
}

proptest! {
    #[test]
    fn a_place_is_never_outside_nor_inside_a_letter(
        text in "[a\r\né🌍\u{301}]{0,30}",
        start in (0usize..8, 0usize..12),
        end in proptest::option::of((0usize..8, 0usize..12)),
    ) {
        let range = at(start, end).range_in(&text).unwrap();
        prop_assert!(range.start <= range.end && text.get(range).is_some());
    }
}
