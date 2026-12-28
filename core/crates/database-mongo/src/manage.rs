//! A find's documents edited and the users changed (Swift's `MongoDriver`'s
//! `DatabaseTableEditing` and `DatabaseUserManagement`): a Save's writes in
//! one transaction where the server has them (a replica set, mongos,
//! DocumentDB), one by one on a standalone server, each checked to find its
//! one document; users and roles from usersInfo and rolesInfo; each user
//! command sent once, never kept.

use std::collections::BTreeSet;

use overterm_database::bson::{Document, Value};
use overterm_database::console::mongo::{self as shell, Action, Command, Fresh, SystemFresh};
use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::{Answer, Told};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableResult, PendingEdits, TableEditing, TableKey,
};
use overterm_database::monitoring::Monitored;
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, UserManagement, UserStatement, UserStatementMaking,
};

use crate::users::MongoUserStatements;
use crate::{Failure, MongoDriver, State, command, doc, documents_of, edit, open_connection};

/// A command sent, a server's refusal kept apart from a lost connection.
async fn asked(state: &mut State, body: Document, database: &str) -> Result<Document, Failure> {
    match open_connection(state) {
        Ok(connection) => connection.send(body, database, None).await,
        Err(error) => Err(Failure::Said(error.to_string())),
    }
}

/// The Save's writes, read before anything is sent, then sent.
async fn save(state: &mut State, statements: Vec<EditStatement>) -> Result<(), DatabaseError> {
    let mut commands: Vec<(Command, EditStatement)> = Vec::new();
    for statement in statements {
        let command = shell::read(&statement.sql, &mut SystemFresh)
            .map_err(|it| DatabaseError::failed(it.0))?;
        if command.action != Action::Write {
            return Err(DatabaseError::failed(format!("Not a write: {}", statement.sql)));
        }
        commands.push((command, statement));
    }
    let current = state.current.clone();
    let checked = |reply: &Document, statement: &EditStatement| {
        edit::check(reply, statement).map_err(DatabaseError::failed)
    };
    if !edit::transactional(state.hello.as_ref()) {
        for (command, statement) in &commands {
            let database = command.database.clone().unwrap_or_else(|| current.clone());
            checked(&self::command(state, command.body.clone(), &database).await?, statement)?;
        }
        return Ok(());
    }
    let session = doc(vec![("id", Value::Binary(4, SystemFresh.uuid().to_vec()))]);
    let number = Value::Int64(1);
    let ran: Result<(), DatabaseError> = async {
        for (index, (command, statement)) in commands.iter().enumerate() {
            let mut body = command.body.clone();
            body.set("lsid", Some(Value::Document(session.clone())));
            body.set("txnNumber", Some(number.clone()));
            body.set("autocommit", Some(Value::Bool(false)));
            if index == 0 {
                body.set("startTransaction", Some(Value::Bool(true)));
            }
            let database = command.database.clone().unwrap_or_else(|| current.clone());
            checked(&self::command(state, body, &database).await?, statement)?;
        }
        let commit = doc(vec![
            ("commitTransaction", Value::Int32(1)),
            ("lsid", Value::Document(session.clone())),
            ("txnNumber", number.clone()),
            ("autocommit", Value::Bool(false)),
        ]);
        self::command(state, commit, "admin").await.map(|_| ())
    }
    .await;
    if ran.is_err() {
        let abort = doc(vec![
            ("abortTransaction", Value::Int32(1)),
            ("lsid", Value::Document(session)),
            ("txnNumber", number),
            ("autocommit", Value::Bool(false)),
        ]);
        let _ = asked(state, abort, "admin").await;
    }
    ran
}

impl TableEditing for MongoDriver {
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        // Never read: its statements are the console's, `edit_statements`.
        Box::pin(async { Dialect::new(Engine::Postgres) })
    }

    /// Not SQL: a find's documents are found by `editable_result`.
    fn key<'a>(&'a self, _table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async { Ok(None) })
    }

    fn editable_result<'a>(
        &'a self,
        statement: &'a str,
        result: &'a QueryResult,
    ) -> Answer<'a, Option<Result<EditableResult, EditRefusal>>> {
        let command = match shell::read(statement, &mut SystemFresh) {
            Ok(command) => command,
            Err(error) => {
                return Box::pin(async move { Ok(Some(Err(EditRefusal::Said(error.0)))) });
            }
        };
        let current = self.with(|state| {
            let current = state.current.clone();
            Box::pin(async move { Ok(current) })
        });
        Box::pin(async move {
            let database = match &command.database {
                Some(database) => database.clone(),
                None => current.await?,
            };
            Ok(Some(edit::editable(&command, &database, result)))
        })
    }

    fn edit_statements<'a>(
        &'a self,
        edits: &'a PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a EditableResult,
    ) -> Answer<'a, Result<Vec<EditStatement>, EditRefusal>> {
        Box::pin(async move { Ok(edit::statements(edits, rows, result)) })
    }

    fn save_note(&self) -> Told<'_, String> {
        let hello = self.with(|state| {
            let hello = state.hello.clone();
            Box::pin(async move { Ok(hello) })
        });
        Box::pin(async move {
            let hello = hello.await.ok().flatten();
            edit::save_note(edit::transactional(hello.as_ref())).to_string()
        })
    }

    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("a write".into())) });
        }
        self.with(move |state| Box::pin(save(state, statements)))
    }
}

fn found(reply: &Document, key: &str) -> Vec<Document> {
    documents_of(reply.get(key))
}

impl UserManagement for MongoDriver {
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        let auth = self.config.auth_database().to_string();
        let user = self.config.user.clone();
        self.with(move |state| {
            Box::pin(async move {
                let every = doc(vec![(
                    "usersInfo",
                    Value::Document(doc(vec![("forAllDBs", Value::Bool(true))])),
                )]);
                let listed = match asked(state, every, "admin").await {
                    Ok(reply) => found(&reply, "users"),
                    Err(_) => {
                        match asked(state, doc(vec![("usersInfo", Value::Int32(1))]), &auth).await {
                            Ok(reply) => found(&reply, "users"),
                            Err(Failure::Server(error)) => {
                                let who = if user.is_empty() { "This connection" } else { &user };
                                return Ok(Monitored::gap(&format!(
                                    "{who} may not read the users ({}) — it takes the viewUser action (userAdmin, userAdminAnyDatabase or root).",
                                    error.message
                                )));
                            }
                            Err(failure) => return Err(failure.into()),
                        }
                    }
                };
                let mut users = crate::users::users(&listed);
                // Custom roles: where the users are, the console's database, admin.
                let mut databases: BTreeSet<String> =
                    users.iter().filter_map(|it| it.host.clone()).collect();
                databases.insert("admin".into());
                databases.insert(state.current.clone());
                for database in databases {
                    let body = doc(vec![
                        ("rolesInfo", Value::Int32(1)),
                        ("showBuiltinRoles", Value::Bool(false)),
                    ]);
                    let Ok(reply) = asked(state, body, &database).await else { continue };
                    users.extend(crate::users::roles(&found(&reply, "roles")));
                }
                Ok(Monitored::Value(users))
            })
        })
    }

    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        let user = user.clone();
        self.with(move |state| {
            Box::pin(async move {
                let database = user.host.clone().unwrap_or_else(|| "admin".into());
                let name = Value::Document(doc(vec![
                    (if user.is_role { "role" } else { "user" }, Value::String(user.name.clone())),
                    ("db", Value::String(database.clone())),
                ]));
                let key = if user.is_role { "rolesInfo" } else { "usersInfo" };
                let with_privileges =
                    doc(vec![(key, name.clone()), ("showPrivileges", Value::Bool(true))]);
                let reply = match asked(state, with_privileges, &database).await {
                    Ok(reply) => reply,
                    // DocumentDB doesn't show privileges: the roles alone.
                    Err(_) => match asked(state, doc(vec![(key, name)]), &database).await {
                        Ok(reply) => reply,
                        Err(Failure::Server(error)) => {
                            return Ok(Monitored::gap(&format!(
                                "{}'s roles couldn't be read: {}",
                                user.display(),
                                error.message
                            )));
                        }
                        Err(failure) => return Err(failure.into()),
                    },
                };
                let entries = found(&reply, if user.is_role { "roles" } else { "users" });
                let Some(entry) = entries.first() else {
                    return Ok(Monitored::gap(&format!("{} wasn't found.", user.display())));
                };
                Ok(Monitored::Value(crate::users::grants(entry)))
            })
        })
    }

    /// Each a command the console reads, sent once; never recorded, never
    /// logged. An error says the server's words, which never repeat a
    /// password.
    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("a user change".into())) });
        }
        let auth = self.config.auth_database().to_string();
        self.with(move |state| {
            Box::pin(async move {
                for statement in &statements {
                    let command = shell::read(&statement.sql, &mut SystemFresh).map_err(|_| {
                        DatabaseError::failed(format!("{} couldn't be read.", statement.shown))
                    })?;
                    let database = command.database.clone().unwrap_or_else(|| auth.clone());
                    self::command(state, command.body, &database).await?;
                }
                Ok(())
            })
        })
    }

    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>> {
        let signs_in_to = self.config.auth_database().to_string();
        Box::pin(async move {
            Box::new(MongoUserStatements { signs_in_to }) as Box<dyn UserStatementMaking>
        })
    }
}
