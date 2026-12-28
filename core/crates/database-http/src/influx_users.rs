//! InfluxDB's users (Swift's `InfluxUserStatements`, `Influx2UserStatements`
//! and `InfluxOps.users1`/`grants1`/`users2`/`tokens`): 1.x's InfluxQL —
//! names in double quotes, passwords in single, each escaped as InfluxQL
//! reads them, the password sent once (InfluxDB keeps it out of its query
//! log); 2.x's API — a user created, its password set, made a member of the
//! connection's organization, dropped, a token revoked (deleted); `{user:name}`
//! and `{org}` the ids the driver looks up just before sending. Tokens aren't
//! made here: a new token's value would have to be shown. Pure.

use overterm_database::console::influx::Series;
use overterm_database::console::rabbit::segment;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantField, GrantFill, GrantKind, GrantTarget, NewUser,
    UserAction, UserForm, UserRefusal, UserRequest, UserStatement, UserStatementMaking, check_name,
};
use serde_json::{Map, Value};

const MASK: &str = "'••••••••'";

fn checked<'a>(name: &'a str, what: &str) -> Result<&'a str, UserRefusal> {
    check_name(name, what)?;
    Ok(name)
}

fn refusal(message: &str) -> UserRefusal {
    UserRefusal::new(message)
}

/// A name in InfluxQL: `"a \"b\""`.
pub fn name(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A string in InfluxQL: `'it\'s'`.
pub fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A column's value in a series' row, by name.
fn cell<'a>(series: &'a Series, row: &'a [Option<String>], column: &str) -> Option<&'a str> {
    let at = series.columns.iter().position(|it| it == column)?;
    row.get(at)?.as_deref()
}

/// 1.x's `SHOW USERS`: an admin its superuser.
pub fn users1(series: &[Series]) -> Vec<DatabaseUser> {
    series
        .iter()
        .flat_map(|s| {
            s.values.iter().filter_map(move |row| {
                let name = cell(s, row, "user")?;
                let admin = cell(s, row, "admin") == Some("true");
                let mut user = DatabaseUser::new(name);
                user.superuser = admin;
                user.attributes = if admin { vec!["admin".into()] } else { Vec::new() };
                Some(user)
            })
        })
        .collect()
}

/// 1.x's `SHOW GRANTS FOR`: a database's privilege each, none left out.
pub fn grants1(series: &[Series]) -> Vec<DatabaseGrant> {
    series
        .iter()
        .flat_map(|s| {
            s.values.iter().filter_map(move |row| {
                let database = cell(s, row, "database")?;
                let privilege = cell(s, row, "privilege").filter(|it| *it != "NO PRIVILEGES")?;
                Some(DatabaseGrant {
                    kind: "database".into(),
                    object: database.into(),
                    privileges: vec![privilege.into()],
                    grantable: false,
                    target: Some(GrantTarget::Database(database.into())),
                })
            })
        })
        .collect()
}

/// What a 1.x admin's grants are: everything.
pub fn admin_grant() -> DatabaseGrant {
    DatabaseGrant {
        kind: "admin".into(),
        object: "every database".into(),
        privileges: vec!["ALL PRIVILEGES".into()],
        grantable: false,
        target: Some(GrantTarget::Server),
    }
}

fn objects<'a>(data: &'a Option<Map<String, Value>>, key: &str) -> Vec<&'a Map<String, Value>> {
    // Swift's `as? [[String: Any]]`: one that isn't an object makes it none.
    let list = data.as_ref().and_then(|it| it.get(key)).and_then(Value::as_array);
    let objects: Option<Vec<&Map<String, Value>>> =
        list.map(|it| it.iter().map(Value::as_object).collect()).unwrap_or(Some(Vec::new()));
    objects.unwrap_or_default()
}

/// 2.x's `/api/v2/users`: an inactive one said so.
pub fn users2(data: &[u8]) -> Vec<DatabaseUser> {
    let object: Option<Map<String, Value>> = serde_json::from_slice(data).ok();
    objects(&object, "users")
        .into_iter()
        .filter_map(|user| {
            let name = user.get("name")?.as_str()?;
            let active = user.get("status").and_then(Value::as_str).unwrap_or("active") == "active";
            let mut found = DatabaseUser::new(name);
            found.can_login = active;
            found.attributes = if active { Vec::new() } else { vec!["inactive".into()] };
            Some(found)
        })
        .collect()
}

/// 2.x's `/api/v2/authorizations`: a user's tokens, by description and what
/// each may do — never a token's value.
pub fn tokens(data: &[u8]) -> Vec<DatabaseGrant> {
    let object: Option<Map<String, Value>> = serde_json::from_slice(data).ok();
    objects(&object, "authorizations")
        .into_iter()
        .filter_map(|token| {
            let id = token.get("id")?.as_str()?;
            let permissions: Vec<String> = token
                .get("permissions")
                .and_then(Value::as_array)
                .and_then(|it| it.iter().map(Value::as_object).collect::<Option<Vec<_>>>())
                .unwrap_or_default()
                .into_iter()
                .map(|permission| {
                    let resource = permission.get("resource").and_then(Value::as_object);
                    let field =
                        |key: &str| resource.and_then(|it| it.get(key)).and_then(Value::as_str);
                    let what = [field("type"), field("name")]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!(
                        "{} {}",
                        permission.get("action").and_then(Value::as_str).unwrap_or("?"),
                        if what.is_empty() { "?" } else { &what }
                    )
                })
                .collect();
            let description = token
                .get("description")
                .and_then(Value::as_str)
                .filter(|it| !it.is_empty())
                .map_or_else(|| format!("token {id}"), str::to_string);
            let status = if token.get("status").and_then(Value::as_str) == Some("inactive") {
                " (inactive)"
            } else {
                ""
            };
            Some(DatabaseGrant {
                kind: "token".into(),
                object: format!("{description}{status}"),
                privileges: permissions,
                grantable: false,
                target: Some(GrantTarget::Named { kind: "token".into(), name: id.into() }),
            })
        })
        .collect()
}

/// InfluxDB 1.x's user statements in InfluxQL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InfluxUserStatements;

impl UserStatementMaking for InfluxUserStatements {
    fn form(&self) -> UserForm {
        UserForm {
            superuser: Some("Admin (ALL PRIVILEGES)".into()),
            password_note: "The password is sent once, over this connection — InfluxDB keeps it out of its query log — and never kept here.".into(),
            grant_kinds: vec![
                GrantKind::new("Database", vec![GrantField::new("Database", GrantFill::Database)]),
                GrantKind::new("Server (admin)", vec![]),
            ],
            no_grants: "No privileges.".into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        let head = format!("CREATE USER {} WITH PASSWORD ", name(checked(&user.name, "A name")?));
        if user.password.is_empty() {
            return Err(refusal("A password, please."));
        }
        let tail = if user.superuser { " WITH ALL PRIVILEGES" } else { "" };
        Ok(vec![UserStatement::masked(
            format!("{head}{}{tail}", literal(&user.password)),
            format!("{head}{MASK}{tail}"),
        )])
    }

    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal> {
        if password.is_empty() {
            return Err(refusal("A password, please."));
        }
        let head = format!("SET PASSWORD FOR {} = ", name(checked(&user.name, "A name")?));
        Ok(UserStatement::masked(format!("{head}{}", literal(password)), format!("{head}{MASK}")))
    }

    fn offers(&self, action: UserAction, _user: &DatabaseUser) -> bool {
        action != UserAction::GrantRole
    }

    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget {
        if kind.title == "Database" {
            GrantTarget::Database(fields.first().cloned().unwrap_or_default())
        } else {
            GrantTarget::Server
        }
    }

    fn privileges(&self, target: &GrantTarget) -> Vec<String> {
        match target {
            GrantTarget::Server => vec!["ALL PRIVILEGES".into()],
            _ => vec!["READ".into(), "WRITE".into(), "ALL".into()],
        }
    }

    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        _grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        let user_name = name(checked(&user.name, "A name")?);
        if privileges.is_empty() {
            return Err(refusal("Pick a privilege."));
        }
        let allowed = self.privileges(target);
        if let Some(privilege) = privileges.iter().find(|it| !allowed.contains(it)) {
            return Err(UserRefusal(format!("{privilege} isn't an InfluxDB privilege here.")));
        }
        match target {
            GrantTarget::Server => {
                Ok(UserStatement::new(format!("GRANT ALL PRIVILEGES TO {user_name}")))
            }
            GrantTarget::Database(database) => {
                let has = |it: &str| privileges.iter().any(|p| p == it);
                let both = has("ALL") || (has("READ") && has("WRITE"));
                let privilege = if both { "ALL" } else { privileges[0].as_str() };
                Ok(UserStatement::new(format!(
                    "GRANT {privilege} ON {} TO {user_name}",
                    name(checked(database, "A database")?)
                )))
            }
            _ => Err(refusal("InfluxDB grants on a database, or everything.")),
        }
    }

    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        let user_name = checked(&user.name, "A name").ok()?;
        match &grant.target {
            Some(GrantTarget::Server) => {
                Some(UserStatement::new(format!("REVOKE ALL PRIVILEGES FROM {}", name(user_name))))
            }
            Some(GrantTarget::Database(database)) => {
                let privilege = match grant.privileges.first().map(String::as_str) {
                    Some("READ") => "READ",
                    Some("WRITE") => "WRITE",
                    _ => "ALL",
                };
                Some(UserStatement::new(format!(
                    "REVOKE {privilege} ON {} FROM {}",
                    name(database),
                    name(user_name)
                )))
            }
            _ => None,
        }
    }

    fn role_candidates(&self, _user: &DatabaseUser, _users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        Vec::new()
    }

    fn grant_role(
        &self,
        _role: &DatabaseUser,
        _user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        Err(refusal("InfluxDB has no roles."))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!("DROP USER {}", name(checked(&user.name, "A name")?))))
    }
}

/// InfluxDB 2's users over its API.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Influx2UserStatements;

impl Influx2UserStatements {
    fn user(name: &str) -> String {
        format!("{{user:{}}}", segment(name))
    }

    /// The name a create's body gives.
    pub fn new_name(body: Option<&str>) -> Option<String> {
        let object: Map<String, Value> = serde_json::from_str(body?).ok()?;
        object.get("name")?.as_str().map(str::to_string)
    }
}

/// Swift's `String.count`: characters as a person sees them.
fn characters(text: &str) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    text.graphemes(true).count()
}

impl UserStatementMaking for Influx2UserStatements {
    fn form(&self) -> UserForm {
        UserForm {
            superuser: None,
            password_note: "The password is sent once, in the request's body as InfluxDB 2's API takes it, and never kept here.".into(),
            grants_note: Some("Its tokens, by description and what each may do — never a token's value. Revoke deletes one.".into()),
            no_grants: "No tokens.".into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        let name = checked(&user.name, "A name")?;
        if user.password.is_empty() {
            return Err(refusal("A password, please."));
        }
        if characters(&user.password) < 8 {
            return Err(refusal("InfluxDB 2 wants a password of 8 characters or more."));
        }
        Ok(vec![
            UserStatement::new(format!(
                "NEW POST /api/v2/users {}",
                UserRequest::json(&[("name", name), ("status", "active")])
            )),
            self.password(&DatabaseUser::new(name), &user.password)?,
            UserStatement::new(format!(
                "POST /api/v2/orgs/{{org}}/members {}",
                UserRequest::json(&[("id", &Self::user(name))])
            )),
        ])
    }

    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal> {
        let path =
            format!("POST /api/v2/users/{}/password ", Self::user(checked(&user.name, "A name")?));
        if characters(password) < 8 {
            return Err(refusal("InfluxDB 2 wants a password of 8 characters or more."));
        }
        Ok(UserStatement::masked(
            format!("{path}{}", UserRequest::json(&[("password", password)])),
            format!("{path}{}", UserRequest::json(&[("password", "••••••••")])),
        ))
    }

    fn offers(&self, action: UserAction, _user: &DatabaseUser) -> bool {
        matches!(action, UserAction::Password | UserAction::Drop)
    }

    fn target(&self, _kind: &GrantKind, _fields: &[String]) -> GrantTarget {
        GrantTarget::Server
    }

    fn privileges(&self, _target: &GrantTarget) -> Vec<String> {
        Vec::new()
    }

    fn grant(
        &self,
        _privileges: &[String],
        _target: &GrantTarget,
        _user: &DatabaseUser,
        _grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        Err(refusal(
            "Tokens are made with `influx auth create`: a new token's value would have to be shown.",
        ))
    }

    fn revoke(&self, grant: &DatabaseGrant, _user: &DatabaseUser) -> Option<UserStatement> {
        let Some(GrantTarget::Named { kind, name: id }) = &grant.target else { return None };
        if kind != "token" || id.is_empty() || !id.chars().all(char::is_alphanumeric) {
            return None;
        }
        Some(UserStatement::new(format!("DELETE /api/v2/authorizations/{id}")))
    }

    fn role_candidates(&self, _user: &DatabaseUser, _users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        Vec::new()
    }

    fn grant_role(
        &self,
        _role: &DatabaseUser,
        _user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        Err(refusal("InfluxDB has no roles."))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!(
            "DELETE /api/v2/users/{}",
            Self::user(checked(&user.name, "A name")?)
        )))
    }
}
