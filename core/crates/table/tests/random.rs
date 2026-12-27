//! Rows held against a plain reading of the whole text: any text, cut
//! anywhere, from a file and from a text, and any part of it.

use std::ops::Range;

use overterm_table::{Error, Limits, Row, Source, Table, Written};
use overterm_text::Rope;
use proptest::collection::vec;
use proptest::prelude::*;

/// Character by character, as the app before this one does it, but for a
/// `\r` alone, which ends a row here.
fn plainly(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut field, mut is_quoted) = (Vec::new(), String::new(), false);
    let mut letters = text.chars().peekable();
    let mut end = |row: &mut Vec<String>, field: &mut String| {
        row.push(std::mem::take(field));
        let row = std::mem::take(row);
        if row != [""] {
            rows.push(row);
        }
    };
    while let Some(letter) = letters.next() {
        match letter {
            '"' if is_quoted && letters.next_if_eq(&'"').is_some() => field.push('"'),
            '"' if is_quoted => is_quoted = false,
            _ if is_quoted => field.push(letter),
            '"' if field.is_empty() => is_quoted = true,
            '\n' | '\r' => end(&mut row, &mut field),
            _ if letter == separator => row.push(std::mem::take(&mut field)),
            _ => field.push(letter),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        end(&mut row, &mut field);
    }
    rows
}

fn cells(row: &Row) -> Vec<String> {
    (0..).map_while(|column| row.cell(column).map(str::to_owned)).collect()
}

fn opened(source: Source, written: Written) -> Table {
    let (table, scan) = Table::open(source, written).unwrap();
    scan.run();
    assert!(table.state().is_done);
    table
}

const WHOLE: Limits = Limits { cell: usize::MAX, row: u64::MAX };

fn compare(table: &Table, expected: &[Vec<String>], parts: &[(usize, usize)]) {
    let state = table.state();
    let body = expected.get(1..).unwrap_or_default();
    assert_eq!(state.rows, body.len() as u64);
    assert_eq!(state.columns, expected.iter().map(Vec::len).max().unwrap_or(0));
    let titles = table.titles().unwrap();
    let names = expected.first().cloned().unwrap_or_default();
    assert_eq!(titles[..names.len()], names);
    assert!(titles[names.len()..].iter().all(String::is_empty));
    for (from, count) in parts {
        let from = from % (body.len() + 1);
        let range = from..(from + count).min(body.len());
        let asked: Range<u64> = from as u64..(from + count) as u64;
        let read = table.rows(asked, WHOLE).unwrap();
        assert_eq!(read.iter().map(cells).collect::<Vec<_>>(), body[range]);
    }
}

/// Few letters, so that what matters meets often.
fn text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        4 => Just(","), 4 => Just("\n"), 1 => Just("\r\n"), 1 => Just("\r"), 3 => Just("\""),
        1 => Just("\"\""), 1 => Just("\",\""), 4 => Just("a"), 2 => Just("bé"), 1 => Just("日本"),
        1 => Just("\u{1F600}"), 1 => Just(" "), 1 => Just("0,1,2\n"),
    ];
    // Again and again, so that there are rows enough for more than one note.
    (vec(piece, 0..60), 1..400usize).prop_map(|(pieces, times)| pieces.concat().repeat(times))
}

proptest! {
    #[test]
    fn rows_are_those_of_the_whole_text(
        text in text(),
        parts in vec((any::<usize>(), 0..80usize), 1..8),
    ) {
        // Without a comma it would be taken for one with semicolons.
        let text = format!("x,y\n{text}");
        let expected = plainly(&text, ',');
        let written = Written::Separated(b',');
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("rows.csv");
        std::fs::write(&file, &text).unwrap();
        compare(&opened(Source::File(file), written), &expected, &parts);
        compare(&opened(Source::Text(Rope::from_str(&text)), written), &expected, &parts);
    }

    /// Only that it ends, and says the same of it every time.
    #[test]
    fn any_bytes_are_rows_or_none(
        bytes in vec(prop_oneof![any::<u8>(), Just(b'\n'), Just(b'"'), Just(b','), Just(b'{')], 0..3000),
        times in 1..60usize,
        from in 0..2000u64,
    ) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("rows");
        std::fs::write(&file, bytes.repeat(times)).unwrap();
        for written in [Written::Separated(b','), Written::Separated(b'\t'), Written::Objects] {
            let (table, scan) = match Table::open(Source::File(file.clone()), written) {
                Ok(opened) => opened,
                Err(Error::Binary) => continue,
                Err(error) => panic!("{error}"),
            };
            scan.run();
            let rows = table.state().rows;
            let read = table.rows(from..from + 50, Limits::SHOWN).unwrap();
            prop_assert_eq!(read.len() as u64, rows.saturating_sub(from).min(50));
            table.titles().unwrap();
        }
    }

    #[test]
    fn objects_are_rows(
        lines in vec(prop_oneof![
            6 => vec((0..12usize, any::<Option<i32>>()), 0..6).prop_map(Some),
            1 => Just(None),
        ], 0..40),
        times in 1..60usize,
        from in 0..2000usize,
    ) {
        let (mut text, mut names, mut expected) = (String::new(), Vec::new(), Vec::new());
        for line in std::iter::repeat_n(&lines, times).flatten() {
            let Some(line) = line else {
                text.push_str("not an object\r\n\n");
                continue;
            };
            let mut row = std::collections::HashMap::new();
            let mut pairs = Vec::new();
            for (key, value) in line {
                if !names.contains(key) {
                    names.push(*key);
                }
                row.insert(*key, value.map(|value| value.to_string()));
                let value = value.map_or("null".to_owned(), |value| value.to_string());
                pairs.push(format!("\"k{key}\": {value}"));
            }
            expected.push(row);
            text.push_str(&format!("{{{}}}\n", pairs.join(",")));
        }
        let table = opened(Source::Text(Rope::from_str(&text)), Written::Objects);
        prop_assert_eq!(table.state().rows as usize, expected.len());
        let titles: Vec<_> = names.iter().map(|name| format!("k{name}")).collect();
        prop_assert_eq!(table.titles().unwrap(), titles);
        let from = from % (expected.len() + 1);
        let read = table.rows(from as u64..from as u64 + 40, WHOLE).unwrap();
        prop_assert_eq!(read.len(), (expected.len() - from).min(40));
        for (row, expected) in read.iter().zip(&expected[from..]) {
            for (column, name) in names.iter().enumerate() {
                let value = expected.get(name).cloned().flatten();
                prop_assert_eq!(row.cell(column), value.as_deref());
            }
        }
    }
}
