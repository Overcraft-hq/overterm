//! ClickHouse's user statements, against what Swift's
//! `ClickHouseUserStatements` answered (`Tests/Answers/database/users-clickhouse`,
//! `DatabaseUsersEnginesAnswerTests`).

use overterm_database::users::UserStatementMaking;
use overterm_database::users::shape;
use overterm_database_http::clickhouse_users::{self, ClickHouseUserStatements};
use serde_json::json;

const SALT: [u8; 16] = [0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45];

#[test]
fn statements() {
    let maker = ClickHouseUserStatements;
    overterm_answers::load("database", "users-clickhouse").check(|input| {
        if input.get("form").is_some() {
            return shape::form(&maker.form());
        }
        if let Some(password) = input.get("hash") {
            return json!(clickhouse_users::hash(
                password.as_str().unwrap(),
                input["salt"].as_str().unwrap()
            ));
        }
        if let Some(words) = input.get("words") {
            return json!(match words.as_str().unwrap() {
                "config" => clickhouse_users::CONFIG_USER,
                _ => clickhouse_users::LDAP_USER,
            });
        }
        shape::answer(&maker, input, &|user| maker.create_salted(user, Some(&SALT)), &|user, to| {
            maker.password_salted(user, to, Some(&SALT))
        })
        .unwrap_or_else(|| panic!("{input}"))
    });
    // No salt: a random one each time.
    let user = overterm_database::users::DatabaseUser::new("ann");
    assert_ne!(maker.password(&user, "x").unwrap().sql, maker.password(&user, "x").unwrap().sql);
}
