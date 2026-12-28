//! A result's rows edited (Swift's `SQLiteDriver: DatabaseTableEditing`): the
//! key read from the catalog's pragmas, a Save between BEGIN and COMMIT with
//! the connection's own mutex held, so no other statement runs between.

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::{Answer, Driver, Told};
use overterm_database::editing::{self, EditStatement, TableEditing, TableKey};
use overterm_database::result::DatabaseError;

use crate::{Handle, SqliteDriver, beside, edit, ffi, run};

/// The connection's mutex, held while it lives: SQLite's own, recursive, so
/// the statements run under it from this thread.
struct Held(*mut ffi::sqlite3_mutex);

impl Held {
    fn take(handle: &Handle) -> Held {
        // SAFETY: the handle is open; a connection opened without a mutex
        // answers null, which entering and leaving accept as nothing.
        let mutex = unsafe { ffi::sqlite3_db_mutex(handle.0) };
        // SAFETY: as above.
        unsafe { ffi::sqlite3_mutex_enter(mutex) };
        Held(mutex)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: entered by `take` on this thread.
        unsafe { ffi::sqlite3_mutex_leave(self.0) };
    }
}

/// The statements between BEGIN and COMMIT; ROLLBACK at the first failure or
/// wrong count.
fn transaction(handle: &Handle, statements: &[EditStatement]) -> Result<(), DatabaseError> {
    let _held = Held::take(handle);
    run(handle, "BEGIN", 0)?;
    let ran = (|| {
        for (index, statement) in statements.iter().enumerate() {
            let changed = run(handle, &statement.sql, 0)?.affected.unwrap_or(0);
            if changed != statement.expected_rows {
                return Err(DatabaseError::failed(editing::wrong_count(
                    index,
                    changed,
                    &statement.sql,
                )));
            }
        }
        run(handle, "COMMIT", 0).map(|_| ())
    })();
    let Err(error) = ran else { return Ok(()) };
    let _ = run(handle, "ROLLBACK", 0);
    Err(match error {
        DatabaseError::Failed(message, _) if !message.contains("Nothing was saved") => {
            DatabaseError::failed(format!("{message} — nothing was saved."))
        }
        DatabaseError::Failed(message, _) => DatabaseError::failed(message),
        other => other,
    })
}

impl TableEditing for SqliteDriver {
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async { Dialect::new(Engine::Sqlite) })
    }

    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async move {
            let schema = table.schema.clone().unwrap_or_else(|| edit::MAIN.into());
            let kind = self.execute(&edit::kind_sql(&schema, &table.name), 1).await?;
            let Some(row) = kind.rows.first() else { return Ok(None) };
            if row.first().cloned().flatten().as_deref() != Some("table") {
                return Ok(None);
            }
            let without_rowid =
                row.get(1).cloned().flatten().is_some_and(|it| edit::without_rowid(&it));
            let info = self.execute(&edit::table_info_sql(&schema, &table.name), 10_000).await?;
            let list = self.execute(&edit::index_list_sql(&schema, &table.name), 1000).await?;
            let mut indexes = Vec::new();
            for name in edit::unique_indexes(&list) {
                let columns = self.execute(&edit::index_info_sql(&schema, &name), 100).await?;
                indexes.push((name, edit::index_columns(&columns)));
            }
            Ok(edit::key(
                TableName { schema: Some(schema), name: table.name.clone() },
                &info,
                &indexes,
                without_rowid,
            ))
        })
    }

    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("saving the edits".into())) });
        }
        let Some(handle) = self.handle() else {
            return Box::pin(async { Err(DatabaseError::NotConnected) });
        };
        beside(move || transaction(&handle, &statements))
    }
}
