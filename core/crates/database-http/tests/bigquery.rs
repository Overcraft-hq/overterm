//! BigQuery against a fake REST API and a fake token endpoint: a service
//! account's key made for the test (openssl, through overterm-platform), and
//! a stand-in gcloud. Never Google, never the person's gcloud.
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use base64::Engine;
use common::{Fake, Reply, form_value};
use futures::executor::block_on;
use overterm_database::connection::{BigQueryAuth, Kind};
use overterm_database::driver::Driver;
use overterm_database_http::bigquery::{self, BigQuery, Gcloud};
use overterm_net::Net;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Command, Processes, Run, Runner};
use overterm_platform::{App, Platform};
use serde_json::{Value, json};
use zeroize::Zeroizing;

/// A throwaway RSA key in PKCS#8 PEM, made now; `None` without openssl.
fn test_key(processes: &Processes, folder: &Path) -> Option<String> {
    let platform = Platform::isolated(App::OVERTERM).ok()?;
    let out = folder.join("key.pem");
    let command = Command::new("/usr/bin/openssl", platform.environment())
        .args(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out"])
        .arg(out.as_os_str());
    let finished = processes.run(Run::new(command), &Cancel::new()).ok()?;
    (finished.exit == overterm_platform::process::Exit::Code(0))
        .then(|| std::fs::read_to_string(out).ok())
        .flatten()
}

const QUERY: &str = r#"{"jobComplete":true,"jobReference":{"jobId":"j1","location":"EU"},"schema":{"fields":[{"name":"n","type":"INTEGER"},{"name":"at","type":"TIMESTAMP"},{"name":"tags","type":"STRING","mode":"REPEATED"}]},
"rows":[{"f":[{"v":"1"},{"v":"1.7E9"},{"v":[{"v":"a"},{"v":"b"}]}]},{"f":[{"v":"2"},{"v":null},{"v":[]}]}],"totalRows":"3","totalBytesProcessed":"1536000","cacheHit":true}"#;

fn api() -> Fake {
    Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        ("POST", "/token") => {
            let assertion = form_value(&asked.body, "assertion").unwrap_or_default();
            if assertion.split('.').count() != 3 {
                return Reply::json(
                    400,
                    r#"{"error":"invalid_grant","error_description":"Invalid JWT"}"#,
                );
            }
            Reply::json(200, r#"{"access_token":"ya29.fake","expires_in":3599}"#)
        }
        _ if asked.header("Authorization").is_none() => Reply::json(401, "{}"),
        ("GET", "/bigquery/v2/projects/acme/datasets") => Reply::json(
            200,
            r#"{"datasets":[{"datasetReference":{"datasetId":"raw"}},{"datasetReference":{"datasetId":"shop"}}]}"#,
        ),
        ("GET", "/bigquery/v2/projects/acme/datasets/shop/tables") => Reply::json(
            200,
            r#"{"tables":[{"tableReference":{"tableId":"orders"},"type":"TABLE"},{"tableReference":{"tableId":"daily"},"type":"VIEW"}]}"#,
        ),
        ("POST", "/bigquery/v2/projects/acme/queries") => {
            let body: Value = serde_json::from_str(&asked.body).unwrap_or_default();
            if body["query"].as_str().unwrap_or("").contains("slow") {
                return Reply::json(
                    200,
                    r#"{"jobComplete":false,"jobReference":{"jobId":"j2","location":"EU"}}"#,
                );
            }
            if body["query"].as_str().unwrap_or("").contains("FORM") {
                return Reply::json(
                    400,
                    r#"{"error":{"code":400,"message":"Syntax error: Unexpected identifier \"FORM\" at [1:10]"}}"#,
                );
            }
            Reply::json(200, QUERY)
        }
        ("GET", "/bigquery/v2/projects/acme/queries/j2") => Reply::json(200, QUERY),
        _ => Reply::json(404, r#"{"error":{"message":"Not found"}}"#),
    })
}

#[test]
fn a_service_account_signs_in_and_statements_run_as_jobs() {
    let processes = Processes::new(Guard::Nobody).unwrap();
    let desk = tempfile::tempdir().unwrap();
    let Some(pem) = test_key(&processes, desk.path()) else {
        eprintln!("no openssl here: skipped");
        return;
    };
    let fake = api();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Bigquery);
    connection.project = "acme".into();
    connection.database = "shop".into();
    connection.big_query_auth = BigQueryAuth::ServiceAccount;
    let key = json!({
        "type": "service_account", "client_email": "bot@acme.iam.gserviceaccount.com", "private_key": pem,
        "token_uri": format!("http://127.0.0.1:{}/token", fake.port),
    });
    let api = format!("http://127.0.0.1:{}", fake.port);
    let driver =
        BigQuery::new(&net, connection, Some(Zeroizing::new(key.to_string())), None, &api).unwrap();
    block_on(driver.connect()).unwrap();
    let asked = fake.asked();
    assert_eq!(asked[0].route(), "/token");
    assert_eq!(
        form_value(&asked[0].body, "grant_type").as_deref(),
        Some("urn:ietf:params:oauth:grant-type:jwt-bearer")
    );
    let assertion = form_value(&asked[0].body, "assertion").unwrap();
    let claims = assertion.split('.').nth(1).unwrap();
    let claims: Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(claims).unwrap(),
    )
    .unwrap();
    assert_eq!(claims["iss"], "bot@acme.iam.gserviceaccount.com");
    assert_eq!(claims["scope"], bigquery::SCOPE);
    assert_eq!(claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(), 3600);
    assert_eq!(fake.last().header("Authorization"), Some("Bearer ya29.fake"));

    let result = block_on(driver.execute("SELECT * FROM orders", 2)).unwrap();
    assert_eq!(result.columns, ["n", "at", "tags"]);
    assert_eq!(result.types, ["INTEGER", "TIMESTAMP", "ARRAY<STRING>"]);
    assert_eq!(
        result.rows[0],
        [Some("1".into()), Some("2023-11-14T22:13:20.000Z".into()), Some(r#"["a","b"]"#.into())]
    );
    assert_eq!(result.rows[1][1], None);
    assert!(result.truncated, "3 rows, 2 read");
    assert_eq!(result.message.as_deref(), Some("1.5 MB processed · from cache"));
    let body: Value = serde_json::from_str(&fake.last().body).unwrap();
    assert_eq!(body["defaultDataset"], json!({"projectId": "acme", "datasetId": "shop"}));
    assert_eq!(body["useLegacySql"], false);
    let tokens = fake.asked().iter().filter(|it| it.route() == "/token").count();
    assert_eq!(tokens, 1, "the token kept");

    block_on(driver.execute("SELECT slow", 10)).unwrap();
    let asked = fake.last();
    assert_eq!(asked.route(), "/bigquery/v2/projects/acme/queries/j2");
    assert_eq!(asked.query("location").as_deref(), Some("EU"));

    let error = block_on(driver.execute("SELECT * FORM t", 10)).unwrap_err();
    let overterm_database::result::DatabaseError::Failed(message, place) = error else { panic!() };
    assert_eq!(message, "Syntax error: Unexpected identifier \"FORM\" at [1:10]");
    assert_eq!(place, Some(9..13));

    assert_eq!(block_on(driver.schemas()).unwrap(), ["shop", "raw"]);
    let tables = block_on(driver.tables("shop")).unwrap();
    let tables: Vec<(&str, bool)> =
        tables.iter().map(|it| (it.name.as_str(), it.is_view)).collect();
    assert_eq!(tables, [("daily", true), ("orders", false)]);
}

#[test]
fn gcloud_gives_the_token_and_says_why_it_cant() {
    let fake = api();
    let net = Net::new().unwrap();
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let desk = tempfile::tempdir().unwrap();
    let program = desk.path().join("gcloud");
    std::fs::write(
        &program,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" > \"$(dirname \"$0\")/asked\"\necho ya29.gcloud\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    let gcloud = Gcloud {
        runner: Runner::new(&processes, 1),
        environment: platform.environment(),
        home: desk.path().to_owned(),
        program: Some(program.clone()),
    };
    let mut connection = fake.connection(Kind::Bigquery);
    connection.project = "acme".into();
    connection.big_query_auth = BigQueryAuth::Gcloud;
    let api = format!("http://127.0.0.1:{}", fake.port);
    let driver = BigQuery::new(&net, connection.clone(), None, Some(gcloud.clone()), &api).unwrap();
    block_on(driver.connect()).unwrap();
    assert_eq!(fake.last().header("Authorization"), Some("Bearer ya29.gcloud"));
    assert_eq!(
        std::fs::read_to_string(desk.path().join("asked")).unwrap(),
        "auth print-access-token\n"
    );

    std::fs::write(&program, "#!/bin/sh\necho 'ERROR: (gcloud.auth.print-access-token) You do not currently have an active account selected.' >&2\nexit 1\n").unwrap();
    let driver = BigQuery::new(&net, connection.clone(), None, Some(gcloud), &api).unwrap();
    assert_eq!(
        block_on(driver.connect()).unwrap_err().to_string(),
        "gcloud: ERROR: (gcloud.auth.print-access-token) You do not currently have an active account selected."
    );

    connection.big_query_auth = BigQueryAuth::ServiceAccount;
    let driver = BigQuery::new(&net, connection, None, None, &api).unwrap();
    assert_eq!(
        block_on(driver.connect()).unwrap_err().to_string(),
        "No service account key — Edit Connection to add it."
    );
}

/// What a job processed, in `ByteCountFormatter`'s file words — a cached
/// query's nothing is "Zero KB", as Swift says it.
#[test]
fn bytes_processed() {
    let said = |bytes: &str| {
        let answer =
            serde_json::json!({"schema": {"fields": []}, "rows": [], "totalBytesProcessed": bytes});
        bigquery::parse(answer.as_object().unwrap(), 10).message
    };
    assert_eq!(said("512").as_deref(), Some("512 bytes processed"));
    assert_eq!(said("2345678901").as_deref(), Some("2.35 GB processed"));
    assert_eq!(said("0").as_deref(), Some("Zero KB processed"));
}
