//! A console over SQLite files of the test's own: a run and its rows, a stop,
//! a statement that destroys asked first, a read-only connection's refusal.

use gpui::{Entity, TestAppContext};

use super::{Stage, sqlite};
use crate::console::Console;
use crate::session::State;
use crate::tree::Node;

impl Stage {
    /// Its console, the connection opened.
    pub fn console(&mut self, id: &str) -> Entity<Console> {
        if !self.update(|it, _, _| it.is_shown) {
            self.toggle();
        }
        let connection = self.update(|it, _, cx| it.connection(id, cx)).unwrap();
        let console =
            self.update(|it, window, cx| it.console_of(&connection, None, window, cx)).unwrap();
        self.cx.run_until_parked();
        console
    }

    pub fn run(&mut self, console: &Entity<Console>, text: &str) {
        let text = text.to_owned();
        self.cx.update(|window, cx| {
            console.update(cx, |it, cx| {
                it.set_text(&text, window, cx);
                it.run(true, window, cx);
            });
        });
        self.cx.run_until_parked();
    }

    pub fn status(&mut self, console: &Entity<Console>) -> Option<(String, bool)> {
        self.cx.update(|_, cx| console.read(cx).status.clone())
    }

    /// Waits for the run to be over, and says what it came to.
    pub fn ran(&mut self, console: &Entity<Console>) -> (String, bool) {
        self.until("it ran", |it| {
            let status = it.status(console);
            let running = it.cx.update(|_, cx| console.read(cx).is_running(cx));
            !running
                && status.is_some_and(|(words, _)| words != "Running…" && words != "Connecting…")
        });
        self.status(console).unwrap()
    }

    pub fn rows(&mut self, console: &Entity<Console>) -> Vec<Vec<Option<String>>> {
        self.cx.update(|_, cx| {
            let grid = console.read(cx).grid.clone();
            grid.map(|it| {
                let grid = it.read(cx);
                grid.order.iter().map(|at| grid.result.rows[*at].clone()).collect()
            })
            .unwrap_or_default()
        })
    }

    /// What its editor offers once `typed` is typed into `text` at its `|`.
    pub fn offered(&mut self, console: &Entity<Console>, text: &str, typed: &str) -> Vec<String> {
        let editor = self.cx.update(|_, cx| console.read(cx).editor.clone());
        let caret = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        self.cx.update(|window, cx| {
            editor.update(cx, |it, cx| {
                it.set_text(text, window, cx);
                it.select(std::slice::from_ref(&(caret..caret)), cx);
            });
            let focus = console.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        self.cx.simulate_input(typed);
        let mut found = Vec::new();
        self.until("offered", |it| {
            found = it.cx.update(|_, cx| editor.update(cx, |it, cx| it.offered(cx)));
            !found.is_empty()
        });
        found
    }
}

#[gpui::test]
fn a_run_shows_its_rows(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT 1 AS one, NULL AS none UNION ALL SELECT 2, 'x';");
    let (words, failed) = stage.ran(&console);
    assert!(!failed, "{words}");
    assert!(words.starts_with("2 rows"), "{words}");
    let one = |text: &str| Some(text.to_owned());
    assert_eq!(stage.rows(&console), [vec![one("1"), None], vec![one("2"), one("x")]]);
    // Its text is kept in its file.
    stage.until("kept", |it| {
        let file = it.folder.path().join("Consoles").join("Shop — 1.sql");
        std::fs::read_to_string(file).is_ok_and(|it| it.contains("UNION ALL"))
    });
    // Copied as CSV, every row where none is chosen.
    let csv = stage.cx.update(|_, cx| {
        let grid = console.read(cx).grid.clone().unwrap();
        grid.read(cx).text(overterm_database::export::Format::Csv)
    });
    assert_eq!(csv, "one,none\n1,\n2,x\n");
}

#[gpui::test]
fn a_failed_statement_says_why_and_stops_the_rest(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT x FROM nowhere; CREATE TABLE after (x);");
    let (words, failed) = stage.ran(&console);
    assert!(failed, "{words}");
    assert!(words.contains("nowhere"), "{words}");
    stage.run(&console, "SELECT name FROM sqlite_master WHERE name = 'after';");
    stage.ran(&console);
    assert!(stage.rows(&console).is_empty(), "the second never ran");
}

#[gpui::test]
fn a_statement_that_destroys_is_asked_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE t (x); INSERT INTO t VALUES (1), (2);");
    stage.ran(&console);
    stage.run(&console, "DELETE FROM t;");
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Run this on “Shop”?");
    assert!(asked.lines.iter().any(|it| it.contains("no WHERE")), "{:?}", asked.lines);
    stage.press("say no");
    assert_eq!(stage.status(&console).unwrap().0, "Not run.");
    stage.run(&console, "SELECT count(*) FROM t;");
    stage.ran(&console);
    assert_eq!(stage.rows(&console), [vec![Some("2".to_owned())]], "nothing deleted");
    stage.run(&console, "DELETE FROM t;");
    stage.until("asked", |it| it.confirming().is_some());
    stage.press("say yes");
    let (words, _) = stage.ran(&console);
    assert!(words.starts_with("2 rows changed"), "{words}");
}

#[gpui::test]
fn a_read_only_connection_refuses_a_write(cx: &mut TestAppContext) {
    let mut kept = sqlite("2", "Kept", "shop.db");
    kept.read_only = true;
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db"), kept], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE t (x);");
    stage.ran(&console);
    let console = stage.console("2");
    stage.run(&console, "DROP TABLE t;");
    assert!(stage.confirming().is_none(), "a write it refuses anyway isn't asked about");
    let (words, failed) = stage.ran(&console);
    assert!(failed, "{words}");
    stage.run(&console, "SELECT count(*) FROM t;");
    let (_, failed) = stage.ran(&console);
    assert!(!failed, "the table is still there");
}

#[gpui::test]
fn a_run_can_be_stopped(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT 1;");
    stage.ran(&console);
    let slow = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) \
                SELECT count(*) FROM c WHERE x < 0;";
    stage.run(&console, slow);
    assert!(stage.cx.update(|_, cx| console.read(cx).is_running(cx)), "it runs");
    stage.cx.update(|_, cx| console.update(cx, |it, cx| it.stop(cx)));
    stage.cx.run_until_parked();
    let (words, failed) = stage.status(&console).unwrap();
    assert!(words.starts_with("Stopped"), "{words}");
    assert!(!failed);
    assert!(!stage.cx.update(|_, cx| console.read(cx).is_running(cx)));
    // The connection is there for the next, begun once: at every look anew, a slow
    // computer would never see its answer. What stood last is said if none comes.
    stage.run(&console, "SELECT 7;");
    let start = std::time::Instant::now();
    loop {
        stage.cx.executor().advance_clock(std::time::Duration::from_millis(100));
        stage.cx.run_until_parked();
        let status = stage.status(&console);
        if status.as_ref().is_some_and(|(words, failed)| !failed && words.starts_with("1 row")) {
            break;
        }
        let running = stage.cx.update(|_, cx| console.read(cx).is_running(cx));
        let state = stage.state("1");
        assert!(
            start.elapsed() < std::time::Duration::from_secs(20),
            "never so: stopped on the server too ({status:?}, running {running}, {state:?})"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[gpui::test]
fn a_hundred_thousand_rows_are_listed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    stage.hub.update(&mut stage.cx, |it, _| it.wishes.row_limit = 100_000);
    let console = stage.console("1");
    let many = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 100000) \
                SELECT x, 'row ' || x AS words FROM c;";
    stage.run(&console, many);
    let (words, failed) = stage.ran(&console);
    assert!(!failed && words.starts_with("100000 rows"), "{words}");
    let started = std::time::Instant::now();
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "drawn at once");
    // Sorted here, by a header: the last first.
    let grid = stage.cx.update(|_, cx| console.read(cx).grid.clone().unwrap());
    stage.cx.update(|window, cx| {
        grid.update(cx, |it, cx| {
            it.listing.sort = Some(overterm_resource_list::Sort { column: 0, is_descending: true });
            overterm_resource_list::Lists::sorted(it, window, cx);
        });
    });
    assert_eq!(stage.rows(&console)[0][0].as_deref(), Some("100000"));
}

#[gpui::test]
fn a_tables_row_shows_its_rows_in_the_console(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE orders (id INTEGER); INSERT INTO orders VALUES (5);");
    stage.ran(&console);
    stage.until("open", |it| it.state("1") == Some(State::Open));
    stage.update(|it, _, cx| {
        it.toggle(&Node::Connection("1".into()), cx);
        it.toggle(&Node::Schema("1".into(), "main".into()), cx);
    });
    stage.until("listed", |it| it.words().contains(&"orders".to_owned()));
    let node = Node::Table("1".into(), "main".into(), "orders".into());
    stage.update(|it, window, cx| it.show_rows(&node, window, cx));
    stage.ran(&console);
    let text = stage.cx.update(|_, cx| console.read(cx).text(cx));
    assert_eq!(text, "SELECT * FROM orders LIMIT 100;");
    assert_eq!(stage.rows(&console), [vec![Some("5".to_owned())]]);
}

#[gpui::test]
fn only_kafkas_driver_follows_a_topic(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT 1;");
    stage.ran(&console);
    let followed = stage.cx.update(|window, cx| {
        console.update(cx, |it, cx| {
            let opened = it.session.read(cx).opened().unwrap();
            let place: fn(&mut Console) -> Option<&mut crate::tail::Tail> = |it| it.tail.as_mut();
            let topic =
                ("orders".to_owned(), None, overterm_database::console::kafka::TailStart::Latest);
            let theme = overterm_window::ChromeTheme::default();
            crate::tail::Tail::begin(
                &opened,
                topic,
                gpui::WeakEntity::new_invalid(),
                theme,
                window,
                cx,
                place,
            )
            .is_some()
        })
    });
    assert!(!followed, "SQLite has no topics");
    assert!(stage.cx.update(|_, cx| console.read(cx).tail.is_none()));
}

/// The console's editor offers the catalog's tables after FROM, a table's
/// columns after its alias's dot, and keywords — the schema read when asked.
#[gpui::test]
fn the_console_completes_from_the_catalog(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE orders (id INTEGER, total REAL);");
    assert!(!stage.ran(&console).1);
    assert_eq!(stage.offered(&console, "SELECT * FROM |", "or"), ["orders"]);
    assert_eq!(stage.offered(&console, "SELECT o| FROM orders o", "."), ["id", "total"]);
    // Keywords in the case being typed.
    assert_eq!(stage.offered(&console, "SELECT * FROM orders |", "wh"), ["when", "where"]);
    // A table made after the schema was read is read again, for the tree too.
    stage.run(&console, "CREATE TABLE customers (id INTEGER);");
    assert!(!stage.ran(&console).1);
    assert_eq!(stage.offered(&console, "SELECT * FROM |", "cu"), ["customers"]);
    let tables = stage.cx.update(|_, cx| {
        let session = console.read(cx).session.read(cx);
        session.tables.get("main").map(|it| it.len())
    });
    assert_eq!(tables, Some(2));
}
