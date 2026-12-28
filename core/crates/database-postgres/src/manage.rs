//! A result's rows edited and the users changed (Swift's `PostgresDriver`'s
//! `DatabaseTableEditing` and `DatabaseUserManagement`): a Save in one
//! transaction on the driver's one connection, each statement's command tag
//! checked; the users' statements sent as they are, one at a time.

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::{Answer, Told, literal};
use overterm_database::editing::{self, EditStatement, TableEditing, TableKey};
use overterm_database::monitoring::{MonitorGap, Monitored};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, SqlUserStatements, UserDialect, UserManagement, UserStatement,
    UserStatementMaking, roles_unread,
};

use crate::{PostgresDriver, described, edit, users, wire};

fn said(error: wire::Failure) -> String {
    match error {
        wire::Failure::Server(error) => described(&error),
        wire::Failure::Io(error) => error,
    }
}

impl PostgresDriver {
    async fn read(&self, sql: &str) -> Result<QueryResult, DatabaseError> {
        use overterm_database::driver::Driver;
        self.execute(sql, 10_000).await
    }
}

/// The statements on `connection`, between BEGIN and COMMIT; ROLLBACK at the
/// first failure or wrong count.
async fn transaction(
    connection: &mut wire::Connection,
    statements: &[EditStatement],
) -> Result<(), DatabaseError> {
    let ran: Result<(), DatabaseError> =
        async {
            connection.command("BEGIN").await.map_err(|it| {
                DatabaseError::failed(format!("{} — nothing was saved.", said(it)))
            })?;
            for (index, statement) in statements.iter().enumerate() {
                let changed = connection.command(&statement.sql).await.map_err(|it| {
                    DatabaseError::failed(format!("{} — nothing was saved.", said(it)))
                })?;
                if changed != statement.expected_rows {
                    return Err(DatabaseError::failed(editing::wrong_count(
                        index,
                        changed,
                        &statement.sql,
                    )));
                }
            }
            connection.command("COMMIT").await.map_err(|it| {
                DatabaseError::failed(format!("{} — nothing was saved.", said(it)))
            })?;
            Ok(())
        }
        .await;
    if ran.is_err() {
        let _ = connection.command("ROLLBACK").await;
    }
    ran
}

impl TableEditing for PostgresDriver {
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        let engine = if self.is_redshift() { Engine::Redshift } else { Engine::Postgres };
        Box::pin(async move { Dialect::new(engine) })
    }

    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async move {
            if self.is_redshift() {
                return Ok(None);
            }
            let regclass = edit::regclass(table);
            let Some(mut key) = edit::key(&self.read(&edit::key_sql(&regclass)).await?) else {
                return Ok(None);
            };
            // Generated columns can't be written (12+; older servers have none).
            if let Ok(generated) = self.read(&edit::generated_sql(&regclass)).await {
                key.read_only_columns = edit::generated(&generated);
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

impl UserManagement for PostgresDriver {
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        Box::pin(async move {
            if self.is_redshift() {
                let found = self.read(users::REDSHIFT_USERS_SQL).await?;
                let groups = self.read(users::REDSHIFT_GROUPS_SQL).await;
                let unread = groups.is_err();
                let groups = groups.unwrap_or_default();
                return Ok(Monitored::Value(roles_unread(
                    users::redshift_users(&found, &groups),
                    unread,
                )));
            }
            Ok(Monitored::Value(users::users(&self.read(users::USERS_SQL).await?)))
        })
    }

    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        Box::pin(async move {
            let name = literal(&user.name);
            if self.is_redshift() {
                return Ok(match self.read(&users::redshift_grants_sql(&name)).await {
                    Ok(result) => Monitored::Value(users::grants(&result)),
                    Err(error) => Monitored::Unavailable(MonitorGap {
                        reason: users::redshift_grants_unread(&error.to_string()),
                        fix: None,
                    }),
                });
            }
            Ok(Monitored::Value(users::grants(&self.read(&users::grants_sql(&name)).await?)))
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
                if let Err(error) = open.command(&statement.sql).await {
                    let words = statement.scrub(&said(error));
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
        let dialect =
            if self.is_redshift() { UserDialect::Redshift } else { UserDialect::Postgres };
        Box::pin(
            async move { Box::new(SqlUserStatements { dialect }) as Box<dyn UserStatementMaking> },
        )
    }
}
