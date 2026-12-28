//! DuckDB against its own library (`Scripts/fetch-duckdb.sh --rust`), on files
//! of the test's own and in memory: values as text — a LIST, a STRUCT, a MAP
//! as `duckdb` prints them —, the catalog, keys, a Save in one transaction,
//! read-only, one file one database, a cancelled scan. Swift's `DuckDBTests`,
//! its answers. Each skips, saying so, in a build without the library.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_database::dialect::TableName;
use overterm_database::driver::Driver;
use overterm_database::editing::{EditStatement, KeyKind, TableEditing};
use overterm_database::result::DatabaseError;
use overterm_database_duckdb::{DuckDbConfig, DuckDbDriver, linked, ops};

fn here() -> bool {
    if !linked() {
        eprintln!("skipped: DuckDB's library isn't in this build (Scripts/fetch-duckdb.sh --rust)");
    }
    linked()
}

fn driver(path: impl Into<PathBuf>, read_only: bool) -> DuckDbDriver {
    DuckDbDriver::new(DuckDbConfig { path: path.into(), read_only })
}

fn connected(path: impl Into<PathBuf>) -> DuckDbDriver {
    let driver = driver(path, false);
    block_on(driver.connect()).expect("connects");
    driver
}

fn run(driver: &DuckDbDriver, sql: &str, limit: usize) -> overterm_database::result::QueryResult {
    block_on(driver.execute(sql, limit)).unwrap_or_else(|error| panic!("{sql}: {error}"))
}

fn rows(values: &[&[Option<&str>]]) -> Vec<Vec<Option<String>>> {
    values.iter().map(|row| row.iter().map(|it| it.map(str::to_owned)).collect()).collect()
}

fn file(folder: &Path, name: &str) -> PathBuf {
    folder.join(name)
}

#[test]
fn the_library_is_the_pinned_release() {
    if !here() {
        return;
    }
    assert_eq!(
        overterm_database_duckdb::version(),
        Some(format!("v{}", overterm_database_duckdb::PINNED))
    );
}

#[test]
fn statements_and_values() {
    if !here() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let driver = connected(file(folder.path(), "a.duckdb"));
    run(&driver, "CREATE TABLE orders (id INTEGER PRIMARY KEY, note VARCHAR)", 10);
    let inserted = run(
        &driver,
        "INSERT INTO orders (id, note) VALUES (1, 'first'), (2, NULL), (3, 'it''s; third')",
        10,
    );
    assert!(!inserted.has_rows());
    assert_eq!(inserted.affected, Some(3));
    let all = run(&driver, "SELECT id, note FROM orders ORDER BY id", 100);
    assert_eq!(all.columns, ["id", "note"]);
    assert_eq!(all.types, ["INTEGER", "VARCHAR"]);
    assert_eq!(
        all.rows,
        rows(&[&[Some("1"), Some("first")], &[Some("2"), None], &[Some("3"), Some("it's; third")]])
    );
    let limited = run(&driver, "SELECT id FROM orders ORDER BY id;", 2);
    assert_eq!(limited.rows, rows(&[&[Some("1")], &[Some("2")]]));
    assert!(limited.truncated, "more rows than the limit");
    let from_first = run(&driver, "FROM orders ORDER BY id DESC -- the newest", 1);
    assert_eq!(
        from_first.rows,
        rows(&[&[Some("3"), Some("it's; third")]]),
        "DuckDB's FROM-first, a comment on its last line"
    );
    let sql = "SELECT nope FROM orders";
    match block_on(driver.execute(sql, 10)) {
        Err(DatabaseError::Failed(message, place)) => {
            assert!(message.contains("nope"), "{message}");
            // Found in the wrapper, said in the statement as written.
            assert_eq!(place, Some(7..11), "{message}");
        }
        other => panic!("a missing column: {other:?}"),
    }
    // Nested values as `duckdb` prints them; the statement's own names, twice the same one too.
    let nested = run(
        &driver,
        r#"SELECT [1,2] AS l, {'a': 1, 'b': 'x y'} AS s, MAP {'k': 2} AS m, 1.5::DECIMAL(4,2) AS d, '{"a":1}'::JSON AS j, 1 AS a, 2 AS a"#,
        10,
    );
    assert_eq!(nested.columns, ["l", "s", "m", "d", "j", "a", "a"]);
    assert_eq!(
        nested.types,
        ["LIST", "STRUCT", "MAP", "DECIMAL(4,2)", "JSON", "INTEGER", "INTEGER"]
    );
    assert_eq!(
        nested.rows,
        rows(&[&[
            Some("[1, 2]"),
            Some("{'a': 1, 'b': x y}"),
            Some("{k=2}"),
            Some("1.50"),
            Some(r#"{"a":1}"#),
            Some("1"),
            Some("2")
        ]])
    );
    let empty = run(&driver, "SELECT 1 AS a WHERE false", 10);
    assert_eq!(empty.columns, ["a"], "an empty result keeps its columns");
    let pragma = run(&driver, "PRAGMA table_info('orders')", 10);
    assert_eq!(pragma.rows.len(), 2, "a statement that isn't a SELECT runs as it is");
    let begin = run(&driver, "BEGIN TRANSACTION", 1);
    assert!(!begin.has_rows());
    assert_eq!(begin.message.as_deref(), Some("Done"));
    run(&driver, "COMMIT", 1);
    let returning = run(&driver, "INSERT INTO orders VALUES (9, 'r') RETURNING id", 10);
    assert_eq!(returning.rows, rows(&[&[Some("9")]]));

    assert_eq!(block_on(driver.schemas()).unwrap(), ["main"]);
    let tables = block_on(driver.tables("main")).unwrap();
    assert_eq!(tables.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["orders"]);
    let columns = block_on(driver.columns("main")).unwrap();
    assert_eq!(columns.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["id", "note"]);
    assert_eq!(columns.iter().map(|it| it.nullable).collect::<Vec<_>>(), [false, true]);
    block_on(driver.close());
}

#[test]
fn files_and_memory() {
    if !here() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let memory = connected(ops::MEMORY);
    // No extension fetched or loaded by itself; CSV, Parquet and JSON are the library's own.
    let settings = run(
        &memory,
        "SELECT current_setting('autoload_known_extensions') AS a, current_setting('autoinstall_known_extensions') AS b",
        1,
    );
    assert_eq!(settings.rows, rows(&[&[Some("false"), Some("false")]]));
    let csv = file(folder.path(), "a.csv");
    std::fs::write(&csv, "a,b\n1,x\n").unwrap();
    let read = run(&memory, &format!("SELECT * FROM '{}'", csv.display()), 5);
    assert_eq!(read.rows, rows(&[&[Some("1"), Some("x")]]));
    let parquet = file(folder.path(), "a.parquet");
    run(&memory, &format!("COPY (SELECT 1 AS a) TO '{}' (FORMAT parquet)", parquet.display()), 1);
    let back = run(&memory, &format!("SELECT * FROM read_parquet('{}')", parquet.display()), 5);
    assert_eq!(back.rows, rows(&[&[Some("1")]]));
    block_on(memory.close());

    // Read-only: DuckDB itself refuses the write.
    let path = file(folder.path(), "ro.duckdb");
    let writer = connected(&path);
    run(&writer, "CREATE TABLE t (a INT)", 1);
    block_on(writer.close());
    drop(writer);
    let reader = driver(&path, true);
    block_on(reader.connect()).unwrap();
    let refused = block_on(reader.execute("CREATE TABLE x (a INT)", 1)).unwrap_err();
    assert!(refused.to_string().contains("read-only"), "{refused}");
    let editing = reader.editing().expect("DuckDB edits rows");
    let saved = block_on(editing.apply(vec![EditStatement::new("DELETE FROM t".into(), None)]));
    assert_eq!(saved, Err(DatabaseError::ReadOnly("saving the edits".into())));
    block_on(reader.close());
    let missing = driver(folder.path().join("ro.duckdb.missing"), true);
    let error = block_on(missing.connect()).unwrap_err();
    assert!(error.to_string().starts_with("No file at"), "{error}");
}

/// DuckDB's lock is the process's: the app opens a file once, however many
/// connections ask for it — a second one closed keeps the first's lock, and
/// read-only beside writable is refused.
#[test]
fn one_file_is_one_database() {
    if !here() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let path = file(folder.path(), "one.duckdb");
    let first = connected(&path);
    run(&first, "CREATE TABLE t (x INT)", 1);
    // Another spelling of the same file.
    let second = connected(folder.path().join(".").join("one.duckdb"));
    assert_eq!(
        run(&second, "SELECT count(*) FROM t", 1).rows,
        rows(&[&[Some("0")]]),
        "the same database"
    );
    block_on(second.close());
    drop(second);
    let after = run(&first, "INSERT INTO t VALUES (1)", 1);
    assert_eq!(after.affected, Some(1), "the first keeps working once the second closed");
    let error = block_on(driver(&path, true).connect()).unwrap_err();
    assert!(error.to_string().contains("open in Overterm already"), "{error}");
    block_on(first.close());

    let memory = connected(ops::MEMORY);
    run(&memory, "CREATE TABLE only_here (a INT)", 1);
    let other = connected(ops::MEMORY);
    assert!(block_on(other.tables("main")).unwrap().is_empty(), "each in-memory database its own");
}

#[test]
fn a_cancelled_run_stops() {
    if !here() {
        return;
    }
    let driver = std::sync::Arc::new(connected(ops::MEMORY));
    let running = std::sync::Arc::clone(&driver);
    let counting = std::thread::spawn(move || {
        block_on(running.execute("SELECT count(*) FROM range(10000000000) a", 1))
    });
    std::thread::sleep(Duration::from_millis(300));
    let cancelled = Instant::now();
    block_on(driver.cancel_running().expect("DuckDB can interrupt")).unwrap();
    let error = counting.join().unwrap().expect_err("ten billion rows counted");
    assert!(error.to_string().contains("Interrupt"), "{error}");
    assert!(cancelled.elapsed() < Duration::from_secs(5));
}

#[test]
fn keys_and_save() {
    if !here() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let driver = connected(file(folder.path(), "keys.duckdb"));
    run(&driver, "CREATE TABLE orders (id INTEGER PRIMARY KEY, note VARCHAR)", 1);
    run(&driver, "INSERT INTO orders VALUES (1, 'first'), (2, NULL), (3, 'third')", 1);
    let key = |schema: Option<&str>, name: &str| {
        let table = TableName { schema: schema.map(str::to_owned), name: name.into() };
        block_on(driver.key(&table)).unwrap()
    };
    let primary = key(None, "ORDERS").expect("a primary key");
    assert_eq!(primary.kind, KeyKind::Primary);
    assert_eq!(
        primary.table,
        TableName { schema: Some("main".into()), name: "orders".into() },
        "found as an unquoted name is"
    );
    run(&driver, "CREATE TABLE coded (code VARCHAR NOT NULL UNIQUE, n INT, tags INT[])", 1);
    let unique = key(Some("main"), "coded").expect("a unique key");
    assert_eq!(unique.kind, KeyKind::Unique("coded_code_key".into()));
    assert_eq!(
        unique.read_only_columns.into_iter().collect::<Vec<_>>(),
        ["tags"],
        "a LIST's text isn't written back"
    );
    run(&driver, "CREATE TABLE pair (a INT, b INT, PRIMARY KEY (b, a))", 1);
    assert_eq!(key(None, "pair").unwrap().columns, ["b", "a"], "the key's own order");
    run(&driver, "CREATE TABLE loose (a INT)", 1);
    assert_eq!(key(None, "loose"), None, "no key: never its rowid");
    run(&driver, "CREATE VIEW v AS SELECT * FROM orders", 1);
    assert_eq!(key(None, "v"), None, "a view isn't edited");

    // A Save, then one whose row is gone: nothing of it is kept.
    let statement = |sql: &str| EditStatement::new(sql.into(), None);
    block_on(driver.apply(vec![
        statement(r#"UPDATE "main"."orders" SET "note" = 'it''s; "quoted" \ DROP' WHERE "id" = 1"#),
        statement(r#"UPDATE "main"."orders" SET "note" = '' WHERE "id" = 2"#),
        statement(r#"UPDATE "main"."orders" SET "note" = NULL WHERE "id" = 3"#),
        statement(r#"INSERT INTO "main"."orders" ("id", "note") VALUES (4, 'new')"#),
    ]))
    .unwrap();
    let after = run(&driver, "SELECT id, note FROM orders ORDER BY id", 100);
    assert_eq!(
        after.rows,
        rows(&[
            &[Some("1"), Some(r#"it's; "quoted" \ DROP"#)],
            &[Some("2"), Some("")],
            &[Some("3"), None],
            &[Some("4"), Some("new")]
        ]),
        "NULL and '' kept apart"
    );
    let stale = block_on(driver.apply(vec![
        statement(r#"DELETE FROM "main"."orders" WHERE "id" = 2"#),
        statement(r#"UPDATE "main"."orders" SET "note" = 'changed' WHERE "id" = 99"#),
    ]))
    .unwrap_err();
    assert!(stale.to_string().to_lowercase().contains("nothing was saved"), "{stale}");
    let untouched = run(&driver, "SELECT note FROM orders WHERE id = 2", 1);
    assert_eq!(untouched.rows, rows(&[&[Some("")]]), "the delete rolled back");
    block_on(driver.close());
}

/// The server page's overview: a file's size, blocks, WAL, memory, tables
/// and threads (Swift's `DuckDBDriver.overview`); in memory, no file.
#[test]
fn the_pages_overview() {
    if !here() {
        return;
    }
    let titles = |overview: &overterm_database::monitoring::ServerOverview| {
        overview.facts.iter().map(|it| it.title.clone()).collect::<Vec<_>>()
    };
    let fact = |overview: &overterm_database::monitoring::ServerOverview, title: &str| {
        let found = overview.facts.iter().find(|it| it.title == title).expect(title);
        (found.value.clone(), found.detail.clone())
    };
    let folder = tempfile::tempdir().unwrap();
    let path = file(folder.path(), "page.duckdb");
    let writer = connected(&path);
    run(&writer, "CREATE TABLE a (n INT); CREATE TABLE b (n INT); CREATE VIEW v AS SELECT 1", 1);
    let page = writer.monitoring().expect("DuckDB has a page");
    assert_eq!(page.parts(), [overterm_database::monitoring::MonitorPart::Overview]);
    let overview = block_on(page.overview()).unwrap();
    assert_eq!(
        titles(&overview),
        ["DuckDB", "File", "Database", "WAL", "Memory", "Tables", "Threads"]
    );
    assert_eq!(
        fact(&overview, "DuckDB"),
        (
            format!("v{}", overterm_database_duckdb::PINNED),
            Some("its own release's library".into())
        )
    );
    let (size, changed) = fact(&overview, "File");
    assert!(size.ends_with("KB") || size.ends_with("MB") || size.ends_with("bytes"), "{size}");
    assert!(changed.unwrap().starts_with("changed 20"));
    assert!(fact(&overview, "Database").1.unwrap().ends_with("blocks used"));
    assert_eq!(fact(&overview, "Tables"), ("2".into(), Some("1 view".into())));
    assert!(fact(&overview, "Memory").1.unwrap().starts_with("of "));
    assert!(overview.notes.is_empty());
    block_on(writer.close());
    drop(writer);

    let reader = driver(&path, true);
    block_on(reader.connect()).unwrap();
    let overview = block_on(reader.monitoring().unwrap().overview()).unwrap();
    assert_eq!(overview.notes, ["Opened read-only."]);
    block_on(reader.close());

    let memory = connected(ops::MEMORY);
    let overview = block_on(memory.monitoring().unwrap().overview()).unwrap();
    assert_eq!(
        fact(&overview, "File"),
        ("In memory".into(), Some("nothing is kept when it closes".into()))
    );
    assert_eq!(fact(&overview, "Tables"), ("0".into(), Some("0 views".into())));
}
