//! The driver against a real MySQL or MariaDB, started by the test from
//! Homebrew's binaries on a port and data folder of its own and stopped
//! after; never a server already running. Skipped, said, when neither is
//! installed.
#![cfg(unix)]

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database::driver::Driver;
use overterm_database_mysql::{MySqlConfig, MySqlDriver};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{
    Cancel, Command, Exit, Processes, Ready, Run, Service, ServiceStart,
};
use overterm_platform::{App, Platform};

/// Homebrew's server, MySQL's or MariaDB's.
fn server() -> Option<PathBuf> {
    ["mysql", "mysql@8.4", "mariadb"]
        .iter()
        .flat_map(|formula| {
            ["/opt/homebrew/opt", "/usr/local/opt"].map(|prefix| {
                let bin = Path::new(prefix).join(formula).join("bin");
                [bin.join("mysqld"), bin.join("mariadbd")]
            })
        })
        .flatten()
        .find(|it| it.exists())
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").and_then(|it| it.local_addr()).map(|it| it.port()).unwrap()
}

#[test]
fn a_real_server_answers_in_text() {
    let Some(mysqld) = server() else {
        eprintln!("no Homebrew mysqld or mariadbd here: the real server's test is skipped");
        return;
    };
    let folder = tempfile::tempdir().expect("a folder");
    let data = folder.path().join("data");
    let platform = Platform::isolated(App::OVERTERM).expect("a platform");
    let processes = Processes::new(Guard::Nobody).expect("processes");
    let mariadb = mysqld.ends_with("mariadbd");
    let initialise = if mariadb {
        let install = mysqld.with_file_name("mariadb-install-db");
        Command::new(install, platform.environment())
            .arg(format!("--datadir={}", data.display()))
            .arg("--auth-root-authentication-method=normal")
    } else {
        Command::new(&mysqld, platform.environment())
            .arg("--initialize-insecure")
            .arg(format!("--datadir={}", data.display()))
    };
    let made = processes.run(Run::new(initialise), &Cancel::new()).expect("initialised");
    assert_eq!(made.exit, Exit::Code(0), "the data folder");
    let port = free_port();
    let command = Command::new(&mysqld, platform.environment())
        .arg("--no-defaults")
        .arg(format!("--datadir={}", data.display()))
        .arg(format!("--port={port}"))
        .arg("--bind-address=127.0.0.1")
        .arg(format!("--socket={}", folder.path().join("s").display()))
        .args(if mariadb { vec![] } else { vec!["--mysqlx=OFF".to_string()] });
    let address: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let service = Service::start(
        &processes,
        ServiceStart {
            command,
            ready: Ready::Tcp(address),
            timeout: Duration::from_secs(60),
            removing: vec![],
        },
        &Cancel::new(),
    )
    .expect("started");

    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let config = MySqlConfig {
        host: "127.0.0.1".into(),
        port,
        user: "root".into(),
        password: None,
        database: String::new(),
        ssl_mode: SslMode::Prefer,
        ca_file: String::new(),
        server_name: None,
        read_only: false,
    };
    let driver = MySqlDriver::new(config, runtime.handle().clone());
    block_on(driver.connect()).expect("connected");
    for statement in [
        "CREATE DATABASE shop",
        "CREATE TABLE shop.t (id INT PRIMARY KEY, price DECIMAL(10,2), note TEXT, at DATETIME)",
        "INSERT INTO shop.t VALUES (1, 1.50, 'ığ👍', '2026-01-02 03:04:05'), (2, NULL, '', NULL)",
    ] {
        block_on(driver.execute(statement, 10)).unwrap_or_else(|error| panic!("{error}"));
    }
    let updated = block_on(driver.execute("UPDATE shop.t SET note = 'y' WHERE id = 2", 10));
    assert_eq!(updated.expect("updated").affected, Some(1));
    let result = block_on(driver.execute("SELECT * FROM shop.t ORDER BY id", 10)).expect("rows");
    assert_eq!(result.columns, ["id", "price", "note", "at"]);
    assert_eq!(
        result.rows[0],
        [
            Some("1".to_string()),
            Some("1.50".into()),
            Some("ığ👍".into()),
            Some("2026-01-02 03:04:05".into())
        ]
    );
    assert_eq!(result.rows[1], [Some("2".to_string()), None, Some("y".into()), None]);
    assert!(block_on(driver.schemas()).expect("schemas").contains(&"shop".to_string()));
    let columns = block_on(driver.columns("shop")).expect("columns");
    assert_eq!(columns[1].kind, "decimal(10,2)");
    block_on(driver.close());
    service.close();
}
