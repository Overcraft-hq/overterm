//! `overterm_database::sql_target` against what Swift's `SQLTarget`
//! answered (`Tests/Answers/database`, `DatabaseTargetAnswerTests`).

use std::collections::BTreeMap;

use overterm_answers::{text, texts};
use overterm_database::completion::{Catalog, CatalogColumn, CatalogTable};
use overterm_database::dialect::{Dialect, Engine};
use overterm_database::sql_target::{self, Answer};
use serde_json::{Value, json};

fn catalog(input: &Value) -> Catalog {
    let tables = input["tables"]
        .as_object()
        .map(|it| {
            it.iter()
                .map(|(schema, tables)| {
                    let list = tables
                        .as_array()
                        .map(|tables| {
                            tables
                                .iter()
                                .map(|table| CatalogTable {
                                    schema: schema.clone(),
                                    name: table["name"].as_str().unwrap_or_default().into(),
                                    is_view: table["view"].as_bool().unwrap_or(false),
                                    detail: None,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    (schema.clone(), list)
                })
                .collect()
        })
        .unwrap_or_default();
    let columns = input["columns"]
        .as_object()
        .map(|it| {
            it.iter()
                .map(|(schema, columns)| {
                    let list = columns
                        .as_array()
                        .map(|columns| {
                            columns
                                .iter()
                                .map(|column| CatalogColumn {
                                    table: column["table"].as_str().unwrap_or_default().into(),
                                    name: column["name"].as_str().unwrap_or_default().into(),
                                    kind: column["type"].as_str().unwrap_or_default().into(),
                                    nullable: true,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    (schema.clone(), list)
                })
                .collect()
        })
        .unwrap_or_default();
    Catalog {
        schemas: texts(input, "schemas"),
        default_schema: input["default-schema"].as_str().map(String::from),
        tables,
        columns,
    }
}

fn dialect(name: &str) -> Dialect {
    if name == "mysql-no-backslash" {
        return Dialect { engine: Engine::Mysql, backslash_escapes: false };
    }
    Dialect::new(Engine::ALL.into_iter().find(|it| it.name() == name).expect("an engine"))
}

#[test]
fn what_a_name_stands_for() {
    let mut catalogs: BTreeMap<String, Catalog> = BTreeMap::new();
    for case in overterm_answers::load("database", "sql-target-catalogs").cases() {
        catalogs.insert(text(&case.input, "name").into(), catalog(&case.answer));
    }
    let answers = overterm_answers::load("database", "sql-targets");
    answers.check(|input| {
        let found = sql_target::find(
            input["caret"].as_u64().unwrap_or(0) as usize,
            text(input, "statement"),
            dialect(text(input, "dialect")),
            &catalogs[text(input, "catalog")],
        );
        match found {
            Answer::Tables(tables) => json!({"tables": tables.iter().map(|it| json!([it.schema, it.name])).collect::<Vec<_>>()}),
            Answer::Read(schema) => json!({"read": schema}),
            Answer::Nothing(why) => json!({"nothing": why}),
        }
    });
    answers.survives("statement", 64, |it| {
        sql_target::find(3, it, dialect("postgres"), &catalogs["main"])
    });
}
