//! Oracle's user statements, against what Swift's `OracleUserStatements`
//! answered (`Tests/Answers/database/users-oracle`,
//! `DatabaseUsersEnginesAnswerTests`).

use overterm_database::users::UserStatementMaking;
use overterm_database::users::shape;
use overterm_database_oracle::users::{self, OracleUserStatements};
use serde_json::json;

#[test]
fn statements() {
    let maker = OracleUserStatements { owner: "APP".into() };
    overterm_answers::load("database", "users-oracle").check(|input| {
        if let Some(form) = input.get("form") {
            return match form.as_str().unwrap() {
                "oracle" => shape::form(&maker.form()),
                _ => shape::form(&OracleUserStatements::default().form()),
            };
        }
        if let Some(typed) = input.get("name") {
            return shape::made(users::name(typed.as_str().unwrap(), "A name"), |it| json!(it));
        }
        if input.get("words").is_some() {
            return json!(users::MAINTAINED);
        }
        shape::answer(&maker, input, &|user| maker.create(user), &|user, to| {
            maker.password(user, to)
        })
        .unwrap_or_else(|| panic!("{input}"))
    });
}
