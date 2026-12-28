//! Browsing a table against what Swift answered (`Tests/Answers/database`,
//! `DatabaseBrowseAnswerTests`): a statement read, its filter and sort
//! written again or refused, a cell as a condition, completion and names.

use overterm_answers::{load, text};
use overterm_database::browse::{self, BrowseRefusal, Direction, TableBrowse};
use overterm_database::dialect::{Dialect, Engine};
use serde_json::{Map, Value as Json, json};

const DIALECTS: [&str; 10] = [
    "postgres",
    "redshift",
    "mysql",
    "mariadb",
    "sqlite",
    "oracle",
    "clickhouse",
    "bigquery",
    "duckdb",
    "mysql-plain",
];

fn dialect(name: &str) -> Dialect {
    if name == "mysql-plain" {
        return Dialect { engine: Engine::Mysql, backslash_escapes: false };
    }
    Dialect::new(*Engine::ALL.iter().find(|it| it.name() == name).expect("an engine"))
}

fn read(browse: &TableBrowse) -> Json {
    let sort: Vec<Json> = browse
        .sort
        .iter()
        .map(|it| json!({"text": it.text, "column": it.column, "quoted": it.quoted, "ascending": it.ascending}))
        .collect();
    json!({
        "statement": browse.statement,
        "filter": browse.filter,
        "table": {"schema": browse.table.schema, "name": browse.table.name},
        "sort": sort,
    })
}

fn result(result: Result<TableBrowse, BrowseRefusal>) -> Json {
    match result {
        Ok(browse) => read(&browse),
        Err(why) => json!({"refusal": why.message()}),
    }
}

fn parsed(input: &Json) -> TableBrowse {
    TableBrowse::parse(text(input, "sql"), dialect(text(input, "dialect"))).expect("a browse")
}

fn direction(name: &str) -> Direction {
    match name {
        "ascending" => Direction::Ascending,
        "descending" => Direction::Descending,
        _ => Direction::None,
    }
}

#[test]
fn parse() {
    let answers = load("database", "browse-parse");
    answers.check(|input| {
        TableBrowse::parse(text(input, "sql"), dialect(text(input, "dialect")))
            .as_ref()
            .map_or(Json::Null, read)
    });
    answers.survives("sql", 128, |sql| TableBrowse::parse(sql, Dialect::new(Engine::Postgres)));
}

#[test]
fn filters() {
    load("database", "browse-filtered")
        .check(|input| result(parsed(input).filtered(text(input, "expression"))));
    load("database", "browse-condition").check(|input| {
        match browse::condition(text(input, "expression"), dialect(text(input, "dialect"))) {
            Ok(condition) => json!({"condition": condition}),
            Err(why) => json!({"refusal": why.message()}),
        }
    });
    load("database", "browse-adding").check(|input| {
        let mut current = parsed(input);
        let mut steps = Vec::new();
        for condition in input["conditions"].as_array().expect("conditions") {
            let next = current.adding(condition.as_str().expect("a condition"));
            if let Ok(read) = &next {
                current = read.clone();
            }
            steps.push(result(next));
        }
        json!(steps)
    });
}

#[test]
fn sorts() {
    load("database", "browse-sorted").check(|input| {
        let mut current = parsed(input);
        let mut answers = Vec::new();
        for step in input["steps"].as_array().expect("steps") {
            let column = text(step, "column");
            let next = current.next_direction(column);
            let index = current.sort_index(column);
            let sorted = current.sorted(
                column,
                direction(text(step, "direction")),
                step["replacing"].as_str(),
            );
            if let Ok(read) = &sorted {
                current = read.clone();
            }
            answers.push(json!({"next": next.name(), "index": index, "result": result(sorted)}));
        }
        answers.push(json!({"unsorted": result(current.unsorted())}));
        json!(answers)
    });
}

#[test]
fn completion_and_names() {
    load("database", "browse-completion").check(|input| {
        let columns: Vec<String> = input["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .map(|it| it.as_str().expect("a column").to_owned())
            .collect();
        match browse::completion(text(input, "text"), &columns, Dialect::new(Engine::Postgres)) {
            Some((typed, columns)) => json!({"typed": typed, "columns": columns}),
            None => Json::Null,
        }
    });
    load("database", "browse-references").check(|input| {
        let name = text(input, "name");
        let answer: Map<String, Json> = DIALECTS
            .iter()
            .map(|it| {
                let dialect = dialect(it);
                let shown = json!({
                    "column": browse::column_reference(dialect, name),
                    "plain": browse::plain_reference(dialect, name),
                    "folds": browse::folds_quoted_names(dialect),
                });
                ((*it).to_owned(), shown)
            })
            .collect();
        Json::Object(answer)
    });
    load("database", "cell-condition").check(|input| {
        let made = browse::cell_condition(
            "c",
            input["value"].as_str(),
            text(input, "type"),
            input["excluding"].as_bool().expect("excluding"),
            input["nullable"].as_bool().expect("nullable"),
            dialect(text(input, "dialect")),
        );
        match made {
            Ok(condition) => json!({"condition": condition}),
            Err(why) => json!({"refusal": why.message()}),
        }
    });
}
