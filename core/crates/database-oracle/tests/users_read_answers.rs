//! Oracle's users, roles and grants as its dictionary lists them, against
//! what Swift's `OracleOps` answered (`Tests/Answers/database/users-oracle-read`,
//! `DatabaseUsersCatalogAnswerTests`).

use overterm_database::driver::literal;
use overterm_database::monitoring::shape::result_from;
use overterm_database::users::shape;
use overterm_database_oracle::users_read;
use serde_json::{Value, json};

#[test]
fn users_and_grants() {
    overterm_answers::load("database", "users-oracle-read").check(|input| {
        if let Some(name) = input.get("sql") {
            return json!(match name.as_str().unwrap() {
                "users" => users_read::USERS_SQL.to_string(),
                "roles" => users_read::ROLES_SQL.to_string(),
                "role-grants" => users_read::ROLE_GRANTS_SQL.to_string(),
                "grants" => users_read::grants_sql(&literal("o'brien")),
                _ => users_read::OWN_GRANTS_SQL.to_string(),
            });
        }
        if let Some(users) = input.get("users") {
            let found = users_read::users(
                &result_from(users),
                &result_from(&input["roles"]),
                &result_from(&input["memberships"]),
            );
            return Value::Array(found.iter().map(shape::user).collect());
        }
        let grants = users_read::grants(&result_from(&input["grants"]));
        Value::Array(grants.iter().map(shape::grant).collect())
    });
    let gap = users_read::users_unread("ORA-00942", "");
    assert_eq!(gap.fix.as_deref(), Some("GRANT SELECT_CATALOG_ROLE TO <this user>; (by a DBA)"));
}
