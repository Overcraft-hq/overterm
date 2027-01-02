//! Redis's users, against what Swift's `RedisUserStatements` and
//! `RedisACLUser` answered (`Tests/Answers/database/users-redis`,
//! `DatabaseUsersMongoRedisAnswerTests`).

use overterm_database::users::{DatabaseGrant, GrantTarget, NewUser, UserStatementMaking, shape};
use overterm_database_redis::users::{self, AclUser, KEY_ACCESS, RedisUserStatements};
use serde_json::{Value, json};

#[test]
fn statements_and_acl_lines() {
    let maker = RedisUserStatements;
    let ann = shape::person("ann");
    overterm_answers::load("database", "users-redis").check(|input| {
        if input.get("form").is_some() {
            return shape::form(&maker.form());
        }
        if let Some(name) = input.get("redis-create") {
            let user = match name.as_str().unwrap() {
                "super" => NewUser {
                    name: "ops".into(),
                    password: "pw".into(),
                    superuser: true,
                    ..NewUser::default()
                },
                "off" => NewUser {
                    name: "idle".into(),
                    password: "pw".into(),
                    login: false,
                    ..NewUser::default()
                },
                _ => NewUser { name: "a b".into(), password: "p w".into(), ..NewUser::default() },
            };
            return shape::made(maker.create(&user), |it| {
                json!(it.iter().map(shape::statement).collect::<Vec<_>>())
            });
        }
        if let Some(name) = input.get("redis-keys") {
            let privileges: Vec<String> = match name.as_str().unwrap() {
                "both" => vec![KEY_ACCESS[0].into()],
                "read" => vec![KEY_ACCESS[1].into()],
                "write" => vec![KEY_ACCESS[2].into()],
                "read-write" => vec![KEY_ACCESS[1].into(), KEY_ACCESS[2].into()],
                "none" => Vec::new(),
                _ => vec!["+@all".into()],
            };
            let target = GrantTarget::Named {
                kind: "Keys".into(),
                name: input["pattern"].as_str().unwrap().into(),
            };
            return shape::made(maker.grant(&privileges, &target, &ann, false), shape::statement);
        }
        if let Some(pattern) = input.get("redis-channels") {
            let target = GrantTarget::Named {
                kind: "Channels".into(),
                name: pattern.as_str().unwrap().into(),
            };
            let privileges = vec!["subscribe and publish (&)".to_string()];
            return shape::made(maker.grant(&privileges, &target, &ann, false), shape::statement);
        }
        if input.get("redis-commands").is_some() {
            let privileges = vec!["+@read".to_string(), "+@write".to_string()];
            return shape::made(
                maker.grant(&privileges, &GrantTarget::Server, &ann, false),
                shape::statement,
            );
        }
        if let Some(kind) = input.get("redis-revoke") {
            let grant = DatabaseGrant {
                kind: kind.as_str().unwrap().into(),
                object: "x".into(),
                privileges: Vec::new(),
                grantable: false,
                target: None,
            };
            let user = shape::person(input["from"].as_str().unwrap());
            return maker.revoke(&grant, &user).as_ref().map_or(Value::Null, shape::statement);
        }
        if let Some(password) = input.get("redis-hash") {
            return json!(users::hash(password.as_str().unwrap()));
        }
        if let Some(line) = input.get("acl") {
            return AclUser::parse(line.as_str().unwrap()).map_or(Value::Null, |it| {
                json!({
                    "user": shape::user(&it.user()),
                    "grants": it.grants().iter().map(shape::grant).collect::<Vec<_>>(),
                })
            });
        }
        shape::answer(&maker, input, &|user| maker.create(user), &|user, to| {
            maker.password(user, to)
        })
        .unwrap_or_else(|| panic!("{input}"))
    });
}
