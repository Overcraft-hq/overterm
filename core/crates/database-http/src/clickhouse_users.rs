//! ClickHouse's user statements (Swift's `ClickHouseUserStatements`): its own
//! SQL — a password as its salted SHA-256 (`sha256_hash`), never in the
//! clear; grants on the server, a database or a table; a role granted, never
//! a user. A user the server's config files or LDAP keep is left alone. Pure.

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::users::{
    self, DatabaseGrant, DatabaseUser, GrantField, GrantFill, GrantKind, GrantTarget, NewUser,
    UserAction, UserForm, UserRefusal, UserStatement, UserStatementMaking, check_name, trimmed,
};
use sha2::{Digest, Sha256};

/// What a user from the server's config files says among its attributes; the
/// page offers no write on it.
pub const CONFIG_USER: &str = "from users.xml — SQL can't change it, its config file does";
pub const LDAP_USER: &str = "from LDAP — changed there, not here";

pub const MASK: &str = "'••••••••'";

fn dialect() -> Dialect {
    Dialect::new(Engine::Clickhouse)
}

fn checked<'a>(name: &'a str, what: &str) -> Result<&'a str, UserRefusal> {
    check_name(name, what)?;
    Ok(name)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

/// ClickHouse's `sha256_hash`: SHA-256 of the password then the salt, in hex.
pub fn hash(password: &str, salt: &str) -> String {
    hex(&Sha256::digest(format!("{password}{salt}").as_bytes()))
}

/// Not a user the server's config files or LDAP keep.
pub fn is_sqls(user: &DatabaseUser) -> bool {
    !user.attributes.iter().any(|it| it == CONFIG_USER || it == LDAP_USER)
}

/// An access type as system.grants names it: words (`ALTER UPDATE`, `dictGet`).
fn is_word(privilege: &str) -> bool {
    let mut chars = privilege.chars();
    chars.next().is_some_and(|it| it.is_ascii_alphabetic())
        && chars.all(|it| it.is_ascii_alphabetic() || it == ' ')
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickHouseUserStatements;

impl ClickHouseUserStatements {
    /// ` IDENTIFIED WITH sha256_hash BY '<hash>' SALT '<salt>'`, and as shown;
    /// `salt` the tests' (16 random bytes otherwise).
    pub fn identified(
        &self,
        password: &str,
        salt: Option<&[u8]>,
    ) -> Result<(String, String), UserRefusal> {
        if password.is_empty() {
            return Err(UserRefusal::new("A password, please."));
        }
        let salt = match salt {
            Some(salt) => hex(salt),
            None => {
                let mut bytes = [0u8; 16];
                getrandom::fill(&mut bytes).expect("the system's random bytes");
                hex(&bytes)
            }
        };
        let tail = format!(" SALT {}", dialect().literal(&salt));
        Ok((
            format!(
                " IDENTIFIED WITH sha256_hash BY {}{tail}",
                dialect().literal(&hash(password, &salt))
            ),
            format!(" IDENTIFIED WITH sha256_hash BY {MASK}{tail}"),
        ))
    }

    pub fn create_salted(
        &self,
        user: &NewUser,
        salt: Option<&[u8]>,
    ) -> Result<Vec<UserStatement>, UserRefusal> {
        let name = dialect().identifier(checked(trimmed(&user.name), "A name")?);
        if !user.login {
            if !user.password.is_empty() {
                return Err(UserRefusal::new("A role has no password — or tick Logs in."));
            }
            return Ok(vec![UserStatement::new(format!("CREATE ROLE {name}"))]);
        }
        let (sql, shown) = self.identified(&user.password, salt)?;
        let until = users::valid_until(&user.valid_until)?
            .map(|it| format!(" VALID UNTIL {}", dialect().literal(&it)))
            .unwrap_or_default();
        Ok(vec![UserStatement::masked(
            format!("CREATE USER {name}{sql}{until}"),
            format!("CREATE USER {name}{shown}{until}"),
        )])
    }

    pub fn password_salted(
        &self,
        user: &DatabaseUser,
        password: &str,
        salt: Option<&[u8]>,
    ) -> Result<UserStatement, UserRefusal> {
        let head = format!("ALTER USER {}", dialect().identifier(checked(&user.name, "A name")?));
        let (sql, shown) = self.identified(password, salt)?;
        Ok(UserStatement::masked(format!("{head}{sql}"), format!("{head}{shown}")))
    }

    /// `*.*`, `` `db`.* ``, `` `db`.`t` ``.
    fn on(&self, target: &GrantTarget) -> Result<String, UserRefusal> {
        match target {
            GrantTarget::Server => Ok("*.*".into()),
            GrantTarget::Database(name) => {
                Ok(format!("{}.*", dialect().identifier(checked(name, "A database")?)))
            }
            GrantTarget::Table(table) => {
                let name = dialect().identifier(checked(&table.name, "A table")?);
                match table.schema.as_deref() {
                    Some(database) if !trimmed(database).is_empty() => {
                        Ok(format!("{}.{name}", dialect().identifier(database)))
                    }
                    _ => Ok(name),
                }
            }
            _ => Err(UserRefusal::new("ClickHouse grants on the server, a database or a table.")),
        }
    }
}

impl UserStatementMaking for ClickHouseUserStatements {
    fn form(&self) -> UserForm {
        UserForm {
            login: true,
            superuser: None,
            valid_until: true,
            password_note: "The password is sent as its salted SHA-256 hash (sha256_hash) — never in the clear, and never kept here.".into(),
            grant_kinds: vec![
                GrantKind::new("Server", vec![]),
                GrantKind::new("Database", vec![GrantField::new("Database", GrantFill::Database)]),
                GrantKind::new(
                    "Table",
                    vec![
                        GrantField::new("Database", GrantFill::Database),
                        GrantField::new("Table", GrantFill::Empty),
                    ],
                ),
            ],
            grant_option: true,
            grants_note: Some("As system.grants says them; “revoked” is a partial revoke.".into()),
            no_grants: "None of its own — it may still have its roles'.".into(),
            sql: true,
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        self.create_salted(user, None)
    }

    fn password(&self, user: &DatabaseUser, to: &str) -> Result<UserStatement, UserRefusal> {
        self.password_salted(user, to, None)
    }

    fn offers(&self, action: UserAction, user: &DatabaseUser) -> bool {
        is_sqls(user) && (action != UserAction::Password || !user.is_role)
    }

    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget {
        let field = |at: usize| fields.get(at).cloned().unwrap_or_default();
        match kind.title.as_str() {
            "Server" => GrantTarget::Server,
            "Table" => GrantTarget::Table(TableName { schema: Some(field(0)), name: field(1) }),
            _ => GrantTarget::Database(field(0)),
        }
    }

    fn privileges(&self, target: &GrantTarget) -> Vec<String> {
        let tables = ["SELECT", "INSERT", "ALTER", "DROP", "TRUNCATE", "OPTIMIZE", "SHOW"];
        let extra: &[&str] = match target {
            GrantTarget::Server => {
                &["CREATE", "KILL QUERY", "ACCESS MANAGEMENT", "SYSTEM", "dictGet"]
            }
            GrantTarget::Database(_) => &["CREATE", "dictGet"],
            GrantTarget::Table(_) => &[],
            _ => return Vec::new(),
        };
        std::iter::once("ALL")
            .chain(tables)
            .chain(extra.iter().copied())
            .map(String::from)
            .collect()
    }

    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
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
        let words = if privileges.iter().any(|it| it == "ALL") {
            "ALL".to_string()
        } else {
            privileges.join(", ")
        };
        Ok(UserStatement::new(format!(
            "GRANT {words} ON {} TO {}{}",
            self.on(target)?,
            dialect().identifier(checked(&user.name, "A name")?),
            if grant_option { " WITH GRANT OPTION" } else { "" }
        )))
    }

    /// The listed grant back: its privileges on its object (a column's or a
    /// partial revoke's left alone), or a role.
    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        if !is_sqls(user) {
            return None;
        }
        let who = checked(&user.name, "A name").ok()?;
        if grant.kind == "role" {
            let role = checked(&grant.object, "A name").ok()?;
            return Some(UserStatement::new(format!(
                "REVOKE {} FROM {}",
                dialect().identifier(role),
                dialect().identifier(who)
            )));
        }
        let on = self.on(grant.target.as_ref()?).ok()?;
        let privileges: Vec<&str> = grant
            .privileges
            .iter()
            .map(String::as_str)
            .filter(|it| !it.starts_with("revoked ") && is_word(it))
            .collect();
        if privileges.is_empty() {
            return None;
        }
        Some(UserStatement::new(format!(
            "REVOKE {} ON {on} FROM {}",
            privileges.join(", "),
            dialect().identifier(who)
        )))
    }

    /// Roles only: ClickHouse grants a role, never a user.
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
        Ok(UserStatement::new(format!(
            "GRANT {} TO {}",
            dialect().identifier(checked(&role.name, "A role")?),
            dialect().identifier(checked(&user.name, "A name")?)
        )))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!(
            "{}{}",
            if user.is_role { "DROP ROLE " } else { "DROP USER " },
            dialect().identifier(checked(&user.name, "A name")?)
        )))
    }
}
