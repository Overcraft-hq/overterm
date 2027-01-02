//! ClickHouse's Save and Users, and BigQuery's read-only refusal, against a
//! fake HTTP interface: each mutation counted by its key first and waited
//! for, one at a time; users and grants from the system tables, a missing
//! privilege said as a gap.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::editing::EditStatement;
use overterm_database::monitoring::Monitored;
use overterm_database::result::DatabaseError;
use overterm_database::users::{DatabaseUser, UserStatement};
use overterm_database_http::bigquery::BigQuery;
use overterm_database_http::clickhouse::ClickHouse;
use overterm_database_http::clickhouse_users;
use overterm_net::Net;

fn fake() -> Fake {
    Fake::start(|asked| {
        let statement = asked.body.as_str();
        if statement.starts_with("SELECT count() FROM `t`") {
            let found = if statement.contains("= 9") { "0" } else { "1" };
            return Reply::json(
                200,
                format!(r#"{{"meta":[{{"name":"c"}}],"data":[["{found}"]]}}"#),
            );
        }
        if statement.starts_with("ALTER TABLE") || statement.starts_with("DELETE") {
            if statement.contains("boom") {
                return Reply::text(
                    400,
                    "Code: 47. DB::Exception: Missing columns: 'boom'. (UNKNOWN_IDENTIFIER)",
                );
            }
            return Reply::text(200, "");
        }
        if statement == clickhouse_users::USERS_SQL {
            return Reply::json(
                200,
                r#"{"meta":[{"name":"name"},{"name":"storage"},{"name":"auth"},{"name":"hosts"},{"name":"default_database"}],
"data":[["ann","local_directory","sha256_password","::/0","shop"],["default","users_xml","no_password","",""]]}"#,
            );
        }
        if statement == clickhouse_users::ROLES_SQL {
            return Reply::json(
                200,
                r#"{"meta":[{"name":"name"},{"name":"storage"}],"data":[["readers","local_directory"]]}"#,
            );
        }
        if statement.starts_with("SELECT access_type") {
            return Reply::text(
                500,
                "Code: 497. DB::Exception: ann: Not enough privileges. To execute this query, it's necessary to have the grant SHOW USERS ON *.*. (ACCESS_DENIED)",
            );
        }
        if statement.starts_with("CREATE USER") {
            return Reply::text(
                500,
                "Code: 62. DB::Exception: Syntax error near 'IDENTIFIED BY 'hunter22''",
            );
        }
        // The memberships: not readable here.
        Reply::text(
            500,
            "Code: 60. DB::Exception: Table system.role_grants doesn't exist. (UNKNOWN_TABLE)",
        )
    })
}

fn driver(fake: &Fake, read_only: bool) -> ClickHouse {
    let mut connection = fake.connection(Kind::Clickhouse);
    connection.read_only = read_only;
    ClickHouse::new(&Net::new().unwrap(), connection, None, None).unwrap()
}

fn counted(sql: &str, condition: &str) -> EditStatement {
    EditStatement::new(sql.into(), Some(format!("SELECT count() FROM `t` WHERE {condition}")))
}

#[test]
fn clickhouse_mutations_run_one_at_a_time_each_counted_first() {
    let fake = fake();
    let driver = driver(&fake, false);
    let editing = driver.editing().expect("ClickHouse edits rows");
    block_on(editing.apply(vec![
        counted("DELETE FROM `t` WHERE `id` = 2", "`id` = 2"),
        counted("ALTER TABLE `t` UPDATE `a` = 1 WHERE `id` = 1", "`id` = 1"),
    ]))
    .expect("saved");
    let posted: Vec<String> = fake.asked().iter().map(|it| it.body.clone()).collect();
    assert_eq!(
        posted,
        [
            "SELECT count() FROM `t` WHERE `id` = 2",
            "DELETE FROM `t` WHERE `id` = 2",
            "SELECT count() FROM `t` WHERE `id` = 1",
            "ALTER TABLE `t` UPDATE `a` = 1 WHERE `id` = 1"
        ]
    );
    assert_eq!(fake.last().query("mutations_sync").as_deref(), Some("1"));

    let stopped = block_on(editing.apply(vec![
        counted("ALTER TABLE `t` UPDATE `a` = 1 WHERE `id` = 1", "`id` = 1"),
        counted("ALTER TABLE `t` UPDATE `a` = 1 WHERE `id` = 9", "`id` = 9"),
    ]))
    .unwrap_err();
    assert!(stopped.to_string().starts_with("Statement 2's key finds 0 rows, not 1"), "{stopped}");
    let failed = block_on(
        editing.apply(vec![EditStatement::new("ALTER TABLE `t` UPDATE boom".into(), None)]),
    )
    .unwrap_err();
    assert!(failed.to_string().starts_with("Statement 1 failed: "), "{failed}");
    assert!(block_on(editing.save_note()).starts_with("ClickHouse: each change is a mutation"));
}

#[test]
fn clickhouse_users_are_read_and_a_missing_privilege_is_a_gap() {
    let fake = fake();
    let driver = driver(&fake, false);
    let manage = driver.user_management().expect("ClickHouse has users");
    let Monitored::Value(users) = block_on(manage.users()).unwrap() else { panic!() };
    let names: Vec<&str> = users.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["ann", "default", "readers"]);
    assert_eq!(users[0].attributes, ["roles not read", "sha256_password", "default shop"]);
    assert_eq!(users[1].attributes[1], clickhouse_users::CONFIG_USER);
    let Monitored::Unavailable(gap) = block_on(manage.grants(&DatabaseUser::new("ann"))).unwrap()
    else {
        panic!()
    };
    assert!(gap.reason.starts_with("This user may not read grants: "), "{gap:?}");
    let failed = block_on(manage.run(vec![UserStatement::masked(
        "CREATE USER ann IDENTIFIED BY 'hunter22'",
        "CREATE USER ann IDENTIFIED BY '••••••••'",
    )]))
    .unwrap_err();
    assert!(!failed.to_string().contains("hunter22"), "{failed}");
}

#[test]
fn read_only_connections_send_no_save_and_no_user_change() {
    let fake = fake();
    let driver = driver(&fake, true);
    let save = vec![EditStatement::new("DELETE FROM `t` WHERE `id` = 1".into(), None)];
    assert_eq!(
        block_on(driver.editing().unwrap().apply(save.clone())),
        Err(DatabaseError::ReadOnly("saving the edits".into()))
    );
    assert_eq!(
        block_on(driver.user_management().unwrap().run(vec![UserStatement::new("DROP USER ann")])),
        Err(DatabaseError::ReadOnly("changing users".into()))
    );
    assert!(fake.asked().is_empty());

    let mut connection = fake.connection(Kind::Bigquery);
    connection.project = "acme".into();
    connection.read_only = true;
    let address = format!("http://127.0.0.1:{}", fake.port);
    let bigquery = BigQuery::new(&Net::new().unwrap(), connection, None, None, &address).unwrap();
    assert!(bigquery.user_management().is_none());
    assert_eq!(
        block_on(bigquery.editing().expect("BigQuery edits rows").apply(save)),
        Err(DatabaseError::ReadOnly("saving the edits".into()))
    );
    assert!(fake.asked().is_empty());
}
