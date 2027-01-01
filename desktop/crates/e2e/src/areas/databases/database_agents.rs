//! Swift's `database` scenario, what agents ask (docs/scenarios/173-databases.md,
//! #174): an agent in a pane of the app reaches the database tools through the
//! bridge, against SQLite files in the run's home — the connections listed,
//! one closed to agents left out and refused by name; a schema read; a query's
//! rows, a column named like a secret masked; a write refused while agents may
//! only read; a connection that asks asking over the pane before a read,
//! nothing read when declined. The history keeps an agent's statement as the
//! agent's and the person's as theirs. An agent is known by what its pane's
//! shell was given, read by `env`: not on Windows.

use std::time::Duration;

use serde_json::json;

use super::agent::{Agent, answer};
use super::saved::{connections, opened, ran, text};
use crate::{Drive, Given, Run, Scenario, System, View};

const SHOP: &str = "0A1B2C3D-0000-4000-8000-0000000000A1";
const CLOSED: &str = "0A1B2C3D-0000-4000-8000-0000000000A2";
const ASKS: &str = "0A1B2C3D-0000-4000-8000-0000000000A3";

pub fn scenario() -> Scenario {
    Scenario::new("An agent's pane reads the databases it may, and asks where it should", steps)
        .only(&[System::Mac, System::Linux])
        .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    connections(
        given,
        json!([
            {"id": SHOP, "name": "Shop", "kind": "sqlite", "filePath": "~/shop.db", "agentAccess": "read"},
            {"id": CLOSED, "name": "Vault", "kind": "sqlite", "filePath": "~/vault.db", "agentAccess": "off"},
            {"id": ASKS, "name": "Careful", "kind": "sqlite", "filePath": "~/careful.db", "agentAccess": "ask"},
        ]),
    )
}

fn soon(run: &mut Run<'_>, holds: impl Fn(&View) -> bool) -> bool {
    run.eventually(Duration::from_secs(20), move |drive: &mut dyn Drive| holds(&drive.view()))
}

fn steps(run: &mut Run<'_>) {
    let agent = Agent::of_first_tab(run);
    run.check("a tab to ask from", agent.is_some(), String::new);
    let Some(agent) = agent else { return };

    let offered = agent.tools();
    let all = ["db_connections", "db_schema", "db_query"].iter().all(|it| offered.iter().any(|o| o == it));
    run.check("agents are offered the database tools", all, || offered.join(" "));

    let listed = answer(run, agent.calls("db_connections", json!({})));
    let shown = listed.contains("Shop") && listed.contains("Careful") && !listed.contains("Vault");
    run.check("db_connections lists those open to agents, not one closed", shown, || listed.clone());
    let refused = answer(run, agent.calls("db_query", json!({"connection": "Vault", "sql": "SELECT 1"})));
    run.check("a connection closed to agents is refused by name", refused.contains("Vault"), || {
        refused.clone()
    });

    // The person makes a table in Shop's console.
    if opened(run, SHOP, "Shop") {
        let made = ran(run, "CREATE TABLE orders (id INTEGER, total REAL);");
        let view = run.view();
        run.check("the person's statement runs", made, || view.to_string());
    }

    let schema = answer(run, agent.calls("db_schema", json!({"connection": "Shop"})));
    run.check("db_schema reads the table made", schema.contains("orders"), || schema.clone());
    let rows = answer(
        run,
        agent.calls(
            "db_query",
            json!({"connection": "Shop", "sql": "SELECT 7 AS id, 'hunter2' AS password"}),
        ),
    );
    let masked = rows.contains("password") && rows.contains('7') && !rows.contains("hunter2");
    run.check("db_query's rows, a column named like a secret masked", masked, || rows.clone());
    let write = answer(
        run,
        agent.calls("db_query", json!({"connection": "Shop", "sql": "DROP TABLE orders"})),
    );
    let unsent = !write.is_empty() && !write.contains("Done");
    let view = run.view();
    let unasked = view.find("card").is_none();
    run.check("a write is refused while agents may only read", unsent && unasked, || write.clone());

    // One that asks before every read, declined — over the agent's pane, the
    // page put away.
    if run.view().find("page.database").is_some() {
        let _ = run.drive().press("icon.database");
    }
    let reading = agent.calls("db_query", json!({"connection": "Careful", "sql": "SELECT 1 AS one"}));
    let asked = soon(run, |view| view.find("card").is_some_and(|it| it.text.contains("Careful")));
    let view = run.view();
    run.check("a connection that asks asks over the pane before a read", asked, || view.to_string());
    let no = view.find("card").and_then(|card| {
        card.children.iter().find(|it| {
            let words = it.text.to_lowercase();
            words.starts_with("don") || words.starts_with("deny") || words == "decline" || words == "cancel"
        })
    });
    if let Some(no) = no.map(|it| it.id.clone())
        && let Err(why) = run.drive().press(&no)
    {
        run.check("its Don't Allow can be pressed", false, || why);
    }
    let said = answer(run, reading);
    run.check("declined, nothing is read", said.contains("declined"), || said.clone());

    // The history: the agent's and the person's, each as whose.
    if run.view().find("page.database").is_none() {
        let _ = run.drive().press("icon.database");
    }
    let _ = run.drive().press(&format!("database.connection.{SHOP}.console"));
    let _ = soon(run, |view| text(view, "database.console").as_deref() == Some("Shop"));
    let _ = run.drive().press("database.console.history");
    let whose = soon(run, |view| {
        let rows: Vec<String> = view
            .all("row")
            .into_iter()
            .filter(|it| it.id.starts_with("database.history.") && it.role == "row")
            .map(|it| it.text.clone())
            .collect();
        let agents = rows.iter().any(|it| it.contains("SELECT 7 AS id") && !it.starts_with("You"));
        let person = rows.iter().any(|it| it.starts_with("You · CREATE TABLE orders"));
        agents && person
    });
    let view = run.view();
    run.check("the history keeps the agent's statement as the agent's, the person's as theirs", whose, || {
        view.to_string()
    });
}
