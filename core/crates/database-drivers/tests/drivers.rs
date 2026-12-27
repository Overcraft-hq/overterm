//! Drivers made from saved connections; one opened through a stand-in ssh
//! that answers as ClickHouse on the tunnel's local end. Never the person's
//! ssh, ~/.ssh, ~/.aws or a real server.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use futures::executor::block_on;
use overterm_database::connection::{Connection, Kind};
use overterm_database::tunnel::{Ssh, Tunnels};
use overterm_database_drivers::{Drivers, Secrets};
use overterm_database_http::aws::AwsProfiles;
use overterm_database_mongo::dns::SystemDns;
use overterm_net::Net;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Platform};

/// Listens on the `-L` port and answers every request with ClickHouse's
/// `SELECT 1`, having written down its arguments.
fn stand_in(folder: &Path) -> std::path::PathBuf {
    let script = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" > '{asked}'
while [ $# -gt 0 ]; do
  if [ "$1" = "-L" ]; then forward="$2"; fi
  shift
done
port="${{forward#127.0.0.1:}}"; port="${{port%%:*}}"
exec /usr/bin/perl -MIO::Socket::INET -e '
$s = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => $ARGV[0], Listen => 5, ReuseAddr => 1) or die "bind: $!";
$body = q({{"meta":[{{"name":"1","type":"UInt8"}}],"data":[[1]],"rows":1}});
while (my $c = $s->accept) {{
  my $length = 0;
  while (my $line = <$c>) {{ $length = $1 if $line =~ /^content-length:\s*(\d+)/i; last if $line =~ /^\r?\n$/; }}
  read($c, my $ignored, $length) if $length;
  print $c "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: " . length($body) . "\r\nConnection: close\r\n\r\n$body";
  close $c;
}}' "$port"
"#,
        asked = folder.join("asked").display(),
    );
    let path = folder.join("ssh");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
    path
}

fn drivers(desk: &Path, runtime: &tokio::runtime::Runtime) -> Drivers {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let ssh =
        Ssh::new(platform.environment(), desk, desk, None, "ot-run-1-a").program(stand_in(desk));
    Drivers {
        net: Net::new().unwrap(),
        runtime: runtime.handle().clone(),
        processes: Processes::new(Guard::Nobody).unwrap(),
        home: desk.to_owned(),
        ssh,
        tunnels: Tunnels::default(),
        aws: Arc::new(AwsProfiles::new(desk, None)),
        gcloud: None,
        bigquery_api: "http://127.0.0.1:9".into(),
        dns: Arc::new(SystemDns),
    }
}

#[test]
fn a_connection_behind_a_bastion_is_opened_through_its_tunnel() {
    let desk = tempfile::tempdir().unwrap();
    let desk = desk.path().canonicalize().unwrap();
    let runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let drivers = drivers(&desk, &runtime);
    let mut connection =
        Connection::new("0A1B2C3D-0000-4000-8000-000000000001", "Behind", Kind::Clickhouse);
    connection.host = "ch.internal".into();
    connection.port = Some(8123);
    connection.ssl_mode = overterm_database::connection::SslMode::Disable;
    connection.ssh_enabled = true;
    connection.ssh_host = "bastion.example".into();
    let opened = block_on(drivers.open(&connection, &Secrets::default())).unwrap();
    block_on(opened.driver.connect()).expect("ClickHouse answered on the tunnel's local end");
    let tunnel = opened.tunnel.as_ref().expect("a tunnel");
    let asked = std::fs::read_to_string(desk.join("asked")).unwrap();
    assert!(
        asked.contains(&format!("-L 127.0.0.1:{}:ch.internal:8123", tunnel.tunnel().local_port())),
        "{asked}"
    );
    assert!(asked.ends_with("bastion.example\n"), "{asked}");
    assert_eq!(drivers.tunnels.listed().len(), 1);
    drop(opened);
    assert!(drivers.tunnels.listed().is_empty(), "closed with its driver");
}

#[test]
fn every_kind_is_made_or_says_why_not() {
    let desk = tempfile::tempdir().unwrap();
    let runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let drivers = drivers(desk.path(), &runtime);
    let mut sqlite = Connection::new("1", "Local", Kind::Sqlite);
    sqlite.file_path = "~/shop.db".into();
    let opened = block_on(drivers.open(&sqlite, &Secrets::default())).unwrap();
    block_on(opened.driver.connect()).unwrap();
    let result = block_on(opened.driver.execute("SELECT 1 AS one", 10)).unwrap();
    assert_eq!(result.columns, ["one"]);
    assert!(desk.path().join("shop.db").exists(), "~ is the home given");

    // DuckDB: a file under the home given, or in a build without its library,
    // that said when it connects.
    let mut duck = Connection::new("5", "Duck", Kind::Duckdb);
    duck.file_path = "~/shop.duckdb".into();
    let opened = block_on(drivers.open(&duck, &Secrets::default())).unwrap();
    match block_on(opened.driver.connect()) {
        Ok(()) => {
            let result = block_on(opened.driver.execute("SELECT 42 AS answer", 10)).unwrap();
            assert_eq!(result.rows, [[Some("42".to_string())]]);
            assert!(desk.path().join("shop.duckdb").exists(), "~ is the home given");
        }
        Err(error) => {
            assert!(!overterm_database_duckdb::linked(), "{error}");
            assert!(
                error.to_string().starts_with("DuckDB's library isn't in this build"),
                "{error}"
            );
        }
    }

    for kind in [
        Kind::Postgres,
        Kind::Redis,
        Kind::Mysql,
        Kind::Mariadb,
        Kind::Mongodb,
        Kind::Documentdb,
        Kind::Kafka,
        Kind::Clickhouse,
        Kind::Bigquery,
        Kind::Prometheus,
        Kind::Neo4j,
        Kind::Ksqldb,
    ] {
        assert!(
            drivers.make(&Connection::new("2", "x", kind), &Secrets::default(), None, None).is_ok(),
            "{kind:?}"
        );
    }
    let refusal = |kind| {
        drivers
            .make(&Connection::new("3", "x", kind), &Secrets::default(), None, None)
            .err()
            .unwrap()
            .to_string()
    };
    assert_eq!(refusal(Kind::S3), "Storage runs no SQL.");
    assert_eq!(refusal(Kind::Oracle), "Oracle Database isn't in this version of Overterm yet.");

    let mut dynamo = Connection::new("4", "Dynamo", Kind::Dynamodb);
    dynamo.aws_profile = "prod".into();
    let error = block_on(drivers.open(&dynamo, &Secrets::default())).err().unwrap();
    assert!(error.to_string().starts_with("No access key for the AWS profile “prod”"), "{error}");
}
