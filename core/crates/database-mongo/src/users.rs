//! MongoDB's users and roles (Swift's `MongoUserStatements` and `MongoOps`'
//! readers): usersInfo's and rolesInfo's answers read — never a credential,
//! none is asked for —, and the user commands as the console writes them:
//! `createUser`, `updateUser`, `grantRolesToUser`, `revokeRolesFromUser`,
//! `dropUser` (and a role's), in the account's database. A grant is a role:
//! a built-in one on a database, or one of the server's own. The password
//! goes once, inside createUser or updateUser; the server keeps only its
//! SCRAM verifiers. Pure.

use overterm_database::bson::{self, Document, Value};
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantField, GrantFill, GrantKind, GrantTarget, NewUser,
    UserAction, UserForm, UserRefusal, UserStatement, UserStatementMaking, check_name, trimmed,
};

fn string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(it)) => Some(it),
        _ => None,
    }
}

fn items(value: Option<&Value>) -> &[Value] {
    match value {
        Some(Value::Array(items)) => items,
        _ => &[],
    }
}

fn documents(value: Option<&Value>) -> impl Iterator<Item = &Document> {
    items(value).iter().filter_map(|it| match it {
        Value::Document(document) => Some(document),
        _ => None,
    })
}

/// A list of roles as `role@db`.
pub fn role_names(value: Option<&Value>) -> Vec<String> {
    documents(value)
        .filter_map(|role| {
            let name = string(role.get("role"))?;
            Some(format!("{name}@{}", string(role.get("db")).unwrap_or("admin")))
        })
        .collect()
}

/// usersInfo's users: a name in a database, its roles.
pub fn users(found: &[Document]) -> Vec<DatabaseUser> {
    let mut out: Vec<DatabaseUser> = found
        .iter()
        .filter_map(|entry| {
            let name = string(entry.get("user"))?;
            let roles = role_names(entry.get("roles"));
            let mut attributes: Vec<String> = items(entry.get("mechanisms"))
                .iter()
                .filter_map(|it| string(Some(it)).map(str::to_string))
                .collect();
            if !items(entry.get("authenticationRestrictions")).is_empty() {
                attributes.push("restricted by address".into());
            }
            let mut user = DatabaseUser::new(name);
            user.host = Some(string(entry.get("db")).unwrap_or("admin").to_string());
            user.superuser = roles.iter().any(|it| it == "root@admin" || it == "__system@admin");
            user.attributes = attributes;
            user.member_of = roles;
            Some(user)
        })
        .collect();
    out.sort_by(|a, b| {
        (a.host.as_deref().unwrap_or(""), &a.name).cmp(&(b.host.as_deref().unwrap_or(""), &b.name))
    });
    out
}

/// rolesInfo's roles that aren't built in.
pub fn roles(found: &[Document]) -> Vec<DatabaseUser> {
    found
        .iter()
        .filter_map(|entry| {
            let name = string(entry.get("role"))?;
            if entry.get("isBuiltin").and_then(Value::bool) == Some(true) {
                return None;
            }
            let mut role = DatabaseUser::new(name);
            role.host = Some(string(entry.get("db")).unwrap_or("admin").to_string());
            role.is_role = true;
            role.can_login = false;
            role.member_of = role_names(entry.get("roles"));
            Some(role)
        })
        .collect()
}

/// A user's or a role's grants: the roles granted (each revocable), then
/// what they give together, by resource.
pub fn grants(entry: &Document) -> Vec<DatabaseGrant> {
    let mut out: Vec<DatabaseGrant> = role_names(entry.get("roles"))
        .into_iter()
        .map(|object| DatabaseGrant {
            kind: "role".into(),
            object,
            privileges: vec!["granted role".into()],
            grantable: false,
            target: None,
        })
        .collect();
    let privileges = match entry.get("inheritedPrivileges") {
        Some(Value::Array(_)) => entry.get("inheritedPrivileges"),
        _ => entry.get("privileges"),
    };
    let empty = Document::default();
    for privilege in documents(privileges) {
        let resource = match privilege.get("resource") {
            Some(Value::Document(it)) => it,
            _ => &empty,
        };
        let mut actions: Vec<String> = items(privilege.get("actions"))
            .iter()
            .filter_map(|it| string(Some(it)).map(str::to_string))
            .collect();
        actions.sort();
        let (kind, object) = if resource.get("cluster").and_then(Value::bool) == Some(true) {
            ("server", "cluster".to_string())
        } else if resource.get("anyResource").and_then(Value::bool) == Some(true) {
            ("server", "any resource".to_string())
        } else {
            let db = string(resource.get("db")).unwrap_or("");
            let collection = string(resource.get("collection")).unwrap_or("");
            let db_name = if db.is_empty() { "every database" } else { db };
            if collection.is_empty() {
                ("database", db_name.to_string())
            } else {
                ("collection", format!("{db_name}.{collection}"))
            }
        };
        out.push(DatabaseGrant {
            kind: kind.into(),
            object,
            privileges: actions,
            grantable: false,
            target: None,
        });
    }
    out
}

pub const DATABASE_ROLES: [&str; 5] = ["read", "readWrite", "dbAdmin", "dbOwner", "userAdmin"];
pub const ADMIN_ROLES: [&str; 11] = [
    "readAnyDatabase",
    "readWriteAnyDatabase",
    "userAdminAnyDatabase",
    "dbAdminAnyDatabase",
    "clusterMonitor",
    "clusterManager",
    "hostManager",
    "clusterAdmin",
    "backup",
    "restore",
    "root",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MongoUserStatements {
    /// The database a new user signs in to unless the sheet says otherwise:
    /// the connection's own (its authSource), else admin.
    pub signs_in_to: String,
}

impl Default for MongoUserStatements {
    fn default() -> MongoUserStatements {
        MongoUserStatements { signs_in_to: "admin".into() }
    }
}

fn checked<'a>(name: &'a str, what: &str) -> Result<&'a str, UserRefusal> {
    check_name(name, what)?;
    Ok(name)
}

fn database(user: &DatabaseUser) -> String {
    match user.host.as_deref() {
        None | Some("") | Some("%") => "admin".into(),
        Some(name) => name.into(),
    }
}

fn doc(fields: Vec<(&str, Value)>) -> Document {
    Document::new(fields.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}

/// `db.getSiblingDB("admin").runCommand({ … })` — every name and value a
/// quoted string of the shell's, so none ends the command.
fn command(body: &Document, database: &str) -> String {
    format!(
        "db.getSiblingDB({}).runCommand({})",
        bson::quoted(database),
        bson::shell(&Value::Document(body.clone()))
    )
}

fn with_password(body: &Document, password: &str, database: &str) -> UserStatement {
    let mut sent = body.clone();
    sent.set("pwd", Some(Value::String(password.into())));
    let mut shown = body.clone();
    shown.set("pwd", Some(Value::String("••••••••".into())));
    UserStatement::masked(command(&sent, database), command(&shown, database))
}

fn roles_value(names: &[String], database: &str) -> Value {
    Value::Array(
        names
            .iter()
            .map(|it| {
                Value::Document(doc(vec![
                    ("role", Value::String(it.clone())),
                    ("db", Value::String(database.into())),
                ]))
            })
            .collect(),
    )
}

impl MongoUserStatements {
    fn roles_command(
        &self,
        grant: bool,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
    ) -> Result<Document, UserRefusal> {
        checked(&user.name, "A name")?;
        let GrantTarget::Database(name) = target else {
            return Err(UserRefusal::new("MongoDB grants roles on a database."));
        };
        checked(name, "A database")?;
        let allowed = self.privileges(target);
        if privileges.is_empty() {
            return Err(UserRefusal::new("Pick a role."));
        }
        if let Some(privilege) = privileges.iter().find(|it| !allowed.contains(it)) {
            return Err(UserRefusal(format!("{privilege} isn't a role on {name}.")));
        }
        let verb = format!(
            "{}{}",
            if grant { "grantRolesTo" } else { "revokeRolesFrom" },
            if user.is_role { "Role" } else { "User" }
        );
        Ok(doc(vec![
            (verb.as_str(), Value::String(user.name.clone())),
            ("roles", roles_value(privileges, name)),
        ]))
    }

    /// Roles taken back from a user on a database.
    pub fn revoke_privileges(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        let body = self.roles_command(false, privileges, target, user)?;
        Ok(UserStatement::new(command(&body, &database(user))))
    }

    /// A role taken back from a user or a role.
    pub fn revoke_role(
        &self,
        role: &DatabaseUser,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        checked(&user.name, "A name")?;
        checked(&role.name, "A role")?;
        let verb = if user.is_role { "revokeRolesFromRole" } else { "revokeRolesFromUser" };
        let body = doc(vec![
            (verb, Value::String(user.name.clone())),
            ("roles", roles_value(std::slice::from_ref(&role.name), &database(role))),
        ]);
        Ok(UserStatement::new(command(&body, &database(user))))
    }
}

impl UserStatementMaking for MongoUserStatements {
    fn form(&self) -> UserForm {
        UserForm {
            account: Some("Database it signs in to (admin if empty)".into()),
            account_fill: Some(self.signs_in_to.clone()),
            superuser: None,
            password_note: "The password is sent once, inside the command, over this connection — TLS keeps it off the wire in the clear. The server keeps only its SCRAM verifiers; nothing is kept here.".into(),
            grant_kinds: vec![GrantKind::new(
                "Database",
                vec![GrantField::new("Database", GrantFill::Database)],
            )],
            no_grants: "No roles of its own.".into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        checked(&user.name, "A name")?;
        if user.password.is_empty() {
            return Err(UserRefusal::new("A password, please."));
        }
        let mut account = DatabaseUser::new(user.name.clone());
        account.host = Some(trimmed(&user.host).to_string());
        let database = database(&account);
        checked(&database, "A database")?;
        let body = doc(vec![
            ("createUser", Value::String(user.name.clone())),
            ("roles", Value::Array(Vec::new())),
        ]);
        Ok(vec![with_password(&body, &user.password, &database)])
    }

    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal> {
        checked(&user.name, "A name")?;
        if user.is_role {
            return Err(UserRefusal::new("A role has no password."));
        }
        if password.is_empty() {
            return Err(UserRefusal::new("A password, please."));
        }
        let body = doc(vec![("updateUser", Value::String(user.name.clone()))]);
        Ok(with_password(&body, password, &database(user)))
    }

    fn offers(&self, action: UserAction, user: &DatabaseUser) -> bool {
        action != UserAction::Password || !user.is_role
    }

    fn target(&self, _kind: &GrantKind, fields: &[String]) -> GrantTarget {
        GrantTarget::Database(fields.first().cloned().unwrap_or_default())
    }

    fn privileges(&self, target: &GrantTarget) -> Vec<String> {
        let GrantTarget::Database(name) = target else { return Vec::new() };
        let mut out: Vec<String> = DATABASE_ROLES.iter().map(|it| (*it).to_string()).collect();
        if name == "admin" {
            out.extend(ADMIN_ROLES.iter().map(|it| (*it).to_string()));
        }
        out
    }

    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        _grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        let body = self.roles_command(true, privileges, target, user)?;
        Ok(UserStatement::new(command(&body, &database(user))))
    }

    /// A role granted (`readWrite@shop`) is revoked; a privilege it gives
    /// isn't the user's own to revoke.
    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        if grant.kind != "role" {
            return None;
        }
        let (name, host) = grant.object.rsplit_once('@')?;
        let mut role = DatabaseUser::new(name);
        role.host = Some(host.to_string());
        role.is_role = true;
        self.revoke_role(&role, user).ok()
    }

    /// Roles only: a user isn't granted to another.
    fn role_candidates(&self, user: &DatabaseUser, users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        users
            .iter()
            .filter(|it| {
                it.is_role && it.id() != user.id() && !user.member_of.contains(&it.display())
            })
            .cloned()
            .collect()
    }

    fn grant_role(
        &self,
        role: &DatabaseUser,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        checked(&user.name, "A name")?;
        checked(&role.name, "A role")?;
        let verb = if user.is_role { "grantRolesToRole" } else { "grantRolesToUser" };
        let body = doc(vec![
            (verb, Value::String(user.name.clone())),
            ("roles", roles_value(std::slice::from_ref(&role.name), &database(role))),
        ]);
        Ok(UserStatement::new(command(&body, &database(user))))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        checked(&user.name, "A name")?;
        let verb = if user.is_role { "dropRole" } else { "dropUser" };
        Ok(UserStatement::new(command(
            &doc(vec![(verb, Value::String(user.name.clone()))]),
            &database(user),
        )))
    }
}
