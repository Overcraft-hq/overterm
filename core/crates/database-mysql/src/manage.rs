//! A result's rows edited and the users changed (Swift's `MySQLDriver`'s
//! `DatabaseTableEditing` and `DatabaseUserManagement`): a Save between START
//! TRANSACTION and COMMIT on the driver's one connection, each statement's
//! count checked — an UPDATE to the same value counts 0, so the key's rows are
//! counted then —; the users' statements sent as text, one at a time.

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::{Answer, Driver, Told};
use overterm_database::editing::{self, EditStatement, TableEditing, TableKey};
use overterm_database::monitoring::{MonitorGap, Monitored};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, SqlUserStatements, UserDialect, UserManagement, UserStatement,
    UserStatementMaking, roles_unread,
};

use crate::{MySqlDriver, described, edit, monitor, users, wire};

impl MySqlDriver {
    async fn user_dialect(&self) -> UserDialect {
        if self.is_mariadb().await { UserDialect::Mariadb } else { UserDialect::Mysql }
    }
}

/// The statements on `connection`, between START TRANSACTION and COMMIT;
/// ROLLBACK at the first failure or wrong count.
async fn transaction(
    connection: &mut wire::Connection,
    statements: &[EditStatement],
) -> Result<(), DatabaseError> {
    let failed =
        |error| DatabaseError::failed(format!("{} — nothing was saved.", described(error)));
    let ran: Result<(), DatabaseError> = async {
        connection.query("START TRANSACTION", 0).await.map_err(failed)?;
        for (index, statement) in statements.iter().enumerate() {
            let mut count = connection.query(&statement.sql, 0).await.map_err(failed)?.affected;
            // MySQL counts only rows whose values changed: an UPDATE to the
            // same value says 0. The key finds the row or it doesn't.
            if count != Some(statement.expected_rows) {
                if let Some(count_sql) = &statement.count_sql {
                    let found = connection.query(count_sql, 1).await.map_err(failed)?;
                    count = found
                        .rows
                        .first()
                        .and_then(|row| row.first().cloned().flatten())
                        .and_then(|it| it.parse().ok());
                }
            }
            let count = count.unwrap_or(0);
            if count != statement.expected_rows {
                return Err(DatabaseError::failed(editing::wrong_count(
                    index,
                    count,
                    &statement.sql,
                )));
            }
        }
        connection.query("COMMIT", 0).await.map_err(failed)?;
        Ok(())
    }
    .await;
    if ran.is_err() {
        let _ = connection.query("ROLLBACK", 0).await;
    }
    ran
}

impl TableEditing for MySqlDriver {
    /// MariaDB or MySQL, and whether the session's strings take `\` as an
    /// escape (no NO_BACKSLASH_ESCAPES in its sql_mode).
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async move {
            let engine = if self.is_mariadb().await { Engine::Mariadb } else { Engine::Mysql };
            let mode = self
                .execute("SELECT @@SESSION.sql_mode", 1)
                .await
                .ok()
                .and_then(|it| it.rows.into_iter().next())
                .and_then(|row| row.into_iter().next().flatten())
                .unwrap_or_default();
            Dialect {
                engine,
                backslash_escapes: !mode.to_uppercase().contains("NO_BACKSLASH_ESCAPES"),
            }
        })
    }

    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async move {
            let dialect = self.edit_dialect().await;
            let schema = table
                .schema
                .as_ref()
                .map(|it| dialect.literal(it))
                .unwrap_or_else(|| edit::CURRENT_SCHEMA.into());
            let name = dialect.literal(&table.name);
            let Some(mut key) = edit::key(&self.read(&edit::key_sql(&schema, &name)).await?) else {
                return Ok(None);
            };
            if let Ok(columns) = self.read(&edit::column_kinds_sql(&schema, &name)).await {
                key.read_only_columns = edit::read_only_columns(&columns);
            }
            Ok(Some(key))
        })
    }

    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("saving the edits".into())) });
        }
        let connection = self.connection.clone();
        let in_transaction = self.in_transaction.clone();
        self.spawn(async move {
            let mut guard = connection.lock().await;
            let open = guard.as_mut().ok_or(DatabaseError::NotConnected)?;
            let done = transaction(open, &statements).await;
            *in_transaction.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                open.in_transaction();
            if open.is_broken() {
                *guard = None;
            }
            done
        })
    }
}

impl UserManagement for MySqlDriver {
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        Box::pin(async move {
            let maria = self.is_mariadb().await;
            let found = self
                .read(if maria { users::MARIA_USERS_SQL } else { users::MYSQL_USERS_SQL })
                .await;
            let found = match found {
                Ok(found) => found,
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    return Ok(Monitored::Unavailable(MonitorGap {
                        reason: users::users_unread(&error.to_string()),
                        fix: Some(users::USERS_UNREAD_FIX.into()),
                    }));
                }
                Err(error) => return Err(error),
            };
            // Before MySQL 8 there are no roles, nor their table.
            let (edges, unread) = match self
                .read(if maria { users::MARIA_ROLES_SQL } else { users::MYSQL_ROLES_SQL })
                .await
            {
                Ok(edges) => (edges, false),
                Err(error) => (QueryResult::default(), monitor::is_privilege(&error.to_string())),
            };
            Ok(Monitored::Value(roles_unread(users::users(&found, &edges), unread)))
        })
    }

    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        Box::pin(async move {
            let dialect = self.user_dialect().await;
            match self.read(&users::grants_sql(user, dialect)).await {
                Ok(result) => {
                    let lines: Vec<String> = result
                        .rows
                        .into_iter()
                        .filter_map(|row| row.into_iter().next().flatten())
                        .collect();
                    Ok(Monitored::Value(users::grants(&lines)))
                }
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    Ok(Monitored::gap(&users::grants_unread(&error.to_string())))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("changing users".into())) });
        }
        let connection = self.connection.clone();
        self.spawn(async move {
            let mut guard = connection.lock().await;
            let open = guard.as_mut().ok_or(DatabaseError::NotConnected)?;
            for statement in &statements {
                if let Err(error) = open.query(&statement.sql, 0).await {
                    let words = statement.scrub(&described(error));
                    if open.is_broken() {
                        *guard = None;
                    }
                    return Err(DatabaseError::failed(words));
                }
            }
            Ok(())
        })
    }

    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>> {
        Box::pin(async move {
            Box::new(SqlUserStatements { dialect: self.user_dialect().await })
                as Box<dyn UserStatementMaking>
        })
    }
}
