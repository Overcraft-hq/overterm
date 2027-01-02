//! The driver against SQLite itself, in files of the test's own and in memory
//! — the cases of Swift's `DatabaseDriverTests` and `SQLErrorPlaceTests` that
//! need a SQLite.

use std::time::Duration;

use futures::executor::block_on;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database::sql;
use overterm_database_sqlite::{SqliteConfig, SqliteDriver};

fn memory() -> SqliteDriver {
    let driver = SqliteDriver::new(SqliteConfig { path: ":memory:".into(), read_only: false });
    block_on(driver.connect()).expect("opened");
    driver
}

fn run(driver: &SqliteDriver, sql: &str) -> overterm_database::result::QueryResult {
    block_on(driver.execute(sql, 100)).unwrap_or_else(|error| panic!("{sql}: {error}"))
}

#[test]
fn values_as_sqlite_says_them() {
    let driver = memory();
    let made = run(
        &driver,
        "CREATE TABLE t (id INTEGER PRIMARY KEY, price REAL, note TEXT NOT NULL, data BLOB, odd)",
    );
    assert_eq!(made.message.as_deref(), Some("Done"));
    assert!(made.columns.is_empty());
    let inserted = run(
        &driver,
        "INSERT INTO t VALUES (1, 0.1, 'ığ👍', x'00ff10', NULL), (2, 3.0, 'it''s', NULL, 7), (3, 1e20, '', x'', 2.5)",
    );
    assert_eq!(inserted.affected, Some(3));
    let result = run(&driver, "SELECT * FROM t ORDER BY id");
    assert_eq!(result.columns, ["id", "price", "note", "data", "odd"]);
    assert_eq!(result.types, ["INTEGER", "REAL", "TEXT", "BLOB", ""]);
    let text = |row: usize| result.rows[row].iter().map(|it| it.as_deref()).collect::<Vec<_>>();
    assert_eq!(text(0), [Some("1"), Some("0.1"), Some("ığ👍"), Some("<3 bytes>"), None]);
    assert_eq!(text(1), [Some("2"), Some("3.0"), Some("it's"), None, Some("7")]);
    assert_eq!(text(2), [Some("3"), Some("1.0e+20"), Some(""), Some("<0 bytes>"), Some("2.5")]);
    let expression = run(&driver, "SELECT 1 + 1 AS two, NULL AS empty");
    assert_eq!(expression.types, ["", ""], "an expression declares no type");
    assert!(!expression.truncated);
}

#[test]
fn rows_past_the_limit_are_said() {
    let driver = memory();
    let result = block_on(driver.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 50) SELECT i FROM n", 10))
        .expect("ran");
    assert_eq!(result.rows.len(), 10);
    assert!(result.truncated);
    let exact = block_on(driver.execute("SELECT 1 UNION ALL SELECT 2", 2)).expect("ran");
    assert!(!exact.truncated, "as many as the limit is not more");
}

fn place(driver: &SqliteDriver, sql: &str) -> Option<String> {
    match block_on(driver.execute(sql, 10)) {
        Err(DatabaseError::Failed(_, at)) => at.map(|it| sql::substring(sql, &it)),
        other => panic!("{sql}: {other:?}"),
    }
}

/// `SQLErrorPlaceTests.testSQLiteSaysWhere`: the library itself, each error
/// through the driver.
#[test]
fn sqlite_says_where() {
    let driver = memory();
    run(&driver, "CREATE TABLE orders (id INTEGER, note TEXT)");
    for (sql, word) in [
        ("SELECT id,\r\n 'şğ👍', nope\r\nFROM orders", "nope"),
        ("SELECT * FORM orders", "FORM"),
        ("SELECT 'ı' FROM orders o WHERE o.nope = 1", "o"),
        ("SELECT nofunc(id) FROM orders", "nofunc"),
    ] {
        assert_eq!(place(&driver, sql).as_deref(), Some(word), "{sql}");
    }
    run(&driver, "CREATE VIEW v AS SELECT id AS total, note FROM orders");
    run(&driver, "ALTER TABLE orders RENAME TO gone");
    match block_on(driver.execute("SELECT note FROM nowhere", 1)) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.contains("no such table: nowhere"), "{message}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_catalog() {
    let driver = memory();
    run(&driver, "CREATE TABLE orders (id INTEGER NOT NULL, \"odd \"\"name\"\"\" TEXT)");
    run(&driver, "CREATE VIEW totals AS SELECT id FROM orders");
    assert_eq!(block_on(driver.schemas()).expect("schemas"), ["main"]);
    let tables = block_on(driver.tables("main")).expect("tables");
    assert_eq!(
        tables.iter().map(|it| (it.name.as_str(), it.is_view)).collect::<Vec<_>>(),
        [("orders", false), ("totals", true)]
    );
    let columns = block_on(driver.columns("main")).expect("columns");
    let seen: Vec<(&str, &str, &str, bool)> = columns
        .iter()
        .map(|it| (it.table.as_str(), it.name.as_str(), it.kind.as_str(), it.nullable))
        .collect();
    assert_eq!(
        seen,
        [
            ("orders", "id", "INTEGER", false),
            ("orders", "odd \"name\"", "TEXT", true),
            ("totals", "id", "INTEGER", true)
        ]
    );
}

#[test]
fn a_read_only_file_is_read_only_at_its_own_level() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("shop.db");
    let missing = SqliteDriver::new(SqliteConfig { path: path.clone(), read_only: true });
    match block_on(missing.connect()) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.starts_with("No file at "), "{message}")
        }
        other => panic!("{other:?}"),
    }
    let writer = SqliteDriver::new(SqliteConfig { path: path.clone(), read_only: false });
    block_on(writer.connect()).expect("made");
    run(&writer, "CREATE TABLE t (x)");
    block_on(writer.close());
    let reader = SqliteDriver::new(SqliteConfig { path, read_only: true });
    block_on(reader.connect()).expect("opened");
    match block_on(reader.execute("INSERT INTO t VALUES (1)", 1)) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.contains("readonly"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run(&reader, "SELECT count(*) FROM t").rows, [[Some("0".to_string())]]);
}

#[test]
fn not_connected_says_so() {
    let driver = SqliteDriver::new(SqliteConfig { path: ":memory:".into(), read_only: false });
    assert_eq!(block_on(driver.execute("SELECT 1", 1)), Err(DatabaseError::NotConnected));
    block_on(driver.connect()).expect("opened");
    block_on(driver.close());
    assert_eq!(block_on(driver.execute("SELECT 1", 1)), Err(DatabaseError::NotConnected));
}

#[test]
fn a_transaction_is_known() {
    let driver = memory();
    assert_eq!(driver.in_transaction(), Some(false));
    run(&driver, "BEGIN");
    assert_eq!(driver.in_transaction(), Some(true));
    run(&driver, "ROLLBACK");
    assert_eq!(driver.in_transaction(), Some(false));
}

#[test]
fn a_running_statement_is_stopped_from_beside_it() {
    let driver = std::sync::Arc::new(memory());
    let running = {
        let driver = driver.clone();
        std::thread::spawn(move || {
            block_on(driver.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n", 1))
        })
    };
    std::thread::sleep(Duration::from_millis(300));
    block_on(driver.cancel_running().expect("it can")).expect("asked");
    match running.join().expect("joined") {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.contains("interrupt"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run(&driver, "SELECT 1").rows, [[Some("1".to_string())]], "the connection goes on");
}

/// A stop asked before the statement's thread steps still stops it: on a
/// slow machine the thread may begin after the stop, and `sqlite3_interrupt`
/// alone is a no-op while nothing is active.
#[test]
fn a_statement_stopped_before_it_steps_never_runs_on() {
    let driver = memory();
    let endless = driver.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n",
        1,
    );
    block_on(driver.cancel_running().expect("it can")).expect("asked");
    match block_on(endless) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.contains("interrupt"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run(&driver, "SELECT 1").rows, [[Some("1".to_string())]], "the next one runs");
}

/// The server page: a file's numbers (Swift's `SQLiteDriver.overview`) and
/// `integrity_check` on request.
#[test]
fn the_pages_overview_and_integrity_check() {
    use overterm_database::monitoring::{MonitorPart, ServerOverview};
    let fact = |overview: &ServerOverview, title: &str| {
        let found = overview.facts.iter().find(|it| it.title == title).expect(title);
        (found.value.clone(), found.detail.clone())
    };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("page.sqlite");
    let writer = SqliteDriver::new(SqliteConfig { path: path.clone(), read_only: false });
    block_on(writer.connect()).expect("opened");
    for sql in ["CREATE TABLE a (n INT)", "CREATE TABLE b (n INT)", "PRAGMA user_version = 7"] {
        run(&writer, sql);
    }
    let page = writer.monitoring().expect("SQLite has a page");
    assert_eq!(page.parts(), [MonitorPart::Overview]);
    let overview = block_on(page.overview()).unwrap();
    let titles: Vec<_> = overview.facts.iter().map(|it| it.title.as_str()).collect();
    assert_eq!(titles, ["SQLite", "File", "Pages", "Free pages", "Journal", "Encoding", "Tables"]);
    assert_eq!(
        fact(&overview, "SQLite"),
        (overterm_database_sqlite::version(), Some("its own release's library".into()))
    );
    assert!(overterm_database_sqlite::version().starts_with("3."));
    let (size, changed) = fact(&overview, "File");
    assert!(size.ends_with("KB"), "{size}");
    assert!(changed.unwrap().starts_with("changed 20"));
    assert_eq!(fact(&overview, "Pages"), ("3".into(), Some("of 4 KB".into())));
    assert_eq!(
        fact(&overview, "Free pages"),
        ("0".into(), Some("0.0% — VACUUM gives them back".into()))
    );
    assert_eq!(fact(&overview, "Journal"), ("delete".into(), Some("journal_mode".into())));
    assert_eq!(fact(&overview, "Encoding"), ("UTF-8".into(), None));
    assert_eq!(fact(&overview, "Tables"), ("2".into(), Some("user_version 7".into())));
    assert!(overview.notes.is_empty());
    assert_eq!(
        block_on(page.integrity_check()).unwrap().as_deref(),
        Some("ok — no problems found.")
    );
    block_on(writer.close());

    let reader = SqliteDriver::new(SqliteConfig { path, read_only: true });
    block_on(reader.connect()).expect("opened");
    let overview = block_on(reader.monitoring().unwrap().overview()).unwrap();
    assert_eq!(overview.notes, ["Opened read-only."]);

    let overview = block_on(memory().monitoring().unwrap().overview()).unwrap();
    assert_eq!(fact(&overview, "File"), ("—".into(), None));
    assert_eq!(fact(&overview, "Free pages").1, None, "no pages, no share");
}

fn save(sql: &str) -> overterm_database::editing::EditStatement {
    overterm_database::editing::EditStatement::new(sql.into(), None)
}

#[test]
fn a_save_is_one_transaction_each_count_checked() {
    use overterm_database::dialect::TableName;
    use overterm_database::editing::KeyKind;
    let driver = memory();
    run(&driver, "CREATE TABLE t (id INTEGER PRIMARY KEY, a TEXT, b BLOB)");
    run(&driver, "CREATE TABLE plain (a TEXT)");
    run(&driver, "INSERT INTO t (id, a) VALUES (1, 'x'), (2, 'y')");
    let editing = driver.editing().expect("SQLite edits rows");
    let key = block_on(editing.key(&TableName { schema: None, name: "T".into() }))
        .unwrap()
        .expect("a key");
    assert_eq!((key.kind, key.columns), (KeyKind::Primary, vec!["id".to_string()]));
    assert!(key.read_only_columns.contains("b"));
    let rowid = block_on(editing.key(&TableName { schema: None, name: "plain".into() }))
        .unwrap()
        .expect("its rowid");
    assert_eq!(rowid.kind, KeyKind::Rowid);
    assert_eq!(block_on(editing.key(&TableName { schema: None, name: "none".into() })), Ok(None));

    block_on(editing.apply(vec![
        save("DELETE FROM t WHERE id = 2"),
        save("UPDATE t SET a = 'z' WHERE id = 1"),
        save("INSERT INTO t (id, a) VALUES (3, 'w')"),
    ]))
    .expect("saved");
    let rows = |driver: &SqliteDriver| run(driver, "SELECT id, a FROM t ORDER BY id").rows;
    let saved = rows(&driver);
    assert_eq!(saved.len(), 2);

    let wrong = block_on(editing.apply(vec![
        save("UPDATE t SET a = 'q' WHERE id = 1"),
        save("UPDATE t SET a = 'q' WHERE id = 9"),
    ]))
    .unwrap_err();
    assert_eq!(
        wrong.to_string(),
        "Statement 2 changed 0 rows, not 1 — the row has changed or gone since it was read. Nothing was saved.\nUPDATE t SET a = 'q' WHERE id = 9"
    );
    let failed = block_on(editing.apply(vec![save("UPDATE nope SET a = 1")])).unwrap_err();
    assert_eq!(failed.to_string(), "no such table: nope — nothing was saved.");
    assert_eq!(rows(&driver), saved, "rolled back");
    assert_eq!(driver.in_transaction(), Some(false));
}

#[test]
fn a_read_only_file_saves_nothing() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("shop.db");
    let writer = SqliteDriver::new(SqliteConfig { path: path.clone(), read_only: false });
    block_on(writer.connect()).expect("made");
    run(&writer, "CREATE TABLE t (x)");
    block_on(writer.close());
    let reader = SqliteDriver::new(SqliteConfig { path, read_only: true });
    block_on(reader.connect()).expect("opened");
    assert_eq!(
        block_on(reader.editing().unwrap().apply(vec![save("DELETE FROM t")])),
        Err(DatabaseError::ReadOnly("saving the edits".into()))
    );
    assert!(reader.user_management().is_none());
}

/// The page reads a schema while the console runs: each statement is told its own error, and
/// how much it changed itself.
#[test]
fn statements_beside_each_other_keep_their_own_words() {
    let driver = memory();
    run(&driver, "CREATE TABLE t (i)");
    run(&driver, "INSERT INTO t VALUES (1), (2), (3)");
    std::thread::scope(|scope| {
        let others = scope.spawn(|| {
            for _ in 0..1_500 {
                run(&driver, "PRAGMA database_list");
                run(&driver, "INSERT INTO t SELECT 9 WHERE 0");
            }
        });
        let mut wrong = Vec::new();
        while !others.is_finished() {
            match block_on(driver.execute("SELECT nope FROM t", 1)) {
                Err(DatabaseError::Failed(said, Some(_))) if said == "no such column: nope" => {}
                other => wrong.push(format!("{other:?}")),
            }
            let changed = run(&driver, "UPDATE t SET i = i WHERE i < 9").affected;
            if changed != Some(3) {
                wrong.push(format!("{changed:?}"));
            }
        }
        assert!(wrong.is_empty(), "{} of them: {}", wrong.len(), wrong[0]);
    });
}
