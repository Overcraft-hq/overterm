//! Elasticsearch and OpenSearch against a fake REST API.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::console::search::Request as SearchRequest;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database_http::http::AwsCredentials;
use overterm_database_http::search::{self, Search};
use overterm_net::Net;
use zeroize::Zeroizing;

const HITS: &str = r#"{"took":1,"hits":{"total":{"value":2,"relation":"eq"},"hits":[{"_index":"orders","_id":"1","_source":{"item":"pen"}},{"_index":"orders","_id":"2","_source":{"item":"ink"}}]}}"#;

fn fake() -> Fake {
    Fake::start(|asked| match asked.route() {
        "/" => Reply::json(
            200,
            r#"{"name":"n","version":{"distribution":"opensearch","number":"2.17.0"}}"#,
        ),
        "/orders/_search" | "/proxy/orders/_search" => Reply::json(200, HITS),
        "/_cat/indices" => Reply::json(
            200,
            r#"[{"index":"orders","docs.count":"1200","health":"green","status":"open"},{"index":".kibana","docs.count":"1"},{"index":"old","status":"close"}]"#,
        ),
        "/_cat/aliases" => Reply::json(200, r#"[{"alias":"current","index":"orders"}]"#),
        "/_data_stream" => {
            Reply::json(404, r#"{"error":"no handler found for uri [/_data_stream]"}"#)
        }
        "/_mapping" => Reply::json(
            200,
            r#"{"orders":{"mappings":{"properties":{"item":{"type":"keyword"},"price":{"type":"double"}}}}}"#,
        ),
        "/secret/_search" => Reply::json(
            401,
            r#"{"error":{"type":"security_exception","reason":"missing authentication credentials"},"status":401}"#,
        ),
        _ => Reply::json(404, r#"{"error":"nothing here"}"#),
    })
}

#[test]
fn requests_are_kibanas_and_their_answers_rows() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Opensearch);
    connection.user = "admin".into();
    let driver =
        Search::new(&net, connection, Some(Zeroizing::new("pw".into())), None, None).unwrap();
    block_on(driver.connect()).unwrap();
    assert_eq!(driver.product().as_deref(), Some("OpenSearch 2.17.0"));
    assert_eq!(fake.last().header("Authorization"), Some("Basic YWRtaW46cHc="));

    let result =
        block_on(driver.execute("GET /orders/_search\n{\"query\": {\"match_all\": {}}}", 100))
            .unwrap();
    assert_eq!(result.rows.len(), 2, "{result:?}");
    let asked = fake.last();
    assert_eq!(asked.method, "POST", "a GET with a body goes as the POST that reads the same");
    assert_eq!(asked.header("Content-Type"), Some("application/json"));
    assert!(asked.body.contains("match_all"));

    block_on(driver.execute("GET /_cat/indices", 100)).unwrap();
    assert_eq!(fake.last().query("format").as_deref(), Some("json"), "_cat's rows as JSON");

    let refused = block_on(driver.execute("GET /secret/_search", 10)).unwrap_err();
    assert!(
        refused
            .to_string()
            .starts_with("OpenSearch refused the credentials (401) — user admin and its password."),
        "{refused}"
    );

    assert_eq!(
        block_on(driver.schemas()).unwrap(),
        ["indices", "aliases"],
        "no data streams on this server"
    );
    let tables = block_on(driver.tables("indices")).unwrap();
    let tables: Vec<(&str, Option<&str>)> =
        tables.iter().map(|it| (it.name.as_str(), it.detail.as_deref())).collect();
    assert_eq!(tables[0].0, "orders");
    assert_eq!(tables.iter().find(|it| it.0 == "old").map(|it| it.1), Some(Some("closed")));
    assert!(!tables.iter().any(|it| it.0 == ".kibana"), "hidden");
    let aliases = block_on(driver.tables("aliases")).unwrap();
    assert_eq!(
        (aliases[0].name.as_str(), aliases[0].detail.as_deref(), aliases[0].is_view),
        ("current", Some("orders"), true)
    );
    let columns = block_on(driver.columns("aliases")).unwrap();
    let columns: Vec<(&str, &str, &str)> =
        columns.iter().map(|it| (it.table.as_str(), it.name.as_str(), it.kind.as_str())).collect();
    assert_eq!(columns, [("current", "item", "keyword"), ("current", "price", "double")]);
}

#[test]
fn a_read_only_connection_and_a_body_nothing_reads_are_refused_before_sending() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Elasticsearch);
    connection.read_only = true;
    let driver = Search::new(&net, connection, None, None, None).unwrap();
    let error = block_on(driver.execute("DELETE /orders", 10)).unwrap_err();
    assert!(matches!(error, DatabaseError::ReadOnly(_)), "{error:?}");
    let request = SearchRequest {
        method: "GET".into(),
        path: "/orders/_doc/1".into(),
        body: Some("{}".into()),
    };
    assert!(search::wire_method(&request).is_err());
    assert!(fake.asked().is_empty());
}

#[test]
fn a_base_path_and_an_api_key_and_the_paths_escaping() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Elasticsearch);
    connection.base_path = "/proxy/".into();
    let driver =
        Search::new(&net, connection, Some(Zeroizing::new("id:key".into())), None, None).unwrap();
    block_on(driver.execute("GET /orders/_search", 10)).unwrap();
    let asked = fake.last();
    assert_eq!(asked.route(), "/proxy/orders/_search");
    assert_eq!(asked.header("Authorization"), Some("ApiKey aWQ6a2V5"));
    assert_eq!(driver.path("/logs-*,web/_search?q=a+b#x"), "/proxy/logs-*,web/_search?q=a%2Bb%23x");
    assert_eq!(search::encode_path("/my index"), "/my%20index");
    assert_eq!(search::encode_path("/my%20index"), "/my%20index", "escaped already");
}

#[test]
fn an_aws_profile_signs_with_sigv4() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Opensearch);
    connection.aws_profile = "prod".into();
    let aws = AwsCredentials {
        access_key: "AKIDEXAMPLE".into(),
        secret_key: Zeroizing::new("secret".into()),
        session_token: Some(Zeroizing::new("token".into())),
        region: Some("eu-west-1".into()),
    };
    let server = "search-x.eu-central-1.es.amazonaws.com";
    let driver = Search::new(&net, connection.clone(), None, Some(aws), Some(server)).unwrap();
    block_on(driver.connect()).unwrap();
    let asked = fake.last();
    let authorization = asked.header("Authorization").unwrap();
    assert!(
        authorization.starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/"),
        "{authorization}"
    );
    assert!(
        authorization.contains("/eu-central-1/es/aws4_request"),
        "the region from the endpoint's name: {authorization}"
    );
    assert_eq!(asked.header("x-amz-security-token"), Some("token"));
    assert!(asked.header("x-amz-date").is_some());

    let without = Search::new(&net, connection, None, None, None).unwrap();
    assert_eq!(
        block_on(without.connect()).unwrap_err().to_string(),
        "The AWS profile “prod” has no access key in ~/.aws/credentials."
    );
}

/// OpenSearch's Server page through the fake: health and nodes as the
/// overview with hot threads; Query Insights off said with its setting;
/// the indices by size; a task cancelled — a failure inside a 200 said —,
/// never a session ended and never on a read-only connection.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    let fake = Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        (_, "/") => Reply::json(
            200,
            r#"{"name":"n","version":{"distribution":"opensearch","number":"2.17.0"}}"#,
        ),
        (_, "/_cluster/health") => {
            Reply::json(200, r#"{"cluster_name":"ot","status":"green","number_of_nodes":1}"#)
        }
        (_, "/_nodes/stats/jvm,os,fs") => Reply::json(403, r#"{"error":"no"}"#),
        (_, "/_nodes/hot_threads") => Reply::text(
            200,
            "::: {n}\n   12.0% (24ms out of 200ms) cpu usage by thread 'search[T#1]'\n",
        ),
        (_, "/_tasks") => Reply::json(
            200,
            r#"{"tasks":[{"node":"n","id":5,"action":"indices:data/read/search","running_time_in_nanos":3000000000}]}"#,
        ),
        (_, "/_insights/top_queries") => Reply::json(200, r#"{"top_queries":[]}"#),
        (_, "/_cluster/settings") => Reply::json(
            200,
            r#"{"defaults":{"search.insights.top_queries.latency.enabled":"false"}}"#,
        ),
        (_, "/_cat/indices") => Reply::json(
            200,
            r#"[{"index":"orders","docs.count":"3","store.size":"8192","pri":"1","rep":"0","health":"green","status":"open"}]"#,
        ),
        ("POST", "/_tasks/n:5/_cancel") => Reply::json(200, r#"{"nodes":{}}"#),
        ("POST", "/_tasks/n:6/_cancel") => Reply::json(
            200,
            r#"{"task_failures":[{"reason":"task [n:6] doesn't support cancellation"}]}"#,
        ),
        _ => Reply::json(404, r#"{"error":"nothing here"}"#),
    });
    let net = Net::new().unwrap();
    let connection = fake.connection(Kind::Opensearch);
    let driver = Search::new(&net, connection.clone(), None, None, None).unwrap();
    let page = driver.monitoring().expect("OpenSearch has a page");
    assert!(!page.parts().contains(&MonitorPart::Locks));
    let overview = block_on(page.overview()).unwrap();
    assert_eq!(overview.facts[0].value, "OpenSearch 2.17.0");
    assert_eq!(overview.facts[0].detail.as_deref(), Some("ot"));
    assert_eq!(
        overview.notes,
        ["Hot thread: 12.0% (24ms out of 200ms) cpu usage by thread 'search[T#1]'"]
    );

    let Monitored::Value(tasks) = block_on(page.activity()).unwrap() else { panic!() };
    assert_eq!(tasks[0].id, "n:5");
    let Monitored::Unavailable(gap) = block_on(page.slow_queries()).unwrap() else { panic!() };
    assert!(
        gap.reason.starts_with("OpenSearch's Query Insights is installed but keeps no top queries")
    );
    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    assert_eq!(sizes.tables[0].detail.as_deref(), Some("3 docs · green · 1 pri/0 rep"));

    block_on(page.stop_session("n:5", false)).expect("cancelled");
    assert_eq!(
        block_on(page.stop_session("n:6", false)).unwrap_err().to_string(),
        "Task n:6 wasn't cancelled: task [n:6] doesn't support cancellation"
    );
    assert!(block_on(page.stop_session("../x", false)).is_err());
    assert!(block_on(page.stop_session("n:5", true)).is_err());

    let mut read_only = connection;
    read_only.read_only = true;
    let reader = Search::new(&net, read_only, None, None, None).unwrap();
    let before = fake.asked().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("n:5", false));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(fake.asked().len(), before);
}
