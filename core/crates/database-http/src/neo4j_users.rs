//! Neo4j's users (Swift's `Neo4jUserStatements` and `Neo4jOps.user`): its
//! statements on `system` — CREATE USER … SET ENCRYPTED PASSWORD (its
//! SHA-256 form, so the password is never in the clear on the wire or in the
//! query log), ALTER USER, DROP USER; Enterprise's roles — CREATE ROLE, GRANT
//! ROLE, privileges granted to a role — and REVOKE of a privilege as the
//! server words it. `SHOW USERS`' rows read. Pure.

use overterm_database::console::cypher;
use overterm_database::monitoring::MonitorGap;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantField, GrantFill, GrantKind, GrantTarget, NewUser,
    UserAction, UserForm, UserRefusal, UserStatement, UserStatementMaking, check_name, trimmed,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::neo4j_edit;

pub const DATABASE_PRIVILEGES: [&str; 8] = [
    "ACCESS",
    "START",
    "STOP",
    "INDEX MANAGEMENT",
    "CONSTRAINT MANAGEMENT",
    "NAME MANAGEMENT",
    "TRANSACTION MANAGEMENT",
    "ALL DATABASE PRIVILEGES",
];

pub const GRAPH_PRIVILEGES: [&str; 5] =
    ["TRAVERSE", "READ {*}", "MATCH {*}", "WRITE", "ALL GRAPH PRIVILEGES"];

const MASK: &str = "'••••••••'";

/// The users that couldn't be listed, and the grant that lists them.
pub fn users_unread(error: &str) -> MonitorGap {
    MonitorGap {
        reason: format!("This user may not list users: {error}"),
        fix: Some("GRANT SHOW USER ON DBMS TO <role>  (Enterprise; an admin's)".into()),
    }
}

/// What Community says of a user's grants.
pub const COMMUNITY_GRANTS: &str =
    "Neo4j Community has no roles or privileges: every user may do everything.";

/// `SHOW USERS`' row: Community's has `user` and `passwordChangeRequired`;
/// Enterprise's `roles`, `suspended`, `home`.
pub fn user(row: &Map<String, Value>) -> Option<DatabaseUser> {
    let name = row.get("user")?.as_str()?;
    let roles: Vec<String> = row
        .get("roles")
        .and_then(Value::as_array)
        .map(|it| it.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let mut attributes = Vec::new();
    if row.get("passwordChangeRequired").and_then(Value::as_bool) == Some(true) {
        attributes.push("must change password".to_string());
    }
    if let Some(home) = row.get("home").and_then(Value::as_str) {
        attributes.push(format!("home {home}"));
    }
    let suspended = row.get("suspended").and_then(Value::as_bool) == Some(true);
    if suspended {
        attributes.push("suspended".into());
    }
    let mut user = DatabaseUser::new(name);
    user.can_login = !suspended;
    user.superuser = roles.iter().any(|it| it == "admin");
    user.attributes = attributes;
    user.member_of = roles.into_iter().filter(|it| it != "PUBLIC").collect();
    Some(user)
}

/// A role as `SHOW ROLES` lists it.
pub fn role(name: &str) -> DatabaseUser {
    let mut role = DatabaseUser::new(name);
    role.is_role = true;
    role.can_login = false;
    role.superuser = name == "admin";
    role
}

/// A user's grants: its roles (a user's), then each privilege `SHOW … PRIVILEGES
/// AS COMMANDS` says — a role's own, revocable by its words.
pub fn grants(user: &DatabaseUser, commands: &[String]) -> Vec<DatabaseGrant> {
    let mut grants: Vec<DatabaseGrant> = Vec::new();
    if !user.is_role {
        grants.extend(user.member_of.iter().map(|role| DatabaseGrant {
            kind: "role".into(),
            object: role.clone(),
            privileges: vec!["member".into()],
            grantable: false,
            target: None,
        }));
    }
    grants.extend(commands.iter().map(|command| {
        DatabaseGrant {
            kind: if user.is_role { "privilege" } else { "via a role" }.into(),
            object: command.clone(),
            privileges: Vec::new(),
            grantable: false,
            target: user
                .is_role
                .then(|| GrantTarget::Named { kind: "command".into(), name: command.clone() }),
        }
    }));
    grants
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

/// Neo4j's stored form of a password (version 1): SHA-256 over the salt then
/// the password, hashed again until 1024 times — `1,<hash>,<salt>`. A random
/// salt when none is given.
pub fn encrypted(password: &str, salt: Option<&[u8]>) -> String {
    let mut random = [0u8; 32];
    let salt = match salt {
        Some(salt) => salt,
        None => {
            let _ = getrandom::fill(&mut random);
            &random
        }
    };
    let mut hash = Sha256::new().chain_update(salt).chain_update(password.as_bytes()).finalize();
    for _ in 1..1024 {
        hash = Sha256::digest(hash);
    }
    format!("1,{},{}", hex(&hash), hex(salt))
}

fn refusal(message: &str) -> UserRefusal {
    UserRefusal::new(message)
}

fn checked<'a>(name: &'a str, what: &str) -> Result<&'a str, UserRefusal> {
    check_name(name, what)?;
    Ok(name)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Neo4jUserStatements {
    pub enterprise: bool,
}

impl Neo4jUserStatements {
    /// CREATE USER with the password's encrypted form of `salt` (random when
    /// `None`).
    pub fn create_salted(
        &self,
        user: &NewUser,
        salt: Option<&[u8]>,
    ) -> Result<Vec<UserStatement>, UserRefusal> {
        let name = cypher::name(checked(&user.name, "A name")?);
        if self.enterprise && !user.login {
            return Ok(vec![UserStatement::new(format!("CREATE ROLE {name}"))]);
        }
        if user.password.is_empty() {
            return Err(refusal("A password, please."));
        }
        let head = format!("CREATE USER {name} SET ENCRYPTED PASSWORD ");
        let tail = " CHANGE NOT REQUIRED";
        let mut statements = vec![UserStatement::masked(
            format!("{head}{}{tail}", neo4j_edit::string(&encrypted(&user.password, salt))),
            format!("{head}{MASK}{tail}"),
        )];
        if self.enterprise && user.superuser {
            statements.push(UserStatement::new(format!("GRANT ROLE admin TO {name}")));
        }
        Ok(statements)
    }

    /// ALTER USER with the password's encrypted form of `salt`.
    pub fn password_salted(
        &self,
        user: &DatabaseUser,
        password: &str,
        salt: Option<&[u8]>,
    ) -> Result<UserStatement, UserRefusal> {
        let name = cypher::name(checked(&user.name, "A name")?);
        if password.is_empty() {
            return Err(refusal("A password, please."));
        }
        let head = format!("ALTER USER {name} SET ENCRYPTED PASSWORD ");
        let tail = " CHANGE NOT REQUIRED";
        Ok(UserStatement::masked(
            format!("{head}{}{tail}", neo4j_edit::string(&encrypted(password, salt))),
            format!("{head}{MASK}{tail}"),
        ))
    }
}

impl UserStatementMaking for Neo4jUserStatements {
    fn form(&self) -> UserForm {
        let enterprise = self.enterprise;
        UserForm {
            login: enterprise,
            superuser: enterprise.then(|| "Admin (the admin role)".to_string()),
            password_note: "The password goes as its salted SHA-256 (SET ENCRYPTED PASSWORD), never in the clear, and is never kept here.".into(),
            grant_kinds: if enterprise {
                vec![
                    GrantKind::new(
                        "Database",
                        vec![GrantField::new("Database (* for all)", GrantFill::Database)],
                    ),
                    GrantKind::new(
                        "Graph",
                        vec![GrantField::new("Graph (* for all)", GrantFill::Database)],
                    ),
                ]
            } else {
                Vec::new()
            },
            grants_note: enterprise.then(|| {
                "A user's privileges are its roles': grant to a role, and the role to the user."
                    .to_string()
            }),
            no_grants: if enterprise {
                "No roles, no privileges."
            } else {
                "Community has no roles or privileges."
            }
            .into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        self.create_salted(user, None)
    }

    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal> {
        self.password_salted(user, password, None)
    }

    fn offers(&self, action: UserAction, user: &DatabaseUser) -> bool {
        match action {
            UserAction::Password => !user.is_role,
            UserAction::Grant => self.enterprise && user.is_role,
            UserAction::GrantRole => self.enterprise && !user.is_role,
            UserAction::Drop => true,
        }
    }

    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget {
        GrantTarget::Named {
            kind: if kind.title == "Graph" { "GRAPH" } else { "DATABASE" }.into(),
            name: fields.first().map(|it| trimmed(it).to_string()).unwrap_or_default(),
        }
    }

    fn privileges(&self, target: &GrantTarget) -> Vec<String> {
        let list: &[&str] = match target {
            GrantTarget::Named { kind, .. } if kind == "GRAPH" => &GRAPH_PRIVILEGES,
            _ => &DATABASE_PRIVILEGES,
        };
        list.iter().map(|it| (*it).to_string()).collect()
    }

    /// One GRANT a privilege, on `*` or a named database or graph.
    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        _grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        let GrantTarget::Named { kind, name: raw } = target else {
            return Err(refusal("Neo4j grants on a database or a graph."));
        };
        if privileges.is_empty() {
            return Err(refusal("Pick a privilege."));
        }
        let allowed = self.privileges(target);
        if let Some(privilege) = privileges.iter().find(|it| !allowed.contains(it)) {
            return Err(UserRefusal(format!(
                "{privilege} isn't a privilege on a {}.",
                kind.to_lowercase()
            )));
        }
        let name = checked(raw, &format!("A {}", kind.to_lowercase()))?;
        let on = if name == "*" {
            format!("{kind} *")
        } else {
            format!("{kind} {}", cypher::name(name))
        };
        let role = cypher::name(checked(&user.name, "A name")?);
        Ok(UserStatement::new(
            privileges
                .iter()
                .map(|it| format!("GRANT {it} ON {on} TO {role}"))
                .collect::<Vec<_>>()
                .join(";\n"),
        ))
    }

    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        let name = checked(&user.name, "A name").ok()?;
        if grant.kind == "role" {
            return Some(UserStatement::new(format!(
                "REVOKE ROLE {} FROM {}",
                cypher::name(&grant.object),
                cypher::name(name)
            )));
        }
        // The server's own words, `GRANT … TO role` → `REVOKE GRANT … FROM role`.
        let Some(GrantTarget::Named { kind, name: command }) = &grant.target else { return None };
        if kind != "command" || !user.is_role {
            return None;
        }
        let suffix = format!(" TO {}", cypher::name(name));
        if !(command.starts_with("GRANT ") || command.starts_with("DENY ")) {
            return None;
        }
        let head = command.strip_suffix(&suffix)?;
        Some(UserStatement::new(format!("REVOKE {head} FROM {}", cypher::name(name))))
    }

    fn role_candidates(&self, user: &DatabaseUser, users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        users
            .iter()
            .filter(|it| it.is_role && it.name != "PUBLIC" && !user.member_of.contains(&it.name))
            .cloned()
            .collect()
    }

    fn grant_role(
        &self,
        role: &DatabaseUser,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!(
            "GRANT ROLE {} TO {}",
            cypher::name(checked(&role.name, "A role")?),
            cypher::name(checked(&user.name, "A name")?)
        )))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!(
            "DROP {} {}",
            if user.is_role { "ROLE" } else { "USER" },
            cypher::name(checked(&user.name, "A name")?)
        )))
    }
}
