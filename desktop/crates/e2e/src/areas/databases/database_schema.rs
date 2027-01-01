//! Swift's `databaseSchemaChangeChecks` (docs/scenarios/173-databases.md,
//! #174), against a SQLite file in the run's home, agents let write
//! (`database.agentWrites`, as the settings file says it before the app
//! opens): an agent's CREATE TABLE, asked and allowed, seen by the page's
//! tree without a refresh and offered by completion; kept in the history as
//! the agent's; its DROP TABLE taking the table from the tree. Not on
//! Windows: the agent is known by what its pane's shell was given (`env`).

use std::time::Duration;

use overterm_platform::Folder;
use serde_json::json;

use super::agent::{Agent, answer};
use super::saved::{connections, opened, ran, text};
use crate::{Drive, Given, Run, Scenario, System, View};

const SHOP: &str = "0A1B2C3D-0000-4000-8000-0000000000B1";

pub fn scenario() -> Scenario {
    Scenario::new("An agent's CREATE and DROP TABLE are seen by the page without a refresh", steps)
        .only(&[System::Mac, System::Linux])
        .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    connections(
        given,
        json!([{"id": SHOP, "name": "Shop", "kind": "sqlite", "filePath": "~/shop.db", "agentAccess": "read"}]),
    )?;
    let folder = given.platform().folders().path(Folder::Settings).to_owned();
    std::fs::create_dir_all(&folder).map_err(|error| format!("the settings' folder: {error}"))?;
    std::fs::write(folder.join("settings.json"), r#"{ "database.agentWrites": true }"#)
        .map_err(|error| format!("settings.json: {error}"))
}

fn soon(run: &mut Run<'_>, holds: impl Fn(&View) -> bool) -> bool {
    run.eventually(Duration::from_secs(20), move |drive: &mut dyn Drive| holds(&drive.view()))
}

/// The card over the agent's pane answered yes — the page put away to see
/// the pane, and shown again —; whether it came.
fn allowed(run: &mut Run<'_>, naming: &str) -> bool {
    let _ = run.drive().press("icon.database");
    let done = allow(run, naming);
    let _ = run.drive().press("icon.database");
    done
}

fn allow(run: &mut Run<'_>, naming: &str) -> bool {
    let naming = naming.to_owned();
    let asked = soon(run, move |view| view.find("card").is_some_and(|it| it.text.contains(&naming)));
    let view = run.view();
    let yes = view
        .find("card")
        .and_then(|card| card.children.iter().find(|it| !it.text.starts_with("Don")))
        .map(|it| it.id.clone());
    match yes.map(|id| run.drive().press(&id)) {
        Some(Ok(())) => asked,
        Some(Err(why)) => {
            run.check("its Allow can be pressed", false, || why);
            false
        }
        None => {
            run.check("a card asks over the agent's pane", false, || view.to_string());
            false
        }
    }
}

fn steps(run: &mut Run<'_>) {
    let agent = Agent::of_first_tab(run);
    run.check("a tab to ask from", agent.is_some(), String::new);
    let Some(agent) = agent else { return };

    if !opened(run, SHOP, "Shop") {
        return;
    }
    let _ = ran(run, "CREATE TABLE orders (id INTEGER);");
    let schema = format!("database.schema.{SHOP}.main");
    let _ = run.drive().press(&schema);
    let orders = format!("database.table.{SHOP}.main.orders");
    let listed = soon(run, |view| view.find(&orders).is_some());
    let view = run.view();
    run.check("the page lists the connection's tables", listed, || view.to_string());

    let creating = agent.calls(
        "db_query",
        json!({"connection": "Shop", "sql": "CREATE TABLE invoices (id INTEGER, amount REAL)"}),
    );
    let asked = allowed(run, "invoices");
    let said = answer(run, creating);
    run.check("an agent's CREATE TABLE is asked, and runs allowed", asked && !said.contains("declined"), || {
        said.clone()
    });
    let invoices = format!("database.table.{SHOP}.main.invoices");
    let seen = soon(run, |view| view.find(&invoices).is_some());
    let view = run.view();
    run.check("the page lists the table without a refresh", seen, || view.to_string());

    let _ = run.drive().press("database.console.editor");
    let _ = run.drive().key("secondary-a");
    run.drive().type_text("SELECT * FROM inv");
    let offered = soon(run, |view| {
        text(view, "database.console.completions").is_some_and(|it| it.lines().any(|it| it == "invoices"))
    });
    let view = run.view();
    run.check("completion offers it, read again", offered, || view.to_string());
    let _ = run.drive().key("escape");

    let _ = run.drive().press("database.console.history");
    let whose = soon(run, |view| {
        view.all("row").iter().any(|it| {
            it.id.starts_with("database.history.")
                && it.text.contains("CREATE TABLE invoices")
                && !it.text.starts_with("You")
        })
    });
    let view = run.view();
    run.check("the history keeps it as the agent's", whose, || view.to_string());
    let _ = run.drive().press("database.console.history");

    let dropping = agent.calls("db_query", json!({"connection": "Shop", "sql": "DROP TABLE invoices"}));
    let asked = allowed(run, "invoices");
    let said = answer(run, dropping);
    run.check("an agent's DROP TABLE is asked, and runs allowed", asked && !said.contains("declined"), || {
        said.clone()
    });
    let gone = soon(run, |view| view.find(&invoices).is_none() && view.find(&orders).is_some());
    let view = run.view();
    run.check("the page stops listing it", gone, || view.to_string());
}
