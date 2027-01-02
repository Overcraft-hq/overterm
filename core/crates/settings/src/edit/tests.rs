//! Edits in place; the shared answers (`tests/answers.rs`) hold the rest
//! against Swift's own.

use super::*;

#[test]
fn a_value_is_changed_on_its_line_and_its_comment_stays() {
    let text = "{\n  // mine\n  \"a\": 1, // after\n  \"b\": 2\n}\n";
    assert_eq!(
        setting(text, "a", Some("3"), None).as_deref(),
        Some("{\n  // mine\n  \"a\": 3, // after\n  \"b\": 2\n}\n")
    );
}

#[test]
fn a_new_value_goes_before_the_brace_with_a_comma_before_it() {
    assert_eq!(
        setting("{\n  \"a\": 1 // mine\n}\n", "b", Some("true"), None).as_deref(),
        Some("{\n  \"a\": 1, // mine\n  \"b\": true\n}\n")
    );
}

#[test]
fn a_removed_value_takes_its_line() {
    assert_eq!(
        setting("{\n  \"a\": 1,\n  \"b\": 2\n}\n", "a", None, None).as_deref(),
        Some("{\n  \"b\": 2\n}\n")
    );
}

#[test]
fn a_one_line_file_is_written_whole_by_the_caller() {
    assert_eq!(setting("{\"a\": 1}", "b", Some("2"), None), None);
    assert_eq!(setting("{\n  \"a\": {\n", "a", Some("1"), None), None);
}

#[test]
fn a_list_over_lines_keeps_each_items_comments() {
    let text =
        "{\n  \"x\": [\n    \"kind-fake\", // mine\n    // dev's\n    \"fake-dev\"\n  ]\n}\n";
    let members: Vec<(String, String)> = ["fake-dev", "kind-fake", "acme-dev"]
        .iter()
        .map(|it| ((*it).to_owned(), format!("\"{it}\"")))
        .collect();
    assert_eq!(
        setting(text, "x", Some("[]"), Some(&members)).as_deref(),
        Some(
            "{\n  \"x\": [\n    // dev's\n    \"fake-dev\",\n    \"kind-fake\", // mine\n    \"acme-dev\"\n  ]\n}\n"
        )
    );
}

#[test]
fn other_scripts_are_cut_where_characters_end() {
    let text = "{\n  \"ad\": \"çğış🙂\", // yorum\n}\n";
    assert_eq!(
        setting(text, "ad", Some("\"ü\""), None).as_deref(),
        Some("{\n  \"ad\": \"ü\", // yorum\n}\n")
    );
    assert_eq!(
        setting("{\n  \"é\": 1 // ğ\n}\n", "ü", Some("2"), None).as_deref(),
        Some("{\n  \"é\": 1, // ğ\n  \"ü\": 2\n}\n")
    );
}

/// Whatever stands beside it on its line stays, and the comments do.
#[test]
fn an_edit_has_happened_however_the_file_is_laid_out() {
    let edited = |text: &str, key: &str, json| edited(text, key, json, None).unwrap();
    let one = "{ /* mine */ \"x\": [1, null], \"a\": 1, \"b\": 2 } // end";
    assert_eq!(edited(one, "a", None), "{ /* mine */ \"x\": [1, null], \"b\": 2 } // end");
    assert_eq!(edited(one, "b", None), "{ /* mine */ \"x\": [1, null], \"a\": 1 } // end");
    assert_eq!(
        edited(one, "b", Some("true")),
        "{ /* mine */ \"x\": [1, null], \"a\": 1, \"b\": true } // end"
    );
    assert_eq!(edited("{\"a\": 1}", "ü", Some("\"ğ\"")), "{\"a\": 1, \"ü\": \"ğ\"}");
    assert_eq!(edited("{}", "a", Some("1")), "{ \"a\": 1 }");
    assert_eq!(edited("{\"a\": 1,}", "a", None), "{}");

    let two = "{\n  \"a\": 1, \"b\": 2, // both\n  \"c\": 3\n}\n";
    assert_eq!(edited(two, "a", None), "{\n  \"b\": 2, // both\n  \"c\": 3\n}\n");
    assert_eq!(edited(two, "b", None), "{\n  \"a\": 1, // both\n  \"c\": 3\n}\n");
    assert_eq!(edited(two, "b", Some("5")), "{\n  \"a\": 1, \"b\": 5, // both\n  \"c\": 3\n}\n");

    let twice = "{\n  \"a\": 1,\n  \"b\": 2,\n  \"a\": 3\n}\n";
    assert_eq!(edited(twice, "a", None), "{\n  \"b\": 2\n}\n");
    assert_eq!(edited(twice, "a", Some("4")), "{\n  \"b\": 2,\n  \"a\": 4\n}\n");

    let within = "{\n  \"x\": {\n    \"a\": 1\n  },\n  a: 2, 'b': 3\n}\n";
    assert_eq!(edited(within, "a", None), "{\n  \"x\": {\n    \"a\": 1\n  },\n  'b': 3\n}\n");
    assert!(edited("// mine\n", "a", Some("1")).starts_with("// mine\n"));
    assert_eq!(super::edited("{ \"a\": ", "a", None, None), None);
}

/// Every key that is there, in files of every layout: it alone is changed.
#[test]
fn an_edit_changes_nothing_else() {
    let layouts = [
        ("{", ", ", "}"),
        ("{ ", ",", ",}"),
        ("{\n  ", ",\n  ", "\n}\n"),
        ("// ç\n{ // one\n\t", ", /* , } */ ", " // }\n}"),
        ("{\r\n  ", ",\r\n  ", ",\r\n}\r\n"),
    ];
    let all = ["\"a\": \"}, \\\"b\\\": 1\"", "b: [1, {\"a\": 2}]", "'ü': null", "\"b\" : 0x10"];
    for (open, between, close) in layouts {
        for count in 0..=all.len() {
            let text = format!("{open}{}{close}", all[..count].join(between));
            let Ok(before) = read::object(&text) else { continue };
            for key in ["a", "b", "ü", "new"] {
                for json in [None, Some("{\"deep\": [true]}")] {
                    let after = edited(&text, key, json, None).unwrap_or_else(|| panic!("{text}"));
                    let mut wanted = before.clone();
                    match json {
                        Some(it) => {
                            _ = wanted.insert(key.into(), serde_json::from_str(it).unwrap())
                        }
                        None => _ = wanted.remove(key),
                    }
                    assert_eq!(read::object(&after).unwrap(), wanted, "{text:?} → {after:?}");
                    let times = read::members(&after).unwrap().1;
                    assert!(times.iter().filter(|it| it.name == key).count() <= 1, "{after:?}");
                    assert_eq!(after.contains("// ç"), text.contains("// ç"), "{after:?}");
                }
            }
        }
    }
}
