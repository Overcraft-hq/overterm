//! Swift's `database` scenario, the console's longer ways (docs/scenarios/173-databases.md,
//! #174), against a SQLite file in the run's home: a placeholder's value asked
//! and written in, then offered again the next time; Load More running the
//! statement again for more rows until it isn't cut (`database.rowLimit` at
//! 100, as the settings file says it before the app opens); Stop on a long
//! statement saying the server was asked to stop it, which is free again; and
//! the Database page by the keyboard — ↓ → ← over connections, schemas and
//! tables, m's menu —, its filter finding a table already read.

use std::time::Duration;

use overterm_platform::Folder;

use super::saved::{connections, opened, ran, text};
use crate::{Drive, Given, Run, Scenario, View};

const SHOP: &str = "0A1B2C3D-0000-4000-8000-0000000000C1";

pub fn scenario() -> Scenario {
    Scenario::new(
        "A SQLite console's values, Load More and Stop, and the page by the keyboard",
        steps,
    )
    .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    connections(
        given,
        serde_json::json!([{"id": SHOP, "name": "Shop", "kind": "sqlite", "filePath": "~/shop.db"}]),
    )?;
    let folder = given.platform().folders().path(Folder::Settings).to_owned();
    std::fs::create_dir_all(&folder).map_err(|error| format!("the settings' folder: {error}"))?;
    std::fs::write(folder.join("settings.json"), r#"{ "database.rowLimit": 100 }"#)
        .map_err(|error| format!("settings.json: {error}"))
}

fn soon(run: &mut Run<'_>, holds: impl Fn(&View) -> bool) -> bool {
    run.eventually(Duration::from_secs(10), move |drive: &mut dyn Drive| holds(&drive.view()))
}

fn cleared(run: &mut Run<'_>) {
    let _ = run.drive().press("database.console.editor");
    let _ = run.drive().key("secondary-a");
    let _ = run.drive().key("backspace");
}

fn status(view: &View) -> String {
    text(view, "database.console.status").unwrap_or_default()
}

fn steps(run: &mut Run<'_>) {
    if !opened(run, SHOP, "Shop") {
        return;
    }
    let made = ran(
        run,
        "CREATE TABLE orders (id INTEGER, total REAL); \
         INSERT INTO orders VALUES (7, 12.5); INSERT INTO orders VALUES (8, 3.0);",
    );
    let view = run.view();
    run.check("a table made in the console", made, || view.to_string());
    values(run);
    load_more(run);
    stop(run);
    explain(run);
    error_mark(run);
    transaction(run);
    keys(run);
}

fn explain(run: &mut Run<'_>) {
    cleared(run);
    run.drive().type_text("DELETE FROM orders WHERE id = 7;");
    let _ = run.drive().press("database.console.explain");
    let plan = soon(run, |view| {
        status(view).starts_with("Plan · nothing ran")
            && text(view, "database.console.result").is_some_and(|it| it.contains("detail"))
    });
    let view = run.view();
    run.check("Explain shows the plan", plan, || view.to_string());
    cleared(run);
    let kept = ran(run, "SELECT count(*) AS n FROM orders;")
        && soon(run, |view| text(view, "database.console.result").as_deref() == Some("n\n2"));
    let view = run.view();
    run.check("…not run: nothing deleted", kept, || view.to_string());
    let _ = run.drive().press("database.console.analyze");
    let said = soon(run, |view| status(view).contains("SQLite has no Analyze"));
    let view = run.view();
    run.check("SQLite's missing Analyze is said", said, || view.to_string());
}

fn error_mark(run: &mut Run<'_>) {
    cleared(run);
    run.drive().type_text("SELECT id FROM orders;\nSELECT nope FROM orders;");
    let _ = run.drive().press("database.console.run");
    let marked = soon(run, |view| {
        text(view, "database.console.error").is_some_and(|it| it.starts_with("2:8 · nope · ") && it.contains("nope"))
    });
    let view = run.view();
    run.check("a failed statement is marked where it failed, in the server's words", marked, || {
        view.to_string()
    });
    let _ = run.drive().press("database.console.error");
    run.drive().type_text("total");
    let edited = soon(run, |view| {
        text(view, "database.console.editor").is_some_and(|it| it.ends_with("SELECT total FROM orders;"))
    });
    let view = run.view();
    run.check("Go to the Statement's Error takes the caret to its word", edited, || view.to_string());
    let gone = run.view().find("database.console.error").is_none();
    let view = run.view();
    run.check("the statement edited, its mark is gone", gone, || view.to_string());
}

fn transaction(run: &mut Run<'_>) {
    cleared(run);
    let began = ran(run, "BEGIN; INSERT INTO orders VALUES (9, 1.0);")
        && soon(run, |view| view.find("database.console").is_some_and(|it| it.is("transaction")));
    let view = run.view();
    run.check("a BEGIN leaves a transaction open in the console", began, || view.to_string());
    let _ = run.drive().press("database.console.close");
    let asked = soon(run, |view| view.find("confirmation").is_some_and(|it| it.text.contains("transaction")));
    let view = run.view();
    run.check("closing the console asks while it is open", asked, || view.to_string());
    let _ = run.drive().press("confirmation.no");
    let kept = soon(run, |view| view.find("confirmation").is_none() && view.find("database.console").is_some());
    let view = run.view();
    run.check("…declined, the console stays", kept, || view.to_string());
    cleared(run);
    let ended = ran(run, "ROLLBACK;")
        && soon(run, |view| view.find("database.console").is_some_and(|it| !it.is("transaction")));
    let view = run.view();
    run.check("Roll Back ends it", ended, || view.to_string());
    let _ = run.drive().press("database.console.close");
    let closed = soon(run, |view| view.find("database.console").is_none());
    let unasked = run.view().find("confirmation").is_none();
    let view = run.view();
    run.check("…and closing asks nothing", closed && unasked, || view.to_string());
}

fn values(run: &mut Run<'_>) {
    cleared(run);
    run.drive().type_text("SELECT total FROM orders WHERE id = :id;");
    let _ = run.drive().press("database.console.run");
    let asked = soon(run, |view| view.find("database.console.value.id").is_some());
    let view = run.view();
    run.check("a placeholder's value is asked before it runs", asked, || view.to_string());
    run.drive().type_text("7\r");
    let filled = soon(run, |view| {
        text(view, "database.console.result").is_some_and(|it| it == "total\n12.5")
    });
    let view = run.view();
    run.check("…and written in", filled, || view.to_string());
    let _ = run.drive().press("database.console.run");
    let again = soon(run, |view| text(view, "database.console.value.id").as_deref() == Some("7"));
    let view = run.view();
    run.check("…and offered again the next time", again, || view.to_string());
    run.drive().type_text("\r");
    let _ = soon(run, |view| view.find("database.console.value.id").is_none());
}

fn load_more(run: &mut Run<'_>) {
    cleared(run);
    let _ = ran(
        run,
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 250) SELECT x FROM c;",
    );
    let cut = soon(run, |view| {
        status(view).starts_with("100 rows, more not fetched") && view.find("database.console.more").is_some()
    });
    let view = run.view();
    run.check("a result past the row limit is cut, with Load More", cut, || view.to_string());
    let _ = run.drive().press("database.console.more");
    let more = soon(run, |view| status(view).starts_with("200 rows, more not fetched"));
    let view = run.view();
    run.check("Load More runs it again for more", more, || view.to_string());
    let _ = run.drive().press("database.console.more");
    let all = soon(run, |view| {
        status(view).starts_with("250 rows ·") && view.find("database.console.more").is_none()
    });
    let view = run.view();
    run.check("…until it isn't cut", all, || view.to_string());
}

fn stop(run: &mut Run<'_>) {
    cleared(run);
    run.drive().type_text(
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c;",
    );
    let _ = run.drive().press("database.console.run");
    let running = soon(run, |view| view.find("database.console.stop").is_some());
    let view = run.view();
    run.check("a long statement runs, with Stop", running, || view.to_string());
    let _ = run.drive().press("database.console.stop");
    let stopped = soon(run, |view| {
        status(view).contains("the server was asked to stop it") && view.find("database.console.stop").is_none()
    });
    let view = run.view();
    run.check("Stop says the server was asked to stop it", stopped, || view.to_string());
    cleared(run);
    let free = ran(run, "SELECT 1 AS one;")
        && soon(run, |view| text(view, "database.console.result").as_deref() == Some("one\n1"));
    let view = run.view();
    run.check("…and the server is free again", free, || view.to_string());
}

fn chosen(view: &View) -> Option<String> {
    view.all("row").into_iter().find(|it| it.is("selected")).map(|it| it.id.clone())
}

fn keys(run: &mut Run<'_>) {
    let connection = format!("database.connection.{SHOP}");
    let schema = format!("database.schema.{SHOP}.main");
    let table = format!("database.table.{SHOP}.main.orders");
    // The connection chosen, open; the page shown again, the keyboard on it.
    let _ = run.drive().press(&connection);
    let _ = soon(run, |view| view.find(&connection).is_some_and(|it| it.is("closed")));
    let _ = run.drive().press(&connection);
    let _ = soon(run, |view| view.find(&connection).is_some_and(|it| it.is("open")));
    let _ = run.drive().press("icon.database");
    let _ = soon(run, |view| view.find("page.database").is_none());
    let _ = run.drive().press("icon.database");
    let focused = soon(run, |view| view.find("page.database").is_some_and(|it| it.is("focused")));
    let view = run.view();
    run.check("the page takes the keyboard", focused, || view.to_string());
    let _ = run.drive().key("down");
    let on_schema = soon(run, |view| chosen(view).as_deref() == Some(schema.as_str()));
    let view = run.view();
    run.check("↓ steps onto the connection's schema", on_schema, || view.to_string());
    let _ = run.drive().key("right");
    let opened = soon(run, |view| view.find(&table).is_some());
    let view = run.view();
    run.check("→ on a schema reads its tables", opened, || view.to_string());
    let _ = run.drive().key("right");
    let into = soon(run, |view| chosen(view).as_deref() == Some(table.as_str()));
    let view = run.view();
    run.check("…and → again steps into it", into, || view.to_string());
    let _ = run.drive().key("m");
    let menu = soon(run, |view| view.find("menu").is_some());
    let view = run.view();
    run.check("m opens the table's menu", menu, || view.to_string());
    let _ = run.drive().key("escape");
    let _ = soon(run, |view| view.find("menu").is_none());
    let _ = run.drive().key("left");
    let up = soon(run, |view| chosen(view).as_deref() == Some(schema.as_str()));
    let view = run.view();
    run.check("← on a table goes up to its schema", up, || view.to_string());
    let _ = run.drive().key("left");
    let closed = soon(run, |view| view.find(&table).is_none());
    let view = run.view();
    run.check("← on the open schema closes it", closed, || view.to_string());

    // The filter: a table already read found, its schema opened to it.
    let _ = run.drive().press("database.filter");
    run.drive().type_text("orders");
    let found = soon(run, |view| view.find(&table).is_some());
    let view = run.view();
    run.check("the filter finds a table already read, the tree opened to it", found, || {
        view.to_string()
    });
    let _ = run.drive().key("secondary-a");
    let _ = run.drive().key("backspace");
    let again = soon(run, |view| {
        text(view, "database.filter").is_some_and(|it| it.is_empty()) && view.find(&connection).is_some()
    });
    let view = run.view();
    run.check("cleared, every connection again", again, || view.to_string());
}
