//! The driver against a real Oracle Database, only when
//! `OVERTERM_ORACLE_URL` names one — an Easy Connect string with its login,
//! `user/password@host:port/service` (`tcps://` for TLS, which then
//! believes any certificate) — and skipped, said, when it doesn't. The test
//! starts no server; it makes no table, and reads only what it selects from
//! `dual` and the dictionary.

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database::console::oracle::parse_address;
use overterm_database::driver::Driver;
use overterm_database_oracle::{OracleConfig, OracleDriver};
use zeroize::Zeroizing;

fn configured() -> Option<OracleConfig> {
    let url = std::env::var("OVERTERM_ORACLE_URL").ok()?;
    let address = parse_address(&url).expect("an Easy Connect string with user/password@");
    Some(OracleConfig {
        host: address.host,
        port: address.port.and_then(|it| u16::try_from(it).ok()),
        user: address.user.unwrap_or_default(),
        password: address.password.map(Zeroizing::new),
        database: address.service,
        sid: address.sid,
        ssl_mode: if address.tls { SslMode::Require } else { SslMode::Disable },
        ca_file: String::new(),
        server_name: None,
        read_only: false,
    })
}

fn cell(driver: &OracleDriver, sql: &str) -> Option<String> {
    let result = block_on(driver.execute(sql, 10)).unwrap_or_else(|error| panic!("{sql}: {error}"));
    result.rows.into_iter().next().and_then(|row| row.into_iter().next().flatten())
}

#[test]
fn a_real_server_answers_in_text() {
    let Some(config) = configured() else {
        eprintln!("OVERTERM_ORACLE_URL isn't set: the real-server test is skipped.");
        return;
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let driver = OracleDriver::new(config, runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    assert!(driver.own_session().is_some());

    for (sql, said) in [
        ("SELECT 1 FROM dual", "1"),
        ("SELECT -12.5 FROM dual", "-12.5"),
        ("SELECT 'héllo' FROM dual", "héllo"),
        ("SELECT N'ünïcode' FROM dual", "ünïcode"),
        ("SELECT DATE '2024-02-29' FROM dual", "2024-02-29"),
        ("SELECT TIMESTAMP '2024-02-29 13:14:15.5' FROM dual", "2024-02-29 13:14:15.5"),
        ("SELECT TIMESTAMP '2024-02-29 13:14:15 +05:30' FROM dual", "2024-02-29 13:14:15 +05:30"),
        ("SELECT INTERVAL '2 03:04:05.5' DAY TO SECOND FROM dual", "+2 03:04:05.5"),
        ("SELECT INTERVAL '1-6' YEAR TO MONTH FROM dual", "+1-06"),
        ("SELECT HEXTORAW('DEAD') FROM dual", "DEAD"),
        ("SELECT TO_BINARY_DOUBLE(1.5) FROM dual", "1.5"),
        ("SELECT TO_BINARY_FLOAT(2) FROM dual", "2.0"),
        ("SELECT TO_CLOB('a clob') FROM dual", "a clob"),
    ] {
        assert_eq!(cell(&driver, sql).as_deref(), Some(said), "{sql}");
    }
    assert_eq!(cell(&driver, "SELECT NULL FROM dual"), None);
    // LOCAL TIME ZONE comes in UTC: shown on the session's clock, as its
    // own TO_CHAR says it.
    let ltz = "CAST(TIMESTAMP '2024-01-02 03:04:05 +00:00' AS TIMESTAMP WITH LOCAL TIME ZONE)";
    assert_eq!(
        cell(&driver, &format!("SELECT {ltz} FROM dual")),
        cell(&driver, &format!("SELECT TO_CHAR({ltz}, 'YYYY-MM-DD HH24:MI:SS') FROM dual"))
    );
    let long =
        cell(&driver, "SELECT TO_CLOB(RPAD('x', 4000, 'x')) || RPAD('y', 1000, 'y') FROM dual");
    assert_eq!(long.as_deref().map(|it| it.ends_with("… (CLOB, 5000 characters)")), Some(true));

    let many = block_on(driver.execute("SELECT level FROM dual CONNECT BY level <= 2500", 2000))
        .expect("rows");
    assert_eq!(many.rows.len(), 2000);
    assert!(many.truncated);
    assert_eq!(many.rows[1999][0].as_deref(), Some("2000"));

    let block =
        block_on(driver.execute("BEGIN DBMS_OUTPUT.PUT_LINE('said'); END;", 10)).expect("a block");
    assert_eq!(block.message.as_deref(), Some("PL/SQL procedure successfully completed.\nsaid"));

    let desc = block_on(driver.execute("DESC dual", 10)).expect("described");
    assert_eq!(desc.columns, ["Name", "Null?", "Type"]);
    assert_eq!(desc.rows[0][2].as_deref(), Some("VARCHAR2(1)"));

    let error =
        block_on(driver.execute("SELECT * FROM no_such_table_here", 10)).expect_err("refused");
    assert!(error.to_string().starts_with("ORA-00942"), "{error}");
    assert_eq!(cell(&driver, "SELECT 'still here' FROM dual").as_deref(), Some("still here"));

    let schemas = block_on(driver.schemas()).expect("schemas");
    assert!(!schemas.is_empty());
    block_on(driver.tables(&schemas[0])).expect("tables");
    block_on(driver.close());
}

/// The Server page against the real server, whoever signs in: each part
/// read, or refused with the GRANT that would open it; with v$session,
/// this connection's own session among the others, never stopped from here.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::Monitored;
    let Some(config) = configured() else { return };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let driver = OracleDriver::new(config, runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    let page = driver.monitoring().expect("Oracle has a page");
    let overview = block_on(page.overview()).expect("an overview");
    assert_eq!(overview.facts[0].title, "Version");
    let refused = |gap: &overterm_database::monitoring::MonitorGap| {
        assert!(gap.fix.as_deref().is_some_and(|it| it.contains("GRANT")), "{gap:?}")
    };
    match block_on(page.activity()).expect("activity") {
        Monitored::Value(sessions) => {
            let own = sessions.iter().find(|it| it.is_own).expect("this connection's own session");
            assert_eq!(
                block_on(page.stop_session(&own.id, true)).unwrap_err().to_string(),
                "That is this connection's own session."
            );
        }
        Monitored::Unavailable(gap) => refused(&gap),
    }
    if let Monitored::Unavailable(gap) = block_on(page.slow_queries()).expect("slow queries") {
        refused(&gap);
    }
    if let Monitored::Unavailable(gap) = block_on(page.locks()).expect("locks") {
        refused(&gap);
    }
    let Monitored::Value(_) = block_on(page.sizes()).expect("sizes") else { panic!() };
    block_on(driver.close());
}
