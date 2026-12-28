//! A result's rows edited (Swift's `ResultEditor`): whether they can be, the
//! statements a Save runs, and what it asks first — every statement shown,
//! production's name typed. Applied by the driver's own editing, in one
//! transaction where the engine has one.

use overterm_database::connection::Connection;
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableQuery, EditableResult, PendingEdits, SaveConfirmation,
    save_confirmation, save_table,
};
use overterm_database::result::QueryResult;
use overterm_database_drivers::Opened;
use overterm_window::Confirmation;

/// The result's table, key and columns, or why its rows aren't edited.
pub async fn editable(
    opened: &Opened,
    statement: &str,
    result: &QueryResult,
    schema: Option<String>,
) -> Result<EditableResult, String> {
    let statement = statement.trim();
    let Some(editing) = opened.driver.editing() else {
        return Err("This kind's rows aren't edited here.".into());
    };
    match editing.editable_result(statement, result).await {
        Ok(Some(found)) => return found.map_err(|it| it.message()),
        Ok(None) => {}
        Err(error) => return Err(error.to_string()),
    }
    let query = EditableQuery::parse(statement).map_err(|it| it.message())?;
    let key = editing
        .key(&query.table)
        .await
        .map_err(|it| it.to_string())?
        .ok_or_else(|| EditRefusal::NoKey(query.table.name.clone()).message())?;
    let schema = key.table.schema.clone().or(schema).unwrap_or_default();
    let columns = opened
        .driver
        .columns(&schema)
        .await
        .map_err(|error| format!("{}'s columns weren't read: {error}", key.table.name))?;
    let names: Vec<String> = columns
        .into_iter()
        .filter(|it| it.table.eq_ignore_ascii_case(&key.table.name))
        .map(|it| it.name)
        .collect();
    EditableResult::matched(&result.columns, &names, key).map_err(|it| it.message())
}

/// A Save's statements, in the engine's own words, and its question.
pub async fn confirmation(
    opened: &Opened,
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
) -> Result<(Vec<EditStatement>, SaveConfirmation), String> {
    let editing = opened.driver.editing().ok_or("This kind's rows aren't edited here.")?;
    let statements = editing
        .edit_statements(edits, rows, result)
        .await
        .map_err(|it| it.to_string())?
        .map_err(|it| it.message())?;
    if statements.is_empty() {
        return Err("Nothing to save.".into());
    }
    let dialect = editing.edit_dialect().await;
    let table = save_table(Some(&result.key), dialect);
    let note = editing.save_note().await;
    let asked = save_confirmation(edits, &table, &statements, &note);
    Ok((statements, asked))
}

/// The window's question for a Save: the connection's name its scope, and on
/// production its name typed (Swift's `DatabaseProduction.guarded`).
pub fn asked(connection: &Connection, save: SaveConfirmation) -> Confirmation {
    let mut lines: Vec<gpui::SharedString> =
        save.detail.split("\n\n").map(|it| it.to_owned().into()).collect();
    let (mut scope, mut typed) = (connection.name.clone(), None);
    if connection.is_production {
        scope = format!("Production · {scope}");
        typed = Some(connection.name.clone().into());
        lines.push(format!("“{}” is production: type its name to go on.", connection.name).into());
    }
    Confirmation {
        title: save.title.into(),
        scope: Some(scope.into()),
        is_grave: connection.is_production,
        lines,
        typed,
        button: save.button.into(),
        is_destructive: save.destroys || connection.is_production,
        ..Confirmation::default()
    }
}
