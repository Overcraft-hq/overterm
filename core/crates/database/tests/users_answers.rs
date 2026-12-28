//! `overterm_database::users` against what Swift's `UserStatements`,
//! `SQLUserStatements`, `GrantTargets` and `UserRequest` answered
//! (`Tests/Answers/database/users-*`, `DatabaseUsersAnswerTests`).

use overterm_answers::text;
use overterm_database::dialect::TableName;
use overterm_database::users::{
    self, DatabaseGrant, DatabaseUser, GrantFill, GrantTarget, NewUser, SqlUserStatements,
    UserAction, UserDialect, UserRefusal, UserRequest, UserStatement, UserStatementMaking,
};
use serde_json::{Value, json};

const SALT: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

fn dialect(name: &str) -> UserDialect {
    match name {
        "postgres" => UserDialect::Postgres,
        "redshift" => UserDialect::Redshift,
        "mysql" => UserDialect::Mysql,
        "mariadb" => UserDialect::Mariadb,
        other => panic!("{other}"),
    }
}

fn statement(statement: &UserStatement) -> Value {
    json!({"sql": statement.sql, "shown": statement.shown})
}

fn made<T>(made: Result<T, UserRefusal>, shape: impl Fn(&T) -> Value) -> Value {
    match made {
        Ok(it) => shape(&it),
        Err(why) => json!({"refused": why.message()}),
    }
}

fn person(name: &str) -> DatabaseUser {
    let mut user = DatabaseUser::new(match name {
        "blank" => " \t",
        "nul" => "a\0b",
        "nohost" => "bob",
        other => other,
    });
    user.host = match name {
        "ann" | "reader" => Some("%".into()),
        "o'brien" => Some("10.0.%".into()),
        _ => None,
    };
    if name == "reader" {
        user.is_role = true;
        user.can_login = false;
    }
    user
}

fn target(name: &str) -> GrantTarget {
    let table = |schema: Option<&str>, name: &str| {
        GrantTarget::Table(TableName { schema: schema.map(str::to_string), name: name.into() })
    };
    match name {
        "server" => GrantTarget::Server,
        "database" => GrantTarget::Database("shop".into()),
        "schema" => GrantTarget::Schema("public".into()),
        "all-tables" => GrantTarget::AllTables("sales".into()),
        "table" => table(Some("shop"), "or`ders"),
        "bare-table" => table(None, "t"),
        "empty-database" => GrantTarget::Database(" ".into()),
        "named" => GrantTarget::Named { kind: "Vhost".into(), name: "/".into() },
        "empty-table" => table(Some("s"), ""),
        other => panic!("{other}"),
    }
}

fn new_user(name: &str) -> NewUser {
    let with = |name: &str, password: &str| NewUser {
        name: name.into(),
        password: password.into(),
        ..NewUser::default()
    };
    let dated = |date: &str| NewUser { valid_until: date.into(), ..with("ann", "x") };
    match name {
        "plain" => with("ann", "s3cret'"),
        "no-password" => with("ann", ""),
        "group" => NewUser { login: false, ..with("readers", "") },
        "everything" => NewUser {
            host: String::new(),
            superuser: true,
            create_databases: true,
            create_roles: true,
            valid_until: " 2027-01-31 ".into(),
            ..with("Ünïcode \"x\"", "p ä\u{00A0}ss")
        },
        "bad-date" => dated("2027-02-30"),
        "leap" => dated("2028-02-29"),
        "short-date" => dated("2027-1-5"),
        "blank" => with("  ", "x"),
        "nul" => with("a\0", "x"),
        "host" => NewUser { host: "localhost".into(), ..with("ann", "x\\y") },
        "zero-year" => dated("0000-01-01"),
        "month-13" => dated("2027-13-01"),
        "words" => dated("tomorrow"),
        "long-year" => dated("99999-01-01"),
        other => panic!("{other}"),
    }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|it| it.as_str().unwrap().to_string()).collect()
}

#[test]
fn statements() {
    overterm_answers::load("database", "users-statements").check(|input| {
        if let Some(name) = input.get("title") {
            return json!(target(name.as_str().unwrap()).title());
        }
        let dialect = dialect(text(input, "dialect"));
        let one = |key: &str| input.get(key).and_then(Value::as_str);
        if let Some(name) = one("create") {
            return made(users::create(&new_user(name), dialect, Some(&SALT)), |it| {
                json!(it.iter().map(statement).collect::<Vec<_>>())
            });
        }
        if let Some(name) = one("account") {
            return json!(users::account(&person(name), dialect));
        }
        if let Some(name) = one("password") {
            return made(
                users::password(&person(name), text(input, "to"), dialect, Some(&SALT)),
                statement,
            );
        }
        if let Some(name) = one("drop") {
            return made(users::drop(&person(name), dialect), statement);
        }
        if let Some(name) = one("grant-role") {
            return made(users::grant_role(&person(name), &person("reader"), dialect), statement);
        }
        if let Some(name) = one("revoke-role") {
            return made(users::revoke_role(&person(name), &person("reader"), dialect), statement);
        }
        if let Some(privileges) = input.get("grant") {
            let option = input["option"].as_bool().unwrap();
            return made(
                users::grant(
                    &strings(privileges),
                    &target(text(input, "on")),
                    &person("o'brien"),
                    dialect,
                    option,
                ),
                statement,
            );
        }
        if let Some(privileges) = input.get("revoke") {
            return made(
                users::revoke(
                    &strings(privileges),
                    &target(text(input, "on")),
                    &person("o'brien"),
                    dialect,
                ),
                statement,
            );
        }
        if let Some(name) = one("privileges") {
            return json!(users::privileges(&target(name), dialect));
        }
        json!(users::target_kinds(dialect))
    });
}

#[test]
fn passwords() {
    overterm_answers::load("database", "users-passwords").check(|input| {
        if let Some(password) = input.get("scram") {
            let salt = base64_decode(text(input, "salt"));
            return json!(users::scram_verifier(
                password.as_str().unwrap(),
                Some(&salt),
                input["iterations"].as_u64().unwrap() as u32
            ));
        }
        if let Some(password) = input.get("md5") {
            return json!(users::redshift_md5(password.as_str().unwrap(), text(input, "user")));
        }
        if let Some(message) = input.get("scrub") {
            let statement = UserStatement::masked(text(input, "sql"), text(input, "shown"));
            return json!(statement.scrub(message.as_str().unwrap()));
        }
        json!(users::MASK)
    });
    // No salt: a random one each time.
    assert_ne!(users::scram_verifier("x", None, 1), users::scram_verifier("x", None, 1));
}

fn base64_decode(text: &str) -> Vec<u8> {
    overterm_database::mongo::base64_decode(text).unwrap()
}

fn optional_text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

fn user_from(value: &Value) -> DatabaseUser {
    let mut user = DatabaseUser::new(value["name"].as_str().unwrap());
    user.host = optional_text(&value["host"]);
    user.is_role = value["role"].as_bool().unwrap();
    user.can_login = value["login"].as_bool().unwrap();
    user.superuser = value["superuser"].as_bool().unwrap();
    user.attributes = strings(&value["attributes"]);
    user.valid_until = optional_text(&value["valid-until"]);
    user.connection_limit = value["limit"].as_i64();
    user.member_of = strings(&value["member-of"]);
    user
}

fn user_shape(user: &DatabaseUser) -> Value {
    json!({
        "name": user.name, "host": user.host, "role": user.is_role, "login": user.can_login,
        "superuser": user.superuser, "attributes": user.attributes, "valid-until": user.valid_until,
        "limit": user.connection_limit, "member-of": user.member_of,
    })
}

fn target_shape(target: Option<&GrantTarget>) -> Value {
    match target {
        None => Value::Null,
        Some(GrantTarget::Server) => json!(["server"]),
        Some(GrantTarget::Database(name)) => json!(["database", name]),
        Some(GrantTarget::Schema(name)) => json!(["schema", name]),
        Some(GrantTarget::AllTables(name)) => json!(["all-tables", name]),
        Some(GrantTarget::Table(table)) => json!(["table", table.schema, table.name]),
        Some(GrantTarget::Named { kind, name }) => json!(["named", kind, name]),
    }
}

fn target_from(value: &Value) -> Option<GrantTarget> {
    let parts = value.as_array()?;
    let at = |index: usize| parts[index].as_str().unwrap_or_default().to_string();
    Some(match parts[0].as_str().unwrap() {
        "server" => GrantTarget::Server,
        "database" => GrantTarget::Database(at(1)),
        "schema" => GrantTarget::Schema(at(1)),
        "all-tables" => GrantTarget::AllTables(at(1)),
        "table" => GrantTarget::Table(TableName { schema: optional_text(&parts[1]), name: at(2) }),
        _ => GrantTarget::Named { kind: at(1), name: at(2) },
    })
}

fn grant_from(value: &Value) -> DatabaseGrant {
    DatabaseGrant {
        kind: value["kind"].as_str().unwrap().into(),
        object: value["object"].as_str().unwrap().into(),
        privileges: strings(&value["privileges"]),
        grantable: value["grantable"].as_bool().unwrap(),
        target: target_from(&value["target"]),
    }
}

fn people() -> Vec<DatabaseUser> {
    let mut out: Vec<DatabaseUser> =
        ["ann", "blank", "nohost", "nul", "o'brien", "quoted\"name", "reader"]
            .iter()
            .map(|it| person(it))
            .collect();
    let mut admins = DatabaseUser::new("admins");
    admins.is_role = true;
    admins.can_login = false;
    out.push(admins);
    out
}

#[test]
fn the_sheets() {
    overterm_answers::load("database", "users-sheets").check(|input| {
        if let Some(unread) = input.get("roles-unread") {
            let mut roles = vec![DatabaseUser::new("a"), DatabaseUser::new("b")];
            roles[1].host = Some("h".into());
            let unread = unread.as_bool().unwrap();
            if !unread {
                roles[0].attributes = vec!["x".into()];
            }
            return json!(
                users::roles_unread(roles, unread).iter().map(user_shape).collect::<Vec<_>>()
            );
        }
        let maker = SqlUserStatements { dialect: dialect(text(input, "dialect")) };
        let form = maker.form();
        if input.get("form").is_some() {
            return json!({
                "account": form.account, "account-fill": form.account_fill, "login": form.login,
                "superuser": form.superuser, "create-databases": form.create_databases,
                "create-roles": form.create_roles, "valid-until": form.valid_until,
                "password-note": form.password_note,
                "grant-kinds": form.grant_kinds.iter().map(|kind| json!({
                    "title": kind.title,
                    "fields": kind.fields.iter().map(|field| match &field.fill {
                        GrantFill::Empty => json!([field.title, "empty"]),
                        GrantFill::Database => json!([field.title, "database"]),
                        GrantFill::Schema => json!([field.title, "schema"]),
                        GrantFill::Text(text) => json!([field.title, "text", text]),
                    }).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "grant-option": form.grant_option, "grants-note": form.grants_note,
                "no-grants": form.no_grants, "noun": form.noun, "sql": form.sql,
            });
        }
        if let Some(action) = input.get("offers") {
            let action = match action.as_str().unwrap() {
                "password" => UserAction::Password,
                "grant" => UserAction::Grant,
                "grant-role" => UserAction::GrantRole,
                _ => UserAction::Drop,
            };
            return json!(maker.offers(action, &person(text(input, "on"))));
        }
        if let Some(title) = input.get("target") {
            let kind =
                form.grant_kinds.iter().find(|it| it.title == title.as_str().unwrap()).unwrap();
            return target_shape(Some(&maker.target(kind, &strings(&input["fields"]))));
        }
        if input.get("revoke-grant").is_some() {
            let made = maker.revoke(&grant_from(&input["grant"]), &person("ann"));
            return made.as_ref().map_or(Value::Null, statement);
        }
        if input.get("revoke-target").is_some() {
            return target_shape(grant_from(&input["grant"]).revoke_target(maker.dialect).as_ref());
        }
        let who = user_from(&input["role-candidates"]);
        json!(
            maker
                .role_candidates(&who, &people())
                .iter()
                .map(DatabaseUser::display)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn requests() {
    overterm_answers::load("database", "users-requests").check(|input| {
        if let Some(text) = input.get("request") {
            return match UserRequest::parse(text.as_str().unwrap()) {
                Some(it) => json!({"new": it.only_new, "method": it.method, "path": it.path, "body": it.body}),
                None => Value::Null,
            };
        }
        let object: Vec<(&str, &str)> = input["json"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str().unwrap()))
            .collect();
        json!(UserRequest::json(&object))
    });
}

#[test]
fn json_strings() {
    assert_eq!(users::json_strings("[\"a\",\"b\"]"), ["a", "b"]);
    assert!(users::json_strings("[1, \"a\"]").is_empty());
    assert!(users::json_strings("nope").is_empty());
}
