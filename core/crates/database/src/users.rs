//! Users and roles, without a database (Swift's `UserStatements`,
//! `UserStatementMaking`, `SQLUserStatements`, `DatabaseUser`,
//! `DatabaseGrant`, `GrantTargets`, `UserRequest`): who a user is as an engine
//! lists it, the statements that make, change and drop users and grants —
//! every name quoted the engine's way, a privilege only a word the engine
//! knows —, and what the Users page's sheets ask for each kind.
//!
//! A password never goes in the clear where it needn't: PostgreSQL's as its
//! SCRAM-SHA-256 verifier (as psql's `\password` sends it), Redshift's as its
//! md5 form; MySQL's as `IDENTIFIED BY`, which the server keeps out of its
//! logs. Every statement is shown with the password masked, and an error is
//! scrubbed of it.

use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use sha2::{Digest, Sha256};

use crate::console::search::base64_encode;
use crate::dialect::{Dialect, Engine, TableName};
use crate::driver::{Answer, Told};
use crate::mongo::sasl_prep;
use crate::monitoring::Monitored;

// MARK: Who

/// Whose words a user statement is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UserDialect {
    Postgres,
    Redshift,
    Mysql,
    Mariadb,
}

impl UserDialect {
    pub fn sql(self) -> Dialect {
        Dialect::new(match self {
            UserDialect::Postgres => Engine::Postgres,
            UserDialect::Redshift => Engine::Redshift,
            UserDialect::Mysql => Engine::Mysql,
            UserDialect::Mariadb => Engine::Mariadb,
        })
    }

    pub fn is_mysql(self) -> bool {
        matches!(self, UserDialect::Mysql | UserDialect::Mariadb)
    }
}

/// A user or a role, as the engine's catalog says it — never its password or
/// the password's hash.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DatabaseUser {
    pub name: String,
    /// MySQL's and MariaDB's: the account's host (`%`, `localhost`).
    pub host: Option<String>,
    pub is_role: bool,
    pub can_login: bool,
    pub superuser: bool,
    /// What else is true of it, in words: "creates databases", "locked"…
    pub attributes: Vec<String>,
    pub valid_until: Option<String>,
    pub connection_limit: Option<i64>,
    /// The roles it is a member of.
    pub member_of: Vec<String>,
}

impl DatabaseUser {
    pub fn new(name: impl Into<String>) -> DatabaseUser {
        DatabaseUser {
            name: name.into(),
            host: None,
            is_role: false,
            can_login: true,
            superuser: false,
            attributes: Vec::new(),
            valid_until: None,
            connection_limit: None,
            member_of: Vec::new(),
        }
    }

    /// `name@host`, or the name.
    pub fn id(&self) -> String {
        self.display()
    }

    pub fn display(&self) -> String {
        match &self.host {
            Some(host) => format!("{}@{host}", self.name),
            None => self.name.clone(),
        }
    }
}

/// Users whose roles couldn't be read: said on each, never shown as having none.
pub fn roles_unread(users: Vec<DatabaseUser>, unread: bool) -> Vec<DatabaseUser> {
    if !unread {
        return users;
    }
    users
        .into_iter()
        .map(|mut user| {
            user.attributes.insert(0, "roles not read".into());
            user
        })
        .collect()
}

/// What a grant is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrantTarget {
    /// MySQL's `*.*`.
    Server,
    /// PostgreSQL's database; MySQL's database's tables (`db.*`).
    Database(String),
    /// PostgreSQL's schema.
    Schema(String),
    /// Every table now in a schema (PostgreSQL's `ALL TABLES IN SCHEMA`).
    AllTables(String),
    Table(TableName),
    /// An engine's own kind of object — RabbitMQ's vhost, Redis's key
    /// pattern, Neo4j's graph: its kind as the engine says it, and its name.
    Named {
        kind: String,
        name: String,
    },
}

impl GrantTarget {
    pub fn title(&self) -> String {
        match self {
            GrantTarget::Server => "Server (*.*)".into(),
            GrantTarget::Database(name) => format!("Database {name}"),
            GrantTarget::Schema(name) => format!("Schema {name}"),
            GrantTarget::AllTables(name) => format!("All tables in {name}"),
            GrantTarget::Table(table) => format!(
                "Table {}{}",
                table.schema.as_deref().map(|it| format!("{it}.")).unwrap_or_default(),
                table.name
            ),
            GrantTarget::Named { kind, name } => format!("{kind} {name}"),
        }
    }
}

/// What a user may do on one object.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DatabaseGrant {
    /// server, database, schema, table, role, owner
    pub kind: String,
    /// The object as the engine names it: `shop`, `public.orders`, `*.*`.
    pub object: String,
    pub privileges: Vec<String>,
    pub grantable: bool,
    /// What a REVOKE of it names, when the engine said it exactly.
    pub target: Option<GrantTarget>,
}

impl DatabaseGrant {
    pub fn id(&self) -> String {
        format!("{} {}", self.kind, self.object)
    }

    /// What a REVOKE of it is on: the engine's own words when it said them,
    /// else read from its kind and object (Swift's `GrantTargets.target`).
    pub fn revoke_target(&self, dialect: UserDialect) -> Option<GrantTarget> {
        if let Some(target) = &self.target {
            return Some(target.clone());
        }
        match self.kind.as_str() {
            "server" => dialect.is_mysql().then_some(GrantTarget::Server),
            "database" => Some(GrantTarget::Database(if dialect.is_mysql() {
                // `shop.*` — Swift's `dropLast(2)`, by character.
                let mut name = self.object.clone();
                name.pop();
                name.pop();
                name
            } else {
                self.object.clone()
            })),
            "schema" => Some(GrantTarget::Schema(self.object.clone())),
            _ => None,
        }
    }
}

/// A new user, as the Create sheet fills it in. The password is in memory
/// only, until the statement that carries it is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewUser {
    pub name: String,
    /// MySQL's account host; `%` when empty.
    pub host: String,
    pub password: String,
    /// PostgreSQL: a role that can log in (a user) or not (a group role).
    pub login: bool,
    pub superuser: bool,
    pub create_databases: bool,
    pub create_roles: bool,
    /// PostgreSQL's VALID UNTIL, `yyyy-MM-dd`; empty: forever.
    pub valid_until: String,
}

impl Default for NewUser {
    fn default() -> NewUser {
        NewUser {
            name: String::new(),
            host: "%".into(),
            password: String::new(),
            login: true,
            superuser: false,
            create_databases: false,
            create_roles: false,
            valid_until: String::new(),
        }
    }
}

// MARK: Statements

/// A statement that changes users, and how it is shown: `shown` has the
/// password replaced, and is all the preview, the confirmation and any error
/// ever say. `sql` lives in memory until it is sent, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserStatement {
    pub sql: String,
    pub shown: String,
}

impl UserStatement {
    pub fn new(sql: impl Into<String>) -> UserStatement {
        let sql = sql.into();
        UserStatement { shown: sql.clone(), sql }
    }

    pub fn masked(sql: impl Into<String>, shown: impl Into<String>) -> UserStatement {
        UserStatement { sql: sql.into(), shown: shown.into() }
    }

    /// An error's text with what the mask hides taken out — a server that
    /// quotes the statement back never shows the password.
    pub fn scrub(&self, message: &str) -> String {
        if self.sql == self.shown {
            return message.into();
        }
        // What differs between the two is the secret's literal; by
        // character, as Swift's strings count.
        let sql: Vec<char> = self.sql.chars().collect();
        let shown: Vec<char> = self.shown.chars().collect();
        let common = sql.iter().zip(&shown).take_while(|(a, b)| a == b).count();
        let tail = sql.iter().rev().zip(shown.iter().rev()).take_while(|(a, b)| a == b).count();
        let end = sql.len() - tail.min(sql.len() - common);
        let secret: String = sql[common..end].iter().collect();
        if secret.is_empty() {
            return message.into();
        }
        let mut scrubbed = message.replace(&secret, "••••");
        // The secret without its quotes, as a server may say it.
        let bare = secret.trim_matches('\'');
        if bare.chars().count() >= 3 {
            scrubbed = scrubbed.replace(bare, "••••");
        }
        scrubbed
    }
}

/// Why a statement wasn't made, in the sheets' words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRefusal(pub String);

impl UserRefusal {
    pub fn new(message: impl Into<String>) -> UserRefusal {
        UserRefusal(message.into())
    }

    pub fn message(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for UserRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UserRefusal {}

/// What a password is shown as.
pub const MASK: &str = "'••••••••'";

/// Swift's `CharacterSet.whitespaces`: the tab and the space separators —
/// not a line's end.
fn is_blank(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

/// Text without the blanks around it (Swift's
/// `trimmingCharacters(in: .whitespaces)`).
pub fn trimmed(text: &str) -> &str {
    text.trim_matches(is_blank)
}

/// A name, checked: something besides blanks, and no NUL.
pub fn check_name(name: &str, what: &str) -> Result<(), UserRefusal> {
    if name.trim_matches(is_blank).is_empty() {
        return Err(UserRefusal(format!("{what}, please.")));
    }
    if name.contains('\0') {
        return Err(UserRefusal(format!("{what} can't hold a NUL character.")));
    }
    Ok(())
}

/// The privileges a target can be granted, each a word the engine knows —
/// nothing typed goes into a GRANT.
pub fn privileges(target: &GrantTarget, dialect: UserDialect) -> Vec<String> {
    let words = |it: &[&str]| it.iter().map(|it| it.to_string()).collect::<Vec<_>>();
    if dialect.is_mysql() {
        let tables = [
            "SELECT",
            "INSERT",
            "UPDATE",
            "DELETE",
            "CREATE",
            "DROP",
            "ALTER",
            "INDEX",
            "REFERENCES",
            "TRIGGER",
            "CREATE VIEW",
            "SHOW VIEW",
        ];
        let mut out = vec!["ALL PRIVILEGES".to_string()];
        match target {
            GrantTarget::Server => {
                out.extend(words(&tables));
                out.extend(words(&[
                    "CREATE USER",
                    "PROCESS",
                    "RELOAD",
                    "SHOW DATABASES",
                    "REPLICATION CLIENT",
                    "REPLICATION SLAVE",
                    "EXECUTE",
                    "CREATE ROUTINE",
                    "ALTER ROUTINE",
                    "EVENT",
                    "LOCK TABLES",
                    "CREATE TEMPORARY TABLES",
                ]));
            }
            GrantTarget::Database(_) => {
                out.extend(words(&tables));
                out.extend(words(&[
                    "EXECUTE",
                    "CREATE ROUTINE",
                    "ALTER ROUTINE",
                    "EVENT",
                    "LOCK TABLES",
                    "CREATE TEMPORARY TABLES",
                ]));
            }
            GrantTarget::Table(_) => out.extend(words(&tables)),
            _ => return Vec::new(),
        }
        return out;
    }
    let redshift = dialect == UserDialect::Redshift;
    match target {
        GrantTarget::Server | GrantTarget::Named { .. } => Vec::new(),
        GrantTarget::Database(_) if redshift => words(&["ALL", "CREATE", "TEMPORARY"]),
        GrantTarget::Database(_) => words(&["ALL", "CONNECT", "CREATE", "TEMPORARY"]),
        GrantTarget::Schema(_) => words(&["ALL", "USAGE", "CREATE"]),
        GrantTarget::Table(_) | GrantTarget::AllTables(_) if redshift => {
            words(&["ALL", "SELECT", "INSERT", "UPDATE", "DELETE", "REFERENCES"])
        }
        GrantTarget::Table(_) | GrantTarget::AllTables(_) => words(&[
            "ALL",
            "SELECT",
            "INSERT",
            "UPDATE",
            "DELETE",
            "TRUNCATE",
            "REFERENCES",
            "TRIGGER",
        ]),
    }
}

/// The targets an engine grants on.
pub fn target_kinds(dialect: UserDialect) -> Vec<&'static str> {
    if dialect.is_mysql() {
        vec!["Server", "Database", "Table"]
    } else {
        vec!["Database", "Schema", "All tables in schema", "Table"]
    }
}

/// A user as a statement names it: `"name"`, or MySQL's `'name'@'host'`
/// (MariaDB's role: its name alone).
pub fn account(user: &DatabaseUser, dialect: UserDialect) -> String {
    let sql = dialect.sql();
    if dialect.is_mysql() {
        if dialect == UserDialect::Mariadb && user.is_role {
            return sql.identifier(&user.name);
        }
        return format!(
            "{}@{}",
            sql.literal(&user.name),
            sql.literal(user.host.as_deref().unwrap_or("%"))
        );
    }
    sql.identifier(&user.name)
}

fn target(target: &GrantTarget, dialect: UserDialect) -> Result<String, UserRefusal> {
    let sql = dialect.sql();
    match (target, dialect.is_mysql()) {
        (GrantTarget::Server, true) => Ok("*.*".into()),
        (GrantTarget::Database(name), true) => {
            check_name(name, "A database")?;
            Ok(format!("{}.*", sql.identifier(name)))
        }
        (GrantTarget::Table(table), true) => {
            check_name(&table.name, "A table")?;
            Ok(sql.qualified(table))
        }
        (GrantTarget::Database(name), false) => {
            check_name(name, "A database")?;
            Ok(format!("DATABASE {}", sql.identifier(name)))
        }
        (GrantTarget::Schema(name), false) => {
            check_name(name, "A schema")?;
            Ok(format!("SCHEMA {}", sql.identifier(name)))
        }
        (GrantTarget::AllTables(name), false) => {
            check_name(name, "A schema")?;
            Ok(format!("ALL TABLES IN SCHEMA {}", sql.identifier(name)))
        }
        (GrantTarget::Table(table), false) => {
            check_name(&table.name, "A table")?;
            Ok(format!("TABLE {}", sql.qualified(table)))
        }
        _ => Err(UserRefusal(format!(
            "{} isn't something {} grants on.",
            target.title(),
            if dialect.is_mysql() { "MySQL" } else { "PostgreSQL" }
        ))),
    }
}

/// CREATE ROLE … LOGIN PASSWORD, CREATE USER … IDENTIFIED BY. `salt` is the
/// tests' (random otherwise).
pub fn create(
    user: &NewUser,
    dialect: UserDialect,
    salt: Option<&[u8]>,
) -> Result<Vec<UserStatement>, UserRefusal> {
    check_name(&user.name, "A name")?;
    let sql = dialect.sql();
    if dialect.is_mysql() {
        let host = if user.host.is_empty() { "%" } else { &user.host };
        let account = format!("{}@{}", sql.literal(&user.name), sql.literal(host));
        if user.password.is_empty() {
            return Err(UserRefusal::new("A password, please."));
        }
        let statement = format!("CREATE USER {account} IDENTIFIED BY ");
        return Ok(vec![UserStatement::masked(
            format!("{statement}{}", sql.literal(&user.password)),
            format!("{statement}{MASK}"),
        )]);
    }
    let mut options: Vec<String> = Vec::new();
    if dialect == UserDialect::Redshift {
        // Redshift: CREATE USER … PASSWORD; a user without a password can't sign in.
        if user.password.is_empty() {
            return Err(UserRefusal::new("A password, please."));
        }
        if user.superuser {
            options.push("CREATEUSER".into());
        }
        if user.create_databases {
            options.push("CREATEDB".into());
        }
        if let Some(until) = valid_until(&user.valid_until)? {
            options.push(format!("VALID UNTIL {}", sql.literal(&until)));
        }
        let head = format!("CREATE USER {} PASSWORD ", sql.identifier(&user.name));
        let tail =
            if options.is_empty() { String::new() } else { format!(" {}", options.join(" ")) };
        return Ok(vec![UserStatement::masked(
            format!("{head}{}{tail}", sql.literal(&redshift_md5(&user.password, &user.name))),
            format!("{head}{MASK}{tail}"),
        )]);
    }
    options.push(if user.login { "LOGIN" } else { "NOLOGIN" }.into());
    if user.superuser {
        options.push("SUPERUSER".into());
    }
    if user.create_databases {
        options.push("CREATEDB".into());
    }
    if user.create_roles {
        options.push("CREATEROLE".into());
    }
    if let Some(until) = valid_until(&user.valid_until)? {
        options.push(format!("VALID UNTIL {}", sql.literal(&until)));
    }
    let head = format!("CREATE ROLE {} WITH {}", sql.identifier(&user.name), options.join(" "));
    if user.password.is_empty() {
        if user.login {
            return Err(UserRefusal::new("A password, please — or a role that doesn't log in."));
        }
        return Ok(vec![UserStatement::new(head)]);
    }
    let verifier = scram_verifier(&user.password, salt, 4096);
    Ok(vec![UserStatement::masked(
        format!("{head} PASSWORD {}", sql.literal(&verifier)),
        format!("{head} PASSWORD {MASK}"),
    )])
}

/// ALTER ROLE … PASSWORD, ALTER USER … IDENTIFIED BY.
pub fn password(
    user: &DatabaseUser,
    password: &str,
    dialect: UserDialect,
    salt: Option<&[u8]>,
) -> Result<UserStatement, UserRefusal> {
    check_name(&user.name, "A name")?;
    if password.is_empty() {
        return Err(UserRefusal::new("A password, please."));
    }
    let sql = dialect.sql();
    let (head, secret) = match dialect {
        UserDialect::Mysql | UserDialect::Mariadb => {
            (format!("ALTER USER {} IDENTIFIED BY ", account(user, dialect)), password.to_string())
        }
        UserDialect::Redshift => (
            format!("ALTER USER {} PASSWORD ", sql.identifier(&user.name)),
            redshift_md5(password, &user.name),
        ),
        UserDialect::Postgres => (
            format!("ALTER ROLE {} PASSWORD ", sql.identifier(&user.name)),
            scram_verifier(password, salt, 4096),
        ),
    };
    Ok(UserStatement::masked(format!("{head}{}", sql.literal(&secret)), format!("{head}{MASK}")))
}

pub fn grant(
    privileges: &[String],
    on: &GrantTarget,
    to: &DatabaseUser,
    dialect: UserDialect,
    grant_option: bool,
) -> Result<UserStatement, UserRefusal> {
    let words = checked(privileges, on, dialect)?;
    let on = target(on, dialect)?;
    Ok(UserStatement::new(format!(
        "GRANT {words} ON {on} TO {}{}",
        account(to, dialect),
        if grant_option { " WITH GRANT OPTION" } else { "" }
    )))
}

pub fn revoke(
    privileges: &[String],
    on: &GrantTarget,
    from: &DatabaseUser,
    dialect: UserDialect,
) -> Result<UserStatement, UserRefusal> {
    let words = checked(privileges, on, dialect)?;
    let on = target(on, dialect)?;
    Ok(UserStatement::new(format!("REVOKE {words} ON {on} FROM {}", account(from, dialect))))
}

/// A role's membership: GRANT role TO user (Redshift: a group's ADD USER).
pub fn grant_role(
    role: &DatabaseUser,
    to: &DatabaseUser,
    dialect: UserDialect,
) -> Result<UserStatement, UserRefusal> {
    check_name(&role.name, "A role")?;
    let sql = dialect.sql();
    if dialect == UserDialect::Redshift {
        return Ok(UserStatement::new(format!(
            "ALTER GROUP {} ADD USER {}",
            sql.identifier(&role.name),
            sql.identifier(&to.name)
        )));
    }
    Ok(UserStatement::new(format!("GRANT {} TO {}", account(role, dialect), account(to, dialect))))
}

pub fn revoke_role(
    role: &DatabaseUser,
    from: &DatabaseUser,
    dialect: UserDialect,
) -> Result<UserStatement, UserRefusal> {
    check_name(&role.name, "A role")?;
    let sql = dialect.sql();
    if dialect == UserDialect::Redshift {
        return Ok(UserStatement::new(format!(
            "ALTER GROUP {} DROP USER {}",
            sql.identifier(&role.name),
            sql.identifier(&from.name)
        )));
    }
    Ok(UserStatement::new(format!(
        "REVOKE {} FROM {}",
        account(role, dialect),
        account(from, dialect)
    )))
}

/// DROP ROLE, DROP USER (a MariaDB role: DROP ROLE).
pub fn drop(user: &DatabaseUser, dialect: UserDialect) -> Result<UserStatement, UserRefusal> {
    check_name(&user.name, "A name")?;
    let account = account(user, dialect);
    Ok(UserStatement::new(match dialect {
        UserDialect::Postgres => format!("DROP ROLE {account}"),
        UserDialect::Redshift if user.is_role => format!("DROP GROUP {account}"),
        UserDialect::Redshift => format!("DROP USER {account}"),
        _ if user.is_role => format!("DROP ROLE {account}"),
        _ => format!("DROP USER {account}"),
    }))
}

fn checked(
    privileges: &[String],
    on: &GrantTarget,
    dialect: UserDialect,
) -> Result<String, UserRefusal> {
    let allowed = self::privileges(on, dialect);
    if privileges.is_empty() {
        return Err(UserRefusal::new("Pick a privilege."));
    }
    if let Some(privilege) = privileges.iter().find(|it| !allowed.contains(it)) {
        return Err(UserRefusal(format!(
            "{privilege} isn't a privilege on {}.",
            on.title().to_lowercase()
        )));
    }
    // ALL alone: beside it the others say nothing more.
    if let Some(all) = privileges.iter().find(|it| it.starts_with("ALL")) {
        return Ok(all.clone());
    }
    Ok(privileges.join(", "))
}

/// `yyyy-MM-dd`, checked to be a date; `None` when empty. Stricter than
/// Swift's `DateFormatter`, which takes any separator and any script's
/// digits: here ASCII digits, dashes, a day the month has.
pub fn valid_until(text: &str) -> Result<Option<String>, UserRefusal> {
    let trimmed = text.trim_matches(is_blank);
    if trimmed.is_empty() {
        return Ok(None);
    }
    let refusal = || UserRefusal::new("Valid until is a date: 2027-01-31.");
    let parts: Vec<&str> = trimmed.split('-').collect();
    let [year, month, day] = parts.as_slice() else { return Err(refusal()) };
    let number = |it: &str| -> Option<u64> {
        (!it.is_empty() && it.bytes().all(|b| b.is_ascii_digit()))
            .then(|| it.trim_start_matches('0'))
            .and_then(|it| if it.is_empty() { Some(0) } else { it.parse().ok() })
    };
    let (Some(year), Some(month), Some(day)) = (number(year), number(month), number(day)) else {
        return Err(refusal());
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(refusal()),
    };
    if year == 0 || day == 0 || day > days {
        return Err(refusal());
    }
    Ok(Some(trimmed.to_string()))
}

// MARK: Passwords, never in the clear

/// PostgreSQL's stored form of a password (RFC 5803, as `\password` makes
/// it): `SCRAM-SHA-256$4096:<salt>$<StoredKey>:<ServerKey>`. No salt: 16
/// random bytes.
pub fn scram_verifier(password: &str, salt: Option<&[u8]>, iterations: u32) -> String {
    let salt = match salt {
        Some(salt) => salt.to_vec(),
        None => {
            let mut bytes = [0u8; 16];
            getrandom::fill(&mut bytes).expect("the system's random bytes");
            bytes.to_vec()
        }
    };
    let prepared = sasl_prep(password);
    let mut salted = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(prepared.as_bytes(), &salt, iterations, &mut salted);
    let hmac = |data: &[u8]| {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&salted)
            .expect("HMAC takes a key of any length");
        mac.update(data);
        mac.finalize().into_bytes().to_vec()
    };
    let client_key = hmac(b"Client Key");
    let stored_key = Sha256::digest(&client_key);
    let server_key = hmac(b"Server Key");
    format!(
        "SCRAM-SHA-256${iterations}:{}${}:{}",
        base64_encode(&salt),
        base64_encode(&stored_key),
        base64_encode(&server_key)
    )
}

/// Redshift's: `md5` and the MD5 of the password then the user's name.
pub fn redshift_md5(password: &str, user: &str) -> String {
    let digest = Md5::digest(format!("{password}{user}").as_bytes());
    let mut out = String::from("md5");
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

// MARK: The sheets

/// Change Password…, Grant…, Grant Role…, Drop….
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UserAction {
    Password,
    Grant,
    GrantRole,
    Drop,
}

/// What a field is filled with when the sheet opens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrantFill {
    Empty,
    /// The connection's database (vhost).
    Database,
    /// The console's schema, else `public`.
    Schema,
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GrantField {
    pub title: String,
    pub fill: GrantFill,
}

impl GrantField {
    pub fn new(title: &str, fill: GrantFill) -> GrantField {
        GrantField { title: title.into(), fill }
    }
}

/// A Grant sheet's kind of target, and the fields it is named by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GrantKind {
    pub title: String,
    pub fields: Vec<GrantField>,
}

impl GrantKind {
    pub fn new(title: &str, fields: Vec<GrantField>) -> GrantKind {
        GrantKind { title: title.into(), fields }
    }
}

/// What the Users page's sheets show for a kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserForm {
    /// What names an account besides its name (`NewUser::host`), as the
    /// Create sheet asks for it; `None`: nothing.
    pub account: Option<String>,
    /// What that field holds when the sheet opens; `None`: `NewUser`'s own.
    pub account_fill: Option<String>,
    /// PostgreSQL's "Logs in" (a group role doesn't).
    pub login: bool,
    /// The superuser toggle's words; `None`: none.
    pub superuser: Option<String>,
    pub create_databases: bool,
    pub create_roles: bool,
    pub valid_until: bool,
    /// Under the password fields: where it goes, and that it isn't kept.
    pub password_note: String,
    pub grant_kinds: Vec<GrantKind>,
    pub grant_option: bool,
    /// Under a user's grants.
    pub grants_note: Option<String>,
    /// When a user has none listed.
    pub no_grants: String,
    /// What a user is called in the sheets' titles.
    pub noun: String,
    /// A SQL engine's statements made by a maker of its own: listed with `;`.
    pub sql: bool,
}

impl Default for UserForm {
    fn default() -> UserForm {
        UserForm {
            account: None,
            account_fill: None,
            login: false,
            superuser: Some("Superuser".into()),
            create_databases: false,
            create_roles: false,
            valid_until: false,
            password_note: "The password is sent once, over this connection, and never kept here."
                .into(),
            grant_kinds: Vec::new(),
            grant_option: false,
            grants_note: None,
            no_grants: "None of its own.".into(),
            noun: "User".into(),
            sql: false,
        }
    }
}

/// How a kind's user changes are made, and what the Users page's sheets ask
/// for them (Swift's `UserStatementMaking`). The SQL engines' is
/// `SqlUserStatements`; a kind whose words aren't SQL's makes its own.
pub trait UserStatementMaking: Send + Sync {
    /// What the sheets show and offer.
    fn form(&self) -> UserForm;
    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal>;
    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal>;
    /// Whether Change Password…, Grant… and Grant Role… are offered.
    fn offers(&self, action: UserAction, user: &DatabaseUser) -> bool;
    /// The target a Grant sheet's kind and its fields name.
    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget;
    fn privileges(&self, target: &GrantTarget) -> Vec<String>;
    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        grant_option: bool,
    ) -> Result<UserStatement, UserRefusal>;
    /// The statement that takes a listed grant back, when the engine can name it.
    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement>;
    /// Who may be granted to a user as a role.
    fn role_candidates(&self, user: &DatabaseUser, users: &[DatabaseUser]) -> Vec<DatabaseUser>;
    fn grant_role(
        &self,
        role: &DatabaseUser,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal>;
    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal>;
}

/// A driver whose engine has users and roles to list and change (Swift's
/// `DatabaseUserManagement`). Reached through
/// [`crate::driver::Driver::user_management`].
pub trait UserManagement: Send + Sync {
    /// Every user and role; unavailable where this user may not read them.
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>>;

    /// A user's privileges, as far as the engine says.
    fn grants<'a>(&'a self, user: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>>;

    /// Statements its [`UserManagement::statements`] made, sent once, in
    /// order, nothing kept — not in a history, not in a log; a failure said
    /// with the password scrubbed ([`UserStatement::scrub`]). Refused on a
    /// read-only connection ([`crate::result::DatabaseError::ReadOnly`]).
    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()>;

    /// How its statements are made and what the sheets ask.
    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>>;
}

/// The SQL engines' user statements — this module's, in their dialect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlUserStatements {
    pub dialect: UserDialect,
}

impl UserStatementMaking for SqlUserStatements {
    fn form(&self) -> UserForm {
        let mysql = self.dialect.is_mysql();
        let postgres = self.dialect == UserDialect::Postgres;
        let kinds = if mysql {
            vec![
                GrantKind::new("Server", vec![]),
                GrantKind::new("Database", vec![GrantField::new("Database", GrantFill::Database)]),
                GrantKind::new(
                    "Table",
                    vec![
                        GrantField::new("Database", GrantFill::Database),
                        GrantField::new("Table", GrantFill::Empty),
                    ],
                ),
            ]
        } else {
            vec![
                GrantKind::new("Database", vec![GrantField::new("Database", GrantFill::Database)]),
                GrantKind::new("Schema", vec![GrantField::new("Schema", GrantFill::Schema)]),
                GrantKind::new(
                    "All tables in schema",
                    vec![GrantField::new("Schema", GrantFill::Schema)],
                ),
                GrantKind::new(
                    "Table",
                    vec![
                        GrantField::new("Schema", GrantFill::Schema),
                        GrantField::new("Table", GrantFill::Empty),
                    ],
                ),
            ]
        };
        let password_note = match self.dialect {
            UserDialect::Postgres => {
                "The password is sent as its SCRAM-SHA-256 verifier — never in the clear, and never kept here."
            }
            UserDialect::Redshift => "The password is sent as its md5 form, and never kept here.",
            _ => "The password is sent once, over this connection, and never kept here.",
        };
        UserForm {
            account: mysql.then(|| "Host (% is any)".into()),
            login: postgres,
            superuser: (!mysql).then(|| "Superuser".into()),
            create_databases: !mysql,
            create_roles: postgres,
            valid_until: !mysql,
            password_note: password_note.into(),
            grant_kinds: kinds,
            grant_option: true,
            grants_note: postgres
                .then(|| "Tables and schemas of this database; databases of the server.".into()),
            no_grants: "None of its own — it may still have what PUBLIC is granted, or its roles'."
                .into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        create(user, self.dialect, None)
    }

    fn password(&self, user: &DatabaseUser, to: &str) -> Result<UserStatement, UserRefusal> {
        password(user, to, self.dialect, None)
    }

    fn offers(&self, action: UserAction, user: &DatabaseUser) -> bool {
        action != UserAction::Password || !user.is_role || !self.dialect.is_mysql()
    }

    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget {
        let field = |at: usize| fields.get(at).cloned().unwrap_or_default();
        match kind.title.as_str() {
            "Server" => GrantTarget::Server,
            "Schema" => GrantTarget::Schema(field(0)),
            "All tables in schema" => GrantTarget::AllTables(field(0)),
            "Table" => GrantTarget::Table(TableName { schema: Some(field(0)), name: field(1) }),
            _ => GrantTarget::Database(field(0)),
        }
    }

    fn privileges(&self, target: &GrantTarget) -> Vec<String> {
        privileges(target, self.dialect)
    }

    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        grant(privileges, target, user, self.dialect, grant_option)
    }

    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        if grant.kind == "role" {
            let mut parts = grant.object.splitn(2, '@');
            let name = parts.next().unwrap_or(&grant.object).to_string();
            let host = parts.next().filter(|_| self.dialect == UserDialect::Mysql);
            let mut role = DatabaseUser::new(name);
            role.host = host.map(str::to_string);
            role.is_role = true;
            return revoke_role(&role, user, self.dialect).ok();
        }
        let target = grant.revoke_target(self.dialect)?;
        let allowed = privileges(&target, self.dialect);
        let chosen: Vec<String> =
            grant.privileges.iter().filter(|it| allowed.contains(it)).cloned().collect();
        if chosen.is_empty() {
            return None;
        }
        revoke(&chosen, &target, user, self.dialect).ok()
    }

    /// Roles first; PostgreSQL grants any role, MySQL 8 any account.
    fn role_candidates(&self, user: &DatabaseUser, users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        let others: Vec<&DatabaseUser> = users
            .iter()
            .filter(|it| it.id() != user.id() && !user.member_of.contains(&it.display()))
            .collect();
        let mut out: Vec<DatabaseUser> =
            others.iter().filter(|it| it.is_role).map(|it| (*it).clone()).collect();
        if !matches!(self.dialect, UserDialect::Mariadb | UserDialect::Redshift) {
            out.extend(others.iter().filter(|it| !it.is_role).map(|it| (*it).clone()));
        }
        out
    }

    fn grant_role(
        &self,
        role: &DatabaseUser,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        grant_role(role, user, self.dialect)
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        drop(user, self.dialect)
    }
}

// MARK: Requests

/// A user change that is an HTTP request — RabbitMQ's management API,
/// InfluxDB 2's — as the preview shows it and the driver reads it back:
/// `METHOD /api/path {json}`; `NEW` before it, only where nothing is there
/// yet (a new user never replaces one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRequest {
    pub only_new: bool,
    pub method: String,
    pub path: String,
    pub body: Option<String>,
}

impl UserRequest {
    pub fn parse(text: &str) -> Option<UserRequest> {
        let (only_new, rest) = match text.strip_prefix("NEW ") {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        // Swift's `split(separator: " ", maxSplits: 2)`, empty parts left out:
        // the third part is everything after the space that ends the second.
        let mut parts: Vec<String> = Vec::new();
        let mut rest = rest;
        while !rest.is_empty() {
            if parts.len() == 2 {
                parts.push(rest.to_string());
                break;
            }
            let Some(end) = rest.find(' ') else {
                parts.push(rest.to_string());
                break;
            };
            if end > 0 {
                parts.push(rest[..end].to_string());
            }
            rest = &rest[end + 1..];
            if parts.len() < 2 {
                rest = rest.trim_start_matches(' ');
            }
        }
        if parts.len() < 2
            || !["GET", "PUT", "POST", "PATCH", "DELETE"].contains(&parts[0].as_str())
            || !parts[1].starts_with("/api/")
        {
            return None;
        }
        Some(UserRequest {
            only_new,
            method: parts[0].clone(),
            path: parts[1].clone(),
            body: parts.get(2).cloned(),
        })
    }

    /// A JSON body, keys sorted.
    pub fn json(object: &[(&str, &str)]) -> String {
        let map: serde_json::Map<String, serde_json::Value> = object
            .iter()
            .map(|(key, value)| (key.to_string(), serde_json::Value::String(value.to_string())))
            .collect();
        crate::json::serialization_compact(&serde_json::Value::Object(map))
    }
}

/// A JSON array of strings as a catalog answers it (PostgreSQL's
/// `array_to_json`); anything else, none.
pub fn json_strings(text: &str) -> Vec<String> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(serde_json::Value::Array(items)) => {
            let strings: Option<Vec<String>> =
                items.into_iter().map(|it| it.as_str().map(str::to_string)).collect();
            strings.unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// The users' shapes as JSON, as the shared answers record them
/// (`Tests/Answers/database/users-*`), and what an engine's own maker is
/// asked there (Swift's `DatabaseUsersEnginesAnswerTests`): one place for
/// every driver crate's test.
pub mod shape {
    use serde_json::{Value, json};

    use super::*;

    pub fn statement(statement: &UserStatement) -> Value {
        json!({"sql": statement.sql, "shown": statement.shown})
    }

    pub fn made<T>(made: Result<T, UserRefusal>, shape: impl Fn(&T) -> Value) -> Value {
        match made {
            Ok(it) => shape(&it),
            Err(why) => json!({"refused": why.message()}),
        }
    }

    pub fn target(target: &GrantTarget) -> Value {
        match target {
            GrantTarget::Server => json!(["server"]),
            GrantTarget::Database(name) => json!(["database", name]),
            GrantTarget::Schema(name) => json!(["schema", name]),
            GrantTarget::AllTables(name) => json!(["all-tables", name]),
            GrantTarget::Table(table) => json!(["table", table.schema, table.name]),
            GrantTarget::Named { kind, name } => json!(["named", kind, name]),
        }
    }

    /// A user as the catalogs' answers write it.
    pub fn user(user: &DatabaseUser) -> Value {
        json!({
            "name": user.name, "host": user.host, "role": user.is_role, "login": user.can_login,
            "superuser": user.superuser, "attributes": user.attributes,
            "valid-until": user.valid_until, "limit": user.connection_limit,
            "member-of": user.member_of,
        })
    }

    /// A grant as the catalogs' answers write it; no target as null.
    pub fn grant(grant: &DatabaseGrant) -> Value {
        json!({
            "kind": grant.kind, "object": grant.object, "privileges": grant.privileges,
            "grantable": grant.grantable,
            "target": grant.target.as_ref().map_or(Value::Null, target),
        })
    }

    pub fn form(form: &UserForm) -> Value {
        json!({
            "account": form.account, "account-fill": form.account_fill, "login": form.login,
            "superuser": form.superuser, "create-databases": form.create_databases,
            "create-roles": form.create_roles, "valid-until": form.valid_until,
            "password-note": form.password_note,
            "grant-kinds": form.grant_kinds.iter().map(|kind| json!({
                "title": kind.title,
                "fields": kind.fields.iter().map(|field| match &field.fill {
                    GrantFill::Empty => json!([field.title, "empty"]),
                    GrantFill::Database => json!([field.title, "database"]),
                    GrantFill::Schema => json!([field.title, "schema"]),
                    GrantFill::Text(text) => json!([field.title, "text", text]),
                }).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "grant-option": form.grant_option, "grants-note": form.grants_note,
            "no-grants": form.no_grants, "noun": form.noun, "sql": form.sql,
        })
    }

    /// The attribute words ClickHouse and Oracle mark users with — their
    /// crates' `CONFIG_USER`, `LDAP_USER`, `MAINTAINED`.
    const CONFIG_USER: &str = "from users.xml — SQL can't change it, its config file does";
    const LDAP_USER: &str = "from LDAP — changed there, not here";
    const MAINTAINED: &str = "Oracle's own";

    pub const PEOPLE: [&str; 9] =
        ["ann", "mixed Case", "role", "config", "ldap", "oracles", "quoted", "blank", "member"];

    pub fn person(name: &str) -> DatabaseUser {
        let mut user = DatabaseUser::new(match name {
            "role" => "readers",
            "config" => "default",
            "ldap" => "ldapper",
            "oracles" => "DBA",
            "quoted" => "we\"ird",
            "blank" => " ",
            "member" => "ann",
            other => other,
        });
        match name {
            "role" | "oracles" => {
                user.is_role = true;
                user.can_login = false;
            }
            _ => {}
        }
        match name {
            "config" => user.attributes = vec![CONFIG_USER.into()],
            "ldap" => user.attributes = vec![LDAP_USER.into()],
            "oracles" => user.attributes = vec![MAINTAINED.into()],
            "member" => user.member_of = vec!["readers".into()],
            _ => {}
        }
        user
    }

    pub fn targets() -> Vec<(&'static str, GrantTarget)> {
        let table = |schema: &str, name: &str| {
            GrantTarget::Table(TableName { schema: Some(schema.into()), name: name.into() })
        };
        vec![
            ("server", GrantTarget::Server),
            ("database", GrantTarget::Database("shop".into())),
            ("table", table("shop", "orders")),
            ("bare-table", table(" ", "orders")),
            ("odd-table", table("app user", "my`t\"")),
            ("schema", GrantTarget::Schema("public".into())),
            ("empty-database", GrantTarget::Database(String::new())),
        ]
    }

    pub fn new_user(name: &str) -> NewUser {
        let with = |name: &str, password: &str| NewUser {
            name: name.into(),
            password: password.into(),
            ..NewUser::default()
        };
        match name {
            "plain" => with("ann", "s3cret'"),
            "mixed" => with(" Ann_1$# ", "p\\w"),
            "no-password" => with("ann", ""),
            "role" => NewUser { login: false, ..with("readers", "") },
            "role-password" => NewUser { login: false, ..with("readers", "x") },
            "dated" => NewUser { valid_until: "2027-01-31".into(), ..with("ann", "x") },
            "bad-date" => NewUser { valid_until: "2027-02-30".into(), ..with("ann", "x") },
            "quoted" => with("a\"b", "x"),
            "quoted-password" => with("ann", "x\"y"),
            "blank" => with("  ", "x"),
            "unicode" => with("Ünal", "ü"),
            "digit" => with("1st", "x"),
            other => panic!("no new user {other}"),
        }
    }

    pub fn grants() -> Vec<DatabaseGrant> {
        let grant = |kind: &str, object: &str, privileges: &[&str], target: Option<GrantTarget>| {
            DatabaseGrant {
                kind: kind.into(),
                object: object.into(),
                privileges: privileges.iter().map(|it| it.to_string()).collect(),
                grantable: false,
                target,
            }
        };
        let table = |schema: Option<&str>, name: &str| {
            Some(GrantTarget::Table(TableName {
                schema: schema.map(str::to_string),
                name: name.into(),
            }))
        };
        vec![
            grant("role", "readers", &["MEMBER"], None),
            grant("role", "we\"ird", &["MEMBER"], None),
            grant("system", "CREATE SESSION", &["CREATE SESSION"], None),
            grant("system", "drop; x", &[], None),
            grant(
                "table",
                "SHOP.ORDERS",
                &["SELECT", "UPDATE", "odd()"],
                table(Some("SHOP"), "ORDERS"),
            ),
            grant("table", "ORDERS", &["SELECT"], table(None, "ORDERS")),
            grant(
                "table",
                "shop.orders",
                &["SELECT", "ALTER UPDATE", "revoked INSERT", "SELECT(a)", "dictGet"],
                table(Some("shop"), "orders"),
            ),
            grant("database", "shop", &["SHOW"], Some(GrantTarget::Database("shop".into()))),
            grant("server", "*.*", &["ALL"], Some(GrantTarget::Server)),
            grant("table", "x", &["SELECT"], None),
            grant("table", "shop.orders", &["revoked SELECT"], table(Some("shop"), "orders")),
        ]
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a string")
    }

    /// What an engine's maker answers to one of the shared asks; `None` for
    /// an ask of the engine's own, which its test answers.
    pub fn answer(
        maker: &dyn UserStatementMaking,
        input: &Value,
        create: &dyn Fn(&NewUser) -> Result<Vec<UserStatement>, UserRefusal>,
        password: &dyn Fn(&DatabaseUser, &str) -> Result<UserStatement, UserRefusal>,
    ) -> Option<Value> {
        let get = |key: &str| input.get(key);
        if let Some(name) = get("create") {
            return Some(made(create(&new_user(text(name))), |it| {
                json!(it.iter().map(statement).collect::<Vec<_>>())
            }));
        }
        if let Some(name) = get("password") {
            return Some(made(password(&person(text(name)), text(&input["to"])), statement));
        }
        if let Some(name) = get("drop") {
            return Some(made(maker.drop(&person(text(name))), statement));
        }
        if let Some(name) = get("grant-role") {
            return Some(made(maker.grant_role(&person("role"), &person(text(name))), statement));
        }
        if let Some(name) = get("role-of") {
            return Some(made(maker.grant_role(&person(text(name)), &person("ann")), statement));
        }
        if let Some(action) = get("offers") {
            let action = match text(action) {
                "password" => UserAction::Password,
                "grant" => UserAction::Grant,
                "grant-role" => UserAction::GrantRole,
                _ => UserAction::Drop,
            };
            return Some(json!(maker.offers(action, &person(text(&input["on"])))));
        }
        if let Some(name) = get("role-candidates") {
            let users: Vec<DatabaseUser> = PEOPLE.iter().map(|it| person(it)).collect();
            let found = maker.role_candidates(&person(text(name)), &users);
            return Some(json!(found.iter().map(DatabaseUser::display).collect::<Vec<_>>()));
        }
        if let Some(index) = get("revoke") {
            let grant = &grants()[index.as_u64()? as usize];
            let made = maker.revoke(grant, &person(text(&input["from"])));
            return Some(made.as_ref().map_or(Value::Null, statement));
        }
        if let Some(title) = get("target") {
            let form = maker.form();
            let kind = form.grant_kinds.iter().find(|it| it.title == text(title))?;
            let fields: Vec<String> =
                input["fields"].as_array()?.iter().map(|it| text(it).to_string()).collect();
            return Some(target(&maker.target(kind, &fields)));
        }
        let on = |name: &str| targets().into_iter().find(|it| it.0 == name).map(|it| it.1);
        if let Some(name) = get("privileges") {
            return Some(json!(maker.privileges(&on(text(name))?)));
        }
        if let Some(index) = get("grant") {
            let on = on(text(&input["on"]))?;
            let all = maker.privileges(&on);
            let privileges: Vec<String> = match index.as_u64()? {
                0 => all.iter().take(1).cloned().collect(),
                1 => all.iter().skip(1).take(2).cloned().collect(),
                2 => vec!["SELECT".into(), "ALL".into()],
                3 => Vec::new(),
                _ => vec!["NOPE".into()],
            };
            let option = input["option"].as_bool()?;
            return Some(made(
                maker.grant(&privileges, &on, &person("mixed Case"), option),
                statement,
            ));
        }
        None
    }
}
