//! InfluxDB 1.x, 2.x and 3.x against a fake HTTP API.

mod common;

use common::{Fake, Reply, form_value};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database_http::influx::InfluxDb;
use overterm_net::Net;
use zeroize::Zeroizing;

fn series(name: &str, columns: &str, values: &str) -> String {
    format!(
        r#"{{"results":[{{"statement_id":0,"series":[{{"name":"{name}","columns":{columns},"values":{values}}}]}}]}}"#
    )
}

const FLUX: &str = "#datatype,string,long,string\r\n#group,false,false,true\r\n#default,_result,,\r\n,result,table,_value\r\n,,0,cpu\r\n,,0,mem\r\n\r\n";

#[test]
fn version_one_speaks_influxql_and_writes_points() {
    let fake = Fake::start(|asked| {
        let q = asked.query("q").or_else(|| form_value(&asked.body, "q")).unwrap_or_default();
        if asked.route() == "/ping" {
            return Reply::text(204, "").header("X-Influxdb-Version", "1.8.10");
        }
        if asked.route() == "/write" {
            return Reply::text(204, "");
        }
        match q.as_str() {
            "SHOW DATABASES" => Reply::json(
                200,
                series("databases", r#"["name"]"#, r#"[["_internal"],["metrics"],["app"]]"#),
            ),
            "SHOW MEASUREMENTS" => {
                Reply::json(200, series("measurements", r#"["name"]"#, r#"[["cpu"]]"#))
            }
            "SHOW FIELD KEYS" => Reply::json(
                200,
                series("cpu", r#"["fieldKey","fieldType"]"#, r#"[["value","float"]]"#),
            ),
            "SHOW TAG KEYS" => Reply::json(200, series("cpu", r#"["tagKey"]"#, r#"[["host"]]"#)),
            "DROP MEASUREMENT cpu" => Reply::json(200, r#"{"results":[{"statement_id":0}]}"#),
            _ => Reply::json(
                200,
                series(
                    "cpu",
                    r#"["time","value"]"#,
                    r#"[["2024-01-01T00:00:00Z",1.5],["2024-01-01T00:01:00Z",2]]"#,
                ),
            ),
        }
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Influxdb);
    connection.user = "admin".into();
    connection.database = "metrics".into();
    let driver = InfluxDb::new(&net, connection, Some(Zeroizing::new("pw".into())), None).unwrap();
    block_on(driver.connect()).unwrap();
    assert_eq!(fake.asked()[0].route(), "/ping", "the version asked first");
    assert_eq!(fake.last().header("Authorization"), Some("Basic YWRtaW46cHc="));

    let result = block_on(driver.execute("SELECT * FROM cpu;", 1)).unwrap();
    assert_eq!(result.columns, ["time", "value"], "one series: no name column");
    assert_eq!(result.rows, [vec![Some("2024-01-01T00:00:00Z".into()), Some("1.5".into())]]);
    assert!(result.truncated);
    let asked = fake.last();
    assert_eq!((asked.method.as_str(), asked.query("db").as_deref()), ("GET", Some("metrics")));
    assert_eq!(asked.query("q").as_deref(), Some("SELECT * FROM cpu"), "its ; dropped");

    let dropped = block_on(driver.execute("DROP MEASUREMENT cpu", 10)).unwrap();
    assert_eq!(dropped.message.as_deref(), Some("Done"));
    let asked = fake.last();
    assert_eq!(asked.method, "POST", "a write is a POST");
    assert_eq!(asked.header("Content-Type"), Some("application/x-www-form-urlencoded"));
    assert_eq!(form_value(&asked.body, "db").as_deref(), Some("metrics"));

    let used = block_on(driver.execute("USE app", 10)).unwrap();
    assert_eq!(used.message.as_deref(), Some("Using app."));
    assert_eq!(driver.database(), "app");

    assert_eq!(block_on(driver.schemas()).unwrap(), ["app", "metrics", "_internal"]);
    let tables = block_on(driver.tables("metrics")).unwrap();
    assert_eq!(tables.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["cpu"]);
    let columns = block_on(driver.columns("metrics")).unwrap();
    let columns: Vec<(&str, &str, &str)> =
        columns.iter().map(|it| (it.table.as_str(), it.name.as_str(), it.kind.as_str())).collect();
    assert_eq!(columns, [("cpu", "value", "float"), ("cpu", "host", "tag")]);
}

#[test]
fn a_read_only_connection_refuses_a_write_before_sending() {
    let fake = Fake::start(|_| Reply::text(204, ""));
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Influxdb);
    connection.location = "1".into();
    connection.read_only = true;
    let driver = InfluxDb::new(&net, connection, None, None).unwrap();
    let error = block_on(driver.execute("DROP MEASUREMENT cpu", 10)).unwrap_err();
    assert!(matches!(error, DatabaseError::ReadOnly(_)), "{error:?}");
    assert!(fake.asked().is_empty());
}

#[test]
fn version_two_speaks_flux_with_a_token_and_its_organization() {
    let fake = Fake::start(|asked| match asked.route() {
        "/ping" => Reply::text(204, "").header("X-Influxdb-Version", "v2.7.11"),
        "/api/v2/buckets" => {
            Reply::json(200, r#"{"buckets":[{"name":"_monitoring"},{"name":"sensors"}]}"#)
        }
        "/api/v2/query" => Reply::text(200, FLUX),
        "/api/v2/write" => Reply::text(204, ""),
        "/api/v2/nothing" => {
            Reply::json(401, r#"{"code":"unauthorized","message":"unauthorized access"}"#)
        }
        _ => Reply::json(404, r#"{"message":"not found"}"#),
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Influxdb);
    connection.project = "acme".into();
    connection.database = "sensors".into();
    let driver = InfluxDb::new(&net, connection, Some(Zeroizing::new("tok".into())), None).unwrap();
    block_on(driver.connect()).unwrap();
    let asked = fake.last();
    assert_eq!(asked.header("Authorization"), Some("Token tok"));
    assert_eq!(
        (asked.query("org").as_deref(), asked.query("limit").as_deref()),
        (Some("acme"), Some("1"))
    );

    let flux = "from(bucket: \"sensors\") |> range(start: -1h)";
    let result = block_on(driver.execute(flux, 100)).unwrap();
    assert_eq!(result.rows.len(), 2);
    let asked = fake.last();
    assert_eq!((asked.route(), asked.header("Accept")), ("/api/v2/query", Some("application/csv")));
    let body: serde_json::Value = serde_json::from_str(&asked.body).unwrap();
    assert_eq!((body["query"].as_str(), body["type"].as_str()), (Some(flux), Some("flux")));

    let written =
        block_on(driver.execute("WRITE cpu,host=a value=1\ncpu,host=b value=2", 10)).unwrap();
    assert_eq!(written.message.as_deref(), Some("2 points written to sensors."));
    let asked = fake.last();
    assert_eq!(asked.route(), "/api/v2/write");
    assert_eq!(
        (asked.query("bucket").as_deref(), asked.query("precision").as_deref()),
        (Some("sensors"), Some("ns"))
    );
    assert_eq!(asked.body, "cpu,host=a value=1\ncpu,host=b value=2");
    assert_eq!(block_on(driver.schemas()).unwrap(), ["sensors", "_monitoring"]);
    let tables = block_on(driver.tables("sensors")).unwrap();
    assert_eq!(tables.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["cpu", "mem"]);
    assert!(fake.last().body.contains(r#"schema.measurements(bucket: \"sensors\", start: -30d)"#));
}

#[test]
fn version_two_without_an_organization_and_a_refused_token_say_why() {
    let fake = Fake::start(|_| {
        Reply::json(401, r#"{"code":"unauthorized","message":"unauthorized access"}"#)
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Influxdb);
    connection.location = "2".into();
    let driver = InfluxDb::new(&net, connection.clone(), None, None).unwrap();
    assert_eq!(
        block_on(driver.connect()).unwrap_err().to_string(),
        "InfluxDB 2 needs the organization — the Organization field."
    );
    connection.project = "acme".into();
    let driver = InfluxDb::new(&net, connection, None, None).unwrap();
    assert_eq!(
        block_on(driver.connect()).unwrap_err().to_string(),
        "InfluxDB refused the credentials (unauthorized access) — check the token (in the password field), and that it may read this organization's buckets."
    );
}

#[test]
fn version_three_speaks_sql_and_influxql() {
    let fake = Fake::start(|asked| match asked.route() {
        "/api/v3/configure/database" => {
            Reply::json(200, r#"[{"iox::database":"_internal"},{"iox::database":"home"}]"#)
        }
        "/api/v3/query_sql" => Reply::text(200, "room,temp\nkitchen,21.5\n"),
        "/api/v3/query_influxql" => Reply::text(200, "iox::measurement,name\nmeasurements,home\n"),
        _ => Reply::json(404, "{}"),
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Influxdb);
    connection.location = "3".into();
    let driver = InfluxDb::new(&net, connection, Some(Zeroizing::new("t3".into())), None).unwrap();
    block_on(driver.connect()).unwrap();
    assert_eq!(fake.last().header("Authorization"), Some("Bearer t3"));
    let error = block_on(driver.execute("SELECT * FROM home", 10)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Which database? Set one on the connection, or `USE name` first."
    );
    let result = block_on(driver.execute("USE home\nSELECT * FROM home", 10)).unwrap();
    assert_eq!(result.columns, ["room", "temp"]);
    let body: serde_json::Value = serde_json::from_str(&fake.last().body).unwrap();
    assert_eq!(body, serde_json::json!({"db": "home", "q": "SELECT * FROM home", "format": "csv"}));
    block_on(driver.execute("USE home\nSHOW MEASUREMENTS", 10)).unwrap();
    assert_eq!(fake.last().route(), "/api/v3/query_influxql");
    assert_eq!(block_on(driver.schemas()).unwrap(), ["home", "_internal"]);
}

/// The Server page of a 1.x: SHOW DIAGNOSTICS refused for want of admin
/// said as a note beside SHOW STATS' facts; SHOW QUERIES as sessions, its
/// own read never killed; KILL QUERY sent, never on a read-only connection.
/// And a 3.x's, which lists nothing over HTTP.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::Monitored;
    let fake = Fake::start(|asked| {
        let q = asked.query("q").or_else(|| form_value(&asked.body, "q")).unwrap_or_default();
        match q.as_str() {
            "SHOW DIAGNOSTICS" => Reply::json(
                403,
                r#"{"error":"error authorizing query: ot not authorized to execute statement 'SHOW DIAGNOSTICS', requires admin privilege"}"#,
            ),
            "SHOW STATS" => Reply::json(
                200,
                series("queryExecutor", r#"["queriesActive","queriesExecuted"]"#, "[[1,10]]"),
            ),
            "SHOW QUERIES" => Reply::json(
                200,
                series(
                    "",
                    r#"["qid","query","database","duration","status"]"#,
                    r#"[[7,"SELECT * FROM cpu","shop","2s","running"],[8,"SHOW QUERIES","","10µs","running"]]"#,
                ),
            ),
            "KILL QUERY 7" => Reply::json(200, r#"{"results":[{"statement_id":0}]}"#),
            _ => Reply::json(200, r#"{"results":[{"statement_id":0}]}"#),
        }
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Influxdb);
    connection.location = "1".into();
    connection.user = "ot".into();
    let driver =
        InfluxDb::new(&net, connection.clone(), Some(Zeroizing::new("pw".into())), None).unwrap();
    let page = driver.monitoring().expect("InfluxDB has a page");
    let overview = block_on(page.overview()).unwrap();
    let facts: Vec<_> =
        overview.facts.iter().map(|it| (it.title.as_str(), it.value.as_str())).collect();
    assert_eq!(facts, [("InfluxDB", "1.x"), ("Queries running", "1")]);
    assert!(overview.notes[0].starts_with("SHOW DIAGNOSTICS needs an admin user:"), "{overview:?}");

    let Monitored::Value(sessions) = block_on(page.activity()).unwrap() else { panic!() };
    assert_eq!(sessions.len(), 2);
    assert!(sessions[1].is_own);
    assert_eq!(
        block_on(page.stop_session("8", false)).unwrap_err().to_string(),
        "That is this page's own query."
    );
    block_on(page.stop_session("7", false)).expect("killed");
    assert_eq!(form_value(&fake.last().body, "q").as_deref(), Some("KILL QUERY 7"));
    assert_eq!(fake.last().method, "POST");

    connection.read_only = true;
    let reader = InfluxDb::new(&net, connection, None, None).unwrap();
    let before = fake.asked().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("7", false));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(fake.asked().len(), before);

    let three = Fake::start(|asked| match asked.route() {
        "/health" => Reply::text(200, "OK\n"),
        _ => Reply::text(404, ""),
    });
    let mut connection = three.connection(Kind::Influxdb);
    connection.location = "3".into();
    let driver = InfluxDb::new(&net, connection, Some(Zeroizing::new("tok".into())), None).unwrap();
    let page = driver.monitoring().unwrap();
    let overview = block_on(page.overview()).unwrap();
    assert_eq!(overview.facts[0].detail.as_deref(), Some("OK"));
    let Monitored::Unavailable(gap) = block_on(page.activity()).unwrap() else { panic!() };
    assert!(gap.reason.starts_with("InfluxDB 3 doesn't list its queries over HTTP"));
    let Monitored::Unavailable(_) = block_on(page.sizes()).unwrap() else { panic!() };
}
