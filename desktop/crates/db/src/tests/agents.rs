//! The database tools for agents over the page's own hub: a SQLite file in
//! the test's folder, opened on the interface's thread as the page opens it,
//! each call made from a thread of its own as the bridge makes them.

use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use overterm_bridge::{Reply, Request, Trial};
use overterm_database::connection::AgentAccess;
use serde_json::{Value, json};

use super::{Stage, sqlite};
use crate::agents::{AgentWishes, ForAgents, feature};

/// Each question's title, and the name it wanted typed.
type Asked = Arc<Mutex<Vec<(String, Option<String>)>>>;

struct Bench {
    trial: Arc<Trial>,
    asked: Asked,
}

fn bench(stage: &mut Stage, wishes: AgentWishes, yes: bool) -> Bench {
    let hub = stage.hub.clone();
    let databases = stage.cx.update(|_, cx| ForAgents::new(&hub, cx));
    let asked: Asked = Arc::default();
    let questions = asked.clone();
    let person = move |request: &Request| {
        let question = &request.question;
        questions.lock().unwrap().push((question.title.clone(), question.typed_name.clone()));
        if yes { Reply::Yes(question.typed_name.clone().unwrap_or_default()) } else { Reply::No }
    };
    let trial = Trial::new(vec![feature(databases, move || wishes)], person).unwrap();
    Bench { trial: Arc::new(trial), asked }
}

/// A call from a thread of its own, the interface's thread pumped meanwhile.
fn call(
    stage: &mut Stage,
    bench: &Bench,
    tool: &'static str,
    arguments: Value,
) -> Result<String, String> {
    let said = Arc::new(Mutex::new(None));
    let (trial, kept) = (bench.trial.clone(), said.clone());
    std::thread::spawn(move || *kept.lock().unwrap() = Some(trial.call(tool, arguments)));
    stage.until(tool, |_| said.lock().unwrap().is_some());
    said.lock().unwrap().take().unwrap()
}

fn on(writes: bool) -> AgentWishes {
    AgentWishes { is_on: true, writes, writes_on_production: false }
}

#[test]
fn the_tools_are_described_as_swifts_are() {
    let feature = feature(
        ForAgents::over(Vec::new(), futures::channel::mpsc::unbounded().0),
        AgentWishes::default,
    );
    let swift = overterm_answers::load("bridge", "tools");
    for tool in feature.tools() {
        let described = tool.described();
        let name = described["name"].as_str().unwrap();
        let case = swift.cases().iter().find(|it| it.input["tool"] == name).expect(name);
        assert_eq!(described, case.answer, "{name}");
    }
}

#[gpui::test]
fn an_agent_reads_a_schema_and_rows_its_secrets_masked(cx: &mut TestAppContext) {
    let mut closed = sqlite("2", "Vault", "vault.db");
    closed.agent_access = Some(AgentAccess::Off);
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db"), closed], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE users (id INTEGER, password_hash TEXT); INSERT INTO users VALUES (1, 'bcrypt-made-up');");
    stage.ran(&console);
    let bench = bench(&mut stage, on(false), false);
    let listed = call(&mut stage, &bench, "db_connections", json!({})).unwrap();
    assert_eq!(listed, "- Shop: SQLite");
    let refused =
        call(&mut stage, &bench, "db_schema", json!({"connection": "vault"})).unwrap_err();
    assert!(refused.contains("closed to agents"), "{refused}");
    let schema = call(&mut stage, &bench, "db_schema", json!({})).unwrap();
    assert!(schema.contains("table users(id INTEGER, password_hash TEXT)"), "{schema}");
    let rows = call(&mut stage, &bench, "db_query", json!({"sql": "SELECT * FROM users"})).unwrap();
    assert!(rows.contains("| 1 |"), "{rows}");
    assert!(!rows.contains("bcrypt-made-up"), "masked by its name: {rows}");
    let two =
        call(&mut stage, &bench, "db_query", json!({"sql": "SELECT 1; SELECT 2"})).unwrap_err();
    assert!(two.contains("One statement at a time"), "{two}");
    let write =
        call(&mut stage, &bench, "db_query", json!({"sql": "DELETE FROM users"})).unwrap_err();
    assert!(write.contains("Agents only read here"), "{write}");
    assert!(bench.asked.lock().unwrap().is_empty(), "nothing asked while agents only read");
    // What an agent ran and was refused is in the history, its as an agent's.
    let kept = stage.cx.update(|_, cx| stage_history(&stage.hub, cx));
    assert!(kept.iter().any(|(sql, refused)| sql == "DELETE FROM users" && *refused), "{kept:?}");
}

fn stage_history(hub: &gpui::Entity<crate::Databases>, cx: &gpui::App) -> Vec<(String, bool)> {
    hub.read(cx)
        .kept
        .history
        .iter()
        .filter(|it| it.agent.is_some())
        .map(|it| (it.sql.clone(), it.refused == Some(true)))
        .collect()
}

#[gpui::test]
fn a_write_is_asked_and_on_production_refused(cx: &mut TestAppContext) {
    let mut prod = sqlite("2", "Prod", "prod.db");
    prod.is_production = true;
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db"), prod], cx);
    let console = stage.console("1");
    stage.run(&console, "CREATE TABLE t (x INTEGER);");
    stage.ran(&console);
    let bench = bench(&mut stage, on(true), true);
    let done = call(
        &mut stage,
        &bench,
        "db_query",
        json!({"connection": "Shop", "sql": "INSERT INTO t VALUES (7)"}),
    )
    .unwrap();
    assert!(done.contains("1 row affected"), "{done}");
    let asked = bench.asked.lock().unwrap().clone();
    assert_eq!(asked, [("An agent wants to run this on “Shop”".to_owned(), None)]);
    let refused = call(
        &mut stage,
        &bench,
        "db_query",
        json!({"connection": "Prod", "sql": "CREATE TABLE u (x)"}),
    )
    .unwrap_err();
    assert!(refused.contains("marked production"), "{refused}");
}

#[gpui::test]
fn the_server_page_is_read_as_text(cx: &mut TestAppContext) {
    let mut asking = sqlite("2", "Careful", "careful.db");
    asking.agent_access = Some(AgentAccess::Ask);
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db"), asking], cx);
    let bench = bench(&mut stage, on(false), false);
    let server = call(&mut stage, &bench, "db_server", json!({"connection": "Shop"})).unwrap();
    assert!(server.starts_with("Shop (SQLite)\n|  | value | detail |"), "{server}");
    let activity = call(&mut stage, &bench, "db_activity", json!({"connection": "Shop"})).unwrap();
    assert_eq!(activity, "SQLite has no sessions to list.");
    let locks = call(&mut stage, &bench, "db_locks", json!({"connection": "Shop"})).unwrap();
    assert_eq!(locks, "SQLite doesn't say who waits on whom.");
    assert!(bench.asked.lock().unwrap().is_empty());
    let declined =
        call(&mut stage, &bench, "db_server", json!({"connection": "Careful"})).unwrap_err();
    assert_eq!(declined, "The user declined.");
    let asked = bench.asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        [("An agent wants to read its server (db_server) on “Careful”".into(), None)]
    );
}

#[gpui::test]
fn a_bucket_is_listed_and_a_file_read(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _) = super::storage::standin(&runtime);
    let mut stage = super::storage::stage_with_secret(
        vec![super::storage::files(port), sqlite("2", "Shop", "shop.db")],
        cx,
    );
    let bench = bench(&mut stage, on(false), false);
    let listed = call(&mut stage, &bench, "storage_connections", json!({})).unwrap();
    assert_eq!(listed, "- Files: S3-Compatible Storage");
    let databases = call(&mut stage, &bench, "db_connections", json!({})).unwrap();
    assert_eq!(databases, "- Shop: SQLite", "storage isn't a database");
    let buckets = call(&mut stage, &bench, "storage_list", json!({})).unwrap();
    assert_eq!(buckets, "Buckets:\n- logs");
    let top = call(&mut stage, &bench, "storage_list", json!({"bucket": "logs"})).unwrap();
    assert_eq!(top, "logs/\n- 2026/");
    let folder =
        call(&mut stage, &bench, "storage_list", json!({"bucket": "logs", "prefix": "2026"}))
            .unwrap();
    assert_eq!(folder, "logs/2026/\n- 2026/a.json  13 bytes");
    let file =
        call(&mut stage, &bench, "storage_read", json!({"bucket": "logs", "key": "2026/a.json"}))
            .unwrap();
    assert_eq!(file, "s3://logs/2026/a.json — 13 bytes, application/json\n\n{\"b\":1,\"a\":2}");
    let unnamed = call(&mut stage, &bench, "storage_read", json!({"key": "a"})).unwrap_err();
    assert!(unnamed.contains("needs “bucket” and “key”"), "{unnamed}");
}

#[test]
fn a_files_text_is_cut_and_binary_refused() {
    let head = "s3://b/k — 1 KB".to_owned();
    assert_eq!(
        crate::agents::file_text(head.clone(), b"a\0b", false, 100),
        format!("{head}\nNot text — nothing to show.")
    );
    let cut = crate::agents::file_text(head.clone(), "abcdé".as_bytes().split_at(5).0, true, 5);
    assert_eq!(cut, format!("{head}\n\na\n… (the first 5 bytes; max_bytes for more)"));
}
