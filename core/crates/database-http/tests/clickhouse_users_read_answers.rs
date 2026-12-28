//! ClickHouse's users, roles and grants as its system tables list them,
//! against what Swift's `ClickHouseOps` answered
//! (`Tests/Answers/database/users-clickhouse-read`,
//! `DatabaseUsersCatalogAnswerTests`).

use overterm_database::monitoring::shape::result_from;
use overterm_database::users::shape;
use overterm_database_http::clickhouse_users;
use serde_json::{Value, json};

#[test]
fn users_and_grants() {
    overterm_answers::load("database", "users-clickhouse-read").check(|input| {
        if input.get("sql").is_some() {
            return json!(clickhouse_users::USERS_SQL);
        }
        if let Some(users) = input.get("users") {
            let found = clickhouse_users::users_read(
                &result_from(users),
                &result_from(&input["roles"]),
                &result_from(&input["memberships"]),
            );
            return Value::Array(found.iter().map(shape::user).collect());
        }
        let grants = clickhouse_users::grants_read(
            &result_from(&input["grants"]),
            &result_from(&input["roles"]),
        );
        Value::Array(grants.iter().map(shape::grant).collect())
    });
}
