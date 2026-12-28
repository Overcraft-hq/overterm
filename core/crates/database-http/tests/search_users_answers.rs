//! Elasticsearch's and OpenSearch's users, against what Swift's
//! `SearchUserStatements` and `SearchOps` answered
//! (`Tests/Answers/database/users-search`, `DatabaseUsersSearchAnswerTests`).

use overterm_database::users::{DatabaseUser, UserStatementMaking, shape};
use overterm_database_http::search_users::{self, Entries, SearchUserStatements};
use serde_json::{Value, json};

fn person(shape: &Value) -> DatabaseUser {
    let strings = |key: &str| -> Vec<String> {
        shape[key]
            .as_array()
            .map(|it| it.iter().filter_map(|it| it.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    let mut user = DatabaseUser::new(shape["name"].as_str().unwrap_or_default());
    user.is_role = shape["role"].as_bool().unwrap_or(false);
    user.can_login = shape["login"].as_bool().unwrap_or(true);
    user.attributes = strings("attributes");
    user.member_of = strings("member-of");
    user
}

fn entries(value: &Value) -> Entries {
    search_users::entries(value.to_string().as_bytes())
}

fn role(name: &str) -> DatabaseUser {
    let mut role = DatabaseUser::new(name);
    role.is_role = true;
    role.can_login = false;
    role
}

#[test]
fn users_and_requests() {
    overterm_answers::load("database", "users-search").check(|input| {
        let maker =
            SearchUserStatements { opensearch: input["opensearch"].as_bool().unwrap_or(false) };
        if let Some(case) = input.get("case") {
            if case.get("form").is_some() {
                return shape::form(&maker.form());
            }
            return shape::answer(&maker, case, &|user| maker.create(user), &|user, to| {
                maker.password(user, to)
            })
            .unwrap_or_else(|| panic!("{case}"));
        }
        if let Some(name) = input.get("grant-role") {
            let made = maker.grant_role(&role(name.as_str().unwrap()), &person(&input["to"]));
            return shape::made(made, shape::statement);
        }
        if let Some(name) = input.get("revoke-role") {
            let made = maker.revoke_role(&role(name.as_str().unwrap()), &person(&input["from"]));
            return shape::made(made, shape::statement);
        }
        if let Some(status) = input.get("gap") {
            let gap = search_users::security_gap(
                status.as_u64().unwrap() as u16,
                input["said"].as_str().unwrap(),
                maker.opensearch,
                input["user"].as_str().unwrap(),
            );
            return json!({"reason": gap.reason, "fix": gap.fix});
        }
        if let Some(users) = input.get("elastic-users") {
            let found = search_users::elastic_users(&entries(users), &entries(&input["roles"]));
            return Value::Array(found.iter().map(shape::user).collect());
        }
        if let Some(users) = input.get("opensearch-users") {
            let found = search_users::opensearch_users(
                &entries(users),
                &entries(&input["roles"]),
                &entries(&input["mapping"]),
            );
            return Value::Array(found.iter().map(shape::user).collect());
        }
        let grants = search_users::grants(&person(&input["grants"]), &entries(&input["roles"]));
        Value::Array(grants.iter().map(shape::grant).collect())
    });
}
