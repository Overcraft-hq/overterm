//! The page as a scenario reads and presses it, over a SQLite file in the
//! test's folder.

use gpui::TestAppContext;

use super::{Stage, sqlite};

fn ids(stage: &mut Stage) -> Vec<String> {
    stage.update(|it, _, cx| {
        let mut out = Vec::new();
        for node in it.nodes(cx) {
            out.push(node.id.clone());
            out.extend(node.children.iter().map(|it| it.id.clone()));
        }
        out
    })
}

fn text(stage: &mut Stage, id: &str) -> Option<String> {
    stage.update(|it, _, cx| {
        let nodes = it.nodes(cx);
        let all = nodes.iter().flat_map(|it| std::iter::once(it).chain(it.children.iter()));
        all.into_iter().find(|it| it.id == id).map(|it| it.text.clone())
    })
}

#[gpui::test]
fn a_scenario_reads_the_tree_opens_a_console_and_runs_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    stage.toggle();
    assert!(ids(&mut stage).contains(&"database.connection.1".to_owned()));
    let pressed = stage.update(|it, window, cx| it.press_node("database.connection.1", window, cx));
    assert_eq!(pressed, Some(Ok(())));
    stage.until("connected", |it| {
        text(it, "database.connection.1").is_some_and(|it| it.contains("connected"))
    });
    let unknown = stage.update(|it, window, cx| it.press_node("nobody", window, cx));
    assert_eq!(unknown, None, "not its own");
    stage.update(|it, window, cx| it.press_node("database.connection.1.console", window, cx));
    assert_eq!(text(&mut stage, "database.console").as_deref(), Some("Shop"));
    let console = stage.update(|it, _, _| it.consoles[0].clone());
    stage.cx.update(|window, cx| {
        console.update(cx, |it, cx| {
            it.set_text(
                "CREATE TABLE t (a INTEGER, api_token TEXT); INSERT INTO t VALUES (1, 'made-up'); SELECT * FROM t;",
                window,
                cx,
            );
        })
    });
    stage.update(|it, window, cx| it.press_node("database.console.run", window, cx));
    stage.until("its rows", |it| text(it, "database.console.result").is_some());
    let result = text(&mut stage, "database.console.result").unwrap();
    assert_eq!(result, "a\tapi_token\n1\t••••", "a secret-named column masked");
}
