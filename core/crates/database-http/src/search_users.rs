//! Elasticsearch's and OpenSearch's users (Swift's `SearchUserStatements`
//! and `SearchOps`' users and grants): the security plugins' requests as Dev
//! Tools writes them — Elasticsearch's `_security/user`, OpenSearch's
//! `_plugins/_security/api`. A grant is a role (a user's own list;
//! OpenSearch's role mappings are said, not changed). The password goes
//! once, in the request's body; the server keeps its hash. And the security
//! APIs' answers read: users, roles, what each role gives. Pure.

use std::collections::{BTreeMap, BTreeSet};

use overterm_database::monitoring::MonitorGap;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantKind, GrantTarget, NewUser, UserAction, UserForm,
    UserRefusal, UserStatement, UserStatementMaking, check_name, trimmed,
};
use serde_json::{Map, Value, json};

use crate::search_edit::{json_text, segment};

/// What of an Elasticsearch user its update writes again, as the page lists
/// it: an update writes the user whole, so they are kept.
pub const FULL_NAME: &str = "name: ";
pub const EMAIL: &str = "email: ";
pub const HAS_METADATA: &str = "has metadata";

const MASK: &str = "••••••••";

/// A security API's answer: each entry's name and its object.
pub type Entries = BTreeMap<String, Map<String, Value>>;

/// An answer's top-level objects by name; anything else left out.
pub fn entries(data: &[u8]) -> Entries {
    match serde_json::from_slice::<Value>(data) {
        Ok(Value::Object(object)) => object
            .into_iter()
            .filter_map(|(name, value)| match value {
                Value::Object(entry) => Some((name, entry)),
                _ => None,
            })
            .collect(),
        _ => Entries::new(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchUserStatements {
    pub opensearch: bool,
}

fn refusal(message: impl Into<String>) -> UserRefusal {
    UserRefusal(message.into())
}

impl SearchUserStatements {
    fn engine(&self) -> &'static str {
        if self.opensearch { "OpenSearch" } else { "Elasticsearch" }
    }

    fn users(&self) -> &'static str {
        if self.opensearch { "/_plugins/_security/api/internalusers" } else { "/_security/user" }
    }

    fn roles_path(&self) -> &'static str {
        if self.opensearch { "/_plugins/_security/api/roles" } else { "/_security/role" }
    }

    fn name(user: &DatabaseUser) -> Result<String, UserRefusal> {
        check_name(&user.name, "A name")?;
        Ok(segment(&user.name))
    }

    /// The request, and as shown: the body's password masked.
    fn secret(head: &str, body: impl Fn(&str) -> Value, password: &str) -> UserStatement {
        UserStatement::masked(
            format!("{head}\n{}", json_text(&body(password))),
            format!("{head}\n{}", json_text(&body(MASK))),
        )
    }

    /// The user's own roles, written whole: Elasticsearch's update of a user
    /// keeps its password (and nothing else unwritten), OpenSearch's patch
    /// changes that one list.
    fn roles(&self, user: &DatabaseUser, roles: Vec<String>) -> Result<UserStatement, UserRefusal> {
        let path = Self::name(user)?;
        if user.is_role {
            return Err(refusal("A role holds privileges, not roles."));
        }
        if self.opensearch {
            let body = json!([{"op": "add", "path": "/opendistro_security_roles", "value": roles}]);
            return Ok(UserStatement::new(format!(
                "PATCH {}/{path}\n{}",
                self.users(),
                json_text(&body)
            )));
        }
        // The update writes the user whole: its name, email and whether it
        // is enabled are written again; metadata would be lost — refused.
        if user.attributes.iter().any(|it| it == HAS_METADATA) {
            return Err(refusal(format!(
                "{} has metadata of its own, which writing its roles would drop — change them in Kibana.",
                user.name
            )));
        }
        let mut body = Map::new();
        body.insert("roles".into(), json!(roles));
        body.insert("enabled".into(), json!(user.can_login));
        for attribute in &user.attributes {
            if let Some(name) = attribute.strip_prefix(FULL_NAME) {
                body.insert("full_name".into(), json!(name));
            }
            if let Some(email) = attribute.strip_prefix(EMAIL) {
                body.insert("email".into(), json!(email));
            }
        }
        Ok(UserStatement::new(format!(
            "POST {}/{path}\n{}",
            self.users(),
            json_text(&Value::Object(body))
        )))
    }

    pub fn revoke_role(
        &self,
        role: &DatabaseUser,
        user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        if !user.member_of.contains(&role.name) {
            return Err(refusal(format!("{} isn't one of {}'s own roles.", role.name, user.name)));
        }
        self.roles(user, user.member_of.iter().filter(|it| **it != role.name).cloned().collect())
    }
}

impl UserStatementMaking for SearchUserStatements {
    /// No Grant…: what a user may do is its roles' (Grant Role…).
    fn form(&self) -> UserForm {
        UserForm {
            superuser: None,
            password_note: "The password is sent once, in the request's body, over this connection — https keeps it off the wire in the clear, http doesn't. The server keeps only its hash; nothing is kept here.".into(),
            no_grants: "No roles of its own.".into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        let path = Self::name(&DatabaseUser::new(user.name.clone()))?;
        if user.password.is_empty() {
            return Err(refusal("A password, please."));
        }
        Ok(vec![if self.opensearch {
            Self::secret(
                &format!("PUT {}/{path}", self.users()),
                |it| json!({"password": it, "opendistro_security_roles": []}),
                &user.password,
            )
        } else {
            Self::secret(
                &format!("POST {}/{path}", self.users()),
                |it| json!({"password": it, "roles": []}),
                &user.password,
            )
        }])
    }

    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal> {
        let path = Self::name(user)?;
        if user.is_role {
            return Err(refusal("A role has no password."));
        }
        if password.is_empty() {
            return Err(refusal("A password, please."));
        }
        Ok(if self.opensearch {
            Self::secret(
                &format!("PATCH {}/{path}", self.users()),
                |it| json!([{"op": "add", "path": "/password", "value": it}]),
                password,
            )
        } else {
            Self::secret(
                &format!("POST {}/{path}/_password", self.users()),
                |it| json!({"password": it}),
                password,
            )
        })
    }

    /// A role has no password and holds privileges, not roles.
    fn offers(&self, action: UserAction, user: &DatabaseUser) -> bool {
        match action {
            UserAction::Password | UserAction::GrantRole => !user.is_role,
            UserAction::Grant => false,
            UserAction::Drop => true,
        }
    }

    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget {
        GrantTarget::Named {
            kind: kind.title.clone(),
            name: fields.first().cloned().unwrap_or_default(),
        }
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
        Err(refusal(format!("{} grants through roles: Grant Role….", self.engine())))
    }

    /// A role of the user's own; one mapped to it is the mapping's to change.
    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        if grant.kind != "role" {
            return None;
        }
        let mut role = DatabaseUser::new(grant.object.clone());
        role.is_role = true;
        self.revoke_role(&role, user).ok()
    }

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
        check_name(&role.name, "A role")?;
        if user.member_of.contains(&role.name) {
            return Err(refusal(format!("{} has {} already.", user.name, role.name)));
        }
        let mut roles = user.member_of.clone();
        roles.push(role.name.clone());
        self.roles(user, roles)
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        let path = Self::name(user)?;
        Ok(UserStatement::new(format!(
            "DELETE {}/{path}",
            if user.is_role { self.roles_path() } else { self.users() }
        )))
    }
}

// MARK: Read

fn strings(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => {
            let all: Option<Vec<String>> =
                items.iter().map(|it| it.as_str().map(str::to_string)).collect();
            all.unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn flag(entry: &Map<String, Value>, key: &str) -> bool {
    entry.get(key) == Some(&Value::Bool(true))
}

/// Why a security API couldn't be read: security off, or this user without
/// the privilege to manage it.
pub fn security_gap(status: u16, said: &str, opensearch: bool, user: &str) -> MonitorGap {
    let who = if user.is_empty() { "This connection's credentials" } else { user };
    let lower = said.to_lowercase();
    let gap = |reason: String| MonitorGap { reason, fix: None };
    if lower.contains("security must be explicitly enabled")
        || lower.contains("security is not enabled")
        || lower.contains("no handler found")
        || (opensearch && status == 400)
    {
        return gap(format!(
            "Security is off on this cluster: it has no users or roles{}.",
            if opensearch {
                " (the security plugin isn't on)"
            } else {
                " (xpack.security.enabled is false)"
            }
        ));
    }
    if status == 403 || status == 401 {
        let privilege = if opensearch {
            "the security REST API (an admin's certificate, or a role with restapi:admin/internalusers)"
        } else {
            "the manage_security cluster privilege (read_security to read only)"
        };
        return gap(format!("{who} may not read the users — that takes {privilege}. {said}"));
    }
    gap(format!("The users couldn't be read: {said}"))
}

/// Elasticsearch's users — never their passwords — then its roles.
pub fn elastic_users(users: &Entries, roles: &Entries) -> Vec<DatabaseUser> {
    let mut out: Vec<DatabaseUser> = users
        .iter()
        .map(|(name, entry)| {
            let mut member_of = strings(entry.get("roles"));
            member_of.sort();
            let mut attributes = Vec::new();
            let metadata = entry.get("metadata").and_then(Value::as_object);
            if metadata.is_some_and(|it| flag(it, "_reserved")) {
                attributes.push("built-in".to_string());
            }
            if let Some(full) =
                entry.get("full_name").and_then(Value::as_str).filter(|it| !it.is_empty())
            {
                attributes.push(format!("{FULL_NAME}{full}"));
            }
            if let Some(email) =
                entry.get("email").and_then(Value::as_str).filter(|it| !it.is_empty())
            {
                attributes.push(format!("{EMAIL}{email}"));
            }
            if metadata.is_some_and(|it| it.keys().any(|key| !key.starts_with('_'))) {
                attributes.push(HAS_METADATA.into());
            }
            let mut user = DatabaseUser::new(name.clone());
            user.can_login = entry.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            user.superuser = member_of.iter().any(|it| it == "superuser");
            user.attributes = attributes;
            user.member_of = member_of;
            user
        })
        .collect();
    out.extend(roles.iter().map(|(name, entry)| {
        let built_in = entry
            .get("metadata")
            .and_then(Value::as_object)
            .is_some_and(|it| flag(it, "_reserved"));
        let mut role = DatabaseUser::new(name.clone());
        role.is_role = true;
        role.can_login = false;
        role.superuser = name == "superuser";
        role.attributes = if built_in { vec!["built-in".into()] } else { Vec::new() };
        role
    }));
    out
}

/// OpenSearch's internal users — their `hash` never read — with the roles
/// they hold: their own (`opendistro_security_roles`) and those mapped to
/// them by name or backend role (`rolesmapping`, said apart).
pub fn opensearch_users(users: &Entries, roles: &Entries, mapping: &Entries) -> Vec<DatabaseUser> {
    let mut out = Vec::new();
    for (name, entry) in users {
        if flag(entry, "hidden") {
            continue;
        }
        // A role is mapped to a user by name, or by a backend role it has.
        let backend = strings(entry.get("backend_roles"));
        let backend_set: BTreeSet<&String> = backend.iter().collect();
        let mut by_mapping: Vec<String> = mapping
            .iter()
            .filter(|(_, map)| {
                strings(map.get("users")).contains(name)
                    || strings(map.get("backend_roles")).iter().any(|it| backend_set.contains(it))
            })
            .map(|(role, _)| role.clone())
            .collect();
        by_mapping.sort();
        let mut own = strings(entry.get("opendistro_security_roles"));
        own.sort();
        let mut attributes = Vec::new();
        if flag(entry, "reserved") || flag(entry, "static") {
            attributes.push("built-in".to_string());
        }
        if !by_mapping.is_empty() {
            attributes.push(format!("mapped: {}", by_mapping.join(", ")));
        }
        if !backend.is_empty() {
            attributes.push(format!("backend roles: {}", backend.join(", ")));
        }
        let mut user = DatabaseUser::new(name.clone());
        user.superuser = own.iter().chain(&by_mapping).any(|it| it == "all_access");
        user.attributes = attributes;
        user.member_of = own;
        out.push(user);
    }
    for (name, entry) in roles {
        if flag(entry, "hidden") {
            continue;
        }
        let built_in = flag(entry, "reserved") || flag(entry, "static");
        let mut role = DatabaseUser::new(name.clone());
        role.is_role = true;
        role.can_login = false;
        role.superuser = name == "all_access";
        role.attributes = if built_in { vec!["built-in".into()] } else { Vec::new() };
        out.push(role);
    }
    out
}

/// A user's roles (each revocable), then what each gives: its cluster
/// privileges, and per index pattern its privileges.
pub fn grants(user: &DatabaseUser, roles: &Entries) -> Vec<DatabaseGrant> {
    let grant = |kind: &str, object: String, privileges: Vec<String>| DatabaseGrant {
        kind: kind.into(),
        object,
        privileges,
        grantable: false,
        target: None,
    };
    let mut out = Vec::new();
    let mut names = if user.is_role { vec![user.name.clone()] } else { user.member_of.clone() };
    if !user.is_role {
        for role in &user.member_of {
            out.push(grant("role", role.clone(), vec!["granted role".into()]));
        }
        if let Some(mapped) = user.attributes.iter().find_map(|it| it.strip_prefix("mapped: ")) {
            let by_mapping: Vec<String> = mapped
                .split(',')
                .filter(|it| !it.is_empty())
                .map(|it| trimmed(it).to_string())
                .collect();
            for role in &by_mapping {
                out.push(grant("mapped role", role.clone(), vec!["by rolesmapping".into()]));
            }
            names.extend(by_mapping);
        }
    }
    let empty = Map::new();
    for name in &names {
        let entry = roles.get(name).unwrap_or(&empty);
        let either = |a: &str, b: &str| entry.get(a).or_else(|| entry.get(b));
        let cluster = strings(either("cluster", "cluster_permissions"));
        if !cluster.is_empty() {
            out.push(grant("server", format!("cluster ({name})"), cluster));
        }
        let indices = match either("indices", "index_permissions") {
            Some(Value::Array(items)) => {
                let all: Option<Vec<&Map<String, Value>>> =
                    items.iter().map(Value::as_object).collect();
                all.unwrap_or_default()
            }
            _ => Vec::new(),
        };
        for index in indices {
            let pick = |a: &str, b: &str| strings(index.get(a).or_else(|| index.get(b)));
            let patterns = pick("names", "index_patterns");
            let privileges = pick("privileges", "allowed_actions");
            out.push(grant("index", format!("{} ({name})", patterns.join(",")), privileges));
        }
    }
    out
}
