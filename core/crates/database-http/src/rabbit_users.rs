//! RabbitMQ's users (Swift's `RabbitUserStatements` and `RabbitOps.user`/
//! `.grants`): the management API's requests, each `METHOD /path {json}` with
//! every path segment percent-encoded — a name never reaches another path. A
//! password goes as its salted SHA-256 (`rabbit_password_hashing_sha256`,
//! RabbitMQ's own), never in the clear; the shown request masks it. Pure.

use overterm_database::console::rabbit::segment;
use overterm_database::console::search::base64_encode;
use overterm_database::monitoring::MonitorGap;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantField, GrantFill, GrantKind, GrantTarget, NewUser,
    UserAction, UserForm, UserRefusal, UserRequest, UserStatement, UserStatementMaking, check_name,
    trimmed,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const ALGORITHM: &str = "rabbit_password_hashing_sha256";
pub const PERMISSIONS: [&str; 3] = ["configure", "write", "read"];

/// The users only an administrator lists, and the tag that lists them.
pub fn users_unread(user: &str) -> MonitorGap {
    MonitorGap {
        reason: format!("Only an administrator lists users — {user} isn't tagged administrator."),
        fix: Some(format!(
            "rabbitmqctl set_user_tags {} administrator",
            if user.is_empty() { "<user>" } else { user }
        )),
    }
}

/// A user, its tags as its attributes (administrator its superuser).
pub fn user(row: &Map<String, Value>) -> Option<DatabaseUser> {
    let name = row.get("name")?.as_str()?;
    let listed: Option<Vec<String>> = row
        .get("tags")
        .and_then(Value::as_array)
        .and_then(|it| it.iter().map(|tag| tag.as_str().map(str::to_string)).collect());
    let tags = listed.unwrap_or_else(|| {
        row.get("tags")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .split(',')
            .map(|it| trimmed(it).to_string())
            .filter(|it| !it.is_empty())
            .collect()
    });
    let mut user = DatabaseUser::new(name);
    user.superuser = tags.iter().any(|it| it == "administrator");
    user.attributes = tags;
    Some(user)
}

/// Its permissions per vhost (configure, write, read: each a regex of the
/// names it may), and its topic permissions per exchange.
pub fn grants(
    permissions: &[Map<String, Value>],
    topics: &[Map<String, Value>],
) -> Vec<DatabaseGrant> {
    let text = |row: &Map<String, Value>, key: &str| {
        row.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
    };
    let mut grants = Vec::new();
    for permission in permissions {
        let Some(vhost) = permission.get("vhost").and_then(Value::as_str) else { continue };
        grants.push(DatabaseGrant {
            kind: "vhost".into(),
            object: vhost.into(),
            privileges: PERMISSIONS
                .iter()
                .map(|it| format!("{it} {}", text(permission, it)))
                .collect(),
            grantable: false,
            target: Some(GrantTarget::Named { kind: "Vhost".into(), name: vhost.into() }),
        });
    }
    for topic in topics {
        let Some(vhost) = topic.get("vhost").and_then(Value::as_str) else { continue };
        let exchange = text(topic, "exchange");
        grants.push(DatabaseGrant {
            kind: "topic".into(),
            object: format!(
                "{vhost} · {}",
                if exchange.is_empty() { "(default)" } else { &exchange }
            ),
            privileges: vec![
                format!("write {}", text(topic, "write")),
                format!("read {}", text(topic, "read")),
            ],
            grantable: false,
            target: Some(GrantTarget::Named { kind: "Topic".into(), name: vhost.into() }),
        });
    }
    grants
}

/// RabbitMQ's `rabbit_password_hashing_sha256`: base64 of a 4-byte salt, then
/// SHA-256 of the salt and the password. A random salt when none is given.
pub fn hash(password: &str, salt: Option<&[u8]>) -> String {
    let mut random = [0u8; 4];
    let salt = match salt {
        Some(salt) => salt,
        None => {
            let _ = getrandom::fill(&mut random);
            &random
        }
    };
    let digest = Sha256::new().chain_update(salt).chain_update(password.as_bytes()).finalize();
    let mut bytes = salt.to_vec();
    bytes.extend_from_slice(&digest);
    base64_encode(&bytes)
}

fn checked<'a>(name: &'a str, what: &str) -> Result<&'a str, UserRefusal> {
    check_name(name, what)?;
    Ok(name)
}

fn refusal(message: &str) -> UserRefusal {
    UserRefusal::new(message)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RabbitUserStatements;

impl RabbitUserStatements {
    /// The user's PUT: its password's hash of `salt` (random when `None`)
    /// and its tags.
    pub fn put(
        &self,
        name: &str,
        password: &str,
        tags: &[String],
        only_new: bool,
        salt: Option<&[u8]>,
    ) -> Result<UserStatement, UserRefusal> {
        let path = format!("/api/users/{}", segment(checked(name, "A name")?));
        if password.is_empty() {
            return Err(refusal("A password, please."));
        }
        let tags = tags.join(",");
        let body = UserRequest::json(&[
            ("hashing_algorithm", ALGORITHM),
            ("password_hash", &hash(password, salt)),
            ("tags", &tags),
        ]);
        let shown = UserRequest::json(&[
            ("hashing_algorithm", ALGORITHM),
            ("password_hash", "••••••••"),
            ("tags", &tags),
        ]);
        Ok(UserStatement::masked(
            format!("{}PUT {path} {body}", if only_new { "NEW " } else { "" }),
            format!("PUT {path} {shown}"),
        ))
    }
}

impl UserStatementMaking for RabbitUserStatements {
    fn form(&self) -> UserForm {
        UserForm {
            superuser: Some("Administrator (the administrator tag)".into()),
            password_note: "The password goes as its salted SHA-256 (RabbitMQ's own hashing), never in the clear, and is never kept here.".into(),
            grant_kinds: vec![GrantKind::new("Vhost", vec![GrantField::new("Vhost", GrantFill::Database)])],
            no_grants: "No permissions: it can't use any vhost.".into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        let tags = if user.superuser { vec!["administrator".to_string()] } else { Vec::new() };
        Ok(vec![self.put(&user.name, &user.password, &tags, true, None)?])
    }

    /// A PUT replaces the user: its tags go with the new password.
    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal> {
        self.put(&user.name, password, &user.attributes, false, None)
    }

    fn offers(&self, action: UserAction, _user: &DatabaseUser) -> bool {
        action != UserAction::GrantRole
    }

    fn target(&self, _kind: &GrantKind, fields: &[String]) -> GrantTarget {
        let vhost = fields.first().map(|it| trimmed(it)).unwrap_or_default();
        GrantTarget::Named {
            kind: "Vhost".into(),
            name: if vhost.is_empty() { "/".into() } else { vhost.into() },
        }
    }

    fn privileges(&self, _target: &GrantTarget) -> Vec<String> {
        PERMISSIONS.iter().map(|it| (*it).to_string()).collect()
    }

    /// The vhost's permissions set: each picked may use every name (`.*`),
    /// each not picked none (`^$`) — what it had there is replaced.
    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        _grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        let GrantTarget::Named { kind, name: vhost } = target else {
            return Err(refusal("RabbitMQ grants on a vhost."));
        };
        if kind != "Vhost" {
            return Err(refusal("RabbitMQ grants on a vhost."));
        }
        if privileges.is_empty() {
            return Err(refusal("Pick configure, write or read."));
        }
        if let Some(privilege) = privileges.iter().find(|it| !PERMISSIONS.contains(&it.as_str())) {
            return Err(UserRefusal(format!("{privilege} isn't a RabbitMQ permission.")));
        }
        let pairs: Vec<(&str, &str)> = PERMISSIONS
            .iter()
            .map(|it| (*it, if privileges.iter().any(|p| p == it) { ".*" } else { "^$" }))
            .collect();
        let path = format!(
            "/api/permissions/{}/{}",
            segment(checked(vhost, "A vhost")?),
            segment(checked(&user.name, "A name")?)
        );
        Ok(UserStatement::new(format!("PUT {path} {}", UserRequest::json(&pairs))))
    }

    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        let Some(GrantTarget::Named { kind, name: vhost }) = &grant.target else { return None };
        let name = checked(&user.name, "A name").ok()?;
        let base = if kind == "Topic" { "/api/topic-permissions/" } else { "/api/permissions/" };
        Some(UserStatement::new(format!("DELETE {base}{}/{}", segment(vhost), segment(name))))
    }

    fn role_candidates(&self, _user: &DatabaseUser, _users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        Vec::new()
    }

    fn grant_role(
        &self,
        _role: &DatabaseUser,
        _user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        Err(refusal("RabbitMQ has no roles — tags."))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(format!(
            "DELETE /api/users/{}",
            segment(checked(&user.name, "A name")?)
        )))
    }
}
