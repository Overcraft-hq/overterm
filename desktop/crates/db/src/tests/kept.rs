//! What a console keeps and asks besides a run: its history and saved
//! queries, `:name` values, a write's rows counted first.

use gpui::TestAppContext;

use super::{Stage, sqlite};
use crate::tree::Node;

#[gpui::test]
fn what_ran_is_in_the_history_and_goes_back_into_the_console(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT 'hunter2' AS password_is;");
    stage.ran(&console);
    stage.run(&console, "SELECT x FROM nowhere;");
    stage.ran(&console);
    let history = stage.hub.read_with(&stage.cx, |it, _| it.kept.history.clone());
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].sql, "SELECT x FROM nowhere");
    assert!(history[0].error.as_deref().is_some_and(|it| it.contains("nowhere")));
    assert_eq!(history[1].rows, Some(1));
    // The history in the console's place: searched, then one put back.
    stage.press("history");
    let view = stage.cx.update(|_, cx| console.read(cx).history.as_ref().unwrap().0.clone());
    let listed = stage.cx.update(|_, cx| view.read(cx).items(cx).len());
    assert_eq!(listed, 2);
    stage.cx.update(|_, cx| {
        view.update(cx, |it, cx| it.search.update(cx, |field, cx| field.set_text("NOWHERE", cx)))
    });
    let listed = stage.cx.update(|_, cx| view.read(cx).items(cx));
    assert_eq!(listed.len(), 1, "case ignored");
    stage.cx.update(|window, cx| console.update(cx, |it, cx| it.set_text("", window, cx)));
    stage.press("history row 0");
    let (text, shows) =
        stage.cx.update(|_, cx| (console.read(cx).text(cx), console.read(cx).shows_history));
    assert_eq!(text, "SELECT x FROM nowhere\n");
    assert!(!shows, "the console again");
}

#[gpui::test]
fn a_query_is_saved_under_its_connection_and_used_from_there(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.cx.update(|window, cx| {
        console.update(cx, |it, cx| {
            it.set_text("SELECT 42 AS answer;", window, cx);
            it.begin_save(it.statement(cx), window, cx);
        });
    });
    stage.types("The answer");
    stage.press("keep the query");
    let saved = stage.hub.read_with(&stage.cx, |it, _| it.kept.saved.clone());
    assert_eq!(saved.len(), 1);
    assert_eq!(
        (saved[0].name.as_str(), saved[0].text.as_str()),
        ("The answer", "SELECT 42 AS answer")
    );
    stage.update(|it, _, cx| {
        it.open.insert(Node::Connection("1".into()));
        it.open.insert(Node::Saved("1".into()));
        it.make(cx);
    });
    let words = stage.words();
    assert!(
        words.starts_with(&["Shop".into(), "Saved Queries".into(), "The answer".into()]),
        "{words:?}"
    );
    // The same name replaces, said before.
    stage.cx.update(|window, cx| {
        console.update(cx, |it, cx| it.begin_save("SELECT 43".into(), window, cx));
    });
    stage.types("The answer");
    let replaced = stage.cx.update(|_, cx| console.read(cx).replaced(cx));
    assert_eq!(replaced.as_deref(), Some("The answer"));
    stage.press("keep the query");
    let saved = stage.hub.read_with(&stage.cx, |it, _| it.kept.saved.clone());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].text, "SELECT 43");
    // Run from the list: into the console, and run.
    let node = Node::Query("1".into(), saved[0].id.clone());
    stage.cx.update(|window, cx| console.update(cx, |it, cx| it.set_text("", window, cx)));
    stage.update(|it, window, cx| it.use_query(&node, true, window, cx));
    stage.ran(&console);
    assert_eq!(stage.rows(&console), [vec![Some("43".to_owned())]]);
    // Deleted, asked first.
    stage.update(|it, window, cx| it.ask_delete_query(&saved[0].id, window, cx));
    stage.until("asked", |it| it.confirming().is_some());
    stage.press("say yes");
    assert!(stage.hub.read_with(&stage.cx, |it, _| it.kept.saved.is_empty()));
}

#[gpui::test]
fn a_placeholders_value_is_asked_and_written_as_sql(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT :name AS v, :n AS n;");
    let names: Vec<String> = stage.cx.update(|_, cx| {
        let asking = console.read(cx).asking.as_ref().expect("asked");
        asking.fields.iter().map(|(name, _)| name.clone()).collect()
    });
    assert_eq!(names, ["name", "n"]);
    stage.types("it's");
    stage.cx.update(|window, cx| {
        console.update(cx, |it, cx| {
            let field = it.asking.as_ref().unwrap().fields[1].1.clone();
            field.update(cx, |field, cx| field.set_text("12", cx));
            it.values_given(window, cx);
        });
    });
    stage.cx.run_until_parked();
    stage.ran(&console);
    assert_eq!(stage.rows(&console), [vec![Some("it's".to_owned()), Some("12".to_owned())]]);
    // Asked again with the last values in.
    stage.run(&console, "SELECT :n;");
    let value = stage.cx.update(|_, cx| {
        let asking = console.read(cx).asking.as_ref().unwrap();
        asking.fields[0].1.read(cx).text().to_owned()
    });
    assert_eq!(value, "12");
}

#[gpui::test]
fn a_writes_rows_are_counted_first_but_not_inside_a_transaction(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE t (x); INSERT INTO t VALUES (1), (1), (2);");
    stage.ran(&console);
    stage.run(&console, "DELETE FROM t WHERE x = 1;");
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.lines[0].as_ref(), "This deletes 2 rows of t on “Shop”.", "{:?}", asked.lines);
    stage.press("say no");
    stage.run(&console, "SELECT count(*) FROM t;");
    stage.ran(&console);
    assert_eq!(stage.rows(&console), [vec![Some("3".to_owned())]], "the count changed nothing");
    stage.run(&console, "BEGIN;");
    stage.ran(&console);
    stage.run(&console, "UPDATE t SET x = 3 WHERE x = 2;");
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert!(asked.lines[0].contains(crate::console::TRANSACTION_OPEN), "{:?}", asked.lines);
    stage.press("say yes");
    stage.ran(&console);
    stage.run(&console, "COMMIT;");
    stage.ran(&console);
    // Counting off: a plain run.
    stage.cx.update(|_, cx| console.update(cx, |it, _| it.wishes.count = false));
    stage.run(&console, "UPDATE t SET x = 4 WHERE x = 3;");
    assert!(stage.confirming().is_none());
    let (words, failed) = stage.ran(&console);
    assert!(!failed && words.starts_with("1 row changed"), "{words}");
}
