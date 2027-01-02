//! A result's rows edited and the users changed (Swift's `OracleDriver`'s
//! `DatabaseTableEditing` and `DatabaseUserManagement`): a Save in one
//! transaction — nothing committed until each statement has changed its one
//! row —, the session's date and number formats set to the grid's while it
//! runs, then put back; the users' statements sent once each (DDL commits
//! itself).

use overterm_database::console::oracle as text;
use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::{Answer, Driver, Told, literal};
use overterm_database::editing::{
    self, EditRefusal, EditStatement, EditableResult, PendingEdits, TableEditing, TableKey,
};
use overterm_database::monitoring::Monitored;
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, UserManagement, UserStatement, UserStatementMaking, roles_unread,
};

use crate::connection::Connection;
use crate::request::Kind;
use crate::users::OracleUserStatements;
use crate::{OracleConfig, OracleDriver, describe, edit, monitor, users_read};

fn kind(sql: &str) -> Kind {
    Kind::of(text::words(sql, 1).first().map(String::as_str).unwrap_or(""))
}

impl OracleDriver {
    async fn read(&self, sql: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        self.execute(sql, limit).await
    }
}

/// The NLS formats set, the statements run without committing, each
/// checked; committed, else rolled back; the formats put back either way.
async fn transaction(
    config: &OracleConfig,
    open: &mut Connection,
    statements: &[EditStatement],
) -> Result<(), DatabaseError> {
    let saved = open
        .query(&edit::nls_read_sql(), Kind::Query, 100, false, false)
        .await
        .map(|it| it.rows)
        .unwrap_or_default();
    let failed = |failure| {
        DatabaseError::failed(format!("{} — nothing was saved.", describe(&failure, config, false)))
    };
    let ran: Result<(), DatabaseError> = async {
        for statement in edit::NLS_SET_STATEMENTS {
            open.query(statement, Kind::Ddl, 0, false, false).await.map_err(failed)?;
        }
        for (index, statement) in statements.iter().enumerate() {
            let changed = open
                .query(&statement.sql, kind(&statement.sql), 0, false, false)
                .await
                .map_err(failed)?
                .row_count;
            if changed != statement.expected_rows {
                return Err(DatabaseError::failed(editing::wrong_count(
                    index,
                    changed,
                    &statement.sql,
                )));
            }
        }
        open.commit().await.map_err(failed)
    }
    .await;
    if ran.is_err() {
        let _ = open.rollback().await;
    }
    for statement in edit::nls_restore_statements(&saved) {
        let _ = open.query(&statement, Kind::Ddl, 0, false, false).await;
    }
    ran
}

impl TableEditing for OracleDriver {
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async { Dialect::new(Engine::Oracle) })
    }

    /// The primary key, else an enabled unique key over NOT NULL columns,
    /// else — a heap table's — its ROWID. A name as written first, then as
    /// Oracle reads it unquoted (upper-case).
    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async move {
            let current = self
                .read(edit::CURRENT_SCHEMA_SQL, 1)
                .await?
                .rows
                .into_iter()
                .next()
                .and_then(|row| row.into_iter().next().flatten())
                .unwrap_or_default();
            for candidate in edit::candidates(table, &current) {
                let owner = literal(candidate.schema.as_deref().unwrap_or_default());
                let name = literal(&candidate.name);
                let found = self.read(&edit::table_sql(&owner, &name), 1).await?;
                let Some(row) = found.rows.first() else { continue };
                let heap = row.first().cloned().flatten().is_none();
                let constraints = self.read(&edit::key_sql(&owner, &name), 10_000).await?;
                let columns = self.read(&edit::columns_sql(&owner, &name), 10_000).await?;
                return Ok(edit::key(&candidate, heap, &constraints, &columns));
            }
            Ok(None)
        })
    }

    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("saving the edits".into())) });
        }
        let config = self.config.clone();
        let session = self.session.clone();
        self.spawn(async move {
            let mut guard = session.lock().await;
            let open = guard.connection.as_mut().ok_or(DatabaseError::NotConnected)?;
            let done = transaction(&config, open, &statements).await;
            if open.is_broken() {
                guard.connection = None;
            }
            done
        })
    }

    /// A new row sets a column at least (Oracle has no DEFAULT VALUES); the
    /// rest is SQL's, in Oracle's quoting.
    fn edit_statements<'a>(
        &'a self,
        edits: &'a PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a EditableResult,
    ) -> Answer<'a, Result<Vec<EditStatement>, EditRefusal>> {
        Box::pin(async move { Ok(edit::statements(edits, rows, result)) })
    }

    fn save_note(&self) -> Told<'_, String> {
        Box::pin(async { edit::save_note() })
    }
}

impl UserManagement for OracleDriver {
    /// dba_users (never a password column — none is asked for), the roles,
    /// who is granted which.
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        Box::pin(async move {
            let read = async {
                let users = self.read(users_read::USERS_SQL, 10_000).await?;
                let roles = self.read(users_read::ROLES_SQL, 10_000).await?;
                Ok::<_, DatabaseError>((users, roles))
            };
            match read.await {
                Ok((users, roles)) => {
                    let memberships = self.read(users_read::ROLE_GRANTS_SQL, 100_000).await;
                    let unread = memberships.is_err();
                    let memberships = memberships.unwrap_or_default();
                    Ok(Monitored::Value(roles_unread(
                        users_read::users(&users, &roles, &memberships),
                        unread,
                    )))
                }
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    Ok(Monitored::Unavailable(users_read::users_unread(
                        &error.to_string(),
                        &self.config.user,
                    )))
                }
                Err(error) => Err(error),
            }
        })
    }

    /// System privileges, roles, object grants — dba_*; this user's own
    /// through user_* when dba_* can't be read.
    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        Box::pin(async move {
            match self.read(&users_read::grants_sql(&literal(&user.name)), 10_000).await {
                Ok(result) => Ok(Monitored::Value(users_read::grants(&result))),
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    let me = self
                        .read("SELECT USER FROM dual", 1)
                        .await
                        .ok()
                        .and_then(|it| it.rows.into_iter().next())
                        .and_then(|row| row.into_iter().next().flatten());
                    if me.as_deref() == Some(user.name.as_str())
                        && let Ok(own) = self.read(users_read::OWN_GRANTS_SQL, 10_000).await
                    {
                        return Ok(Monitored::Value(users_read::grants(&own)));
                    }
                    Ok(Monitored::Unavailable(users_read::grants_unread(
                        &error.to_string(),
                        &self.config.user,
                    )))
                }
                Err(error) => Err(error),
            }
        })
    }

    /// Sent once each, in order (DDL commits itself); an error said with the
    /// password scrubbed.
    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("changing users".into())) });
        }
        let config = self.config.clone();
        let session = self.session.clone();
        self.spawn(async move {
            let mut guard = session.lock().await;
            let open = guard.connection.as_mut().ok_or(DatabaseError::NotConnected)?;
            for statement in &statements {
                if let Err(failure) =
                    open.query(&statement.sql, kind(&statement.sql), 0, true, false).await
                {
                    let words = statement.scrub(&describe(&failure, &config, false));
                    if open.is_broken() {
                        guard.connection = None;
                    }
                    return Err(DatabaseError::failed(words));
                }
            }
            Ok(())
        })
    }

    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>> {
        let owner = self.config.user.to_uppercase();
        Box::pin(
            async move { Box::new(OracleUserStatements { owner }) as Box<dyn UserStatementMaking> },
        )
    }
}
