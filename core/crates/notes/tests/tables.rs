//! What asks of the whole vault: a search, a query, a base.

mod support;

use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_notes::base::{self, Base, Cover, Drawn, Evaluator, Expression, Failure, Filter};
use overterm_notes::base::{Operator, Row, Run, Sort, State, Value};
use overterm_notes::canvas::Color;
use overterm_notes::index::Index;
use overterm_notes::query::{self, MOST_ROWS, Query};
use overterm_notes::search::{Line, Search, away_note};
use overterm_notes::vault::{Facts, Vault};
use overterm_text::Cancel;
use proptest::prelude::*;
use serde_json::{Value as Json, json};

fn fixture(name: &str) -> String {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    std::fs::read_to_string(folder.join(name)).unwrap()
}

// Search

/// A vault in a folder of its own, gone with the test.
fn vault(notes: &[(&str, &str)]) -> (tempfile::TempDir, Vault, Index) {
    let folder = tempfile::tempdir().unwrap();
    for (path, text) in notes {
        let place = folder.path().join(path);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        std::fs::write(place, text).unwrap();
    }
    let vault = Vault::new(folder.path());
    let mut index = Index::default();
    index.take(overterm_notes::index::Update::all(&vault, &index.known()));
    (folder, vault, index)
}

#[test]
fn a_search_finds_the_lines_that_have_every_word() {
    let (_folder, vault, index) = vault(&[
        (
            "Retry.md",
            "# Retry\n\nThe retry budget is spent.\nA budget to retry.\nretry budget again\n",
        ),
        ("Zebra.md", "Café au lait\nbudget, and on another line\nretry\n"),
        ("Note 10.md", "one budget: retry ten\n"),
        ("Note 9.md", "one BUDGET: RETRY nine\n"),
    ]);
    let search = |query: &str, most| {
        let found = Search::new(&index, query).run(&vault, most, &Cancel::default());
        assert_eq!(found.away, 0);
        found.lines.into_iter().map(|it| (it.path, it.line, it.text)).collect::<Vec<_>>()
    };
    let line = |path: &str, line, text: &str| (path.to_owned(), line, text.to_owned());
    // Two lines a note, notes in the Finder's order.
    let all = [
        line("Note 9.md", 0, "one BUDGET: RETRY nine"),
        line("Note 10.md", 0, "one budget: retry ten"),
        line("Retry.md", 2, "The retry budget is spent."),
        line("Retry.md", 3, "A budget to retry."),
    ];
    assert_eq!(search("retry budget", 30), all);
    assert_eq!(search("budget   retry", 3), all[..3]);
    assert_eq!(search("CAFE", 30), [line("Zebra.md", 0, "Café au lait")]);
    assert_eq!(search("nothing says this", 30), []);
    // One letter is on every line.
    assert_eq!(search("a", 30), []);
    assert_eq!(search("  ", 30), []);

    let stopped = Cancel::default();
    stopped.cancel();
    assert_eq!(Search::new(&index, "retry").run(&vault, 30, &stopped).lines, Vec::<Line>::new());
}

#[test]
fn a_line_found_is_cut_between_letters() {
    let long = format!("needle {}", "ğ".repeat(900));
    let (_folder, vault, index) = vault(&[("Long.md", &long)]);
    let found = Search::new(&index, "needle").run(&vault, 30, &Cancel::default());
    assert_eq!(found.lines[0].text.chars().count(), 200);
}

#[test]
fn a_note_that_is_only_in_the_cloud_is_said_and_not_fetched() {
    // The placeholder an older macOS leaves for a file it put away.
    let (folder, vault, mut index) = vault(&[("Here.md", "needle\n")]);
    std::fs::write(folder.path().join(".Away.md.icloud"), "").unwrap();
    index.take(overterm_notes::index::Update::all(&vault, &index.known()));
    let found = Search::new(&index, "needle").run(&vault, 30, &Cancel::default());
    assert_eq!((found.lines.len(), found.away), (1, 1));
    assert_eq!(away_note(0), None);
    assert!(away_note(1).unwrap().starts_with("1 note in iCloud isn't"));
    assert!(away_note(3).unwrap().starts_with("3 notes in iCloud aren't"));
}

// Queries

fn work() -> Index {
    let mut index = Index::default();
    let notes = [
        ("Projects/Alpha.md", "---\nstatus: open\npriority: 2\ntags: [work]\n---\n"),
        ("Projects/Beta.md", "---\nstatus: Done\npriority: 1\n---\n#work/later\n"),
        ("Projects/Gamma.md", "---\nstatus: open\npriority: 10\n---\n"),
        ("Home.md", "---\npriority: soon\n---\n#house\n"),
        ("Zeta.md", "nothing\n"),
    ];
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_748_779_200);
    for (path, text) in notes {
        index.set(path, text, Facts { modified, ..Facts::default() });
    }
    index
}

fn rows(text: &str, index: &Index) -> Vec<Vec<String>> {
    let table = query::table(text, index, &TimeZone::UTC).unwrap();
    table.rows.into_iter().map(|row| row.into_iter().map(|cell| cell.text).collect()).collect()
}

#[test]
fn a_query_makes_a_table_of_the_notes() {
    let index = work();
    let text = "TABLE status, priority AS \"P\"\nFROM \"Projects\"\nWHERE status = \"open\"\nSORT priority DESC";
    let table = query::table(text, &index, &TimeZone::UTC).unwrap();
    assert_eq!(table.columns, ["File", "status", "P"]);
    assert_eq!(table.rows[0][0].path.as_deref(), Some("Projects/Gamma.md"));
    // 10 is more than 2, however they are written.
    assert_eq!(rows(text, &index), [["Gamma", "open", "10"], ["Alpha", "open", "2"]]);

    for (text, names) in [
        ("LIST FROM #work SORT file.name", &["Alpha", "Beta"][..]),
        ("list from \"Projects\" and #work sort file.name desc", &["Beta", "Alpha"]),
        ("LIST FROM #house OR \"Projects/Beta\"", &["Home", "Beta"]),
        ("LIST WHERE contains(tags, \"work\")", &["Alpha"]),
        ("LIST WHERE contains(file.tags, \"work/later\")", &["Beta"]),
        ("LIST SORT file.name LIMIT 2", &["Alpha", "Beta"]),
        ("LIST WHERE status = \"Done\"", &["Beta"]),
        ("LIST WHERE status = \"done\"", &[]),
        ("LIST WHERE !status AND !priority", &["Zeta"]),
        ("LIST WHERE status != \"open\" AND status", &["Beta"]),
        ("LIST WHERE priority >= 2 AND priority < 11", &["Alpha", "Gamma"]),
        ("LIST WHERE (priority = 1 OR priority = 2) AND status = open", &[]),
        // Nothing is last, whichever way; words after numbers.
        ("LIST SORT priority", &["Beta", "Alpha", "Gamma", "Home", "Zeta"]),
        ("LIST SORT priority DESC", &["Home", "Gamma", "Alpha", "Beta", "Zeta"]),
    ] {
        let found: Vec<String> =
            rows(text, &index).into_iter().map(|mut it| it.remove(0)).collect();
        assert_eq!(found, names, "{text}");
    }
    let text = "TABLE WITHOUT ID file.name WHERE priority > 1 OR !priority SORT file.name ASC";
    assert_eq!(rows(text, &index), [["Alpha"], ["Gamma"], ["Home"], ["Zeta"]]);
    let text = "TABLE file.folder, file.path, file.mtime, file.tags FROM #work/later";
    let beta = ["Beta", "Projects", "Projects/Beta.md", "2025-06-01 12:00", "#work/later"];
    assert_eq!(rows(text, &index), [beta]);
}

#[test]
fn a_query_that_cant_be_read_says_why() {
    let says = |text: &str| Query::parse(text).unwrap_err();
    assert_eq!(says("SELECT * FROM notes"), "“*” isn't understood here.");
    assert_eq!(says("SELECT x FROM notes"), "A notes table starts with TABLE or LIST.");
    assert_eq!(says("TABLE x WHERE (a = 1"), "A parenthesis isn't closed.");
    assert_eq!(says("LIST FROM notes"), "FROM takes a folder in quotes or a #tag.");
    assert_eq!(says("LIST LIMIT many"), "LIMIT takes a number.");
    assert_eq!(says("LIST WHERE a = \"open"), "A quoted text isn't closed.");
    assert_eq!(
        says("TABLE a GROUP BY b"),
        "“GROUP” isn't understood here: FROM, WHERE, SORT or LIMIT."
    );
    let deep = format!("LIST WHERE {}a{}", "(".repeat(100_000), ")".repeat(100_000));
    assert_eq!(says(&deep), "WHERE nests too deep.");
    assert_eq!(says(&format!("LIST WHERE {}a", "!".repeat(10_000))), "WHERE nests too deep.");
    let limit = Query::parse("LIST LIMIT 99999999999999999999").unwrap().limit;
    assert_eq!(limit, Some(MOST_ROWS));
    assert_eq!(query::blocks("x\n```dataview\nLIST\n```\n```\ndataview\n```\n"), [(1, "LIST\n")]);
}

#[test]
fn a_table_has_so_many_rows_and_says_when_there_are_more() {
    let mut index = Index::default();
    for number in 0..MOST_ROWS + 1 {
        index.set(&format!("{number}.md"), "", Facts::default());
    }
    let table = |text: &str| query::table(text, &index, &TimeZone::UTC).unwrap();
    let all = table("LIST");
    assert_eq!((all.rows.len(), all.is_cut), (MOST_ROWS, true));
    let some = table("LIST LIMIT 3");
    assert_eq!((some.rows.len(), some.is_cut), (3, false));
}

// Bases

const DAY: u64 = 86_400;

fn books() -> Index {
    let data: Json = serde_json::from_str(&fixture("bases.json")).unwrap();
    let at = |days: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_748_779_200 - days * DAY);
    let mut index = Index::default();
    for (path, text) in data["notes"].as_object().unwrap() {
        let modified = match &**path {
            "Books/Dune.md" => at(3),
            "Books/Ulysses.md" => at(30),
            _ => at(1),
        };
        let facts = Facts { modified, created: Some(at(30)), size: Some(120), ..Facts::default() };
        index.set(path, text.as_str().unwrap(), facts);
    }
    for file in ["assets/dune.png", "Books/scan.pdf", "Reading.base"] {
        index.set_file(file, Facts { modified: at(0), size: Some(2048), ..Facts::default() });
    }
    index
}

/// 2025-06-01 12:00.
fn now() -> jiff::ZonedDateTime {
    Timestamp::from_second(1_748_779_200).unwrap().to_zoned_datetime(TimeZone::UTC)
}

fn run(index: &Index) -> Run<'_> {
    Run { index, this: Some("Reading.base"), now: now(), shows: &|_| true }
}

fn json_of(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(is_true) => json!(is_true),
        Value::Number(number) => json!(number),
        Value::Text(text) => json!(text),
        Value::List(items) => items.iter().map(json_of).collect(),
        Value::Date { .. } => json!({"date": value.shown()}),
        Value::Duration(_) => json!({"duration": value.shown()}),
        Value::Link { path, .. } => json!({"file": path}),
        Value::File(path) => json!({"file": path}),
        other => json!(other.shown()),
    }
}

#[test]
fn an_expression_gives_what_obsidian_gives() {
    let data: Json = serde_json::from_str(&fixture("bases.json")).unwrap();
    let index = books();
    for case in data["values"].as_array().unwrap() {
        let source = case[0].as_str().unwrap();
        let row = case[2].as_str().unwrap_or("Books/Dune.md");
        let mut evaluator = Evaluator::new(&index, Some("Reading.base"), now(), &[], &|_| true);
        let value = evaluator.evaluate(&Expression::parse(source).unwrap(), &Row::new(row));
        let value = match value {
            Ok(value) => json_of(&value),
            Err(Failure::Unsupported(name)) => json!({"unsupported": name}),
            Err(Failure::Invalid(message)) => json!({"error": message}),
        };
        support::assert_holds(&case[1], &value, source);
    }
    for case in data["durations"].as_array().unwrap() {
        let duration = base::Duration::parse(case[0].as_str().unwrap());
        assert_eq!(json!(duration.map(|it| Value::Duration(it).shown())), case[1], "{case}");
    }
    for source in data["expressions that aren't"].as_array().unwrap() {
        assert!(Expression::parse(source.as_str().unwrap()).is_err(), "{source}");
    }
}

#[test]
fn operators_bind_as_javascripts_do() {
    let number = |number: f64| Box::new(Expression::Value(Value::Number(number)));
    let two = |sign, one, other| Box::new(Expression::Binary(sign, one, other));
    let product = two(Operator::Multiply, number(2.0), number(3.0));
    let sum = two(Operator::Add, number(1.0), product);
    let seven = two(Operator::Equal, sum, number(7.0));
    let not = Box::new(Expression::Not(Box::new(Expression::Value(Value::Bool(false)))));
    let whole = Expression::parse("1 + 2 * 3 == 7 && !false");
    assert_eq!(whole, Ok(*two(Operator::And, seven, not)));
    // From the left.
    let left = two(Operator::Subtract, number(3.0), number(2.0));
    assert_eq!(Expression::parse("3 - 2 - 1"), Ok(*two(Operator::Subtract, left, number(1.0))));
    assert_eq!(Expression::parse("4 / 2"), Ok(*two(Operator::Divide, number(4.0), number(2.0))));
    for deep in [
        "(".repeat(500) + "1" + &")".repeat(500),
        "!".repeat(5000) + "x",
        "x".to_owned() + &".y".repeat(5000),
        "[".repeat(5000),
    ] {
        assert!(Expression::parse(&deep).is_err());
    }
}

#[test]
fn formulas_see_each_other_and_not_themselves() {
    let index = books();
    let formula = |name: &str, formulas: &[(&str, &str)]| {
        let formulas: Vec<_> =
            formulas.iter().map(|(name, text)| ((*name).to_owned(), (*text).to_owned())).collect();
        let mut evaluator = Evaluator::new(&index, None, now(), &formulas, &|_| true);
        evaluator.formula(name, "Books/Dune.md").map(|value| value.shown())
    };
    let twice = [("x", "rating * 2"), ("y", "formula.x + 1"), ("z", "formula[\"y\"]")];
    assert_eq!(formula("z", &twice), Ok("11".to_owned()));
    let circle = [("a", "formula.b"), ("b", "formula.a")];
    let says = Failure::Invalid("formula.a refers to itself.".to_owned());
    assert_eq!(formula("a", &circle), Err(says));
    let says = Failure::Invalid("formula.a: The expression ends too soon.".to_owned());
    assert_eq!(formula("a", &[("a", "1 +")]), Err(says));
}

#[test]
fn the_example_of_the_documentation_is_read() {
    let base = Base::parse(&fixture("bases/docs-example.base")).unwrap();
    let Some(Filter::Any(any)) = &base.filters else { panic!("{:?}", base.filters) };
    let [Filter::Is(tag), Filter::All(both), Filter::Not(none)] = &any[..] else {
        panic!("{any:?}")
    };
    assert_eq!(Ok(tag.clone()), Expression::parse("file.hasTag(\"tag\")"));
    assert_eq!((both.len(), none.len()), (2, 2));
    assert!(base.formulas.contains(&("ppu".to_owned(), "(price / age).toFixed(2)".to_owned())));
    let summary = ("customAverage".to_owned(), "values.mean().round(3)".to_owned());
    assert_eq!(base.summaries, [summary]);
    for (id, title) in [
        ("status", "Status"),
        ("note.status", "Status"),
        ("formula.formatted_price", "Price"),
        ("file.ext", "Extension"),
        ("note.age", "age"),
        ("file.name", "file.name"),
    ] {
        assert_eq!(base.title(id), title);
    }
    let [view] = &base.views[..] else { panic!("{:?}", base.views) };
    assert_eq!((&*view.kind, &*view.name, view.limit), ("table", "My table", Some(10)));
    let group = Sort { property: "note.age".to_owned(), is_descending: true };
    assert_eq!(view.group_by, Some(group));
    let order = ["file.name", "file.ext", "note.age", "formula.ppu", "formula.formatted_price"];
    assert_eq!(view.order, order);
    assert_eq!(view.summaries, [("formula.ppu".to_owned(), "Average".to_owned())]);
    assert!(matches!(&view.filters, Some(Filter::All(all)) if all.len() == 2));
}

#[test]
fn every_view_and_its_options_are_read() {
    let base = Base::parse(&fixture("bases/reading.base")).unwrap();
    let views: Vec<_> = base.views.iter().map(|view| (&*view.name, &*view.kind)).collect();
    let all = [("Reading", "table"), ("Shelf", "cards"), ("Unread", "list"), ("Board", "kanban")];
    assert_eq!(views, all);
    let rating = Sort { property: "rating".to_owned(), is_descending: true };
    assert_eq!(base.views[0].sort, [rating]);
    let shelf = &base.views[1];
    assert_eq!(shelf.image.as_deref(), Some("note.cover"));
    assert_eq!(shelf.image_fit.as_deref(), Some("contain"));
    assert_eq!((shelf.image_ratio, shelf.card_size), (Some(1.5), Some(180.0)));
    assert_eq!((base.view_named("shelf"), base.view_named("none")), (Some(1), None));

    let odd = "views:\n  - cardSize: 5\n    imageAspectRatio: 99\n    imageFit: fill\n    limit: -1\n  - 3\n  - type: map\n    limit: 1e30\n";
    let odd = Base::parse(odd).unwrap();
    let [first, second] = &odd.views[..] else { panic!("{:?}", odd.views) };
    assert_eq!(
        (&*first.name, first.card_size, first.image_ratio),
        ("Table", Some(80.0), Some(10.0))
    );
    assert_eq!((&first.image_fit, first.limit), (&None, None));
    assert_eq!((&*second.name, second.limit), ("Map 2", Some(usize::MAX)));
}

#[test]
fn an_empty_base_is_one_table_and_what_isnt_a_base_is_said() {
    for empty in ["", "# only a comment\n", "\n\n"] {
        let base = Base::parse(empty).unwrap();
        assert_eq!((base.views.len(), &*base.views[0].kind), (1, "table"));
    }
    for odd in ["- a list\n- not a base\n", "views: [\n", "words"] {
        assert!(Base::parse(odd).is_err(), "{odd}");
    }
    let base = Base::parse("filters: 'status =='\n").unwrap();
    assert!(matches!(base.filters, Some(Filter::Invalid { source, .. }) if source == "status =="));
}

#[test]
fn a_table_is_filtered_sorted_and_filled() {
    let index = books();
    let (tables, first) = run(&index).all(&fixture("bases/reading.base"), None).unwrap();
    let table = &tables[first];
    assert_eq!((&table.error, table.matched), (&None, 3));
    let titles: Vec<_> = table.columns.iter().map(|column| &*column.title).collect();
    assert_eq!(titles, ["file.name", "Author", "rating", "pages_left"]);
    // The best first, nothing last; scan.pdf isn't a note.
    let paths: Vec<_> = table.rows.iter().map(|row| &*row.path).collect();
    assert_eq!(paths, ["Books/Dune.md", "Books/Emma.md", "Books/Ulysses.md"]);
    let part = |row: usize, cell: usize| {
        let part = &table.rows[row].cells[cell].parts[0];
        (&*part.text, part.path.as_deref())
    };
    assert_eq!(part(0, 0), ("Dune.md", Some("Books/Dune.md")));
    assert_eq!(part(0, 1), ("Herbert", Some("Herbert.md")));
    assert_eq!(part(1, 3), ("300", None));
    assert_eq!(table.rows[2].cells[2].text(), "");

    let unread = &tables[2];
    assert_eq!(unread.drawn, Drawn::List);
    let paths: Vec<_> = unread.rows.iter().map(|row| &*row.path).collect();
    assert_eq!(paths, ["Books/Emma.md", "Books/Ulysses.md"]);

    let board = &tables[3];
    assert_eq!(board.drawn, Drawn::Table);
    assert!(board.notices[0].starts_with("Kanban views aren't drawn here"));
    let groups: Vec<_> = board.groups.iter().flatten().map(|group| &*group.title).collect();
    assert_eq!(groups, ["read", "reading", "unread"]);
}

#[test]
fn a_view_is_grouped_and_cut() {
    let index = books();
    let base = Base::parse(
        "filters: 'file.inFolder(\"Books\") && file.ext == \"md\"'\nviews:\n  - type: table\n    groupBy:\n      property: status\n      direction: DESC\n    sort:\n      - property: file.name\n  - type: table\n    limit: 2\n    sort:\n      - property: pages\n        direction: DESC\n",
    )
    .unwrap();
    let run = run(&index);
    let grouped = run.view(&base, &base.views[0]);
    let groups = grouped.groups.iter().flatten();
    let groups: Vec<_> = groups
        .map(|group| (&*group.title, &*grouped.rows[group.rows.start].path, group.rows.len()))
        .collect();
    let all = [
        ("unread", "Books/Ulysses.md", 1),
        ("reading", "Books/Emma.md", 1),
        ("read", "Books/Dune.md", 1),
    ];
    assert_eq!(groups, all);
    // The limit is taken after the sort, and one asked for isn't said.
    let limited = run.view(&base, &base.views[1]);
    let paths: Vec<_> = limited.rows.iter().map(|row| &*row.path).collect();
    assert_eq!(paths, ["Books/Ulysses.md", "Books/Dune.md"]);
    assert_eq!((limited.matched, limited.notices.len()), (3, 0));
    let cut = run.view_of(&base, &base.views[0], 1);
    assert_eq!((cut.rows.len(), &*cut.notices[0]), (1, "The first 1 of 3 are shown."));
}

#[test]
fn a_card_takes_its_cover_from_a_property() {
    let index = books();
    let (tables, first) = run(&index).all(&fixture("bases/reading.base"), Some("shelf")).unwrap();
    let shelf = &tables[first];
    assert_eq!((shelf.drawn, shelf.card_size), (Drawn::Cards, Some(180.0)));
    let covers: Vec<_> = shelf.rows.iter().map(|row| row.cover.clone().unwrap()).collect();
    let all = [
        Cover::Image("assets/dune.png".to_owned()),
        Cover::Color(Color::Hex("#ff8800".to_owned())),
        Cover::Remote("https://example.test/u.png".to_owned()),
    ];
    assert_eq!(covers, all);
    let (tables, first) = run(&index).all(&fixture("bases/reading.base"), Some("Nope")).unwrap();
    assert_eq!(first, 0);
    assert_eq!(tables[0].notices[0], "The base has no view “Nope”: its first is shown.");
}

#[test]
fn what_cant_be_run_is_said_and_never_guessed() {
    let index = books();
    let run = run(&index);
    let table = |text: &str| {
        let base = Base::parse(text).unwrap();
        run.view(&base, &base.views[0])
    };
    let cells = table(
        "filters: 'rating'\nformulas:\n  shout: title.upper()\n  html: html(\"x\")\nviews:\n  - type: table\n    order: [file.name, formula.shout, formula.html, formula.none]\n    summaries:\n      file.name: customAverage\n",
    );
    let dune = &cells.rows[0].cells;
    assert_eq!(
        (dune[1].state, &*dune[1].text()),
        (State::Unsupported, "not supported here: upper()")
    );
    assert_eq!(dune[2].state, State::Unsupported);
    assert_eq!(
        (dune[3].state, &*dune[3].text()),
        (State::Error, "Error: There's no formula “none”.")
    );
    assert_eq!(cells.notices[0], "The summary “customAverage” isn't supported here.");
    assert!(cells.notices[1].starts_with("Not supported here: html(), upper() —"));

    // No rows, rather than wrong ones.
    let none = table("filters: 'title.upper() == \"DUNE\"'\n");
    assert_eq!(none.rows, []);
    assert!(none.error.unwrap().starts_with("This view's filter uses upper(), which"));
    let none = table("views:\n  - type: table\n    filters:\n      and:\n        - 'status =='\n");
    assert_eq!(none.rows, []);
    assert!(none.error.unwrap().starts_with("The filter “status ==” can't be read"));
    // One file's mistake leaves that file out.
    let some = table("filters: 'rating || number(status)'\n");
    assert_eq!(
        some.notices[0],
        "The filter couldn't be run on 1 file, left out: “unread” isn't a number."
    );
}

#[test]
fn a_column_is_summed_up() {
    let index = books();
    let summaries = |kinds: &str| {
        let text = format!(
            "filters: 'file.inFolder(\"Books\") && file.ext == \"md\"'\nviews:\n  - type: table\n    order: [file.name, rating, pages, finished]\n    summaries:\n{kinds}"
        );
        let base = Base::parse(&text).unwrap();
        let summaries = run(&index).view(&base, &base.views[0]).summaries;
        summaries.into_iter().map(Option::unwrap_or_default).collect::<Vec<_>>()
    };
    let two = "      rating: Average\n      note.pages: Sum\n";
    assert_eq!(summaries(two), ["", "4.5", "1700", ""]);
    let two = "      file.name: Unique\n      rating: Empty\n      pages: Median\n      finished: Latest\n";
    assert_eq!(summaries(two), ["3", "1", "600", "2025-03-01 00:00"]);
    let two =
        "      file.name: Sum\n      rating: Stddev\n      pages: Range\n      finished: Filled\n";
    assert_eq!(summaries(two), ["", "0.5", "300", "1"]);
}

#[test]
fn an_agent_reads_rows_of_open_folders_without_secrets() {
    let index = books();
    let base = Base::parse(
        "filters: 'author'\nviews:\n  - type: table\n    name: People\n    order: [file.name, author, password]\n",
    )
    .unwrap();
    let open = |path: &str| !path.starts_with("Secret/");
    let closed = Run { shows: &open, ..run(&index) };
    let table = closed.view(&base, &base.views[0]);
    let paths: Vec<_> = table.rows.iter().map(|row| &*row.path).collect();
    assert_eq!(paths, ["Books/Dune.md", "Books/Emma.md", "Books/Ulysses.md"]);

    let all = run(&index).view(&base, &base.views[0]);
    let text = all.text("People.base", &|text| text.replace("hunter2", "•••"));
    assert!(text.starts_with("# People.base — People (table)\n4 of 4 files shown."), "{text}");
    assert!(text.contains("- Books/Dune.md | file.name: Dune.md | author: Herbert"), "{text}");
    assert!(text.contains("password: •••"), "{text}");

    // Who links here doesn't name a note that isn't open.
    let mut evaluator = Evaluator::new(&index, None, now(), &[], &open);
    let backlinks = Expression::parse("file.backlinks").unwrap();
    let backlinks = evaluator.evaluate(&backlinks, &Row::new("Herbert.md")).unwrap();
    assert_eq!(backlinks.shown(), "Dune");
    assert_eq!(evaluator.property("author", "Secret/Plan.md"), Value::Null);
}

#[test]
fn a_block_in_a_note_is_a_base_too() {
    let note = "# Reading\n\n```base\nfilters: 'file.hasLink(this)'\n```\n\n```yaml\n```base inside another is code\n```\n";
    let blocks = base::blocks(note);
    assert_eq!(blocks, [(2, "filters: 'file.hasLink(this)'\n")]);
    let index = books();
    let this = Run { this: Some("Herbert.md"), ..run(&index) };
    let (tables, _) = this.all(blocks[0].1, None).unwrap();
    let paths: Vec<_> = tables[0].rows.iter().map(|row| &*row.path).collect();
    assert_eq!(paths, ["Books/Dune.md", "Secret/Plan.md"]);
}

#[test]
fn a_base_that_never_ends_is_stopped() {
    let index = books();
    let ten = "[1,2,3,4,5,6,7,8,9,10]";
    let endless = format!(
        "{ten}.map({ten}.map({ten}.map({ten}.map({ten}.map({ten}.map({ten}.map({ten}.map(value))))))))"
    );
    let base = Base::parse(&format!("filters: '{endless}'\n")).unwrap();
    let started = std::time::Instant::now();
    let table = run(&index).view(&base, &base.views[0]);
    assert_eq!(table.rows, []);
    assert!(table.notices[0].contains("8 files"), "{:?}", table.notices);
    assert!(started.elapsed() < Duration::from_secs(60));
}

proptest! {
    #[test]
    fn no_text_stops_a_query_or_a_base(text in "[ -~\\nğİ“”]{0,80}") {
        let index = work();
        let _ = query::table(&text, &index, &TimeZone::UTC);
        let _ = query::table(&format!("LIST WHERE {text}"), &index, &TimeZone::UTC);
        let _ = run(&index).all(&text, Some("x"));
        let quoted = text.replace('\'', "''").replace('\n', " ");
        let _ = run(&index).all(&format!("filters: '{quoted}'\nformulas:\n  a: '{quoted}'\n"), None);
    }

    #[test]
    fn no_words_of_the_language_stop_a_base(
        words in prop::collection::vec(prop::sample::select(vec![
            "file", "note", "this", "formula", ".", "name", "tags", "map", "reduce", "(", ")", "[", "]",
            ",", "value", "acc", "+", "-", "*", "/", "%", "==", "<", "&&", "||", "!", "1", "2.5", "\"ğ\"",
            "\"1d\"", "now()", "slice", "repeat", "split", "replace", "/a|/g", "sort", "date", "99999999",
        ]), 0..24),
    ) {
        let index = books();
        let Ok(expression) = Expression::parse(&words.concat()) else { return Ok(()) };
        let mut evaluator = Evaluator::new(&index, None, now(), &[], &|_| true);
        for path in ["Books/Dune.md", "Books/scan.pdf"] {
            if let Ok(value) = evaluator.evaluate(&expression, &Row::new(path)) {
                let _ = value.shown();
            }
        }
    }
}
