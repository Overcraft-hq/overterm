//! Elasticsearch's/OpenSearch's and DynamoDB's Save, and the search engines'
//! users, against a fake HTTP server: a search engine's requests one by one,
//! a version conflict stopping the rest; DynamoDB's statements in one
//! ExecuteTransaction, at most 100; a read-only connection sending nothing.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::editing::EditStatement;
use overterm_database::monitoring::Monitored;
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::users::{DatabaseUser, UserStatement};
use overterm_database_http::dynamo::DynamoDb;
use overterm_database_http::search::Search;
use overterm_net::Net;
use serde_json::Value;

fn request(text: &str) -> EditStatement {
    let mut statement = EditStatement::new(text.into(), None);
    statement.terminator = "\n".into();
    statement
}

fn search_fake() -> Fake {
    Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        ("POST", "/orders/_update/2") => Reply::json(
            409,
            r#"{"error":{"type":"version_conflict_engine_exception","reason":"[2]: version conflict"},"status":409}"#,
        ),
        ("POST", "/orders/_update/gone") => Reply::json(
            404,
            r#"{"error":{"type":"document_missing_exception","reason":"[gone]: document missing"},"status":404}"#,
        ),
        ("POST" | "PUT" | "DELETE", _) if asked.route().starts_with("/orders/") => {
            Reply::json(200, r#"{"result":"updated"}"#)
        }
        ("GET", "/_security/user") => Reply::json(
            200,
            r#"{"elastic":{"roles":["superuser"],"metadata":{"_reserved":true},"enabled":true},"ann":{"roles":["reader"],"enabled":true}}"#,
        ),
        ("GET", "/_security/role") => Reply::json(
            200,
            r#"{"reader":{"cluster":["monitor"],"indices":[{"names":["orders"],"privileges":["read"]}]}}"#,
        ),
        ("GET", "/_plugins/_security/api/internalusers") => {
            Reply::json(403, r#"{"status":"FORBIDDEN","message":"no permissions for []"}"#)
        }
        ("PUT", "/_security/user/bad") => Reply::json(
            400,
            r#"{"error":{"type":"illegal_argument_exception","reason":"password is too short"},"status":400}"#,
        ),
        _ => Reply::json(200, "{}"),
    })
}

fn search(fake: &Fake, kind: Kind, read_only: bool) -> Search {
    let mut connection = fake.connection(kind);
    connection.read_only = read_only;
    Search::new(&Net::new().unwrap(), connection, None, None, None).unwrap()
}

#[test]
fn a_search_save_runs_one_by_one_and_a_conflict_stops_the_rest() {
    let fake = search_fake();
    let driver = search(&fake, Kind::Elasticsearch, false);
    let editing = driver.editing().expect("a search engine edits hits");
    block_on(editing.apply(vec![request("DELETE /orders/_doc/9?refresh=wait_for")]))
        .expect("a delete is a _doc write");
    let stopped = block_on(editing.apply(vec![
        request("POST /orders/_update/1?refresh=wait_for\n{\"doc\":{\"a\":1}}"),
        request("POST /orders/_update/2?if_seq_no=5&if_primary_term=1&refresh=wait_for\n{\"doc\":{\"a\":2}}"),
        request("POST /orders/_doc?refresh=wait_for\n{\"a\":3}"),
    ]))
    .unwrap_err();
    assert_eq!(
        stopped.to_string(),
        "POST /orders/_update/2: the document changed since it was read (a version conflict) — nothing after it ran."
    );
    let routes: Vec<String> = fake.asked().iter().map(|it| it.route().to_string()).collect();
    assert_eq!(routes, ["/orders/_doc/9", "/orders/_update/1", "/orders/_update/2"]);
    assert_eq!(fake.asked()[2].query("if_seq_no").as_deref(), Some("5"));

    let gone = block_on(editing.apply(vec![request("POST /orders/_update/gone\n{\"doc\":{}}")]))
        .unwrap_err();
    assert_eq!(
        gone.to_string(),
        "POST /orders/_update/gone: the document is gone — nothing after it ran."
    );
    let before = fake.asked().len();
    let refused = block_on(editing.apply(vec![request("GET /orders/_search")])).unwrap_err();
    assert_eq!(refused.to_string(), "Not a document's write: GET /orders/_search");
    assert_eq!(fake.asked().len(), before, "nothing sent once one isn't a write");

    let hits = QueryResult {
        columns: vec!["_index".into(), "_id".into(), "name".into()],
        types: vec![String::new(), String::new(), "string".into()],
        ..QueryResult::default()
    };
    let found = block_on(editing.editable_result("GET /orders/_search", &hits)).unwrap().unwrap();
    assert_eq!(found.unwrap().key.table.name, "orders");
    let note = block_on(editing.save_note());
    assert!(note.starts_with("One by one — Elasticsearch has no transactions"), "{note}");
}

#[test]
fn search_users_are_read_and_changed_request_by_request() {
    let fake = search_fake();
    let driver = search(&fake, Kind::Elasticsearch, false);
    let manage = driver.user_management().expect("a search engine has users");
    let Monitored::Value(users) = block_on(manage.users()).unwrap() else { panic!() };
    let names: Vec<&str> = users.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["ann", "elastic", "reader"]);
    let mut ann = DatabaseUser::new("ann");
    ann.member_of = vec!["reader".into()];
    let Monitored::Value(grants) = block_on(manage.grants(&ann)).unwrap() else { panic!() };
    assert_eq!(grants.len(), 3);
    let failed = block_on(manage.run(vec![
        UserStatement::new("DELETE /_security/user/old"),
        UserStatement::masked(
            "PUT /_security/user/bad\n{\"password\":\"hunter22\"}",
            "PUT /_security/user/bad\n{\"password\":\"••••••••\"}",
        ),
        UserStatement::new("DELETE /_security/user/never"),
    ]))
    .unwrap_err();
    assert!(failed.to_string().starts_with("PUT /_security/user/bad: "), "{failed}");
    assert!(!failed.to_string().contains("hunter22"));
    assert_eq!(fake.asked().last().unwrap().route(), "/_security/user/bad");
    assert!(block_on(manage.statements()).form().superuser.is_none());

    let open = search(&fake, Kind::Opensearch, false);
    let Monitored::Unavailable(gap) = block_on(open.user_management().unwrap().users()).unwrap()
    else {
        panic!()
    };
    assert!(gap.reason.contains("may not read the users"), "{gap:?}");
}

#[test]
fn a_read_only_search_or_dynamo_sends_no_write() {
    let fake = search_fake();
    let driver = search(&fake, Kind::Elasticsearch, true);
    let write = vec![request("POST /orders/_doc\n{}")];
    assert_eq!(
        block_on(driver.editing().unwrap().apply(write.clone())),
        Err(DatabaseError::ReadOnly("a write".into()))
    );
    assert_eq!(
        block_on(
            driver
                .user_management()
                .unwrap()
                .run(vec![UserStatement::new("DELETE /_security/user/a")])
        ),
        Err(DatabaseError::ReadOnly("a user change".into()))
    );
    let mut connection = fake.connection(Kind::Dynamodb);
    connection.read_only = true;
    let dynamo = DynamoDb::new(&Net::new().unwrap(), connection, None, None, None).unwrap();
    assert!(dynamo.user_management().is_none());
    assert_eq!(
        block_on(
            dynamo.editing().unwrap().apply(vec![EditStatement::new(
                "DELETE FROM \"t\" WHERE \"pk\" = 'a'".into(),
                None
            )])
        ),
        Err(DatabaseError::ReadOnly("a write".into()))
    );
    assert!(fake.asked().is_empty());
}

fn dynamo_fake() -> Fake {
    Fake::start(|asked| {
        let target = asked.header("X-Amz-Target").unwrap_or_default();
        if target.ends_with("DescribeTable") {
            return Reply::json(
                200,
                r#"{"Table":{"TableName":"orders","KeySchema":[{"AttributeName":"pk","KeyType":"HASH"}],"AttributeDefinitions":[{"AttributeName":"pk","AttributeType":"S"}]}}"#,
            );
        }
        if asked.body.contains("'taken'") {
            return Reply::json(
                400,
                r#"{"__type":"com.amazonaws.dynamodb.v20120810#TransactionCanceledException","message":"Transaction cancelled, please refer cancellation reasons for specific reasons [ConditionalCheckFailed]"}"#,
            );
        }
        Reply::json(200, "{}")
    })
}

fn dynamo(fake: &Fake) -> DynamoDb {
    DynamoDb::new(&Net::new().unwrap(), fake.connection(Kind::Dynamodb), None, None, None).unwrap()
}

#[test]
fn a_dynamo_save_is_one_transaction() {
    let fake = dynamo_fake();
    let driver = dynamo(&fake);
    let editing = driver.editing().expect("DynamoDB edits items");
    block_on(editing.apply(vec![
        EditStatement::new("DELETE FROM \"orders\" WHERE \"pk\" = 'a'".into(), None),
        EditStatement::new("INSERT INTO \"orders\" VALUE {'pk': 'b'}".into(), None),
    ]))
    .expect("saved");
    let asked = fake.last();
    assert_eq!(asked.header("X-Amz-Target"), Some("DynamoDB_20120810.ExecuteTransaction"));
    let body: Value = serde_json::from_str(&asked.body).unwrap();
    assert_eq!(
        body["TransactStatements"],
        serde_json::json!([
            {"Statement": "DELETE FROM \"orders\" WHERE \"pk\" = 'a'"},
            {"Statement": "INSERT INTO \"orders\" VALUE {'pk': 'b'}"}
        ])
    );
    let cancelled = block_on(editing.apply(vec![EditStatement::new(
        "INSERT INTO \"orders\" VALUE {'pk': 'taken'}".into(),
        None,
    )]))
    .unwrap_err();
    assert!(
        cancelled.to_string().ends_with("a new item's key is taken: nothing was kept."),
        "{cancelled}"
    );
    let before = fake.asked().len();
    let many: Vec<EditStatement> = (0..101)
        .map(|it| EditStatement::new(format!("DELETE FROM \"orders\" WHERE \"pk\" = '{it}'"), None))
        .collect();
    let refused = block_on(editing.apply(many)).unwrap_err();
    assert!(refused.to_string().starts_with("DynamoDB's transaction takes 100 statements at most"));
    assert_eq!(fake.asked().len(), before);

    let read = QueryResult {
        columns: vec!["pk".into(), "n".into()],
        types: vec!["S".into(), "N".into()],
        ..QueryResult::default()
    };
    let found =
        block_on(editing.editable_result("SELECT * FROM \"orders\"", &read)).unwrap().unwrap();
    assert_eq!(found.unwrap().key.columns, ["pk"]);
    let index = block_on(editing.editable_result("SELECT * FROM \"orders\".\"byN\"", &read))
        .unwrap()
        .unwrap();
    assert!(index.is_err());
    let not_select =
        block_on(editing.editable_result("DELETE FROM orders", &read)).unwrap().unwrap();
    assert!(not_select.is_err());
}
