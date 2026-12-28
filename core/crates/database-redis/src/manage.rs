//! Redis's users (Swift's `RedisDriver: DatabaseUserManagement`): ACL LIST
//! read for the users and each one's rules, ACL commands run one at a time —
//! a new user's line never over one that exists.

use overterm_database::driver::{Answer, Told};
use overterm_database::monitoring::{MonitorGap, Monitored};
use overterm_database::redis::{self, Value};
use overterm_database::result::DatabaseError;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, UserManagement, UserStatement, UserStatementMaking,
};

use crate::users::{AclUser, RedisUserStatements};
use crate::{RedisDriver, refused};

/// What ACL LIST's answer says: the users, or why there are none to read.
pub fn acl_list(reply: &Value, user: &str) -> Monitored<Vec<AclUser>> {
    if let Value::Error(message) = reply {
        if message.to_uppercase().contains("UNKNOWN") {
            return Monitored::gap(
                "This server has no users — Redis has them from 6.0 on (ACL); before, one password (requirepass).",
            );
        }
        return Monitored::Unavailable(
            refused(reply, "ACL LIST", format!("ACL SETUSER {user} +acl|list"))
                .unwrap_or(MonitorGap { reason: message.clone(), fix: None }),
        );
    }
    let Value::Array(Some(lines)) = reply else { return Monitored::Value(Vec::new()) };
    Monitored::Value(
        lines.iter().filter_map(|it| it.text().and_then(|it| AclUser::parse(&it))).collect(),
    )
}

impl RedisDriver {
    async fn acl(&self) -> Result<Monitored<Vec<AclUser>>, DatabaseError> {
        let reply = self.command(vec!["ACL".into(), "LIST".into()], None).await?;
        Ok(acl_list(&reply, self.user()))
    }
}

impl UserManagement for RedisDriver {
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        Box::pin(async move {
            Ok(match self.acl().await? {
                Monitored::Value(users) => {
                    Monitored::Value(users.iter().map(AclUser::user).collect())
                }
                Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
            })
        })
    }

    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        Box::pin(async move {
            Ok(match self.acl().await? {
                Monitored::Value(users) => match users.iter().find(|it| it.name == user.name) {
                    Some(found) => Monitored::Value(found.grants()),
                    None => Monitored::gap(&format!("{} is gone.", user.name)),
                },
                Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
            })
        })
    }

    /// Each statement a command line, as redis-cli takes it; sent once,
    /// nothing kept.
    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("changing users".into()));
            }
            for statement in &statements {
                let words = redis::words(&statement.sql).map_err(|_| {
                    DatabaseError::failed(format!("Couldn't read {}.", statement.shown))
                })?;
                if words.first().map(|it| it.to_uppercase()).as_deref() != Some("ACL") {
                    return Err(DatabaseError::failed(format!(
                        "Only ACL commands change users: {}",
                        statement.shown
                    )));
                }
                // A new user's line starts with `reset`: never over one that exists.
                if words.len() > 3 && words[1].to_uppercase() == "SETUSER" && words[3] == "reset" {
                    let existing = self
                        .command(vec!["ACL".into(), "GETUSER".into(), words[2].clone()], None)
                        .await?;
                    if let Value::Error(message) = &existing {
                        return Err(DatabaseError::failed(message.clone()));
                    }
                    if let Value::Array(Some(parts)) = &existing
                        && !parts.is_empty()
                    {
                        return Err(DatabaseError::failed(format!(
                            "There is already a user {} — nothing was changed.",
                            words[2]
                        )));
                    }
                }
                if let Value::Error(message) = self.command(words, None).await? {
                    return Err(DatabaseError::failed(format!("{message} — {}", statement.shown)));
                }
            }
            Ok(())
        })
    }

    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>> {
        Box::pin(async { Box::new(RedisUserStatements) as Box<dyn UserStatementMaking> })
    }
}
