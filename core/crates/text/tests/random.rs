//! Random edits, undone and made again, against a plain `String`: whatever
//! is done, the text is the one it should be.

#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]

use overterm_text::position::{self, Point};
use overterm_text::{
    Buffer, Cancel, Change, Edit, Encoding, Finder, Kind, Query, Rope, Selection, Splice, commands,
};
use proptest::prelude::*;
use proptest::sample::Index;
use unicode_segmentation::UnicodeSegmentation;

/// What goes wrong first: line endings of all kinds, more than one byte, more
/// than one UTF-16 unit, characters joined to one, brackets.
fn text() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        4 => "[a-c ]{0,6}",
        2 => Just("\n".to_owned()),
        2 => Just("\r\n".to_owned()),
        1 => Just("\r".to_owned()),
        1 => Just("\u{2028}".to_owned()),
        2 => "[şİığ日本語😀]{1,3}",
        1 => Just("👩‍👩‍👧".to_owned()),
        1 => Just("s\u{327}".to_owned()),
        1 => "[(){}\"\t]{1,3}",
        // Past a leaf of the rope.
        1 => (400usize..900).prop_map(|count| "ş\n".repeat(count)),
    ];
    proptest::collection::vec(part, 0..12).prop_map(|parts| parts.concat())
}

#[derive(Debug, Clone)]
enum Step {
    /// Places taken two by two, each with its new text.
    Edit(Vec<(Index, Index, String)>, Kind),
    /// Typed, or taken out, where the last edit ended.
    Type(String),
    Backspace,
    Undo,
    Redo,
    Save,
    ReplaceAll(String),
    Command(u8, Vec<Index>),
}

fn step() -> impl Strategy<Value = Step> {
    let kind = prop_oneof![Just(Kind::Typing), Just(Kind::Deleting), Just(Kind::Command)];
    let change = (any::<Index>(), any::<Index>(), text());
    prop_oneof![
        3 => (proptest::collection::vec(change, 1..4), kind).prop_map(|(c, k)| Step::Edit(c, k)),
        4 => "[a-zş😀\n]{1,2}".prop_map(Step::Type),
        3 => Just(Step::Backspace),
        3 => Just(Step::Undo),
        2 => Just(Step::Redo),
        1 => Just(Step::Save),
        1 => text().prop_map(Step::ReplaceAll),
        3 => (any::<u8>(), proptest::collection::vec(any::<Index>(), 1..5))
            .prop_map(|(which, at)| Step::Command(which, at)),
    ]
}

fn place(text: &str, index: &Index) -> usize {
    let mut at = index.index(text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn plainly(text: &str, changes: &[Change]) -> String {
    let mut text = text.to_owned();
    for change in changes.iter().rev() {
        text.replace_range(change.range.clone(), &change.text);
    }
    text
}

/// The splices alone take the old text to the new one, their points right.
fn follow(before: &str, after: &str, splices: &[Splice]) {
    let point = |text: &str, at: usize| {
        let line_start = text[..at].rfind('\n').map_or(0, |at| at + 1);
        Point { line: text[..at].matches('\n').count(), column: at - line_start }
    };
    let mut text = before.to_owned();
    for (index, splice) in splices.iter().enumerate() {
        assert_eq!(splice.start_point, point(&text, splice.start));
        assert_eq!(splice.old_end_point, point(&text, splice.old_end));
        // What goes in is where the later ones, before it, leave it.
        let growth: isize = splices[index + 1..]
            .iter()
            .map(|later| later.new_end as isize - later.old_end as isize)
            .sum();
        let new = splice.start.checked_add_signed(growth).unwrap()
            ..splice.new_end.checked_add_signed(growth).unwrap();
        text.replace_range(splice.start..splice.old_end, &after[new]);
        assert_eq!(splice.new_end_point, point(&text, splice.new_end));
    }
    assert_eq!(text, after);
}

fn command(which: u8, text: &Rope, at: &[Selection]) -> Option<Edit> {
    use commands::{CommentStyle, Direction};
    let style = overterm_text::IndentStyle::Spaces(3);
    let direction = if which & 0x80 == 0 { Direction::Up } else { Direction::Down };
    match which % 16 {
        0 => Some(commands::newline(text, at, style, Some("python"))),
        1 => Some(commands::insert_line_below(text, at, style, Some("bash"))),
        2 => Some(commands::insert_line_above(text, at)),
        3 => commands::type_character(text, at, '(', None),
        4 => commands::type_character(text, at, '"', None),
        5 => commands::delete_pair(text, at),
        6 => Some(commands::delete_character(text, at, direction)),
        7 => commands::toggle_comment(text, at, CommentStyle::Block("/*", "*/")),
        8 => commands::toggle_comment(text, at, CommentStyle::Line("//")),
        9 => commands::outdent(text, at, style, 4),
        10 => Some(commands::insert_tab(text, at, style, 4)),
        11 => commands::move_lines(text, at, direction),
        12 => Some(commands::duplicate_lines(text, at, direction)),
        13 => Some(commands::delete_word(text, at, direction)),
        14 => Some(commands::delete_to_line_edge(text, at, direction)),
        _ if which & 0x40 == 0 => Some(commands::delete_lines(text, at)),
        _ => commands::join_lines(text, at),
    }
}

/// Every step done to a buffer and to a plain `String` alike: the texts are
/// the same after each, and undone and made again all the way.
fn edits_and_undo(first: String, steps: Vec<Step>) -> Result<(), TestCaseError> {
    let mut buffer = Buffer::new(first.as_str());
    let mut plain = first.clone();
    let mut caret = 0..0;
    // Every caret the last edit left: Backspace takes out at each, as it
    // does for a person with several.
    let mut carets = vec![0..0];
    // Every text a state had, by the state.
    let mut seen = vec![(buffer.state(), first.clone())];
    let mut saved = first.clone();
    for step in steps {
        let before = plain.clone();
        let applied = match step {
            Step::Edit(places, kind) => {
                let mut ends: Vec<usize> = places
                    .iter()
                    .flat_map(|(a, b, _)| [place(&plain, a), place(&plain, b)])
                    .collect();
                ends.sort_unstable();
                let changes: Vec<Change> = ends
                    .chunks(2)
                    .zip(places)
                    .map(|(ends, (_, _, new))| Change::new(ends[0]..ends[1], new))
                    .collect();
                plain = plainly(&plain, &changes);
                // From where the last left the carets, to one after each
                // change: several places typed or taken out at, which the next
                // may go on from.
                let ends: Vec<_> = changes.iter().map(|it| it.range.end..it.range.end).collect();
                Some(buffer.edit(Edit::carrying(changes, &ends), kind, &carets).unwrap())
            }
            Step::Type(new) => {
                let change = [Change::new(caret.clone(), new)];
                plain = plainly(&plain, &change);
                let old = [caret.clone()];
                let edit = Edit::carrying(change.to_vec(), &[caret.end..caret.end]);
                Some(buffer.edit(edit, Kind::Typing, &old).unwrap())
            }
            Step::Backspace => {
                let old = carets.clone();
                let edit = commands::delete_character(buffer.text(), &old, commands::Direction::Up);
                plain = plainly(&plain, &edit.changes);
                Some(buffer.edit(edit, Kind::Deleting, &old).unwrap())
            }
            Step::Undo => buffer.undo(),
            Step::Redo => buffer.redo(),
            Step::Save => {
                buffer.mark_saved(buffer.state());
                saved = plain.clone();
                None
            }
            Step::ReplaceAll(new) => {
                let applied = buffer.replace_all(&Rope::from_str(&new), &[caret.clone()]);
                plain = new;
                Some(applied)
            }
            Step::Command(which, places) => {
                let places = places.iter().map(|at| place(&plain, at)).collect::<Vec<_>>();
                let old: Vec<_> = places
                    .chunks(2)
                    .map(|two| two[0].min(two[two.len() - 1])..two[0].max(two[two.len() - 1]))
                    .collect();
                command(which, buffer.text(), &old).map(|edit| {
                    plain = plainly(&plain, &edit.changes);
                    buffer.edit(edit, Kind::Command, &old).unwrap()
                })
            }
        };
        let now = buffer.text().to_string();
        if let Some((_, text)) = seen.iter().find(|(state, _)| *state == buffer.state()) {
            // Been here, by undo or redo: the text that was.
            plain = text.clone();
        } else {
            seen.push((buffer.state(), plain.clone()));
        }
        prop_assert_eq!(&now, &plain);
        if !buffer.is_edited() {
            prop_assert_eq!(&now, &saved);
        }
        if let Some(applied) = applied {
            follow(&before, &now, &applied.splices);
            for one in &applied.selections {
                prop_assert!(one.start <= one.end && one.end <= now.len());
                prop_assert!(now.is_char_boundary(one.start) && now.is_char_boundary(one.end));
            }
            caret = applied.selections.last().cloned().unwrap_or(0..0);
            carets =
                if applied.selections.is_empty() { vec![0..0] } else { applied.selections.clone() };
        }
    }
    while buffer.undo().is_some() {}
    prop_assert_eq!(buffer.text().to_string(), first);
    while buffer.redo().is_some() {}
    let (_, last) = seen.iter().find(|(state, _)| *state == buffer.state()).unwrap();
    prop_assert_eq!(&buffer.text().to_string(), last);
    buffer.text().assert_invariants();
    Ok(())
}

/// Edits and Backspace at several places, of one kind, so that they go on
/// from one another as a step.
fn close_step() -> impl Strategy<Value = Step> {
    let change = (any::<Index>(), any::<Index>(), "[x-z]{0,2}");
    let kind = prop_oneof![Just(Kind::Typing), Just(Kind::Deleting)];
    prop_oneof![
        2 => (proptest::collection::vec(change, 1..4), kind).prop_map(|(c, k)| Step::Edit(c, k)),
        3 => Just(Step::Backspace),
        1 => Just(Step::Undo),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..Default::default() })]

    #[test]
    fn edits_never_corrupt_the_text(first in text(), steps in proptest::collection::vec(step(), 1..40)) {
        edits_and_undo(first, steps)?;
    }

    #[test]
    fn steps_joined_are_the_same_text(first in text(), steps in proptest::collection::vec(step(), 1..12)) {
        let mut buffer = Buffer::new(first.as_str());
        for step in steps {
            let text = buffer.text().to_string();
            let changes = match step {
                Step::Edit(changes, _) => {
                    let mut end = 0;
                    let mut places: Vec<_> = changes
                        .iter()
                        .map(|(one, other, new)| {
                            let (one, other) = (place(&text, one), place(&text, other));
                            (one.min(other)..one.max(other), new)
                        })
                        .collect();
                    places.sort_by_key(|(range, _)| (range.start, range.end));
                    places.retain(|(range, _)| {
                        let apart = range.start >= end;
                        end = end.max(range.end);
                        apart
                    });
                    places.into_iter().map(|(range, new)| Change::new(range, new.as_str())).collect()
                }
                Step::Command(which, at) => {
                    let at = place(&text, &at[0]);
                    command(which, buffer.text(), &[at..at]).unwrap_or_default().changes
                }
                _ => continue,
            };
            buffer.edit(Edit { changes, selections: vec![] }, Kind::Command, &[]).unwrap();
        }
        let since = Buffer::new(first.as_str()).state();
        let last = buffer.text().to_string();
        prop_assert!(buffer.join(since));
        prop_assert_eq!(buffer.text().to_string(), last.as_str());
        prop_assert!(buffer.undo().is_some() || first == last);
        prop_assert_eq!(buffer.text().to_string(), first.as_str());
        prop_assert!(!buffer.can_undo());
        if let Some(applied) = buffer.redo() {
            follow(&first, &last, &applied.splices);
        }
        prop_assert_eq!(buffer.text().to_string(), last);
    }

    #[test]
    fn letters_are_what_a_person_sees(text in text()) {
        let rope = Rope::from_str(&text);
        let starts: Vec<_> = text.grapheme_indices(true).map(|(at, _)| at).chain([text.len()]).collect();
        for pair in starts.windows(2) {
            prop_assert_eq!(position::letter_after(&rope, pair[0]), pair[1]);
            prop_assert_eq!(position::letter_before(&rope, pair[1]), pair[0]);
            for inside in pair[0]..pair[1] {
                prop_assert_eq!(position::letter_at(&rope, inside), pair[0]);
            }
        }
        prop_assert_eq!(position::letter_at(&rope, text.len() + 3), text.len());
    }

    #[test]
    fn places_agree(text in text(), at in any::<Index>(), past in 0usize..5) {
        let rope = Rope::from_str(&text);
        let byte = place(&text, &at);
        let before = &text[..byte];
        prop_assert_eq!(position::chars(&rope, byte), before.chars().count());
        prop_assert_eq!(position::utf16(&rope, byte), before.encode_utf16().count());
        prop_assert_eq!(position::from_chars(&rope, before.chars().count()), byte);
        prop_assert_eq!(position::from_utf16(&rope, before.encode_utf16().count()), byte);
        let point = position::point(&rope, byte);
        prop_assert_eq!(point.line, before.matches('\n').count());
        prop_assert_eq!(position::from_point(&rope, point), byte);
        prop_assert_eq!(position::from_utf16_point(&rope, position::utf16_point(&rope, byte)), byte);
        // From outside, anything: never a panic, always between characters.
        for any in [byte + past, usize::MAX] {
            for place in [
                position::clamp(&rope, any),
                position::from_utf16(&rope, any),
                position::from_chars(&rope, any),
                position::from_point(&rope, Point { line: point.line, column: any }),
                position::from_point(&rope, Point { line: any, column: 0 }),
                position::from_utf16_point(&rope, Point { line: point.line, column: any }),
            ] {
                prop_assert!(text.is_char_boundary(place));
            }
        }
    }

    #[test]
    fn a_file_is_written_as_it_was_read(text in text(), mark in 0..4) {
        let units = |swap: bool| -> Vec<u8> {
            std::iter::once(0xFEFF).chain(text.encode_utf16())
                .flat_map(|unit| if swap { unit.to_be_bytes() } else { unit.to_le_bytes() })
                .collect()
        };
        let bytes = match mark {
            0 => text.clone().into_bytes(),
            1 => format!("\u{FEFF}{text}").into_bytes(),
            2 => units(false),
            _ => units(true),
        };
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.txt");
        std::fs::write(&path, &bytes).unwrap();
        let mut document = overterm_text::Document::open(&path).unwrap();
        prop_assert_eq!(document.buffer().text().to_string(), text);
        let saved = document.save().unwrap().run().unwrap();
        document.saved(saved);
        prop_assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn any_bytes_are_read_or_refused(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
        if let Some((text, Encoding::Latin1)) = Encoding::decode(bytes.clone()) {
            prop_assert_eq!(text.len_chars(), bytes.len());
        }
    }

    /// Looking in some parts of it finds in each what the whole has there, with
    /// what is around the part still seen.
    #[test]
    fn parts_have_what_the_whole_has(
        text in text(),
        ends in proptest::collection::vec(any::<Index>(), 0..8),
        pattern in prop_oneof![
            Just("a"), Just("^"), Just("$"), Just(r"\s+"), Just(r"\bb"), Just("c|ş"), Just("^a?"),
        ],
    ) {
        let query = Query { text: pattern.into(), regex: true, ..Default::default() };
        let finder = Finder::new(&query).unwrap().unwrap();
        let rope = Rope::from_str(&text);
        let mut ends: Vec<_> =
            ends.iter().map(|end| position::clamp(&rope, end.index(text.len() + 1))).collect();
        ends.sort_unstable();
        ends.dedup();
        let parts: Vec<_> = ends.as_chunks::<2>().0.iter().map(|[start, end]| *start..*end).collect();
        let regex = regex::RegexBuilder::new(pattern)
            .case_insensitive(true).multi_line(true).crlf(true).build().unwrap();
        let mut expected = Vec::new();
        for part in &parts {
            let mut at = part.start;
            while let Some(found) = regex.find_at(&text, at).filter(|found| found.end() <= part.end) {
                expected.push(found.range());
                let next = text[found.end()..].chars().next().map_or(1, char::len_utf8);
                at = found.end() + if found.is_empty() { next } else { 0 };
                if at > text.len() {
                    break;
                }
            }
        }
        let found = finder.find_in(&rope, &parts, usize::MAX, &Cancel::default());
        prop_assert_eq!(&found.matches, &expected);
        let changes = finder.replace_in(&rope, &parts, "x", &Cancel::default()).unwrap();
        prop_assert_eq!(changes.into_iter().map(|one| one.range).collect::<Vec<_>>(), expected);
        // No more than are asked for, over all of them.
        let some = finder.find_in(&rope, &parts, 2, &Cancel::default());
        prop_assert_eq!(some.stopped, found.matches.len() >= 2);
        prop_assert_eq!(&some.matches[..], &found.matches[..found.matches.len().min(2)]);
    }

    #[test]
    fn pieces_find_what_the_whole_does(text in text(), pattern in prop_oneof![
        Just("a"), Just("^"), Just("$"), Just(r"\s+"), Just("[^a]*"), Just(r"\bb"), Just("c|ş"),
        Just(r"\Aa"), Just("(?-u:b)"), Just("İ"),
    ]) {
        let query = Query { text: pattern.into(), regex: true, ..Default::default() };
        let finder = Finder::new(&query).unwrap().unwrap();
        let found = finder.find_all(&Rope::from_str(&text), 0..text.len(), usize::MAX, &Cancel::default());
        let regex = regex::RegexBuilder::new(pattern)
            .case_insensitive(true).multi_line(true).crlf(true).build().unwrap();
        let mut expected: Vec<_> = regex.find_iter(&text).map(|found| found.range()).collect();
        // One that begins where the last ended, with nothing in it, the regex
        // crate leaves out.
        let mut matches = found.matches;
        let mut end = usize::MAX;
        matches.retain(|one| {
            let extra = one.is_empty() && one.start == end;
            end = one.end;
            !extra
        });
        expected.dedup();
        prop_assert_eq!(matches, expected);
    }
}

proptest! {
    // Small and quick, and what it finds is rare: many of them.
    #![proptest_config(ProptestConfig {
        cases: 20_000,
        failure_persistence: None,
        ..Default::default()
    })]

    /// A few letters, so that places often touch: one taken out beside
    /// another's text, a step that goes on from the last at several.
    #[test]
    fn edits_close_together_never_corrupt_the_text(
        first in "[a-c]{0,6}",
        steps in proptest::collection::vec(close_step(), 1..12),
    ) {
        edits_and_undo(first, steps)?;
    }
}
