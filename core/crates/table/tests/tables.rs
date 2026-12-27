//! Files as people have them, and those that are too much.

use std::io::{BufWriter, Write as _};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use overterm_table::{Error, Format, Limits, Row, Source, Table, Written};
use overterm_text::Rope;

const COMMAS: Written = Written::Separated(b',');

fn text(text: &str, written: Written) -> Table {
    let (table, scan) = Table::open(Source::Text(Rope::from_str(text)), written).unwrap();
    scan.run();
    table
}

struct File(tempfile::TempDir);

impl File {
    fn of(bytes: &[u8]) -> Self {
        let file = Self(tempfile::tempdir().unwrap());
        std::fs::write(file.path(), bytes).unwrap();
        file
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("rows.csv")
    }

    fn table(&self, written: Written) -> Table {
        let (table, scan) = Table::open(Source::File(self.path()), written).unwrap();
        scan.run();
        table
    }
}

fn shown(table: &Table) -> Vec<Vec<Option<String>>> {
    let columns = table.state().columns;
    let cells =
        |row: &Row| (0..columns).map(|column| row.cell(column).map(str::to_owned)).collect();
    table.rows(0..1000, Limits::SHOWN).unwrap().iter().map(cells).collect()
}

fn some(cells: &[&str]) -> Vec<Option<String>> {
    cells.iter().map(|cell| Some((*cell).to_owned())).collect()
}

#[test]
fn a_short_row_has_no_cell_there_and_a_long_one_its_own() {
    let table = text("a,b\n1,\"x, y\"\n2\n\n3,4,5\n", COMMAS);
    assert_eq!(table.titles().unwrap(), ["a", "b", ""]);
    let rows = shown(&table);
    assert_eq!(rows[0], [Some("1".into()), Some("x, y".into()), None]);
    assert_eq!(rows[1], [Some("2".into()), None, None]);
    assert_eq!(rows[2], some(&["3", "4", "5"]));
}

#[test]
fn quotes_line_breaks_and_what_people_write() {
    let table = text("a,b\r\n\"one\r\ntwo\",\"say \"\"it\"\"\"\r5\" pipe,\"x\"y", COMMAS);
    let rows = shown(&table);
    assert_eq!(rows, [some(&["one\r\ntwo", "say \"it\""]), some(&["5\" pipe", "xy"])]);
}

#[test]
fn nothing_is_no_table() {
    for nothing in ["", "\n\r\n\n", "\"\"\n"] {
        let state = text(nothing, COMMAS).state();
        assert_eq!((state.rows, state.columns, state.is_done), (0, 0, true), "{nothing:?}");
    }
    let state = text("a,b\n", COMMAS).state();
    assert_eq!((state.rows, state.columns), (0, 2));
}

#[test]
fn semicolons_where_a_comma_is_the_decimal_point() {
    let table = text("name;price\nx;1,5\n", COMMAS);
    assert_eq!(table.written(), Written::Separated(b';'));
    assert_eq!(shown(&table), [some(&["x", "1,5"])]);
    assert_eq!(text("a\tb\n", COMMAS).written(), Written::Separated(b'\t'));
    // Only by the first row, and never against a comma or the name.
    assert_eq!(text("a,b;c\n", COMMAS).written(), COMMAS);
    assert_eq!(text("\"a;b\"\n1;2\n", COMMAS).written(), COMMAS);
    let tabs = Written::Separated(b'\t');
    assert_eq!(text("a;b\n", tabs).written(), tabs);
}

#[test]
fn a_file_in_another_encoding() {
    let expected = [some(&["é", "日"])];
    let file = File::of("\u{FEFF}a,b\né,日\n".as_bytes());
    let marked = file.table(COMMAS);
    assert_eq!(marked.titles().unwrap(), ["a", "b"]);
    assert_eq!(shown(&marked), expected);
    for (mark, bytes) in
        [([0xFF, 0xFE], u16::to_le_bytes as fn(u16) -> _), ([0xFE, 0xFF], u16::to_be_bytes)]
    {
        let text = "a,b\né,日\n".encode_utf16().flat_map(bytes);
        let file = File::of(&mark.into_iter().chain(text).collect::<Vec<_>>());
        assert_eq!(shown(&file.table(COMMAS)), expected);
    }
    // Known only at its end.
    let mut old = b"a,b\n".to_vec();
    old.extend(b"some row,1\n".repeat(200_000));
    old.extend(b"caf\xE9,2\n");
    let file = File::of(&old);
    let (table, scan) = Table::open(Source::File(file.path()), COMMAS).unwrap();
    assert!(!table.state().is_latin1 && !table.state().is_done);
    scan.run();
    assert!(table.state().is_latin1);
    let last = table.rows(200_000..200_001, Limits::SHOWN).unwrap();
    assert_eq!(last[0].cell(0), Some("café"));
}

#[test]
fn what_is_no_text_is_refused() {
    let open = |file: &File| Table::open(Source::File(file.path()), COMMAS).map(|_| ());
    assert!(matches!(open(&File::of(b"a,b\0\n")), Err(Error::Binary)));
    let folder = tempfile::tempdir().unwrap();
    let open = |path| Table::open(Source::File(path), COMMAS).map(|_| ());
    assert!(matches!(open(folder.path().to_owned()), Err(Error::Binary)));
    let gone = open(folder.path().join("none")).unwrap_err().to_string();
    assert!(gone.starts_with("The file can't be read: "), "{gone}");
}

#[test]
fn a_row_without_an_end_is_cut_and_the_next_is_there() {
    // 40 MB in one cell, 40 MB of cells, and a row after them.
    let mut long = b"a,b\n1,\"".to_vec();
    long.resize(40 << 20, b'x');
    long.extend(b"\"\n");
    long.extend(b"2,".repeat(20 << 20));
    long.extend(b"\n3,4\n");
    let file = File::of(&long);
    let table = file.table(COMMAS);
    let state = table.state();
    assert_eq!((state.rows, state.columns, state.has_more_columns), (3, 16_384, true));
    let begun = Instant::now();
    let rows = table.rows(0..3, Limits::SHOWN).unwrap();
    assert!(begun.elapsed() < Duration::from_millis(500), "{:?}", begun.elapsed());
    assert_eq!(rows[0].cell(0), Some("1"));
    assert_eq!(rows[0].cell(1).unwrap().len(), 1000);
    assert!(rows[0].is_cut && rows[1].is_cut && !rows[2].is_cut);
    assert_eq!((rows[1].cell(16_383), rows[1].cell(16_384)), (Some("2"), None));
    assert_eq!(rows[2].cell(1), Some("4"));
    // The whole cell, but not the whole row of too many.
    assert_eq!(table.value(0, 1).unwrap().unwrap().len(), (40 << 20) - 7);
    let copied = table.copied(std::slice::from_ref(&(1..2)), None, Format::Tabs, "t", false);
    assert!(matches!(copied, Err(Error::TooMuchToCopy)));
}

#[test]
fn a_quote_that_nobody_closes_takes_the_rest() {
    let table = text("a,b\n1,\"2\n3,4\n5,6\n", COMMAS);
    assert_eq!(shown(&table), [some(&["1", "2\n3,4\n5,6\n"])]);
}

#[test]
fn objects_a_line() {
    let table =
        text("{\"b\":1,\"n\":null}\n\nnot one\n{\"a\":[1, 2],\"b\":\"x\"}", Written::Objects);
    let state = table.state();
    assert_eq!((state.rows, state.columns, state.strange), (2, 3, 1));
    assert_eq!(table.titles().unwrap(), ["b", "n", "a"]);
    let expected =
        [vec![Some("1".into()), None, None], vec![Some("x".into()), None, Some("[1, 2]".into())]];
    assert_eq!(shown(&table), expected);
}

#[test]
fn sorted_by_a_column() {
    let table = text("n,w\n10,b\n9,a\n,c\nx,\n9,d\n", COMMAS);
    let sorted = |column, is_descending| table.sorted(column, is_descending, || true).unwrap();
    assert_eq!(sorted(0, false), [1, 4, 0, 3, 2]);
    assert_eq!(sorted(0, true), [3, 0, 1, 4, 2]);
    assert_eq!(sorted(1, false), [1, 0, 2, 4, 3]);
    let rows = table.picked(&[4, 0], Limits::SHOWN).unwrap();
    assert_eq!((rows[0].cell(1), rows[1].cell(1)), (Some("d"), Some("b")));
    assert!(matches!(table.sorted(0, false, || false), Err(Error::Stopped)));
}

#[test]
fn copied_as_others_read_it() {
    let table = text("id,name\n1,\"a\tb\"\n007,\"it's, \"\"x\"\"\"\n3\n", COMMAS);
    let copied = |format, has_titles| {
        table.copied(&[0..1, 1..3], None, format, "people", has_titles).unwrap()
    };
    assert_eq!(copied(Format::Tabs, false), "1\ta b\n007\tit's, \"x\"\n3\t");
    assert_eq!(copied(Format::Tabs, true), "id\tname\n1\ta b\n007\tit's, \"x\"\n3\t");
    assert_eq!(copied(Format::Commas, true), "id,name\n1,a\tb\n007,\"it's, \"\"x\"\"\"\n3,\n");
    let json = "[\n  {\"id\": \"1\", \"name\": \"a\\tb\"},\n  {\"id\": \"007\", \"name\": \
                \"it's, \\\"x\\\"\"},\n  {\"id\": \"3\", \"name\": null}\n]";
    assert_eq!(copied(Format::Json, true).replace("[  ", "[\n  "), json);
    let markdown = "| id | name |\n| --- | --- |\n| 1 | a\tb |\n| 007 | it's, \"x\" |\n| 3 |  |";
    assert_eq!(copied(Format::Markdown, true), markdown);
    let insert = "INSERT INTO people (id, name) VALUES (1, 'a\tb');\n\
                  INSERT INTO people (id, name) VALUES ('007', 'it''s, \"x\"');\n\
                  INSERT INTO people (id, name) VALUES (3, NULL);";
    assert_eq!(copied(Format::Insert, true), insert);
    let odd = text("\"a\nb\",\"x) VALUES (1); DROP TABLE y; --\"\n1,\");--\"\n", COMMAS);
    let copied = odd.copied(&[0..1, 0..0], None, Format::Insert, "my \"file\"", true).unwrap();
    let insert = "INSERT INTO \"my \"\"file\"\"\" (\"a b\", \"x) VALUES (1); DROP TABLE y; --\") \
                  VALUES (1, ');--');";
    assert_eq!(copied, insert);
    // In the order they are seen in.
    let order = table.sorted(0, true, || true).unwrap();
    let copied = table.copied(&[0..1, 1..2], Some(&order), Format::Tabs, "", false).unwrap();
    assert_eq!(copied, "007\tit's, \"x\"\n3\t");
}

#[test]
fn a_table_nobody_wants_stops_its_scan() {
    let file = File::of(b"");
    let mut out = BufWriter::new(std::fs::File::create(file.path()).unwrap());
    for row in 0..3_000_000 {
        writeln!(out, "{row},some words,{}", row * 7).unwrap();
    }
    out.into_inner().unwrap();
    let (table, scan) = Table::open(Source::File(file.path()), COMMAS).unwrap();
    let first = table.state();
    assert!(first.rows > 1000 && !first.is_done, "{first:?}");
    let scan = std::thread::spawn(move || scan.run());
    while !table.state().is_done {
        std::thread::sleep(Duration::from_millis(1));
    }
    scan.join().unwrap();
    assert_eq!(table.state().rows, 2_999_999);
    let row = table.rows(2_345_677..2_345_678, Limits::SHOWN).unwrap();
    assert_eq!(row[0].cell(0), Some("2345678"));
    assert!(matches!(table.sorted(0, false, || true), Err(Error::TooManyToSort)));

    let (table, scan) = Table::open(Source::File(file.path()), COMMAS).unwrap();
    drop(table);
    let begun = Instant::now();
    scan.run();
    assert!(begun.elapsed() < Duration::from_millis(50));
}
