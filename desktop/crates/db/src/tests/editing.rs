//! A result's rows edited over a SQLite file: asked first with every
//! statement shown, applied, read again; a read-only connection saves
//! nothing; a result that isn't one table's says why.

use gpui::{Entity, TestAppContext};
use overterm_database::dialect::CellValue;

use super::{Stage, sqlite};
use crate::console::Console;
use crate::grid::Grid;

impl Stage {
    pub fn grid(&mut self, console: &Entity<Console>) -> Entity<Grid> {
        self.cx.update(|_, cx| console.read(cx).grid.clone()).expect("a result")
    }

    /// Waits for the result's rows to be found editable, or not.
    fn editable(&mut self, console: &Entity<Console>) -> Result<(), String> {
        self.until("found out", |it| {
            let grid = it.grid(console);
            it.cx.update(|_, cx| grid.read(cx).editable.is_some())
        });
        let grid = self.grid(console);
        self.cx.update(|_, cx| grid.read(cx).refusal()).map_or(Ok(()), Err)
    }
}

fn shop(cx: &mut TestAppContext, read_only: bool) -> (Stage, Entity<Console>) {
    let mut kept = sqlite("2", "Kept", "shop.db");
    kept.read_only = read_only;
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db"), kept], cx);
    let console = stage.console("1");
    stage.run(
        &console,
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO t VALUES (1, 'a'), (2, 'b');",
    );
    stage.ran(&console);
    (stage, console)
}

#[gpui::test]
fn a_save_is_asked_first_and_the_rows_read_again(cx: &mut TestAppContext) {
    let (mut stage, console) = shop(cx, false);
    stage.run(&console, "SELECT * FROM t ORDER BY id;");
    stage.ran(&console);
    assert_eq!(stage.editable(&console), Ok(()));
    let grid = stage.grid(&console);
    stage.cx.update(|_, cx| {
        grid.update(cx, |it, cx| it.set(0, 1, CellValue::Text("z".into()), cx));
    });
    stage.cx.update(|_, cx| console.update(cx, |it, cx| it.save(cx)));
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert!(asked.title.starts_with("Save 1 change to "), "{}", asked.title);
    assert!(asked.lines.iter().any(|it| it.contains("UPDATE")), "{:?}", asked.lines);
    stage.press("say no");
    stage.run(&console, "SELECT name FROM t WHERE id = 1;");
    stage.ran(&console);
    assert_eq!(stage.rows(&console), [vec![Some("a".to_owned())]], "nothing saved");

    stage.run(&console, "SELECT * FROM t ORDER BY id;");
    stage.ran(&console);
    assert_eq!(stage.editable(&console), Ok(()));
    let grid = stage.grid(&console);
    stage.cx.update(|_, cx| {
        grid.update(cx, |it, cx| it.set(0, 1, CellValue::Text("z".into()), cx));
    });
    stage.cx.update(|_, cx| console.update(cx, |it, cx| it.save(cx)));
    stage.until("asked", |it| it.confirming().is_some());
    stage.press("say yes");
    stage.until("read again", |it| {
        it.rows(&console).first().and_then(|row| row.get(1).cloned()).flatten().as_deref()
            == Some("z")
    });
}

#[gpui::test]
fn a_read_only_connection_saves_nothing(cx: &mut TestAppContext) {
    let (mut stage, _) = shop(cx, true);
    let console = stage.console("2");
    stage.run(&console, "SELECT * FROM t;");
    stage.ran(&console);
    assert_eq!(stage.editable(&console), Ok(()));
    let grid = stage.grid(&console);
    stage.cx.update(|_, cx| grid.update(cx, |it, cx| it.set(0, 1, CellValue::Null, cx)));
    stage.cx.update(|_, cx| console.update(cx, |it, cx| it.save(cx)));
    stage.cx.run_until_parked();
    assert!(stage.confirming().is_none(), "nothing asked");
    let (words, failed) = stage.status(&console).unwrap();
    assert!(failed && words.contains("read-only"), "{words}");
}

#[gpui::test]
fn a_result_of_no_one_table_says_why(cx: &mut TestAppContext) {
    let (mut stage, console) = shop(cx, false);
    stage.run(&console, "SELECT count(*) FROM t;");
    stage.ran(&console);
    let why = stage.editable(&console).unwrap_err();
    assert!(why.contains("computed") || why.contains("one table"), "{why}");
    // Its rows can't be marked deleted either.
    let grid = stage.grid(&console);
    stage.cx.update(|_, cx| grid.update(cx, |it, cx| it.delete_chosen(cx)));
    assert!(stage.cx.update(|_, cx| grid.read(cx).edits.is_empty()));
}
