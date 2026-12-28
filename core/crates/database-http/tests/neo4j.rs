//! Neo4j against a fake HTTP API: the transactional one, else the Query API.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database_http::neo4j::{Api, Neo4j};
use overterm_net::Net;
use serde_json::{Value, json};
use zeroize::Zeroizing;

fn rows(columns: &[&str], rows: Value) -> Reply {
    let data: Vec<Value> =
        rows.as_array().unwrap().iter().map(|row| json!({"row": row, "meta": []})).collect();
    Reply::json(
        200,
        json!({"results": [{"columns": columns, "data": data}], "errors": []}).to_string(),
    )
}

fn transactional(asked: &common::Asked) -> Reply {
    let body: Value = serde_json::from_str(&asked.body).unwrap_or_default();
    let statement = body["statements"][0]["statement"].as_str().unwrap_or_default().to_owned();
    if statement.starts_with("SHOW DATABASES") {
        return rows(&["name"], json!([["movies"], ["neo4j"], ["system"]]));
    }
    if statement.starts_with("CALL db.labels") {
        return rows(&["label"], json!([["Movie"], ["Person"]]));
    }
    if statement.starts_with("CALL db.relationshipTypes") {
        return rows(&["relationshipType"], json!([["ACTED_IN"]]));
    }
    if statement.starts_with("CALL db.schema.nodeTypeProperties") {
        return rows(
            &["nodeLabels", "propertyName", "propertyTypes", "mandatory"],
            json!([
                [["Movie"], "title", ["String"], true],
                [["Person", "Actor"], "born", ["Long"], false]
            ]),
        );
    }
    if statement.starts_with("CALL db.schema.relTypeProperties") {
        return rows(
            &["relType", "propertyName", "propertyTypes", "mandatory"],
            json!([[":`ACTED_IN`", "roles", ["StringArray"], false]]),
        );
    }
    if statement.starts_with("MATCH (x") {
        return Reply::json(200, json!({"results": [], "errors": [{"code": "Neo.ClientError.Statement.SyntaxError", "message": "Invalid input 'x'"}]}).to_string());
    }
    rows(&["n"], json!([[1], [2], [3]]))
}

#[test]
fn statements_go_to_the_transactional_api_with_basic_auth() {
    let fake = Fake::start(transactional);
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Neo4j);
    connection.user = "neo4j".into();
    connection.read_only = true;
    let driver = Neo4j::new(&net, connection, Some(Zeroizing::new("pw".into())), None).unwrap();
    block_on(driver.connect()).unwrap();
    let asked = fake.last();
    assert_eq!((asked.method.as_str(), asked.route()), ("POST", "/db/neo4j/tx/commit"));
    assert_eq!(asked.header("Authorization"), Some("Basic bmVvNGo6cHc="));
    assert_eq!(asked.header("access-mode"), Some("READ"));

    let result = block_on(driver.execute("MATCH (n) RETURN n;", 2)).unwrap();
    assert_eq!(result.columns, ["n"]);
    assert_eq!(result.rows, [vec![Some("1".into())], vec![Some("2".into())]]);
    assert!(result.truncated);
    let body: Value = serde_json::from_str(&fake.last().body).unwrap();
    assert_eq!(body["statements"][0]["statement"], "MATCH (n) RETURN n");
    assert_eq!(body["statements"][0]["resultDataContents"], json!(["row", "graph"]));

    let refused = block_on(driver.execute("CREATE (n:Movie)", 10)).unwrap_err();
    assert!(matches!(refused, DatabaseError::ReadOnly(_)), "{refused:?}");
    let error = block_on(driver.execute("MATCH (x RETURN x", 10)).unwrap_err();
    assert!(error.to_string().contains("Invalid input 'x'"), "{error}");

    let used = block_on(driver.execute(":use movies", 10)).unwrap();
    assert_eq!(used.message.as_deref(), Some("Using movies."));
    assert_eq!(driver.database(), "movies");
    assert_eq!(fake.last().route(), "/db/movies/tx/commit");

    assert_eq!(block_on(driver.schemas()).unwrap(), ["movies", "neo4j"]);
    let tables = block_on(driver.tables("movies")).unwrap();
    let names: Vec<&str> = tables.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["Movie", "Person", "[:ACTED_IN]"]);
    let columns = block_on(driver.columns("movies")).unwrap();
    let columns: Vec<(&str, &str, &str, bool)> = columns
        .iter()
        .map(|it| (it.table.as_str(), it.name.as_str(), it.kind.as_str(), it.nullable))
        .collect();
    assert_eq!(
        columns,
        [
            ("Movie", "title", "String", false),
            ("Person", "born", "Long", true),
            ("Actor", "born", "Long", true),
            ("[:ACTED_IN]", "roles", "StringArray", true),
        ]
    );
}

#[test]
fn without_the_transactional_api_the_query_api_answers() {
    let fake = Fake::start(|asked| {
        if asked.route().ends_with("/tx/commit") {
            return Reply::text(404, "");
        }
        Reply::json(
            200,
            json!({"data": {"fields": ["x"], "values": [[7]]}, "counters": {}}).to_string(),
        )
    });
    let net = Net::new().unwrap();
    let driver = Neo4j::new(&net, fake.connection(Kind::Neo4j), None, None).unwrap();
    let result = block_on(driver.execute("RETURN 7 AS x", 10)).unwrap();
    assert_eq!(
        (result.columns.clone(), result.rows.clone()),
        (vec!["x".to_owned()], vec![vec![Some("7".to_owned())]])
    );
    assert_eq!(driver.api(), Api::Query);
    let asked = fake.last();
    assert_eq!(asked.route(), "/db/neo4j/query/v2");
    let body: Value = serde_json::from_str(&asked.body).unwrap();
    assert_eq!(body["accessMode"], "Write");
    assert!(fake.last().header("Authorization").is_none(), "no user, no password");
}

#[test]
fn bolts_port_says_so() {
    let fake = Fake::start(|_| Reply::text(404, ""));
    let net = Net::new().unwrap();
    let driver = Neo4j::new(&net, fake.connection(Kind::Neo4j), None, None).unwrap();
    assert_eq!(
        block_on(driver.connect()).unwrap_err().to_string(),
        format!(
            "Neo4j has no HTTP API at 127.0.0.1:{} — its HTTP port (7474, 7473 with TLS), not Bolt's (7687)?",
            fake.port
        )
    );
}

/// The Server page over the transactional API: components, databases and
/// counts as the overview (no JMX: no store); transactions as sessions and
/// lock waits; labels and types counted; TERMINATE TRANSACTION, never the
/// page's own, never on a read-only connection.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    let page_fake = Fake::start(|asked| {
        let body: Value = serde_json::from_str(&asked.body).unwrap_or_default();
        let statement = body["statements"][0]["statement"].as_str().unwrap_or_default().to_owned();
        match statement.as_str() {
            s if s.starts_with("CALL dbms.components") => rows(
                &["name", "versions", "edition"],
                json!([["Neo4j Kernel", ["5.26.0"], "community"]]),
            ),
            s if s.starts_with("SHOW DATABASES") => rows(
                &["name", "currentStatus"],
                json!([["neo4j", "online"], ["system", "online"], ["old", "offline"]]),
            ),
            "MATCH (n) RETURN count(n) AS c" => rows(&["c"], json!([[171]])),
            "MATCH ()-[r]->() RETURN count(r) AS c" => rows(&["c"], json!([[253]])),
            "SHOW TRANSACTIONS YIELD *" => rows(
                &["transactionId", "currentQuery", "username", "database", "status", "elapsedTime"],
                json!([
                    ["neo4j-transaction-1", "MATCH (n) SET n.x = 1", "app", "neo4j", "Running", "PT3S"],
                    ["neo4j-transaction-2", "MATCH (n) SET n.x = 2", "app", "neo4j", "Blocked by: [neo4j-transaction-1]", "PT1S"],
                    ["neo4j-transaction-3", "SHOW TRANSACTIONS YIELD *", "neo4j", "neo4j", "Running", "PT0S"]
                ]),
            ),
            s if s.starts_with("CALL dbms.queryJmx") => Reply::json(
                200,
                json!({"results": [], "errors": [{"code": "Neo.ClientError.Procedure.ProcedureNotFound", "message": "no such procedure"}]}).to_string(),
            ),
            s if s.starts_with("CALL db.labels") => rows(&["label"], json!([["Movie"], ["Person"]])),
            s if s.starts_with("CALL db.relationshipTypes") => {
                rows(&["relationshipType"], json!([["ACTED_IN"]]))
            }
            "MATCH (n:Movie) RETURN count(n) AS c" => rows(&["c"], json!([[38]])),
            "MATCH (n:Person) RETURN count(n) AS c" => rows(&["c"], json!([[133]])),
            "MATCH ()-[r:ACTED_IN]->() RETURN count(r) AS c" => rows(&["c"], json!([[172]])),
            "TERMINATE TRANSACTION 'neo4j-transaction-1'" => rows(
                &["transactionId", "username", "message"],
                json!([["neo4j-transaction-1", "app", "Transaction terminated."]]),
            ),
            _ => rows(&["n"], json!([])),
        }
    });
    let net = Net::new().unwrap();
    let mut connection = page_fake.connection(Kind::Neo4j);
    connection.user = "neo4j".into();
    let password = || Some(Zeroizing::new("pw".into()));
    let driver = Neo4j::new(&net, connection.clone(), password(), None).unwrap();
    let page = driver.monitoring().expect("Neo4j has a page");
    assert_eq!(page.parts().len(), 5);
    assert_eq!(page.parts()[3], MonitorPart::Locks);

    let overview = block_on(page.overview()).unwrap();
    let facts: Vec<_> = overview
        .facts
        .iter()
        .map(|it| (it.title.as_str(), it.value.as_str(), it.detail.as_deref()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Neo4j Kernel", "5.26.0", Some("community edition")),
            ("Databases", "3", Some("2 online")),
            ("Nodes", "171", Some("in neo4j")),
            ("Relationships", "253", Some("in neo4j")),
            ("Transactions", "3", Some("open now, every database")),
        ]
    );

    let Monitored::Value(sessions) = block_on(page.activity()).unwrap() else { panic!() };
    assert_eq!(sessions[1].state.as_deref(), Some("Blocked"));
    assert!(sessions[2].is_own);
    let Monitored::Value(locks) = block_on(page.locks()).unwrap() else { panic!() };
    assert_eq!(
        (locks[0].waiting.as_str(), locks[0].blocking.as_str()),
        ("neo4j-transaction-2", "neo4j-transaction-1")
    );
    let Monitored::Value(slow) = block_on(page.slow_queries()).unwrap() else { panic!() };
    assert_eq!(slow.len(), 2, "the page's own left out");

    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    let counted: Vec<_> = sizes.tables.iter().map(|it| (it.name.as_str(), it.size())).collect();
    assert_eq!(
        counted,
        [
            ("[:ACTED_IN]", "172 relationships".to_string()),
            ("Person", "133 nodes".into()),
            ("Movie", "38 nodes".into())
        ]
    );
    assert!(sizes.notes[0].starts_with("Counts, not bytes"));

    assert_eq!(
        block_on(page.stop_session("neo4j-transaction-3", true)).unwrap_err().to_string(),
        "That is this page's own transaction."
    );
    block_on(page.stop_session("neo4j-transaction-1", true)).expect("terminated");

    connection.read_only = true;
    let reader = Neo4j::new(&net, connection, password(), None).unwrap();
    let before = page_fake.asked().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("neo4j-transaction-1", true));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(page_fake.asked().len(), before);
}
