//! The words a Save lists and stops with, against what Swift answered
//! (`Tests/Answers/database/edit-save`, `DatabaseEditingEnginesAnswerTests`),
//! and its confirmation — inline in Swift's `ResultEditor.save`, so checked
//! here by hand.

use std::collections::BTreeMap;

use overterm_database::dialect::{CellValue, Dialect, Engine, TableName};
use overterm_database::editing::{
    self, EditRefusal, EditStatement, KeyKind, PendingEdits, TableKey,
};
use serde_json::{Value, json};

#[test]
fn listing_and_wrong_count() {
    overterm_answers::load("database", "edit-save").check(|input| {
        if let Some(list) = input.get("listing") {
            let statements: Vec<EditStatement> = list
                .as_array()
                .unwrap()
                .iter()
                .map(|it| {
                    let mut statement = EditStatement::new(it[0].as_str().unwrap().into(), None);
                    statement.terminator = it[1].as_str().unwrap().into();
                    statement
                })
                .collect();
            return json!(editing::listing(&statements));
        }
        let ask = &input["wrong-count"];
        json!(editing::wrong_count(
            ask[0].as_u64().unwrap() as usize,
            ask[1].as_u64().unwrap(),
            ask[2].as_str().unwrap()
        ))
    });
}

fn key(kind: KeyKind) -> TableKey {
    TableKey::new(
        TableName { schema: Some("shop".into()), name: "or\"ders".into() },
        kind,
        vec!["id".into()],
    )
}

#[test]
fn the_confirmation() {
    let mut edits = PendingEdits::default();
    edits.set(0, 1, CellValue::Text("x".into()), Some("y"));
    let mut first = EditStatement::new("UPDATE t SET a = 'x' WHERE id = 1".into(), None);
    first.note = Some("by ROWID".into());
    let mut second = first.clone();
    second.sql = "DELETE FROM t WHERE id = 2".into();
    let third = EditStatement::new("INSERT INTO t (a) VALUES ('z')".into(), None);
    let table = editing::save_table(Some(&key(KeyKind::Primary)), Dialect::new(Engine::Postgres));
    assert_eq!(table, "\"shop\".\"or\"\"ders\"");
    let said =
        editing::save_confirmation(&edits, &table, &[first, second, third], editing::SAVE_NOTE);
    assert_eq!(said.title, "Save 1 change to \"shop\".\"or\"\"ders\"?");
    assert_eq!(
        said.detail,
        "UPDATE t SET a = 'x' WHERE id = 1;\nDELETE FROM t WHERE id = 2;\nINSERT INTO t (a) VALUES ('z');\n\nby ROWID\n\nIn one transaction: if any statement fails, none is kept."
    );
    assert_eq!(said.button, "Save");
    assert!(!said.destroys);

    edits.delete(&[3]);
    edits.add(BTreeMap::new());
    let identity = key(KeyKind::Identity("_id".into()));
    let table = editing::save_table(Some(&identity), Dialect::new(Engine::Postgres));
    assert_eq!(table, "shop.or\"ders");
    let said = editing::save_confirmation(&edits, &table, &[], "a note");
    assert_eq!(said.title, "Save 3 changes to shop.or\"ders?");
    assert_eq!(said.detail, "\n\na note");
    assert!(said.destroys);
    assert_eq!(editing::save_table(None, Dialect::new(Engine::Postgres)), "");
}

#[test]
fn the_preview() {
    assert_eq!(editing::preview(&Ok(vec![])), "Nothing to save.");
    assert_eq!(
        editing::preview(&Ok(vec![EditStatement::new("DELETE FROM t".into(), None)])),
        "DELETE FROM t;"
    );
    assert_eq!(
        editing::preview(&Err(EditRefusal::TruncatedKey)),
        "The key's values aren't all there."
    );
    let _: Value = editing::shape::key(None);
}
