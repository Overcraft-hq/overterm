//! PostgreSQL's and Redshift's users and roles, against what Swift's
//! `PostgresOps` answered (`Tests/Answers/database/users-postgres`,
//! `DatabaseUsersAnswerTests`).

use overterm_database::driver::literal;
use overterm_database::monitoring::shape::result_from;
use overterm_database::users::{DatabaseGrant, DatabaseUser, GrantTarget};
use overterm_database_postgres::users;
use serde_json::{Value, json};

fn user(user: &DatabaseUser) -> Value {
    json!({
        "name": user.name, "host": user.host, "role": user.is_role, "login": user.can_login,
        "superuser": user.superuser, "attributes": user.attributes, "valid-until": user.valid_until,
        "limit": user.connection_limit, "member-of": user.member_of,
    })
}

fn grant(grant: &DatabaseGrant) -> Value {
    let target = match &grant.target {
        None => Value::Null,
        Some(GrantTarget::Database(name)) => json!(["database", name]),
        Some(GrantTarget::Schema(name)) => json!(["schema", name]),
        Some(GrantTarget::Table(table)) => json!(["table", table.schema, table.name]),
        Some(other) => panic!("{other:?}"),
    };
    json!({"kind": grant.kind, "object": grant.object, "privileges": grant.privileges, "grantable": grant.grantable, "target": target})
}

#[test]
fn users_and_grants() {
    overterm_answers::load("database", "users-postgres").check(|input| {
        if let Some(name) = input.get("sql") {
            return json!(match name.as_str().unwrap() {
                "users" => users::USERS_SQL.to_string(),
                "redshift-users" => users::REDSHIFT_USERS_SQL.to_string(),
                "redshift-groups" => users::REDSHIFT_GROUPS_SQL.to_string(),
                "grants" => users::grants_sql(&literal("o'brien")),
                _ => users::redshift_grants_sql(&literal("o'brien")),
            });
        }
        if let Some(result) = input.get("users") {
            return json!(users::users(&result_from(result)).iter().map(user).collect::<Vec<_>>());
        }
        if let Some(result) = input.get("redshift-users") {
            let found = users::redshift_users(&result_from(result), &result_from(&input["groups"]));
            return json!(found.iter().map(user).collect::<Vec<_>>());
        }
        json!(users::grants(&result_from(&input["grants"])).iter().map(grant).collect::<Vec<_>>())
    });
    assert_eq!(
        users::redshift_grants_unread("no"),
        "Redshift's svv_relation_privileges couldn't be read: no"
    );
}
