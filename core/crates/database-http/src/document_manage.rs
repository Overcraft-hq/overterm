//! Elasticsearch's/OpenSearch's hits and DynamoDB's items edited, and the
//! search engines' users (Swift's `SearchDriver` and `DynamoDBDriver` as
//! `DatabaseTableEditing`, `SearchDriver` as `DatabaseUserManagement`). A
//! search engine has no transaction: its requests run one by one, a failure
//! stopping the rest; DynamoDB's statements go in one ExecuteTransaction.

use overterm_database::connection::Kind;
use overterm_database::console::{dynamo as dynamo_text, search as search_text};
use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::{Answer, Told};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableResult, PendingEdits, TableEditing, TableKey,
};
use overterm_database::monitoring::{MonitorGap, Monitored};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::sql;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, UserManagement, UserStatement, UserStatementMaking, roles_unread,
};
use serde_json::{Value, json};

use crate::dynamo::DynamoDb;
use crate::search::Search;
use crate::search_users::{self, Entries, SearchUserStatements};
use crate::{dynamo_edit, search_edit};

// MARK: Search

impl Search {
    fn opensearch(&self) -> bool {
        self.config().kind == Kind::Opensearch
    }

    /// A security API's answer, or why it can't be read: security off, or
    /// this user without the privilege to manage it.
    async fn security_read(
        &self,
        path: &str,
    ) -> Result<Result<Entries, MonitorGap>, DatabaseError> {
        let request = search_text::Request { method: "GET".into(), path: path.into(), body: None };
        let (data, status) = self.send(&request).await?;
        if (200..300).contains(&status) {
            return Ok(Ok(search_users::entries(&data)));
        }
        Ok(Err(search_users::security_gap(
            status,
            &search_text::error(&data, status),
            self.opensearch(),
            &self.config().user,
        )))
    }
}

impl TableEditing for Search {
    /// Never read: its statements are requests (`edit_statements`).
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async { Dialect::new(Engine::Postgres) })
    }

    /// Not SQL: a search's hits are found by `editable_result`.
    fn key<'a>(&'a self, _table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async { Ok(None) })
    }

    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config().read_only {
                return Err(DatabaseError::ReadOnly("a write".into()));
            }
            let mut requests = Vec::new();
            for statement in &statements {
                let request = search_text::Request::parse(&statement.sql)?;
                if !["_update", "_doc", "_create"]
                    .contains(&request.endpoint().unwrap_or_default().as_str())
                {
                    return Err(DatabaseError::failed(format!(
                        "Not a document's write: {}",
                        request.verb()
                    )));
                }
                requests.push(request);
            }
            for request in &requests {
                let (data, status) = self.send(request).await?;
                let verb = request.verb();
                match status {
                    200..300 => {}
                    409 => {
                        return Err(DatabaseError::failed(format!(
                            "{verb}: the document changed since it was read (a version conflict) — nothing after it ran."
                        )));
                    }
                    404 => {
                        return Err(DatabaseError::failed(format!(
                            "{verb}: the document is gone — nothing after it ran."
                        )));
                    }
                    _ => {
                        return Err(DatabaseError::failed(format!(
                            "{verb}: {}",
                            search_text::error(&data, status)
                        )));
                    }
                }
            }
            Ok(())
        })
    }

    fn editable_result<'a>(
        &'a self,
        statement: &'a str,
        result: &'a QueryResult,
    ) -> Answer<'a, Option<Result<EditableResult, EditRefusal>>> {
        Box::pin(async move {
            Ok(Some(match search_text::Request::parse(statement) {
                Ok(request) => search_edit::editable(&request, result),
                Err(error) => Err(EditRefusal::Said(error.to_string())),
            }))
        })
    }

    fn edit_statements<'a>(
        &'a self,
        edits: &'a PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a EditableResult,
    ) -> Answer<'a, Result<Vec<EditStatement>, EditRefusal>> {
        Box::pin(async move { Ok(search_edit::statements(edits, rows, result)) })
    }

    fn save_note(&self) -> Told<'_, String> {
        let title = self.config().kind.title();
        Box::pin(async move {
            format!(
                "One by one — {title} has no transactions: a failure (a document changed since it was read, or gone) stops the rest, and those before it are kept. Each waits for the index to refresh, so the hits read again show it."
            )
        })
    }
}

impl UserManagement for Search {
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        Box::pin(async move {
            if self.opensearch() {
                let users =
                    match self.security_read("/_plugins/_security/api/internalusers").await? {
                        Ok(users) => users,
                        Err(gap) => return Ok(Monitored::Unavailable(gap)),
                    };
                let roles = match self.security_read("/_plugins/_security/api/roles").await? {
                    Ok(roles) => roles,
                    Err(gap) => return Ok(Monitored::Unavailable(gap)),
                };
                let mapping = self
                    .security_read("/_plugins/_security/api/rolesmapping")
                    .await
                    .ok()
                    .and_then(Result::ok);
                let unread = mapping.is_none();
                let mapping = mapping.unwrap_or_default();
                return Ok(Monitored::Value(roles_unread(
                    search_users::opensearch_users(&users, &roles, &mapping),
                    unread,
                )));
            }
            let users = match self.security_read("/_security/user").await? {
                Ok(users) => users,
                Err(gap) => return Ok(Monitored::Unavailable(gap)),
            };
            let roles = match self.security_read("/_security/role").await? {
                Ok(roles) => roles,
                Err(gap) => return Ok(Monitored::Unavailable(gap)),
            };
            Ok(Monitored::Value(search_users::elastic_users(&users, &roles)))
        })
    }

    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        Box::pin(async move {
            let path =
                if self.opensearch() { "/_plugins/_security/api/roles" } else { "/_security/role" };
            Ok(match self.security_read(path).await? {
                Ok(roles) => Monitored::Value(search_users::grants(user, &roles)),
                Err(gap) => Monitored::Unavailable(gap),
            })
        })
    }

    /// Each a request as the console writes it, sent once; the error the
    /// server's words, never the request's body.
    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config().read_only {
                return Err(DatabaseError::ReadOnly("a user change".into()));
            }
            for statement in &statements {
                let Ok(request) = search_text::Request::parse(&statement.sql) else {
                    return Err(DatabaseError::failed(format!(
                        "{} couldn't be read.",
                        statement.shown
                    )));
                };
                let (data, status) = self.send(&request).await?;
                if !(200..300).contains(&status) {
                    return Err(DatabaseError::failed(format!(
                        "{}: {}",
                        request.verb(),
                        search_text::error(&data, status)
                    )));
                }
            }
            Ok(())
        })
    }

    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>> {
        let opensearch = self.opensearch();
        Box::pin(async move {
            Box::new(SearchUserStatements { opensearch }) as Box<dyn UserStatementMaking>
        })
    }
}

// MARK: DynamoDB

impl TableEditing for DynamoDb {
    /// Never read: its statements are PartiQL (`edit_statements`).
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async { Dialect::new(Engine::Postgres) })
    }

    /// Not SQL: a SELECT's items are found by `editable_result`.
    fn key<'a>(&'a self, _table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async { Ok(None) })
    }

    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config().read_only {
                return Err(DatabaseError::ReadOnly("a write".into()));
            }
            if statements.len() > dynamo_edit::TRANSACTION_LIMIT {
                return Err(DatabaseError::failed(format!(
                    "DynamoDB's transaction takes {} statements at most — save fewer changes at a time.",
                    dynamo_edit::TRANSACTION_LIMIT
                )));
            }
            let body: Vec<Value> =
                statements.iter().map(|it| json!({"Statement": it.sql})).collect();
            match self.call("ExecuteTransaction", json!({"TransactStatements": body})).await {
                Ok(_) => Ok(()),
                Err(error) => {
                    let said = error.to_string();
                    if ["ConditionalCheckFailed", "DuplicateItem", "Transaction cancelled"]
                        .iter()
                        .any(|it| said.contains(it))
                    {
                        Err(DatabaseError::failed(format!(
                            "{said} — an item changed or is gone since it was read, or a new item's key is taken: nothing was kept."
                        )))
                    } else {
                        Err(error)
                    }
                }
            }
        })
    }

    fn editable_result<'a>(
        &'a self,
        statement: &'a str,
        result: &'a QueryResult,
    ) -> Answer<'a, Option<Result<EditableResult, EditRefusal>>> {
        Box::pin(async move {
            let table = dynamo_text::subject(statement);
            let (true, Some(table)) = (sql::verb(statement) == "SELECT", table) else {
                return Ok(Some(Err(EditRefusal::Said(
                    "Items are edited in a SELECT from one table.".into(),
                ))));
            };
            if dynamo_edit::reads_index(statement) {
                return Ok(Some(Err(EditRefusal::Said(
                    "These items were read from an index, which may not hold every attribute: SELECT from the table to edit them.".into(),
                ))));
            }
            let description = self.describe(&table).await?;
            Ok(Some(dynamo_edit::editable(&table, &description, result)))
        })
    }

    fn edit_statements<'a>(
        &'a self,
        edits: &'a PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a EditableResult,
    ) -> Answer<'a, Result<Vec<EditStatement>, EditRefusal>> {
        Box::pin(async move { Ok(dynamo_edit::statements(edits, rows, result)) })
    }

    fn save_note(&self) -> Told<'_, String> {
        Box::pin(async {
            "In one transaction (ExecuteTransaction): if any statement fails — an item changed or gone since it was read, a new item's key taken — none is kept. An item already deleted elsewhere is simply gone.".to_string()
        })
    }
}
