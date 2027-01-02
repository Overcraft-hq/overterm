//! A result looked into: its fetched rows searched, more of a cut read, one
//! table's rows filtered and sorted on the server, a row as a record.

use gpui::{Entity, TestAppContext};

use super::{Stage, sqlite};
use crate::console::Console;

impl Stage {
    fn first_column(&mut self, console: &Entity<Console>) -> Vec<String> {
        self.rows(console).into_iter().map(|it| it[0].clone().unwrap_or_default()).collect()
    }
}

const FIVE: &str = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 5) \
                    SELECT x, CASE x WHEN 3 THEN 'Ada' ELSE 'grace' END AS name FROM c";

#[gpui::test]
fn the_fetched_rows_are_searched(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, FIVE);
    stage.ran(&console);
    let grid = stage.grid(&console);
    stage.cx.update(|_, cx| {
        grid.update(cx, |it, cx| {
            it.search.update(cx, |field, cx| field.set_text("ADA", cx));
            it.searched(cx);
        });
    });
    stage.cx.run_until_parked();
    assert_eq!(stage.first_column(&console), ["3"]);
    stage.cx.update(|_, cx| {
        grid.update(cx, |it, cx| {
            it.search.update(cx, |field, cx| field.set_text("", cx));
            it.searched(cx);
        });
    });
    stage.cx.run_until_parked();
    assert_eq!(stage.first_column(&console).len(), 5);
}

#[gpui::test]
fn a_cut_read_loads_more(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    stage.hub.update(&mut stage.cx, |it, _| it.wishes.row_limit = 2);
    let console = stage.console("1");
    stage.run(&console, FIVE);
    stage.ran(&console);
    assert_eq!(stage.first_column(&console), ["1", "2"]);
    stage.press("load more");
    stage.ran(&console);
    assert_eq!(stage.first_column(&console), ["1", "2", "3", "4"]);
    stage.press("load more");
    stage.ran(&console);
    assert_eq!(stage.first_column(&console).len(), 5);
    let truncated =
        stage.cx.update(|_, cx| console.read(cx).grid.as_ref().unwrap().read(cx).result.truncated);
    assert!(!truncated, "all of it");
}

#[gpui::test]
fn one_tables_rows_are_filtered_and_sorted_on_the_server(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE orders (id INTEGER, note TEXT); INSERT INTO orders VALUES (1, 'a'), (2, '{\"b\":1,\"a\":2}'), (3, NULL);");
    stage.ran(&console);
    stage.run(&console, "SELECT * FROM orders");
    stage.ran(&console);
    let grid = stage.grid(&console);
    assert!(stage.cx.update(|_, cx| grid.read(cx).browse.is_some()), "one table's rows");
    stage.cx.update(|_, cx| {
        grid.update(cx, |it, cx| {
            it.filter.update(cx, |field, cx| field.set_text("id > 1", cx));
            it.filter_typed(cx);
        })
    });
    stage.ran(&console);
    assert_eq!(stage.first_column(&console), ["2", "3"]);
    stage.cx.run_until_parked();
    let text = stage.cx.update(|_, cx| console.read(cx).text(cx));
    assert_eq!(text, "SELECT * FROM orders WHERE id > 1", "back where it stood");
    // A header's sort, by the server.
    let grid = stage.grid(&console);
    stage.cx.update(|window, cx| {
        grid.update(cx, |it, cx| {
            it.listing.sort = Some(overterm_resource_list::Sort { column: 0, is_descending: true });
            overterm_resource_list::Lists::sorted(it, window, cx);
        });
    });
    stage.ran(&console);
    assert_eq!(stage.first_column(&console), ["3", "2"]);
    let statement =
        stage.cx.update(|_, cx| console.read(cx).grid.as_ref().unwrap().read(cx).statement.clone());
    assert!(statement.contains("ORDER BY"), "{statement}");
    // A filter that would write is refused at the bar.
    let grid = stage.grid(&console);
    stage.cx.update(|_, cx| {
        grid.update(cx, |it, cx| {
            it.filter.update(cx, |field, cx| field.set_text("1; DROP TABLE orders", cx));
            it.filter_typed(cx);
        })
    });
    let said = stage.cx.update(|_, cx| grid.read(cx).said.clone());
    assert!(said.is_some_and(|it| it.contains(';')));
    // The second row as a record, its JSON laid out.
    stage.cx.update(|_, cx| grid.update(cx, |it, _| it.listing.chosen.one(1)));
    let record = stage.cx.update(|_, cx| grid.read(cx).record()).unwrap();
    assert_eq!(record[0], ("id".to_owned(), Some("2".to_owned())));
    let note = record[1].1.clone().unwrap();
    assert_eq!(overterm_database::inspection::pretty(&note), "{\n  \"a\" : 2,\n  \"b\" : 1\n}");
}
