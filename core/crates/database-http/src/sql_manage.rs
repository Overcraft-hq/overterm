//! ClickHouse's and BigQuery's rows edited, and ClickHouse's users (Swift's
//! `ClickHouseDriver` and `BigQueryDriver` as `DatabaseTableEditing` and
//! `DatabaseUserManagement`). Neither has a transaction a Save opens over
//! HTTP: ClickHouse's mutations run one at a time, each counted by its key
//! first and waited for; BigQuery's run as one script that is a transaction.

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::{Answer, Driver, Told};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableQuery, EditableResult, PendingEdits, TableEditing, TableKey,
};
use overterm_database::monitoring::{Monitored, ResultRow};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, UserManagement, UserStatement, UserStatementMaking, roles_unread,
};

use crate::bigquery::BigQuery;
use crate::clickhouse::ClickHouse;
use crate::clickhouse_monitor as page;
use crate::clickhouse_users::{self as chusers, ClickHouseUserStatements};
use crate::{bigquery_edit, clickhouse_edit};

fn first_number(result: &QueryResult) -> i64 {
    result
        .rows
        .first()
        .and_then(|row| row.first().cloned().flatten())
        .and_then(|it| it.parse().ok())
        .unwrap_or(0)
}

// MARK: ClickHouse

impl TableEditing for ClickHouse {
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async { Dialect::new(Engine::Clickhouse) })
    }

    /// A plain MergeTree table's primary key, its columns plain names. Why
    /// another table's rows aren't edited fails, as the edit bar says it.
    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async move {
            let found = self.execute(&clickhouse_edit::table_sql(table), 1).await?;
            let Some(row) = ResultRow::rows(&found).into_iter().next() else { return Ok(None) };
            let columns = self.execute(&clickhouse_edit::columns_sql(table), 10_000).await?;
            match clickhouse_edit::key(&row, &columns) {
                Ok(key) => Ok(Some(key)),
                Err(refusal) => Err(DatabaseError::failed(refusal.message())),
            }
        })
    }

    /// One at a time, each waited for (`mutations_sync`): an UPDATE or DELETE
    /// only once its key finds exactly one row. ClickHouse has no transaction
    /// to roll back: one that fails stops the rest, and says which ran.
    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config().read_only {
                return Err(DatabaseError::ReadOnly("saving the edits".into()));
            }
            for (index, statement) in statements.iter().enumerate() {
                if let Some(count_sql) = &statement.count_sql {
                    let found = first_number(&self.execute(count_sql, 1).await?);
                    if found != statement.expected_rows as i64 {
                        return Err(DatabaseError::failed(clickhouse_edit::stopped(
                            index,
                            found,
                            &statement.sql,
                        )));
                    }
                }
                if let Err(error) = self.send(&statement.sql, 1, &[("mutations_sync", "1")]).await {
                    return Err(DatabaseError::failed(clickhouse_edit::failed(
                        index,
                        &error.to_string(),
                        &statement.sql,
                    )));
                }
            }
            Ok(())
        })
    }

    /// Mutations: ALTER TABLE … UPDATE, a lightweight DELETE, an INSERT —
    /// each UPDATE and DELETE counting its key's rows first.
    fn edit_statements<'a>(
        &'a self,
        edits: &'a PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a EditableResult,
    ) -> Answer<'a, Result<Vec<EditStatement>, EditRefusal>> {
        Box::pin(async move { Ok(clickhouse_edit::statements(edits, rows, result)) })
    }

    fn save_note(&self) -> Told<'_, String> {
        Box::pin(async { clickhouse_edit::MUTATION_NOTE.to_string() })
    }
}

impl UserManagement for ClickHouse {
    /// system.users and system.roles — never `auth_params`; a user from the
    /// server's users.xml marked: SQL can't change it.
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        Box::pin(async move {
            let read = async {
                let users = self.execute(chusers::USERS_SQL, 10_000).await?;
                let roles = self.execute(chusers::ROLES_SQL, 10_000).await?;
                Ok::<_, DatabaseError>((users, roles))
            };
            match read.await {
                Ok((users, roles)) => {
                    let memberships = self.execute(chusers::MEMBERSHIPS_SQL, 10_000).await;
                    let unread = memberships.is_err();
                    let memberships = memberships.unwrap_or_default();
                    Ok(Monitored::Value(roles_unread(
                        chusers::users_read(&users, &roles, &memberships),
                        unread,
                    )))
                }
                Err(error) if page::is_privilege(&error.to_string()) => {
                    Ok(Monitored::Unavailable(chusers::users_unread(&error.to_string())))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        Box::pin(async move {
            let who = Dialect::new(Engine::Clickhouse).literal(&user.name);
            let read = async {
                let result = self.execute(&chusers::grants_sql(&who, user.is_role), 10_000).await?;
                let roles =
                    self.execute(&chusers::roles_granted_sql(&who, user.is_role), 10_000).await?;
                Ok::<_, DatabaseError>(chusers::grants_read(&result, &roles))
            };
            match read.await {
                Ok(grants) => Ok(Monitored::Value(grants)),
                Err(error) if page::is_privilege(&error.to_string()) => {
                    Ok(Monitored::Unavailable(chusers::grants_unread(&error.to_string())))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config().read_only {
                return Err(DatabaseError::ReadOnly("changing users".into()));
            }
            for statement in &statements {
                if let Err(error) = self.execute(&statement.sql, 1).await {
                    return Err(DatabaseError::failed(statement.scrub(&error.to_string())));
                }
            }
            Ok(())
        })
    }

    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>> {
        Box::pin(async { Box::new(ClickHouseUserStatements) as Box<dyn UserStatementMaking> })
    }
}

// MARK: BigQuery

/// The table's key, its columns' types and its columns, from its dataset's
/// INFORMATION_SCHEMA; `None`: no such table.
type Described = (TableKey, std::collections::BTreeMap<String, String>, Vec<String>);

impl BigQuery {
    async fn describe(
        &self,
        table: &TableName,
    ) -> Result<Option<Result<Described, EditRefusal>>, DatabaseError> {
        let schema = bigquery_edit::information_schema(
            &self.config().project,
            table.schema.as_deref().unwrap_or_default(),
        );
        let name = Dialect::new(Engine::Bigquery).literal(&table.name);
        let kind = self.own_query(&bigquery_edit::table_type_sql(&schema, &name), 1).await?;
        let Some(kind) = kind.rows.first().and_then(|row| row.first().cloned().flatten()) else {
            return Ok(None);
        };
        let constraints = self.own_query(&bigquery_edit::key_sql(&schema, &name), 100).await?;
        let columns = self.own_query(&bigquery_edit::columns_sql(&schema, &name), 10_000).await?;
        let (types, order) = bigquery_edit::types(&columns);
        Ok(Some(
            bigquery_edit::key(table, &kind, &constraints, &columns).map(|key| (key, types, order)),
        ))
    }
}

impl TableEditing for BigQuery {
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async { Dialect::new(Engine::Bigquery) })
    }

    /// A table's declared primary key — BigQuery enforces none, so a table
    /// without one isn't edited.
    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async move {
            let Some(table) = bigquery_edit::table(table, &self.config().database) else {
                return Err(DatabaseError::failed(bigquery_edit::NO_DATASET));
            };
            match self.describe(&table).await? {
                None => Ok(None),
                Some(Ok((key, _, _))) => Ok(Some(key)),
                Some(Err(refusal)) => Err(DatabaseError::failed(refusal.message())),
            }
        })
    }

    /// One script: a transaction whose every statement must change its one
    /// row (`@@row_count`), else everything is rolled back and the error
    /// says which.
    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config().read_only {
                return Err(DatabaseError::ReadOnly("saving the edits".into()));
            }
            if statements.is_empty() {
                return Ok(());
            }
            match self.execute(&bigquery_edit::script(&statements), 1).await {
                Ok(_) => Ok(()),
                Err(error) => {
                    let message = error.to_string();
                    Err(DatabaseError::failed(if message.contains("Nothing was saved") {
                        message
                    } else {
                        format!("{message} — nothing was saved.")
                    }))
                }
            }
        })
    }

    /// The table's declared primary key and every column's type — the
    /// literals are cast to them (BigQuery converts no text on its own).
    fn editable_result<'a>(
        &'a self,
        statement: &'a str,
        result: &'a QueryResult,
    ) -> Answer<'a, Option<Result<EditableResult, EditRefusal>>> {
        Box::pin(async move {
            let query = match EditableQuery::parse(statement) {
                Ok(query) => query,
                Err(refusal) => return Ok(Some(Err(refusal))),
            };
            let Some(table) = bigquery_edit::table(&query.table, &self.config().database) else {
                return Ok(Some(Err(EditRefusal::Said(bigquery_edit::NO_DATASET.into()))));
            };
            let (key, types, columns) = match self.describe(&table).await? {
                None => return Ok(Some(Err(EditRefusal::NoKey(table.name)))),
                Some(Err(refusal)) => return Ok(Some(Err(refusal))),
                Some(Ok(found)) => found,
            };
            Ok(Some(EditableResult::matched(&result.columns, &columns, key).map(|mut editable| {
                editable.types = editable
                    .columns
                    .iter()
                    .map(|it| types.get(it).cloned().unwrap_or_default())
                    .collect();
                editable
            })))
        })
    }

    fn edit_statements<'a>(
        &'a self,
        edits: &'a PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a EditableResult,
    ) -> Answer<'a, Result<Vec<EditStatement>, EditRefusal>> {
        Box::pin(async move { Ok(bigquery_edit::statements(edits, rows, result)) })
    }

    fn save_note(&self) -> Told<'_, String> {
        Box::pin(async { bigquery_edit::SAVE_NOTE.to_string() })
    }
}
