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
