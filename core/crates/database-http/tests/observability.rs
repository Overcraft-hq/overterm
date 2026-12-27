//! Prometheus, Loki and Tempo against fake HTTP APIs.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::observability::{Payload, TimeRange};
use overterm_database_http::observability::Observability;
use overterm_net::Net;
use zeroize::Zeroizing;

const NOW: f64 = 1_700_000_000.0;

#[test]
fn prometheus_graphs_a_window_and_falls_back_to_an_instant() {
    let fake = Fake::start(|asked| match asked.route() {
        "/api/v1/status/buildinfo" => {
            Reply::json(200, r#"{"status":"success","data":{"version":"3.0.0"}}"#)
        }
        "/api/v1/query_range" if asked.query("query").as_deref() == Some("up[5m]") => Reply::json(
            400,
            r#"{"status":"error","errorType":"bad_data","error":"invalid expression type \"range vector\" for range query, must be Scalar or instant Vector"}"#,
        ),
        "/api/v1/query_range" => Reply::json(
            200,
            r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"__name__":"up","job":"api"},"values":[[1699996400,"1"],[1699996412,"0"]]}]}}"#,
        ),
        "/api/v1/query" => Reply::json(
            200,
            r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"job":"api"},"values":[[1699999700,"1"],[1699999715,"1"]]}]}}"#,
        ),
        "/api/v1/label/__name__/values" => {
            Reply::json(200, r#"{"status":"success","data":["up","http_requests_total"]}"#)
        }
        "/api/v1/rules" => Reply::json(
            200,
            r#"{"status":"success","data":{"groups":[{"name":"g","rules":[{"name":"HighLoad","type":"alerting","health":"ok","state":"inactive","query":"load > 1"}]}]}}"#,
        ),
        _ => Reply::json(404, r#"{"status":"error","error":"not found"}"#),
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Prometheus);
    connection.database = "team-a".into();
    let driver =
        Observability::new(&net, connection, Some(Zeroizing::new("tok".into())), None).unwrap();
    block_on(driver.connect()).unwrap();
    let asked = fake.last();
    assert_eq!(asked.header("Authorization"), Some("Bearer tok"), "a token alone is Bearer");
    assert_eq!(asked.header("X-Scope-OrgID"), Some("team-a"));

    let observed = block_on(driver.observe("rate(x[5m]) + 1", 100, TimeRange::H1, NOW)).unwrap();
    let Some(Payload::Series(series)) = &observed.payload else { panic!("{observed:?}") };
    assert_eq!(series[0].points.len(), 2);
    let asked = fake.last();
    assert_eq!(asked.query("query").as_deref(), Some("rate(x[5m]) + 1"), "its + arrives as one");
    assert!(asked.path.contains("%2B"), "{}", asked.path);
    assert_eq!(asked.query("start").as_deref(), Some("1699996400.000"));
    assert_eq!(asked.query("end").as_deref(), Some("1700000000.000"));
    assert_eq!(asked.query("step").as_deref(), Some("12"));

    let instant = block_on(driver.observe("up[5m]", 100, TimeRange::H1, NOW)).unwrap();
    assert_eq!(instant.result.columns, ["series", "time", "value"]);
    assert_eq!(instant.result.rows.len(), 2);
    assert_eq!(fake.last().query("time").as_deref(), Some("1700000000.000"));

    let rules = block_on(driver.execute(".rules", 10)).unwrap();
    assert_eq!(
        rules.rows,
        [vec![
            Some("g".into()),
            Some("HighLoad".into()),
            Some("alerting".into()),
            Some("ok".into()),
            Some("inactive".into()),
            Some("load > 1".into())
        ]]
    );
    let tables = block_on(driver.tables("metrics")).unwrap();
    assert_eq!(
        tables.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(),
        ["http_requests_total", "up"],
        "sorted"
    );
    assert_eq!(block_on(driver.schemas()).unwrap(), ["metrics"]);
}

#[test]
fn loki_reads_lines_backward_and_basic_auth_with_a_user() {
    let fake = Fake::start(|asked| match asked.route() {
        "/loki/api/v1/labels" => Reply::json(200, r#"{"status":"success","data":["app","level"]}"#),
        "/loki/api/v1/query_range" => Reply::json(
            200,
            r#"{"status":"success","data":{"resultType":"streams","result":[{"stream":{"app":"api"},"values":[["1699999990000000000","error: boom"],["1699999980000000000","ok"]]}]}}"#,
        ),
        _ => Reply::text(400, "parse error at line 1, col 1: syntax error"),
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Loki);
    connection.user = "ops".into();
    let driver = Observability::new(&net, connection, None, None).unwrap();
    block_on(driver.connect()).unwrap();
    assert_eq!(fake.last().header("Authorization"), Some("Basic b3BzOg=="));
    let observed = block_on(driver.observe("{app=\"api\"}", 50, TimeRange::M5, NOW)).unwrap();
    let Some(Payload::Logs(lines)) = &observed.payload else { panic!("{observed:?}") };
    assert_eq!(lines.len(), 2);
    let asked = fake.last();
    assert_eq!(asked.query("direction").as_deref(), Some("backward"));
    assert_eq!(asked.query("limit").as_deref(), Some("50"));
    assert_eq!(asked.query("start").as_deref(), Some("1699999700000000000"));
    let lines = block_on(driver.tail("{app=\"api\"}", 1_699_999_980_000_000_000, 10)).unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(fake.last().query("direction").as_deref(), Some("forward"));
    assert_eq!(fake.last().query("start").as_deref(), Some("1699999980000000001"));
}

#[test]
fn tempo_searches_and_reads_a_trace_through_v1_where_v2_is_missing() {
    let fake = Fake::start(|asked| match asked.route() {
        "/api/echo" => Reply::text(200, "echo"),
        "/api/search" if asked.query("q").as_deref() == Some("{ x }") => {
            Reply::text(400, "invalid TraceQL query: parse error at line 1, col 3")
        }
        "/api/search" => Reply::json(200, r#"{"traces":[]}"#),
        "/api/v2/traces/0af7651916cd43dd8448eb211c80319c" => Reply::text(404, "404 page not found"),
        "/api/traces/0af7651916cd43dd8448eb211c80319c" => Reply::json(
            200,
            r#"{"batches":[{"resource":{"attributes":[{"key":"service.name","value":{"stringValue":"api"}}]},"scopeSpans":[{"spans":[{"traceId":"0af7651916cd43dd8448eb211c80319c","spanId":"b7ad6b7169203331","name":"GET /","startTimeUnixNano":"1699999990000000000","endTimeUnixNano":"1699999990500000000"}]}]}]}"#,
        ),
        _ => Reply::text(500, ""),
    });
    let net = Net::new().unwrap();
    let driver = Observability::new(&net, fake.connection(Kind::Tempo), None, None).unwrap();
    block_on(driver.connect()).unwrap();
    let empty = block_on(driver.observe("{ status = error }", 20, TimeRange::H1, NOW)).unwrap();
    assert!(empty.result.message.unwrap().starts_with("No traces in the "), "a sentence");
    assert_eq!(fake.last().query("start").as_deref(), Some("1699996400"));
    let trace =
        block_on(driver.observe("0af7651916cd43dd8448eb211c80319c", 20, TimeRange::H1, NOW))
            .unwrap();
    let Some(Payload::Trace(detail)) = &trace.payload else { panic!("{trace:?}") };
    assert_eq!(detail.services(), ["api"]);
    assert_eq!(fake.last().route(), "/api/traces/0af7651916cd43dd8448eb211c80319c");

    let broken = block_on(driver.observe("{ x }", 20, TimeRange::H1, NOW)).unwrap_err();
    assert_eq!(
        broken.to_string(),
        "invalid TraceQL query: parse error at line 1, col 3",
        "Tempo's own words"
    );
    let refused = Fake::start(|_| Reply::text(401, ""));
    let driver = Observability::new(&net, refused.connection(Kind::Tempo), None, None).unwrap();
    assert_eq!(
        block_on(driver.connect()).unwrap_err().to_string(),
        "Tempo refused the credentials (401) — a user and password for Basic auth, or only a token for Bearer."
    );
}
