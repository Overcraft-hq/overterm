//! Swift's `databaseScenario`, its kept checks against a database a scenario
//! can make without a server (docs/scenarios/173-databases.md): a SQLite
//! connection saved in Overterm's folder before the app opens, listed on
//! the page, connected, its console opened with the keyboard in it, a
//! statement typed and run, its schema's tables read once it opens, and a
//! table's rows read in its console.

use std::time::Duration;

use overterm_platform::Folder;

use crate::{Drive, Given, Run, Scenario, System, View};

/// The connection's id, as the file keeps it.
const ID: &str = "0A1B2C3D-0000-4000-8000-0000000000D1";

pub fn scenario() -> Scenario {
    Scenario::new(
        "A saved SQLite connection is listed, connected, run in its console and its table read",
        steps,
    )
    .only(&[System::Mac, System::Linux])
    .given(given)
}

/// `connections.json`, where the app keeps it: one SQLite file in the
/// run's home, made when it is first opened.
fn given(given: &mut Given) -> Result<(), String> {
    let folder = given.platform().folders().path(Folder::Support).join("Database");
    std::fs::create_dir_all(&folder).map_err(|error| format!("the folder: {error}"))?;
    let file = serde_json::json!({
        "connections": [{"id": ID, "name": "Shop", "kind": "sqlite", "filePath": "~/shop.db"}]
    });
    std::fs::write(folder.join("connections.json"), file.to_string())
        .map_err(|error| format!("connections.json: {error}"))
}

fn text(view: &View, id: &str) -> Option<String> {
    view.find(id).map(|it| it.text.clone())
}

fn row(kind: &str, rest: &str) -> String {
    format!("database.{kind}.{ID}{rest}")
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.database");
    let connection = row("connection", "");
    let listed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), &connection).is_some_and(|it| it.starts_with("Shop"))
    });
    let view = run.view();
    run.check("the saved connection is listed on the page", listed, || view.to_string());

    let _ = run.drive().press(&connection);
    let connected = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), &connection).is_some_and(|it| it.contains("connected"))
    });
    let view = run.view();
    run.check("pressed, it connects", connected, || view.to_string());

    let _ = run.drive().press(&format!("{connection}.console"));
    let console = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.console").as_deref() == Some("Shop")
    });
    let view = run.view();
    run.check("its console opens", console, || view.to_string());

    run.drive().type_text("CREATE TABLE orders (id INTEGER, total REAL); INSERT INTO orders VALUES (7, 12.5);");
    let _ = run.drive().press("database.console.run");
    let ran = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.console.status").is_some_and(|it| !it.is("problem"))
            && text(&drive.view(), "database.console.status").is_some_and(|it| !it.contains("Running"))
    });
    let view = run.view();
    run.check("a statement typed in it runs", ran, || view.to_string());

    let schema = row("schema", ".main");
    let _ = run.drive().press(&schema);
    let table = row("table", ".main.orders");
    let tables = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find(&table).is_some()
    });
    let view = run.view();
    run.check("its schema opens to the table made", tables, || view.to_string());

    let _ = run.drive().press(&table);
    let rows = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.console.result").is_some_and(|it| it.contains("7\t12.5"))
    });
    let view = run.view();
    run.check("the table's rows are read in its console", rows, || view.to_string());
}
