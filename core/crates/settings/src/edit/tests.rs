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
