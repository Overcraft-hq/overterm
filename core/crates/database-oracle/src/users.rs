//! Oracle's user statements (Swift's `OracleUserStatements`): its own SQL —
//! a plain name upper-cased as Oracle reads it, a password as a quoted
//! identifier, system privileges or a table's, a role granted, never a user.
//! Oracle's own roles are granted, never changed or dropped. Pure.

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantField, GrantFill, GrantKind, GrantTarget, NewUser,
    UserAction, UserForm, UserRefusal, UserStatement, UserStatementMaking, check_name, trimmed,
};

/// What an Oracle-maintained role says among its attributes.
pub const MAINTAINED: &str = "Oracle's own";

pub const MASK: &str = "\"••••••••\"";

fn dialect() -> Dialect {
    Dialect::new(Engine::Oracle)
}

/// A plain name — a letter, then letters, digits, `_`, `$`, `#` — as Oracle
/// reads it unquoted: upper-case. Anything else as written. A `"` can't be in
/// an Oracle name at all.
pub fn name(typed: &str, what: &str) -> Result<String, UserRefusal> {
    let name = trimmed(typed);
    if name.is_empty() {
        return Err(UserRefusal(format!("{what}, please.")));
    }
    if name.contains('\0') || name.contains('"') {
        return Err(UserRefusal(format!("{what} can't hold a \" or a NUL in Oracle.")));
    }
    let mut chars = name.chars();
    let plain = chars.next().is_some_and(|it| it.is_ascii_alphabetic())
        && chars.all(|it| it.is_ascii_alphanumeric() || "_$#".contains(it));
    Ok(if plain { name.to_uppercase() } else { name.to_string() })
}

/// A catalog's name, quoted as it is.
fn quoted(name: &str) -> Result<String, UserRefusal> {
    if name.contains('"') {
        return Err(UserRefusal::new("An Oracle name can't hold a \"."));
    }
    check_name(name, "A name")?;
    Ok(dialect().identifier(name))
}

/// Oracle's password is a quoted identifier: anything but `"`.
fn password(password: &str) -> Result<String, UserRefusal> {
    if password.is_empty() {
        return Err(UserRefusal::new("A password, please."));
    }
    if password.contains('"') || password.contains('\0') {
        return Err(UserRefusal::new("An Oracle password can't hold a \"."));
    }
    Ok(format!("\"{password}\""))
}

/// A privilege's name as the catalog says it: words of capitals.
fn is_word(privilege: &str) -> bool {
    let mut chars = privilege.chars();
    chars.next().is_some_and(|it| it.is_ascii_uppercase())
        && chars.all(|it| it.is_ascii_uppercase() || it == ' ')
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OracleUserStatements {
    /// Whose tables a Grant sheet's Owner starts with: the connection's user.
    pub owner: String,
}

impl OracleUserStatements {
    /// `"OWNER"."TABLE"` — a typed name as Oracle reads it; `None`: a system
    /// privilege.
    fn object(&self, target: &GrantTarget) -> Result<Option<String>, UserRefusal> {
        match target {
            GrantTarget::Server => Ok(None),
            GrantTarget::Table(table) => {
                let table_name = dialect().identifier(&name(&table.name, "A table")?);
                match table.schema.as_deref() {
                    Some(owner) if !trimmed(owner).is_empty() => Ok(Some(format!(
                        "{}.{table_name}",
                        dialect().identifier(&name(owner, "An owner")?)
                    ))),
                    _ => Ok(Some(table_name)),
                }
            }
            _ => Err(UserRefusal::new("Oracle grants system privileges, or on a table.")),
        }
    }

    fn words(&self, privileges: &[String], target: &GrantTarget) -> Result<String, UserRefusal> {
        let allowed = self.privileges(target);
        if privileges.is_empty() {
            return Err(UserRefusal::new("Pick a privilege."));
        }
        if let Some(privilege) = privileges.iter().find(|it| !allowed.contains(it)) {
            return Err(UserRefusal(format!(
                "{privilege} isn't a privilege on {}.",
                target.title().to_lowercase()
            )));
        }
        Ok(if privileges.iter().any(|it| it == "ALL") {
            "ALL".into()
        } else {
            privileges.join(", ")
        })
    }
}

impl UserStatementMaking for OracleUserStatements {
    fn form(&self) -> UserForm {
        let owner = if self.owner.is_empty() {
            GrantFill::Schema
        } else {
            GrantFill::Text(self.owner.clone())
        };
        UserForm {
            login: true,
            superuser: None,
            password_note: "The password is sent once, over this connection (encrypted only over TCPS), and never kept here. A plain name is upper-cased, as Oracle reads it.".into(),
            grant_kinds: vec![
                GrantKind::new("System privilege", vec![]),
                GrantKind::new(
                    "Table",
                    vec![GrantField::new("Owner", owner), GrantField::new("Table", GrantFill::Empty)],
                ),
            ],
            grant_option: true,
            grants_note: Some(
                "System privileges, roles, and grants on objects (tables, views, procedures)."
                    .into(),
            ),
            no_grants: "None of its own — it may still have PUBLIC's, or its roles'.".into(),
            sql: true,
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        let who = dialect().identifier(&name(&user.name, "A name")?);
        let head = format!("CREATE USER {who} IDENTIFIED BY ");
        let mut statements = vec![UserStatement::masked(
            format!("{head}{}", password(&user.password)?),
            format!("{head}{MASK}"),
        )];
        if user.login {
            statements.push(UserStatement::new(format!("GRANT CREATE SESSION TO {who}")));
        }
        Ok(statements)
    }

    fn password(&self, user: &DatabaseUser, to: &str) -> Result<UserStatement, UserRefusal> {
        let head = format!("ALTER USER {} IDENTIFIED BY ", quoted(&user.name)?);
        Ok(UserStatement::masked(format!("{head}{}", password(to)?), format!("{head}{MASK}")))
    }

    /// Oracle's own roles (CONNECT, DBA…) are granted, never changed or dropped.
    fn offers(&self, action: UserAction, user: &DatabaseUser) -> bool {
        let oracles = user.attributes.iter().any(|it| it == MAINTAINED);
        match action {
            UserAction::Password => !user.is_role,
            UserAction::Grant | UserAction::GrantRole => !oracles || !user.is_role,
            UserAction::Drop => !oracles,
        }
    }

    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget {
        if kind.title != "Table" {
            return GrantTarget::Server;
        }
        GrantTarget::Table(TableName {
            schema: Some(fields.first().cloned().unwrap_or_default()),
            name: fields.get(1).cloned().unwrap_or_default(),
        })
    }

    fn privileges(&self, target: &GrantTarget) -> Vec<String> {
        let words: &[&str] = match target {
            GrantTarget::Server => &[
                "CREATE SESSION",
                "CREATE TABLE",
                "CREATE VIEW",
                "CREATE SEQUENCE",
                "CREATE PROCEDURE",
                "CREATE TRIGGER",
                "CREATE TYPE",
                "CREATE SYNONYM",
                "CREATE MATERIALIZED VIEW",
                "UNLIMITED TABLESPACE",
                "ALTER SESSION",
                "SELECT ANY TABLE",
                "INSERT ANY TABLE",
                "UPDATE ANY TABLE",
                "DELETE ANY TABLE",
                "SELECT ANY DICTIONARY",
                "CREATE USER",
                "ALTER USER",
                "DROP USER",
                "CREATE ROLE",
                "GRANT ANY ROLE",
                "ALTER SYSTEM",
            ],
            GrantTarget::Table(_) => &[
                "ALL",
                "SELECT",
                "INSERT",
                "UPDATE",
                "DELETE",
                "ALTER",
                "INDEX",
                "REFERENCES",
                "READ",
            ],
            _ => &[],
        };
        words.iter().map(|it| it.to_string()).collect()
    }

    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        let words = self.words(privileges, target)?;
        let who = quoted(&user.name)?;
        Ok(UserStatement::new(match self.object(target)? {
            None => format!(
                "GRANT {words} TO {who}{}",
                if grant_option { " WITH ADMIN OPTION" } else { "" }
            ),
            Some(object) => format!(
                "GRANT {words} ON {object} TO {who}{}",
                if grant_option { " WITH GRANT OPTION" } else { "" }
            ),
        }))
    }

    /// The listed grant taken back: a system privilege, a role, a table's privileges.
    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        let who = quoted(&user.name).ok()?;
        match grant.kind.as_str() {
            "system" => is_word(&grant.object)
                .then(|| UserStatement::new(format!("REVOKE {} FROM {who}", grant.object))),
            "role" => {
                let role = quoted(&grant.object).ok()?;
                Some(UserStatement::new(format!("REVOKE {role} FROM {who}")))
            }
            _ => {
                let Some(GrantTarget::Table(table)) = &grant.target else { return None };
                let owner = table.schema.as_deref()?;
                let table_name = quoted(&table.name).ok()?;
                let schema = quoted(owner).ok()?;
                let privileges: Vec<&str> =
                    grant.privileges.iter().map(String::as_str).filter(|it| is_word(it)).collect();
                if privileges.is_empty() {
                    return None;
                }
                Some(UserStatement::new(format!(
                    "REVOKE {} ON {schema}.{table_name} FROM {who}",
                    privileges.join(", ")
                )))
            }
        }
    }

    /// Roles only: Oracle grants a role, never a user.
    fn role_candidates(&self, user: &DatabaseUser, users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        users
            .iter()
            .filter(|it| it.is_role && it.id() != user.id() && !user.member_of.contains(&it.name))
            .cloned()
            .collect()
    }

    fn grant_role(
        &self,
        role: &DatabaseUser,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!("GRANT {} TO {}", quoted(&role.name)?, quoted(&user.name)?)))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!(
            "{}{}",
            if user.is_role { "DROP ROLE " } else { "DROP USER " },
            quoted(&user.name)?
        )))
    }
}
