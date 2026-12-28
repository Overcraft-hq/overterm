//! MySQL's and MariaDB's users and roles, against what Swift's `MySQLOps`
//! answered (`Tests/Answers/database/users-mysql`, `DatabaseUsersAnswerTests`).

use overterm_database::monitoring::shape::result_from;
use overterm_database::users::{DatabaseGrant, DatabaseUser, GrantTarget, UserDialect};
use overterm_database_mysql::users;
use serde_json::{Value, json};

fn user(user: &DatabaseUser) -> Value {
    json!({
        "name": user.name, "host": user.host, "role": user.is_role, "login": user.can_login,
        "superuser": user.superuser, "attributes": user.attributes, "valid-until": user.valid_until,
        "limit": user.connection_limit, "member-of": user.member_of,
    })
}

fn target(target: Option<&GrantTarget>) -> Value {
    match target {
        None => Value::Null,
        Some(GrantTarget::Server) => json!(["server"]),
        Some(GrantTarget::Database(name)) => json!(["database", name]),
        Some(GrantTarget::Table(table)) => json!(["table", table.schema, table.name]),
        Some(other) => panic!("{other:?}"),
    }
}

fn grant(grant: &DatabaseGrant) -> Value {
    json!({
        "kind": grant.kind, "object": grant.object, "privileges": grant.privileges,
        "grantable": grant.grantable, "target": target(grant.target.as_ref()),
    })
}

#[test]
fn users_and_grants() {
    overterm_answers::load("database", "users-mysql").check(|input| {
        let (ask, value) =
            input.as_object().unwrap().iter().find(|(key, _)| *key != "roles").unwrap();
        match ask.as_str() {
            "sql" => json!(match value.as_str().unwrap() {
                "mysql-users" => users::MYSQL_USERS_SQL,
                "maria-users" => users::MARIA_USERS_SQL,
                "mysql-roles" => users::MYSQL_ROLES_SQL,
                _ => users::MARIA_ROLES_SQL,
            }),
            "users" => json!(
                users::users(&result_from(value), &result_from(&input["roles"]))
                    .iter()
                    .map(user)
                    .collect::<Vec<_>>()
            ),
            "grants" => json!(
                users::grants(&[value.as_str().unwrap().to_string()])
                    .iter()
                    .map(grant)
                    .collect::<Vec<_>>()
            ),
            "redact" => json!(users::redact(value.as_str().unwrap())),
            "target" => target(users::target(value.as_str().unwrap()).as_ref()),
            other => panic!("{other}"),
        }
    });
}

#[test]
fn a_users_grants_asked() {
    let mut role = DatabaseUser::new("editor");
    role.is_role = true;
    assert_eq!(users::grants_sql(&role, UserDialect::Mariadb), "SHOW GRANTS FOR `editor`");
    role.host = Some("%".into());
    assert_eq!(users::grants_sql(&role, UserDialect::Mysql), "SHOW GRANTS FOR 'editor'@'%'");
}
