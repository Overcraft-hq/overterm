use super::*;
use crate::edits::{Hunk, Source};

/// An edit in the `second` with hunks of (old start, old lines, new start, new lines).
fn edit(reason: &str, second: i64, hunks: &[(u32, u32, u32, u32)]) -> Edit {
    let hunks = hunks.iter().map(|&(old_start, old_lines, new_start, new_lines)| Hunk {
        old_start,
        old_lines,
        new_start,
        new_lines,
    });
    Edit {
        agent: Agent::Claude,
        session: "s".to_owned(),
        at: Timestamp::from_second(second).ok(),
        hunks: hunks.collect(),
        is_new: false,
        reason: Arc::new(Reason { text: reason.to_owned(), source: Source::Said }),
    }
}

/// The groups of files with their hunks' heads, by reason, each with what is in it.
fn grouped(changed: &[Changed], edits: &[(&str, Vec<Edit>)]) -> Vec<(String, Vec<String>)> {
    let edits = edits.iter().map(|(file, edits)| ((*file).to_owned(), edits.clone())).collect();
    let words = |group: &Group| {
        let reason = group.reason.as_ref();
        reason.map_or_else(|| "?".to_owned(), |(_, reason)| reason.text.clone())
    };
    let labels = |group: &Group| group.items.iter().map(Item::label).collect();
    groups(changed, &edits).iter().map(|group| (words(group), labels(group))).collect()
}

fn is(found: &[(String, Vec<String>)], expected: &[(&str, &[&str])]) {
    let found: Vec<(&str, Vec<&str>)> = found
        .iter()
        .map(|(reason, items)| (reason.as_str(), items.iter().map(String::as_str).collect()))
        .collect();
    let expected: Vec<_> =
        expected.iter().map(|(reason, items)| (*reason, items.to_vec())).collect();
    assert_eq!(found, expected);
}

#[test]
fn a_change_goes_to_the_newest_edit_whose_lines_it_touches() {
    let hunks = ["@@ -2 +2 @@", "@@ -40 +40 @@ fn main() {", "@@ -90 +90 @@"];
    let changed = Changed { file: "f.txt", hunks: Some(&hunks) };
    let edits = vec![
        edit("Tidy the header", 3, &[(1, 4, 1, 4)]),
        edit("Rename the flag", 2, &[(38, 5, 38, 5)]),
        edit("Fix the parser", 1, &[(1, 5, 1, 5)]),
    ];
    is(
        &grouped(&[changed], &[("f.txt", edits)]),
        &[
            ("Tidy the header", &["f.txt:2"]),
            ("Rename the flag", &["f.txt:40"]),
            ("?", &["f.txt:90"]),
        ],
    );
}

#[test]
fn an_edits_lines_move_with_those_that_came_after_it() {
    // At 50 to 52, then ten lines more at 5: it is at 60 to 62.
    let edits = vec![edit("second", 2, &[(5, 1, 5, 11)]), edit("first", 1, &[(50, 3, 50, 3)])];
    assert_eq!(lines_now(&edits), [vec![(5, 15)], vec![(60, 62)]]);
    let changed = Changed { file: "f.txt", hunks: Some(&["@@ -50 +61 @@"]) };
    is(&grouped(&[changed], &[("f.txt", edits)]), &[("first", &["f.txt:61"])]);
    // And up again, when lines above it go.
    let edits = [edit("second", 2, &[(5, 21, 5, 1)]), edit("first", 1, &[(50, 3, 50, 3)])];
    assert_eq!(lines_now(&edits)[1], [(30, 32)]);
}

#[test]
fn without_a_place_the_newest_edit_has_all_of_a_file() {
    let changed = [
        Changed { file: "s.txt", hunks: Some(&["@@ -1 +1 @@", "@@ -9 +9,3 @@"]) },
        Changed { file: "new.txt", hunks: None },
        Changed { file: "mine.txt", hunks: None },
    ];
    let edits = [
        ("s.txt", vec![edit("another agent's", 1, &[])]),
        ("new.txt", vec![edit("Add the file", 5, &[(0, 0, 1, 9)]), edit("before", 1, &[])]),
    ];
    is(
        &grouped(&changed, &edits),
        &[
            ("Add the file", &["new.txt"]),
            ("another agent's", &["s.txt:1", "s.txt:9–11"]),
            ("?", &["mine.txt"]),
        ],
    );
    // With a place of one of them the others are no longer guessed at.
    let edits = [("s.txt", vec![edit("no place", 2, &[]), edit("a place", 1, &[(9, 1, 9, 3)])])];
    is(&grouped(&changed[..1], &edits), &[("a place", &["s.txt:9–11"]), ("?", &["s.txt:1"])]);
}

#[test]
fn one_reason_is_one_group_and_two_agents_have_two() {
    let changed = [
        Changed { file: "a", hunks: None },
        Changed { file: "b", hunks: Some(&["@@ -1 +1 @@"]) },
        Changed { file: "c", hunks: None },
    ];
    let by_codex = Edit { agent: Agent::Codex, ..edit("Update the tests", 3, &[]) };
    let edits = [
        ("a", vec![edit("Update the tests", 1, &[])]),
        ("b", vec![edit("Update the tests", 4, &[])]),
        ("c", vec![by_codex.clone()]),
    ];
    let edits = edits.into_iter().map(|(file, edits)| (file.to_owned(), edits)).collect();
    let found = groups(&changed, &edits);
    let agents: Vec<_> =
        found.iter().map(|it| (it.reason.as_ref().unwrap().0, it.files())).collect();
    assert_eq!(agents, [(Agent::Claude, 2), (Agent::Codex, 1)]);
    assert_eq!(found[0].at, Timestamp::from_second(4).ok());

    let all = [
        edit("Update the tests", 4, &[]),
        by_codex,
        edit("Update the tests", 1, &[]),
        edit("Tidy up", 0, &[]),
    ];
    let times = |most| {
        let edits = differing(&all, most);
        edits.iter().map(|edit| edit.at.unwrap().as_second()).collect::<Vec<_>>()
    };
    assert_eq!(times(3), [4, 3, 0]);
    assert_eq!(times(1), [4]);
}

#[test]
fn the_lines_of_a_hunk() {
    for (head, expected) in [
        ("@@ -10 +10,2 @@", Some(10..=11)),
        ("@@ -1 +1 @@", Some(1..=1)),
        // It only takes away: the lines on both sides of it.
        ("@@ -4,2 +3,0 @@ fn main() {", Some(3..=4)),
        ("@@ -1,2 +0,0 @@", Some(1..=1)),
        ("@@@ -1 -1 +1 @@@", None),
        ("@@ -1 +x @@", None),
        ("", None),
    ] {
        assert_eq!(lines(head), expected, "{head}");
    }
}

#[test]
fn a_commits_first_line_from_what_an_agent_said() {
    for (reason, expected) in [
        (
            "Now let me fix the off-by-one in the pager.\nMore here.",
            "Fix the off-by-one in the pager",
        ),
        ("I'll add a test: it fails first", "Add a test"),
        ("a.txt stops at two; it goes on to three.", "a.txt stops at two; it goes on to three"),
        ("isReady reads better", "isReady reads better"),
        ("\n\n  Ship it…  ", "Ship it…"),
        ("ölç, then cut", "Ölç, then cut"),
        ("Let me ", "Let me"),
        ("...", ""),
        ("", ""),
    ] {
        assert_eq!(subject(reason), expected, "{reason:?}");
    }
    let long = subject(&"word ".repeat(30));
    assert_eq!(long.chars().count(), 69);
    assert!(long.ends_with("word"));
    assert_eq!(subject(&"ş".repeat(100)).chars().count(), SUBJECT, "one word that is too long");
}
