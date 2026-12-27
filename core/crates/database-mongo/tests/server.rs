//! The driver against a real MongoDB, started by the test from Homebrew's
//! `mongod` on a port and data folder of its own and stopped after; never a
//! server already running. Skipped, said, when it isn't installed.
#![cfg(unix)]

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use overterm_database::connection::{Kind, SslMode};
use overterm_database::driver::Driver;
use overterm_database_mongo::dns::SystemDns;
use overterm_database_mongo::{MongoConfig, MongoDriver};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Command, Processes, Ready, Service, ServiceStart};
use overterm_platform::{App, Platform};

/// `OVERTERM_MONGOD` names a `mongod` of the person's choice (MongoDB's own
/// archive, unpacked anywhere); else Homebrew's.
fn mongod() -> Option<PathBuf> {
    if let Some(named) =
        std::env::var_os("OVERTERM_MONGOD").map(PathBuf::from).filter(|it| it.exists())
    {
        return Some(named);
    }
    ["/opt/homebrew/opt", "/usr/local/opt"]
        .iter()
        .flat_map(|prefix| {
            ["mongodb-community", "mongodb-community@8.0", "mongodb-community@7.0"]
                .map(|formula| Path::new(prefix).join(formula).join("bin/mongod"))
        })
        .find(|it| it.exists())
}

#[test]
fn a_real_server_answers() {
    let Some(mongod) = mongod() else {
        eprintln!(
            "no Homebrew mongod here and no OVERTERM_MONGOD: the real server's test is skipped"
        );
        return;
    };
    let folder = tempfile::tempdir().expect("a folder");
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let platform = Platform::isolated(App::OVERTERM).expect("a platform");
    let processes = Processes::new(Guard::Nobody).expect("processes");
    let command = Command::new(mongod, platform.environment())
        .arg("--dbpath")
        .arg(folder.path().as_os_str())
        .args(["--bind_ip", "127.0.0.1", "--port", &port.to_string(), "--nounixsocket"]);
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
    let config = MongoConfig {
        kind: Kind::Mongodb,
        host: format!("127.0.0.1:{port}"),
        port: None,
        srv: false,
        user: String::new(),
        password: None,
        database: "shop".into(),
        auth_source: String::new(),
        ssl_mode: SslMode::Disable,
        ca_file: String::new(),
        server_name: None,
        read_only: false,
    };
    let driver = MongoDriver::new(config, runtime.handle().clone(), Arc::new(SystemDns));
    block_on(driver.connect()).expect("connected");
    let inserted =
        block_on(driver.execute("db.users.insertMany([{ name: 'a', n: 1 }, { name: 'b' }])", 10));
    assert_eq!(inserted.expect("inserted").affected, Some(2));
    let found = block_on(driver.execute("db.users.find({}, { _id: 0 }).sort({ name: 1 })", 10));
    let found = found.expect("found");
    assert_eq!(found.columns, ["name", "n"]);
    assert_eq!(found.rows[1], [Some("b".to_string()), None]);
    assert!(block_on(driver.schemas()).expect("schemas").contains(&"shop".to_string()));
    assert_eq!(block_on(driver.tables("shop")).expect("tables")[0].name, "users");
    block_on(driver.close());
    service.close();
}
