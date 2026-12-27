//! DynamoDB against a fake JSON API, as DynamoDB Local answers.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::console::dynamo;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database_http::dynamo::DynamoDb;
use overterm_net::Net;
use serde_json::Value;
use zeroize::Zeroizing;

const TABLE: &str = r#"{"Table":{"TableName":"orders","KeySchema":[{"AttributeName":"pk","KeyType":"HASH"},{"AttributeName":"sk","KeyType":"RANGE"}],"AttributeDefinitions":[{"AttributeName":"pk","AttributeType":"S"},{"AttributeName":"sk","AttributeType":"N"}]}}"#;

fn fake() -> Fake {
    Fake::start(|asked| {
        let body: Value = serde_json::from_str(&asked.body).unwrap_or_default();
        match asked.header("X-Amz-Target").unwrap_or_default() {
            "DynamoDB_20120810.ListTables"
                if body.get("ExclusiveStartTableName").is_none() && body["Limit"] == 100 =>
            {
                Reply::json(200, r#"{"TableNames":["orders"],"LastEvaluatedTableName":"orders"}"#)
            }
            "DynamoDB_20120810.ListTables" if body["Limit"] == 100 => {
                Reply::json(200, r#"{"TableNames":["users"]}"#)
            }
            "DynamoDB_20120810.ListTables" => Reply::json(200, r#"{"TableNames":["orders"]}"#),
            "DynamoDB_20120810.DescribeTable" if body["TableName"] == "orders" => {
                Reply::json(200, TABLE)
            }
            "DynamoDB_20120810.DescribeTable" => Reply::json(
                400,
                r#"{"__type":"com.amazonaws.dynamodb.v20120810#AccessDeniedException","message":"not allowed"}"#,
            ),
            "DynamoDB_20120810.ExecuteStatement"
                if body["Statement"].as_str().unwrap_or("").contains("nowhere") =>
            {
                Reply::json(
                    400,
                    r#"{"__type":"com.amazonaws.dynamodb.v20120810#ResourceNotFoundException","message":"Requested resource not found"}"#,
                )
            }
            "DynamoDB_20120810.ExecuteStatement"
                if body.get("NextToken").is_none() && body.get("Limit").is_some() =>
            {
                Reply::json(
                    200,
                    r#"{"Items":[{"note":{"S":"first"},"sk":{"N":"1"},"pk":{"S":"a"}}],"NextToken":"t1"}"#,
                )
            }
            "DynamoDB_20120810.ExecuteStatement" if body.get("Limit").is_some() => {
                Reply::json(200, r#"{"Items":[{"sk":{"N":"2"},"pk":{"S":"b"}}]}"#)
            }
            "DynamoDB_20120810.ExecuteStatement" => Reply::json(200, "{}"),
            _ => Reply::json(400, r#"{"__type":"UnknownOperationException"}"#),
        }
    })
}

#[test]
fn partiql_goes_through_execute_statement_signed_and_paged() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Dynamodb);
    connection.location = "eu-west-1".into();
    let driver = DynamoDb::new(&net, connection, None, None, None).unwrap();
    block_on(driver.connect()).unwrap();
    let asked = fake.last();
    let authorization = asked.header("Authorization").unwrap();
    assert!(
        authorization.starts_with("AWS4-HMAC-SHA256 Credential=overterm/"),
        "DynamoDB Local's placeholder: {authorization}"
    );
    assert!(authorization.contains("/eu-west-1/dynamodb/aws4_request"));
    assert!(authorization.contains("x-amz-target"), "the target is signed: {authorization}");
    assert_eq!(asked.header("Content-Type"), Some("application/x-amz-json-1.0"));

    let result = block_on(driver.execute("SELECT * FROM \"orders\";", 10)).unwrap();
    assert_eq!(result.columns, ["pk", "sk", "note"], "the keys first");
    assert_eq!(
        result.rows,
        [
            vec![Some("a".into()), Some("1".into()), Some("first".into())],
            vec![Some("b".into()), Some("2".into()), None],
        ]
    );
    assert!(!result.truncated);
    let statements: Vec<Value> = fake
        .asked()
        .iter()
        .filter(|it| it.header("X-Amz-Target") == Some("DynamoDB_20120810.ExecuteStatement"))
        .map(|it| serde_json::from_str(&it.body).unwrap())
        .collect();
    assert_eq!(statements.len(), 2, "two pages");
    assert_eq!(
        (statements[0]["Statement"].as_str(), statements[0]["Limit"].as_i64()),
        (Some("SELECT * FROM \"orders\""), Some(100))
    );
    assert_eq!(statements[1]["NextToken"], "t1");

    let missing = block_on(driver.execute("SELECT * FROM nowhere", 10)).unwrap_err();
    let body = br#"{"__type":"com.amazonaws.dynamodb.v20120810#ResourceNotFoundException","message":"Requested resource not found"}"#;
    let (kind, message) = dynamo::error_type(body).unwrap();
    assert_eq!(
        missing.to_string(),
        dynamo::explain(&kind, &message),
        "DynamoDB's error said as the console says it"
    );
    let written =
        block_on(driver.execute("UPDATE orders SET note = 'x' WHERE pk = 'a'", 10)).unwrap();
    assert_eq!(written.message.as_deref(), Some("Done"));

    assert_eq!(block_on(driver.schemas()).unwrap(), ["eu-west-1"]);
    let tables = block_on(driver.tables("eu-west-1")).unwrap();
    assert_eq!(tables.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["orders", "users"]);
    let columns = block_on(driver.columns("eu-west-1")).unwrap();
    assert!(
        columns.iter().all(|it| it.table == "orders"),
        "one table refused leaves the other: {columns:?}"
    );
    assert!(!columns.is_empty());
}

#[test]
fn keys_are_needed_for_aws_and_a_read_only_connection_only_selects() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Dynamodb);
    connection.read_only = true;
    let driver = DynamoDb::new(&net, connection.clone(), None, None, None).unwrap();
    let error = block_on(driver.execute("DELETE FROM orders WHERE pk = 'a'", 10)).unwrap_err();
    assert!(matches!(error, DatabaseError::ReadOnly(_)), "{error:?}");
    assert!(fake.asked().is_empty());

    let aws = DynamoDb::new(
        &net,
        connection.clone(),
        None,
        None,
        Some("dynamodb.eu-west-1.amazonaws.com"),
    )
    .unwrap();
    assert_eq!(
        block_on(aws.connect()).unwrap_err().to_string(),
        "No credentials — an access key and its secret, or an AWS profile."
    );
    connection.user = "AKID".into();
    let keyed =
        DynamoDb::new(&net, connection, Some(Zeroizing::new("s".into())), None, None).unwrap();
    block_on(keyed.connect()).unwrap();
    assert!(fake.last().header("Authorization").unwrap().contains("Credential=AKID/"));
    assert_eq!(keyed.region(), "us-east-1");
}

/// The Server page: the tables counted, the account's limits when
/// DescribeLimits answers; Sizes from DescribeTable, its TTL and backups —
/// a table it may not describe left out, a missing TTL or backup left unsaid.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    let fake = Fake::start(|asked| {
        let body: Value = serde_json::from_str(&asked.body).unwrap_or_default();
        match asked.header("X-Amz-Target").unwrap_or_default() {
            "DynamoDB_20120810.ListTables" => {
                Reply::json(200, r#"{"TableNames":["orders","secret"]}"#)
            }
            "DynamoDB_20120810.DescribeLimits" => Reply::json(
                200,
                r#"{"AccountMaxReadCapacityUnits":80000,"AccountMaxWriteCapacityUnits":80000}"#,
            ),
            "DynamoDB_20120810.DescribeTable" if body["TableName"] == "orders" => Reply::json(
                200,
                r#"{"Table":{"TableName":"orders","ItemCount":3,"TableSizeBytes":4096,"BillingModeSummary":{"BillingMode":"PAY_PER_REQUEST"}}}"#,
            ),
            "DynamoDB_20120810.DescribeTimeToLive" => Reply::json(
                200,
                r#"{"TimeToLiveDescription":{"TimeToLiveStatus":"ENABLED","AttributeName":"expires"}}"#,
            ),
            "DynamoDB_20120810.DescribeTable" => Reply::json(
                400,
                r#"{"__type":"com.amazonaws.dynamodb.v20120810#AccessDeniedException","message":"not allowed"}"#,
            ),
            _ => Reply::json(400, r#"{"__type":"UnknownOperationException"}"#),
        }
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Dynamodb);
    connection.location = "eu-west-1".into();
    let driver = DynamoDb::new(&net, connection, None, None, None).unwrap();
    let page = driver.monitoring().expect("DynamoDB has a page");
    assert_eq!(page.parts(), [MonitorPart::Overview, MonitorPart::Sizes]);
    let overview = block_on(page.overview()).unwrap();
    let facts: Vec<_> =
        overview.facts.iter().map(|it| (it.title.as_str(), it.value.as_str())).collect();
    assert_eq!(
        facts,
        [("Region", "eu-west-1"), ("Tables", "2"), ("Account capacity", "80000 / 80000")]
    );
    assert_eq!(overview.facts[0].detail.as_deref(), Some("DynamoDB Local or another endpoint"));

    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    assert_eq!(sizes.tables.len(), 1, "the table it may not describe is left out");
    assert_eq!(sizes.tables[0].detail.as_deref(), Some("3 items · on-demand · TTL on expires"));
    assert_eq!(sizes.notes.len(), 1);
    assert_eq!(page.session_stops(&Default::default()), Some(Vec::new()));
}
