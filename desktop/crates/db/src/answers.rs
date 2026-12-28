//! The page's pure parts against Swift's answers (`Tests/Answers/database/page-*`,
//! `DatabasePageAnswerTests`).

use overterm_database::connection::{Connection, Kind};
use serde_json::{Value, json};

use crate::{form, tree};

#[test]
fn what_the_form_says_is_missing_is_swifts() {
    overterm_answers::load("database", "page-problem").check(|input| {
        let entry: Value = serde_json::from_str(overterm_answers::text(input, "entry")).unwrap();
        let connection = Connection::read(&entry).expect("an entry Swift read");
        json!(form::problem(&connection))
    });
}

#[test]
fn the_groups_are_swifts() {
    overterm_answers::load("database", "page-groups").check(|input| {
        let list = input["list"].as_array().cloned().unwrap_or_default();
        let connections: Vec<Connection> = list
            .iter()
            .enumerate()
            .map(|(at, it)| {
                let name = it["name"].as_str().unwrap_or_default();
                let mut connection = Connection::new(at.to_string(), name, Kind::Postgres);
                connection.group = it["group"].as_str().unwrap_or_default().to_owned();
                connection.is_production = it["production"].as_bool().unwrap_or_default();
                connection
            })
            .collect();
        let sections: Vec<Value> = tree::sections(&connections)
            .into_iter()
            .map(|(title, members)| {
                let names: Vec<&str> = members.iter().map(|it| it.name.as_str()).collect();
                json!({ "title": title, "names": names })
            })
            .collect();
        json!(sections)
    });
}
