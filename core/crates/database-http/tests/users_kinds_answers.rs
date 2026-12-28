//! Neo4j's, InfluxDB's (1.x and 2.x) and RabbitMQ's users, against what
//! Swift answered (`Tests/Answers/database/users-neo4j`, `-influx`,
//! `-influx2`, `-rabbit`; `DatabaseUsersKindsAnswerTests`): the statements,
//! the sheets, and the answers read. A password's random salt is `<hash>` in
//! the statements; the hash is checked with a salt given.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use overterm_database::console::influx::Series;
use overterm_database::dialect::TableName;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantTarget, NewUser, UserAction, UserRefusal, UserStatement,
    UserStatementMaking, shape,
};
use overterm_database_http::influx_users::{self, Influx2UserStatements, InfluxUserStatements};
use overterm_database_http::neo4j_users::{self, Neo4jUserStatements};
use overterm_database_http::rabbit_users::{self, RabbitUserStatements};
use regex::Regex;
use serde_json::{Map, Value, json};

fn salted(text: &str) -> String {
    static NEO4J: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"'1,[0-9a-f]{64},[0-9a-f]{64}'").unwrap());
    static RABBIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""password_hash":"[A-Za-z0-9+/=]{48}""#).unwrap());
    let text = NEO4J.replace_all(text, "'<hash>'");
    RABBIT.replace_all(&text, r#""password_hash":"<hash>""#).into_owned()
}

fn statement(statement: &UserStatement) -> Value {
    json!({"sql": salted(&statement.sql), "shown": salted(&statement.shown)})
}

fn made<T>(made: Result<T, UserRefusal>, shape: impl Fn(&T) -> Value) -> Value {
    match made {
        Ok(it) => shape(&it),
        Err(why) => json!({"refused": why.message()}),
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("{value}"))
}

const PEOPLE: [&str; 11] = [
    "ann",
    "mixed Case",
    "role",
    "admin-role",
    "public",
    "tagged",
    "quoted",
    "slashed",
    "blank",
    "nul",
    "member",
];

fn person(name: &str) -> DatabaseUser {
    let mut user = DatabaseUser::new(match name {
        "role" => "readers",
        "admin-role" => "admin",
        "public" => "PUBLIC",
        "tagged" => "ops",
        "quoted" => "we\"i'rd`",
        "slashed" => "a/b c",
        "blank" => " ",
        "nul" => "a\0b",
        "member" => "ann",
        other => other,
    });
    if ["role", "admin-role", "public"].contains(&name) {
        user.is_role = true;
        user.can_login = false;
    }
    match name {
        "admin-role" => user.superuser = true,
        "tagged" => {
            user.superuser = true;
            user.attributes = vec!["administrator".into(), "monitoring".into()];
        }
        "member" => user.member_of = vec!["readers".into()],
        _ => {}
    }
    user
}

fn new_user(name: &str) -> NewUser {
    let with = |name: &str, password: &str| NewUser {
        name: name.into(),
        password: password.into(),
        ..NewUser::default()
    };
    match name {
        "plain" => with("ann", "s3cret'pass"),
        "short" => with("ann", "short"),
        "no-password" => with("ann", ""),
        "role" => NewUser { login: false, ..with("readers", "") },
        "admin" => NewUser { superuser: true, ..with("boss", "longenough") },
        "quoted" => with("a\"b`c", "x\\y'z\"12"),
        "slashed" => with("a/b", "12345678"),
        "blank" => with("  ", "12345678"),
        "unicode" => with("Ünal", "üüüüüüüü"),
        "seven" => with("ann", "ü234567"),
        other => panic!("no new user {other}"),
    }
}

fn named(kind: &str, name: &str) -> GrantTarget {
    GrantTarget::Named { kind: kind.into(), name: name.into() }
}

fn targets() -> Vec<(&'static str, GrantTarget)> {
    vec![
        ("server", GrantTarget::Server),
        ("database", GrantTarget::Database("shop".into())),
        ("empty-database", GrantTarget::Database(String::new())),
        ("odd-database", GrantTarget::Database("a\"b\\c".into())),
        (
            "table",
            GrantTarget::Table(TableName { schema: Some("shop".into()), name: "orders".into() }),
        ),
        ("graph", named("GRAPH", "movies")),
        ("all-graphs", named("GRAPH", "*")),
        ("named-database", named("DATABASE", "neo4j")),
        ("vhost", named("Vhost", "/")),
        ("odd-vhost", named("Vhost", "prod/eu")),
        ("topic", named("Topic", "/")),
    ]
}

fn grant(
    kind: &str,
    object: &str,
    privileges: &[&str],
    target: Option<GrantTarget>,
) -> DatabaseGrant {
    DatabaseGrant {
        kind: kind.into(),
        object: object.into(),
        privileges: privileges.iter().map(|it| (*it).to_string()).collect(),
        grantable: false,
        target,
    }
}

fn grants() -> Vec<DatabaseGrant> {
    let command = |text: &str| Some(named("command", text));
    vec![
        grant("role", "readers", &["member"], None),
        grant("role", "we`ird", &["member"], None),
        grant(
            "privilege",
            "GRANT ACCESS ON DATABASE * TO readers",
            &[],
            command("GRANT ACCESS ON DATABASE * TO readers"),
        ),
        grant(
            "privilege",
            "DENY WRITE ON GRAPH * TO `mixed Case`",
            &[],
            command("DENY WRITE ON GRAPH * TO `mixed Case`"),
        ),
        grant("privilege", "SET X TO readers", &[], command("SET X TO readers")),
        grant("admin", "every database", &["ALL PRIVILEGES"], Some(GrantTarget::Server)),
        grant("database", "shop", &["READ"], Some(GrantTarget::Database("shop".into()))),
        grant("database", "shop", &["WRITE"], Some(GrantTarget::Database("shop".into()))),
        grant("database", "shop", &["ALL PRIVILEGES"], Some(GrantTarget::Database("shop".into()))),
        grant("token", "ci", &["read buckets"], Some(named("token", "0a1b2c"))),
        grant("token", "odd", &[], Some(named("token", "../x"))),
        grant("vhost", "/", &["configure .*"], Some(named("Vhost", "/"))),
        grant("topic", "/ · amq.topic", &["write .*"], Some(named("Topic", "prod/eu"))),
        grant("table", "x", &["SELECT"], None),
    ]
}

/// The statement maker's answer to one recorded case; `None`: not one of
/// the harness's.
fn answer(maker: &dyn UserStatementMaking, input: &Value) -> Option<Value> {
    let get = |key: &str| input.get(key);
    if get("form").is_some() {
        return Some(shape::form(&maker.form()));
    }
    if let Some(name) = get("create") {
        return Some(made(maker.create(&new_user(text(name))), |it| {
            json!(it.iter().map(statement).collect::<Vec<_>>())
        }));
    }
    if let Some(name) = get("password") {
        return Some(made(maker.password(&person(text(name)), text(&input["to"])), statement));
    }
    if let Some(name) = get("drop") {
        return Some(made(maker.drop(&person(text(name))), statement));
    }
    if let Some(name) = get("grant-role") {
        return Some(made(maker.grant_role(&person("role"), &person(text(name))), statement));
    }
    if let Some(action) = get("offers") {
        let action = match text(action) {
            "password" => UserAction::Password,
            "grant" => UserAction::Grant,
            "grant-role" => UserAction::GrantRole,
            _ => UserAction::Drop,
        };
        return Some(json!(maker.offers(action, &person(text(&input["on"])))));
    }
    if let Some(name) = get("role-candidates") {
        let users: Vec<DatabaseUser> = PEOPLE.iter().map(|it| person(it)).collect();
        let found = maker.role_candidates(&person(text(name)), &users);
        return Some(json!(found.iter().map(DatabaseUser::display).collect::<Vec<_>>()));
    }
    if let Some(index) = get("revoke") {
        let grant = &grants()[index.as_u64()? as usize];
        let made = maker.revoke(grant, &person(text(&input["from"])));
        return Some(made.as_ref().map_or(Value::Null, statement));
    }
    if let Some(title) = get("target") {
        let form = maker.form();
        let kind = form.grant_kinds.iter().find(|it| it.title == text(title))?;
        let fields: Vec<String> =
            input["fields"].as_array()?.iter().map(|it| text(it).to_string()).collect();
        return Some(shape::target(&maker.target(kind, &fields)));
    }
    let on = |name: &str| targets().into_iter().find(|it| it.0 == name).map(|it| it.1);
    if let Some(name) = get("privileges") {
        return Some(json!(maker.privileges(&on(text(name))?)));
    }
    if let Some(index) = get("grant") {
        let on = on(text(&input["on"]))?;
        let all = maker.privileges(&on);
        let privileges: Vec<String> = match index.as_u64()? {
            0 => all.iter().take(1).cloned().collect(),
            1 => all.iter().skip(1).take(2).cloned().collect(),
            2 => vec!["READ".into(), "WRITE".into()],
            3 => vec!["ALL".into()],
            4 => Vec::new(),
            _ => vec!["NOPE".into()],
        };
        let who = person(text(&input["to"]));
        return Some(made(maker.grant(&privileges, &on, &who, false), statement));
    }
    None
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn neo4j() {
    let community = Neo4jUserStatements { enterprise: false };
    let enterprise = Neo4jUserStatements { enterprise: true };
    overterm_answers::load("database", "users-neo4j").check(|input| {
        if let Some(password) = input.get("encrypted") {
            let salt = hex(text(&input["salt"]));
            return json!(neo4j_users::encrypted(text(password), Some(&salt)));
        }
        if let Some(row) = input.get("user-row") {
            return neo4j_users::user(&object(row)).as_ref().map_or(Value::Null, shape::user);
        }
        if let Some(inner) = input.get("enterprise") {
            return answer(&enterprise, inner).unwrap_or_else(|| panic!("{input}"));
        }
        answer(&community, input).unwrap_or_else(|| panic!("{input}"))
    });
    // No salt given: a random one each time.
    let user = DatabaseUser::new("ann");
    assert_ne!(
        community.password(&user, "x").unwrap().sql,
        community.password(&user, "x").unwrap().sql
    );
}

fn series(value: &Value) -> Vec<Series> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|it| Series {
            name: String::new(),
            tags: BTreeMap::new(),
            columns: it["columns"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| text(c).to_string())
                .collect(),
            values: it["values"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    row.as_array().unwrap().iter().map(|v| v.as_str().map(str::to_string)).collect()
                })
                .collect(),
        })
        .collect()
}

#[test]
fn influx() {
    overterm_answers::load("database", "users-influx").check(|input| {
        if let Some(name) = input.get("name") {
            return json!(influx_users::name(text(name)));
        }
        if let Some(literal) = input.get("literal") {
            return json!(influx_users::literal(text(literal)));
        }
        if let Some(found) = input.get("users1") {
            return Value::Array(
                influx_users::users1(&series(found)).iter().map(shape::user).collect(),
            );
        }
        if let Some(found) = input.get("grants1") {
            return Value::Array(
                influx_users::grants1(&series(found)).iter().map(shape::grant).collect(),
            );
        }
        answer(&InfluxUserStatements, input).unwrap_or_else(|| panic!("{input}"))
    });
}

#[test]
fn influx2() {
    overterm_answers::load("database", "users-influx2").check(|input| {
        if let Some(body) = input.get("new-name") {
            return json!(Influx2UserStatements::new_name(Some(text(body))));
        }
        if let Some(data) = input.get("users2") {
            let found = influx_users::users2(text(data).as_bytes());
            return Value::Array(found.iter().map(shape::user).collect());
        }
        if let Some(data) = input.get("tokens") {
            let found = influx_users::tokens(text(data).as_bytes());
            return Value::Array(found.iter().map(shape::grant).collect());
        }
        answer(&Influx2UserStatements, input).unwrap_or_else(|| panic!("{input}"))
    });
}

#[test]
fn rabbit() {
    overterm_answers::load("database", "users-rabbit").check(|input| {
        if let Some(password) = input.get("hash") {
            let salt = hex(text(&input["salt"]));
            return json!(rabbit_users::hash(text(password), Some(&salt)));
        }
        if let Some(row) = input.get("user-row") {
            return rabbit_users::user(&object(row)).as_ref().map_or(Value::Null, shape::user);
        }
        if let Some(permissions) = input.get("permissions") {
            let list = |value: &Value| -> Vec<Map<String, Value>> {
                value.as_array().unwrap().iter().map(object).collect()
            };
            let found = rabbit_users::grants(&list(permissions), &list(&input["topics"]));
            return Value::Array(found.iter().map(shape::grant).collect());
        }
        answer(&RabbitUserStatements, input).unwrap_or_else(|| panic!("{input}"))
    });
}
