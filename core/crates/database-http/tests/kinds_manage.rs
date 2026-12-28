//! Neo4j's nodes edited and its users, InfluxDB's and RabbitMQ's users,
//! against fake HTTP APIs: a node query's rows, a Save in one explicit
//! transaction (committed, or rolled back on a wrong count), user statements
//! sent once with their ids looked up, a refusal said as a gap, and a
//! read-only connection sending nothing.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::editing::{EditStatement, PendingEdits};
use overterm_database::monitoring::Monitored;
use overterm_database::result::DatabaseError;
use overterm_database::users::{DatabaseUser, UserStatement};
use overterm_database_http::influx::InfluxDb;
use overterm_database_http::neo4j::Neo4j;
use overterm_database_http::rabbit::RabbitMq;
use overterm_net::Net;
use serde_json::{Value, json};
use zeroize::Zeroizing;

fn statements(asked: &common::Asked) -> Vec<String> {
    let body: Value = serde_json::from_str(&asked.body).unwrap_or_default();
    body["statements"]
        .as_array()
        .map(|it| it.iter().filter_map(|s| s["statement"].as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

fn neo4j_fake() -> Fake {
    Fake::start(|asked| {
        let sent = statements(asked);
        let first = sent.first().cloned().unwrap_or_default();
        match (asked.method.as_str(), asked.route()) {
            ("POST", "/db/neo4j/tx/commit" | "/db/system/tx/commit") => {
                if first.starts_with("MATCH (n:Person) RETURN n") {
                    return Reply::json(
                        200,
                        json!({"results": [{"columns": ["n"], "data": [
                            {"row": [{"name": "Ann", "age": 41, "born": "1984"}], "meta": [{"elementId": "4:x:1", "type": "node"}]},
                            {"row": [{"name": "Bob"}], "meta": [{"elementId": "4:x:2", "type": "node"}]}
                        ]}], "errors": []})
                        .to_string(),
                    );
                }
                if first.starts_with("CALL db.schema.nodeTypeProperties") {
                    return Reply::json(
                        200,
                        json!({"results": [{"columns": ["nodeLabels", "propertyName", "propertyTypes"], "data": [
                            {"row": [["Person"], "name", ["String"]], "meta": []},
                            {"row": [["Person"], "age", ["Long"]], "meta": []},
                            {"row": [["Person"], "born", ["Date"]], "meta": []}
                        ]}], "errors": []})
                        .to_string(),
                    );
                }
                if first.starts_with("CALL dbms.components") {
                    return Reply::json(
                        200,
                        json!({"results": [{"columns": ["name", "versions", "edition"], "data": [{"row": ["Neo4j Kernel", ["5.26.0"], "community"]}]}], "errors": []}).to_string(),
                    );
                }
                if first == "SHOW USERS" {
                    return Reply::json(
                        200,
                        json!({"results": [{"columns": ["user", "passwordChangeRequired"], "data": [{"row": ["neo4j", false]}, {"row": ["ann", true]}]}], "errors": []}).to_string(),
                    );
                }
                Reply::json(
                    200,
                    json!({"results": [{"columns": [], "data": []}], "errors": []}).to_string(),
                )
            }
            ("POST", "/db/neo4j/tx") => {
                let counts: Vec<Value> = sent
                    .iter()
                    .map(|it| {
                        let found = if it.contains("'4:x:9'") { 0 } else { 1 };
                        json!({"columns": ["count(n)"], "data": [{"row": [found]}]})
                    })
                    .collect();
                Reply::json(
                    201,
                    json!({"commit": "http://127.0.0.1/db/neo4j/tx/7/commit", "results": counts, "errors": []}).to_string(),
                )
            }
            ("POST", "/db/neo4j/tx/7/commit") | ("DELETE", "/db/neo4j/tx/7") => {
                Reply::json(200, json!({"results": [], "errors": []}).to_string())
            }
            _ => Reply::json(404, "{}"),
        }
    })
}

fn neo4j(fake: &Fake, read_only: bool) -> Neo4j {
    let mut connection = fake.connection(Kind::Neo4j);
    connection.user = "neo4j".into();
    connection.read_only = read_only;
    Neo4j::new(&Net::new().unwrap(), connection, Some(Zeroizing::new("pw".into())), None).unwrap()
}

fn node(sql: &str) -> EditStatement {
    EditStatement::new(sql.into(), None)
}

#[test]
fn neo4j_nodes_are_rows_and_a_save_is_one_transaction() {
    let fake = neo4j_fake();
    let driver = neo4j(&fake, false);
    let statement = "MATCH (n:Person) RETURN n";
    let result = block_on(driver.execute(statement, 100)).unwrap();
    assert_eq!(result.columns, ["elementId(n)", "age", "born", "name"]);
    assert_eq!(
        result.rows[0],
        [Some("4:x:1".into()), Some("41".into()), Some("1984".into()), Some("Ann".into())]
    );
    let editing = driver.editing().expect("Neo4j edits nodes");
    let editable = block_on(editing.editable_result(statement, &result)).unwrap().unwrap().unwrap();
    assert!(!editable.is_editable(0) && editable.is_editable(1) && !editable.is_editable(2));
    let mut edits = PendingEdits::default();
    edits.set(0, 1, overterm_database::dialect::CellValue::Text("42".into()), Some("41"));
    let made = block_on(editing.edit_statements(&edits, &result.rows, &editable)).unwrap().unwrap();
    assert_eq!(
        made[0].sql,
        "MATCH (n) WHERE elementId(n) = '4:x:1' SET n.age = 42 RETURN count(n)"
    );
    let refused = block_on(editing.editable_result("MATCH (n) RETURN n", &result)).unwrap();
    assert!(matches!(refused, Some(Err(_))));

    block_on(editing.apply(made)).expect("saved");
    let wrong = block_on(editing.apply(vec![
        node("MATCH (n) WHERE elementId(n) = '4:x:1' DETACH DELETE n RETURN count(n)"),
        node("MATCH (n) WHERE elementId(n) = '4:x:9' DETACH DELETE n RETURN count(n)"),
    ]))
    .unwrap_err();
    assert!(wrong.to_string().starts_with("Statement 2 changed 0 rows, not 1"), "{wrong}");
    let calls: Vec<String> = fake
        .asked()
        .iter()
        .filter(|it| it.route().contains("/tx/7") || it.route() == "/db/neo4j/tx")
        .map(|it| format!("{} {}", it.method, it.route()))
        .collect();
    assert_eq!(
        calls,
        [
            "POST /db/neo4j/tx",
            "POST /db/neo4j/tx/7/commit",
            "POST /db/neo4j/tx",
            "DELETE /db/neo4j/tx/7"
        ]
    );
}

#[test]
fn neo4j_users_are_listed_and_community_has_no_grants() {
    let fake = neo4j_fake();
    let driver = neo4j(&fake, false);
    let manage = driver.user_management().expect("Neo4j has users");
    let Monitored::Value(users) = block_on(manage.users()).unwrap() else { panic!() };
    assert_eq!(users.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["neo4j", "ann"]);
    assert_eq!(users[1].attributes, ["must change password"]);
    assert!(matches!(block_on(manage.grants(&users[0])).unwrap(), Monitored::Unavailable(_)));
    assert!(!block_on(manage.statements()).form().login, "Community: no roles");
    block_on(manage.run(vec![UserStatement::new("DROP USER ann")])).expect("ran");
    assert_eq!(statements(&fake.last()), ["DROP USER ann"]);
    assert_eq!(fake.last().route(), "/db/system/tx/commit");

    let read_only = neo4j(&fake, true);
    let before = fake.asked().len();
    assert_eq!(
        block_on(read_only.editing().unwrap().apply(vec![node("CREATE (n:X) RETURN count(n)")])),
        Err(DatabaseError::ReadOnly("saving the edits".into()))
    );
    assert_eq!(
        block_on(
            read_only.user_management().unwrap().run(vec![UserStatement::new("DROP USER ann")])
        ),
        Err(DatabaseError::ReadOnly("changing users".into()))
    );
    assert_eq!(fake.asked().len(), before);
}

#[test]
fn influx_two_looks_up_the_ids_its_requests_name() {
    let fake = Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        ("GET", "/api/v2/users") => match asked.query("name").as_deref() {
            Some("ann") => Reply::json(200, r#"{"users":[{"id":"u1","name":"ann"}]}"#),
            Some(_) => Reply::json(404, r#"{"code":"not found","message":"user not found"}"#),
            None => Reply::json(
                200,
                r#"{"users":[{"id":"u1","name":"ann"},{"id":"u2","name":"bob","status":"inactive"}]}"#,
            ),
        },
        ("GET", "/api/v2/orgs") => Reply::json(200, r#"{"orgs":[{"id":"o1","name":"acme"}]}"#),
        ("POST", _) => Reply::json(201, "{}"),
        _ => Reply::json(404, r#"{"message":"no"}"#),
    });
    let mut connection = fake.connection(Kind::Influxdb);
    connection.location = "2".into();
    connection.project = "acme".into();
    let driver =
        InfluxDb::new(&Net::new().unwrap(), connection, Some(Zeroizing::new("tok".into())), None)
            .unwrap();
    let manage = driver.user_management().expect("InfluxDB has users");
    let Monitored::Value(users) = block_on(manage.users()).unwrap() else { panic!() };
    assert_eq!(users.len(), 2);
    assert_eq!(users[1].attributes, ["inactive"]);
    block_on(
        manage.run(vec![UserStatement::new(
            "POST /api/v2/orgs/{org}/members {\"id\":\"{user:ann}\"}",
        )]),
    )
    .expect("ran");
    let last = fake.last();
    assert_eq!((last.route(), last.body.as_str()), ("/api/v2/orgs/o1/members", "{\"id\":\"u1\"}"));
    let exists = block_on(manage.run(vec![UserStatement::new(
        "NEW POST /api/v2/users {\"name\":\"ann\",\"status\":\"active\"}",
    )]))
    .unwrap_err();
    assert_eq!(exists.to_string(), "There is already such a user — nothing was changed.");
    let gone = block_on(manage.run(vec![UserStatement::new("DELETE /api/v2/users/{user:zed}")]))
        .unwrap_err();
    assert_eq!(gone.to_string(), "There's no user zed.");
}

#[test]
fn influx_one_says_a_missing_admin_and_reads_grants() {
    let fake = Fake::start(|asked| {
        let q =
            asked.query("q").or_else(|| common::form_value(&asked.body, "q")).unwrap_or_default();
        if q == "SHOW USERS" {
            return Reply::json(
                200,
                r#"{"results":[{"statement_id":0,"error":"error authorizing query: ann not authorized to execute statement 'SHOW USERS', requires admin privilege"}]}"#,
            );
        }
        if q.starts_with("SHOW GRANTS FOR") {
            return Reply::json(
                200,
                r#"{"results":[{"statement_id":0,"series":[{"columns":["database","privilege"],"values":[["shop","READ"],["logs","NO PRIVILEGES"]]}]}]}"#,
            );
        }
        Reply::json(200, r#"{"results":[{"statement_id":0}]}"#)
    });
    let mut connection = fake.connection(Kind::Influxdb);
    connection.location = "1".into();
    connection.user = "ann".into();
    let driver = InfluxDb::new(
        &Net::new().unwrap(),
        connection.clone(),
        Some(Zeroizing::new("pw".into())),
        None,
    )
    .unwrap();
    let manage = driver.user_management().unwrap();
    let Monitored::Unavailable(gap) = block_on(manage.users()).unwrap() else { panic!() };
    assert_eq!(gap.fix.as_deref(), Some("GRANT ALL PRIVILEGES TO \"ann\""));
    let Monitored::Value(grants) = block_on(manage.grants(&DatabaseUser::new("bob"))).unwrap()
    else {
        panic!()
    };
    assert_eq!(grants.len(), 1);
    block_on(manage.run(vec![UserStatement::new("DROP USER \"bob\"")])).expect("ran");
    assert_eq!(fake.last().method, "POST");

    connection.read_only = true;
    let read_only = InfluxDb::new(&Net::new().unwrap(), connection, None, None).unwrap();
    let before = fake.asked().len();
    assert_eq!(
        block_on(
            read_only.user_management().unwrap().run(vec![UserStatement::new("DROP USER \"bob\"")])
        ),
        Err(DatabaseError::ReadOnly("changing users".into()))
    );
    assert_eq!(fake.asked().len(), before);
}

#[test]
fn rabbit_users_need_an_administrator_and_a_new_one_replaces_none() {
    let fake = Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        ("GET", "/api/users") => {
            Reply::json(401, r#"{"error":"not_authorised","reason":"Not administrator user"}"#)
        }
        ("GET", "/api/users/ann") => Reply::json(200, r#"{"name":"ann","tags":[]}"#),
        ("GET", "/api/users/bob") => {
            Reply::json(404, r#"{"error":"Object Not Found","reason":"Not Found"}"#)
        }
        ("GET", "/api/users/ann/permissions") => {
            Reply::json(200, r#"[{"vhost":"/","configure":".*","write":".*","read":".*"}]"#)
        }
        ("GET", "/api/users/ann/topic-permissions") => Reply::json(500, "{}"),
        ("PUT", _) => Reply::json(201, ""),
        _ => Reply::json(404, "{}"),
    });
    let mut connection = fake.connection(Kind::Rabbitmq);
    connection.user = "ops".into();
    let driver = RabbitMq::new(
        &Net::new().unwrap(),
        connection.clone(),
        Some(Zeroizing::new("pw".into())),
        None,
    )
    .unwrap();
    let manage = driver.user_management().expect("RabbitMQ has users");
    let users = block_on(manage.users());
    // 401 is said by the request itself; only a 403 or not_authorised is a gap.
    match users {
        Ok(Monitored::Unavailable(gap)) => {
            assert_eq!(gap.fix.as_deref(), Some("rabbitmqctl set_user_tags ops administrator"))
        }
        Err(error) => assert!(error.to_string().contains("refused"), "{error}"),
        other => panic!("{other:?}"),
    }
    let Monitored::Value(grants) = block_on(manage.grants(&DatabaseUser::new("ann"))).unwrap()
    else {
        panic!()
    };
    assert_eq!(grants[0].privileges, ["configure .*", "write .*", "read .*"]);
    let exists =
        block_on(manage.run(vec![UserStatement::new("NEW PUT /api/users/ann {\"tags\":\"\"}")]))
            .unwrap_err();
    assert_eq!(exists.to_string(), "There is already one at /api/users/ann — nothing was changed.");
    block_on(manage.run(vec![UserStatement::new("NEW PUT /api/users/bob {\"tags\":\"\"}")]))
        .expect("made");
    assert_eq!((fake.last().method.as_str(), fake.last().route()), ("PUT", "/api/users/bob"));

    connection.read_only = true;
    let read_only = RabbitMq::new(&Net::new().unwrap(), connection, None, None).unwrap();
    let before = fake.asked().len();
    assert_eq!(
        block_on(
            read_only
                .user_management()
                .unwrap()
                .run(vec![UserStatement::new("DELETE /api/users/bob")])
        ),
        Err(DatabaseError::ReadOnly("changing users".into()))
    );
    assert_eq!(fake.asked().len(), before);
}
