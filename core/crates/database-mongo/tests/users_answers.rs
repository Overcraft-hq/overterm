//! MongoDB's users, against what Swift's `MongoUserStatements` and `MongoOps`
//! answered (`Tests/Answers/database/users-mongo`,
//! `DatabaseUsersMongoRedisAnswerTests`). Documents come as the mongo shell
//! writes them, read by the console's parser.

use overterm_database::bson::{Document, Value as Bson};
use overterm_database::console::mongo::{Parser, SystemFresh};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantTarget, NewUser, UserStatementMaking, shape,
};
use overterm_database_mongo::users::{self, MongoUserStatements};
use serde_json::{Value, json};

fn documents(text: &str) -> Vec<Document> {
    match Parser::new(text, &mut SystemFresh).value() {
        Ok(Bson::Array(items)) => items
            .into_iter()
            .filter_map(|it| match it {
                Bson::Document(document) => Some(document),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

const FOUND: &str = "[{ user: 'zed', db: 'shop', roles: [{ role: 'readWrite', db: 'shop' }], mechanisms: ['SCRAM-SHA-256'] }, { user: 'admin', db: 'admin', roles: [{ role: 'root', db: 'admin' }, { role: 'read' }], mechanisms: ['SCRAM-SHA-1', 'SCRAM-SHA-256', 5], authenticationRestrictions: [{ clientSource: ['10.0.0.0/8'] }] }, { user: 'sys', roles: [{ role: '__system', db: 'admin' }], authenticationRestrictions: [] }, { db: 'x' }, { user: 'amy', db: 'shop', roles: 'none' }]";
const ROLES: &str = "[{ role: 'auditors', db: 'shop', isBuiltin: false, roles: [{ role: 'read', db: 'shop' }] }, { role: 'read', db: 'shop', isBuiltin: true }, { role: 'ops', roles: [] }, { role: 'flag', db: 'a', isBuiltin: 1 }, { db: 'nameless' }]";
const ENTRIES: &str = "[{ user: 'ann', roles: [{ role: 'readWrite', db: 'shop' }, { role: 'clusterMonitor', db: 'admin' }], inheritedPrivileges: [{ resource: { db: 'shop', collection: '' }, actions: ['update', 'find', 'insert'] }, { resource: { db: 'shop', collection: 'orders' }, actions: ['remove'] }, { resource: { cluster: true }, actions: ['serverStatus'] }, { resource: { anyResource: true }, actions: ['anyAction'] }, { resource: { db: '', collection: '' }, actions: ['listDatabases'] }, { actions: ['x', 7] }], privileges: [{ resource: { db: 'never' }, actions: ['read'] }] }, { role: 'auditors', roles: [], privileges: [{ resource: { db: 'shop', collection: 'audit' }, actions: ['find'] }] }, { user: 'bare' }]";

fn in_shop(role: bool) -> DatabaseUser {
    let mut user = DatabaseUser::new(if role { "auditors" } else { "ann" });
    user.host = Some("shop".into());
    user.is_role = role;
    user.can_login = !role;
    user
}

fn of(input: &Value, key: &str) -> DatabaseUser {
    in_shop(input[key].as_str() == Some("role"))
}

#[test]
fn statements_and_catalog() {
    let maker = MongoUserStatements { signs_in_to: "shop".into() };
    overterm_answers::load("database", "users-mongo").check(|input| {
        if let Some(form) = input.get("form") {
            return match form.as_str().unwrap() {
                "mongo" => shape::form(&maker.form()),
                _ => shape::form(&MongoUserStatements::default().form()),
            };
        }
        if let Some(host) = input.get("create-in") {
            let user = NewUser {
                name: "ann".into(),
                host: host.as_str().unwrap().into(),
                password: "pw\"x".into(),
                ..NewUser::default()
            };
            return shape::made(maker.create(&user), |it| {
                json!(it.iter().map(shape::statement).collect::<Vec<_>>())
            });
        }
        if input.get("password-in").is_some() {
            return shape::made(maker.password(&in_shop(false), "n3w"), shape::statement);
        }
        if let Some(name) = input.get("mongo-grant") {
            let (roles, database): (&[&str], &str) = match name.as_str().unwrap() {
                "one" => (&["readWrite"], "shop"),
                "admin" => (&["root", "read"], "admin"),
                "not-here" => (&["root"], "shop"),
                "none" => (&[], "shop"),
                _ => (&["read"], " "),
            };
            let roles: Vec<String> = roles.iter().map(|it| it.to_string()).collect();
            let target = GrantTarget::Database(database.into());
            return shape::made(
                maker.grant(&roles, &target, &of(input, "to"), false),
                shape::statement,
            );
        }
        if let Some(object) = input.get("mongo-revoke") {
            let grant = DatabaseGrant {
                kind: input["kind"].as_str().unwrap().into(),
                object: object.as_str().unwrap().into(),
                privileges: vec!["granted role".into()],
                grantable: false,
                target: None,
            };
            return maker
                .revoke(&grant, &of(input, "from"))
                .as_ref()
                .map_or(Value::Null, shape::statement);
        }
        if input.get("mongo-grant-role").is_some() {
            return shape::made(
                maker.grant_role(&in_shop(true), &in_shop(false)),
                shape::statement,
            );
        }
        if input.get("mongo-drop").is_some() {
            return shape::made(maker.drop(&in_shop(true)), shape::statement);
        }
        if input.get("mongo-users").is_some() {
            return Value::Array(users::users(&documents(FOUND)).iter().map(shape::user).collect());
        }
        if input.get("mongo-roles").is_some() {
            return Value::Array(users::roles(&documents(ROLES)).iter().map(shape::user).collect());
        }
        if let Some(index) = input.get("mongo-grants") {
            let entry = &documents(ENTRIES)[index.as_u64().unwrap() as usize];
            return Value::Array(users::grants(entry).iter().map(shape::grant).collect());
        }
        shape::answer(&maker, input, &|user| maker.create(user), &|user, to| {
            maker.password(user, to)
        })
        .unwrap_or_else(|| panic!("{input}"))
    });
}
