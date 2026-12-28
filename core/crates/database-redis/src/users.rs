//! Redis's users (Swift's `RedisACLUser` and `RedisUserStatements`): an ACL
//! LIST line read — its password hashes counted, never kept —, and ACL
//! SETUSER and DELUSER, each a command line whose every word is one argument
//! (`redis::quoted`), so a name or a pattern never adds a rule. A password
//! goes as its SHA-256 (`#<hex>`): never in the clear on the wire, in MONITOR
//! or the slow log. Pure.

use overterm_database::redis::quoted;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantField, GrantFill, GrantKind, GrantTarget, NewUser,
    UserAction, UserForm, UserRefusal, UserStatement, UserStatementMaking, check_name,
};
use sha2::{Digest, Sha256};

/// An ACL LIST line: `user alice on #<sha256> ~cache:* &* -@all +get`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AclUser {
    pub name: String,
    pub enabled: bool,
    pub passwords: usize,
    pub nopass: bool,
    pub keys: Vec<String>,
    pub channels: Vec<String>,
    pub commands: Vec<String>,
    /// Redis 7's selectors: `(~logs:* +get)`.
    pub selectors: Vec<String>,
    pub flags: Vec<String>,
}

impl AclUser {
    /// The line read; `None` when it isn't a user's.
    pub fn parse(line: &str) -> Option<AclUser> {
        // Selectors are parenthesized and may hold spaces: taken out first.
        let mut rest = line.to_string();
        let mut selectors = Vec::new();
        while let Some(open) = rest.find('(') {
            let Some(length) = rest[open..].find(')') else { break };
            let close = open + length;
            selectors.push(rest[open + 1..close].to_string());
            rest.replace_range(open..=close, "");
        }
        let words: Vec<&str> = rest.split(' ').filter(|it| !it.is_empty()).collect();
        if words.len() < 2 || words[0] != "user" {
            return None;
        }
        let mut user = AclUser { name: words[1].to_string(), selectors, ..AclUser::default() };
        for word in &words[2..] {
            match *word {
                "on" => user.enabled = true,
                "off" => user.enabled = false,
                "nopass" => user.nopass = true,
                "allkeys" => user.keys.push("*".into()),
                "allchannels" => user.channels.push("*".into()),
                "resetkeys" | "resetchannels" | "resetpass" => {}
                word if word.starts_with('#') || word.starts_with('>') => user.passwords += 1,
                word if word.starts_with('~') => user.keys.push(word[1..].to_string()),
                word if word.starts_with('%') => user.keys.push(word.to_string()),
                word if word.starts_with('&') => user.channels.push(word[1..].to_string()),
                word if word.starts_with('+')
                    || word.starts_with('-')
                    || word == "allcommands"
                    || word == "nocommands" =>
                {
                    user.commands.push(word.to_string())
                }
                word => user.flags.push(word.to_string()),
            }
        }
        Some(user)
    }

    /// Everything: every command, every key.
    pub fn is_superuser(&self) -> bool {
        (self.commands.iter().any(|it| it == "+@all" || it == "allcommands"))
            && !self.commands.iter().any(|it| it.starts_with('-'))
            && self.keys.iter().any(|it| it == "*")
    }

    pub fn user(&self) -> DatabaseUser {
        let mut attributes = Vec::new();
        if self.nopass {
            attributes.push("no password".to_string());
        } else if self.passwords > 0 {
            attributes.push(if self.passwords == 1 {
                "a password set".to_string()
            } else {
                format!("{} passwords set", self.passwords)
            });
        }
        if !self.selectors.is_empty() {
            let count = self.selectors.len();
            attributes.push(format!("{count} selector{}", if count == 1 { "" } else { "s" }));
        }
        attributes.extend(self.flags.iter().cloned());
        let mut user = DatabaseUser::new(self.name.clone());
        user.can_login = self.enabled && (self.nopass || self.passwords > 0);
        user.superuser = self.is_superuser();
        user.attributes = attributes;
        user
    }

    pub fn grants(&self) -> Vec<DatabaseGrant> {
        let named =
            |kind: &str| Some(GrantTarget::Named { kind: kind.into(), name: String::new() });
        let mut grants = vec![DatabaseGrant {
            kind: "commands".into(),
            object: "commands".into(),
            privileges: if self.commands.is_empty() {
                vec!["-@all".into()]
            } else {
                self.commands.clone()
            },
            grantable: false,
            target: Some(GrantTarget::Server),
        }];
        if !self.keys.is_empty() {
            grants.push(DatabaseGrant {
                kind: "keys".into(),
                object: self.keys.join(" "),
                privileges: vec!["~".into()],
                grantable: false,
                target: named("Keys"),
            });
        }
        if !self.channels.is_empty() {
            grants.push(DatabaseGrant {
                kind: "channels".into(),
                object: self.channels.join(" "),
                privileges: vec!["&".into()],
                grantable: false,
                target: named("Channels"),
            });
        }
        for (at, selector) in self.selectors.iter().enumerate() {
            grants.push(DatabaseGrant {
                kind: "selector".into(),
                object: format!("({selector})"),
                privileges: vec![format!("selector {}", at + 1)],
                grantable: false,
                target: named("Selectors"),
            });
        }
        grants
    }
}

pub const COMMAND_CATEGORIES: [&str; 21] = [
    "+@all",
    "+@read",
    "+@write",
    "+@keyspace",
    "+@string",
    "+@hash",
    "+@list",
    "+@set",
    "+@sortedset",
    "+@stream",
    "+@bitmap",
    "+@geo",
    "+@hyperloglog",
    "+@pubsub",
    "+@transaction",
    "+@scripting",
    "+@connection",
    "+@fast",
    "+@slow",
    "+@admin",
    "+@dangerous",
];

pub const KEY_ACCESS: [&str; 3] = ["read and write (~)", "read only (%R~)", "write only (%W~)"];

/// `#<hex>`: the password's SHA-256, as ACL SETUSER takes it.
pub fn hash(password: &str) -> String {
    let digest = Sha256::digest(password.as_bytes());
    format!("#{}", digest.iter().map(|it| format!("{it:02x}")).collect::<String>())
}

fn checked<'a>(name: &'a str, what: &str) -> Result<&'a str, UserRefusal> {
    check_name(name, what)?;
    Ok(name)
}

fn line(words: &[String]) -> String {
    words.iter().map(|it| quoted(it)).collect::<Vec<_>>().join(" ")
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|it| (*it).to_string()).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RedisUserStatements;

impl UserStatementMaking for RedisUserStatements {
    fn form(&self) -> UserForm {
        UserForm {
            login: true,
            superuser: Some("Every command, key and channel (~* &* +@all)".into()),
            password_note: "The password goes as its SHA-256 (#…), never in the clear, and is never kept here. ACL SETUSER changes the running server: ACL SAVE (with an aclfile) or CONFIG REWRITE keeps it over a restart.".into(),
            grant_kinds: vec![
                GrantKind::new("Commands", Vec::new()),
                GrantKind::new("Keys", vec![GrantField::new("Key pattern", GrantFill::Text("*".into()))]),
                GrantKind::new(
                    "Channels",
                    vec![GrantField::new("Channel pattern", GrantFill::Text("*".into()))],
                ),
            ],
            no_grants: "No rules: it may run no command.".into(),
            ..UserForm::default()
        }
    }

    fn create(&self, user: &NewUser) -> Result<Vec<UserStatement>, UserRefusal> {
        let name = checked(&user.name, "A name")?;
        if user.password.is_empty() {
            return Err(UserRefusal::new("A password, please."));
        }
        // `reset` first: an ACL SETUSER of a name that exists would add to it.
        let mut head =
            strings(&["ACL", "SETUSER", name, "reset", if user.login { "on" } else { "off" }]);
        if user.superuser {
            head.extend(strings(&["~*", "&*", "+@all"]));
        }
        let mut sent = head.clone();
        sent.push(hash(&user.password));
        Ok(vec![UserStatement::masked(line(&sent), format!("{} #••••••••", line(&head)))])
    }

    fn password(&self, user: &DatabaseUser, password: &str) -> Result<UserStatement, UserRefusal> {
        let name = checked(&user.name, "A name")?;
        if password.is_empty() {
            return Err(UserRefusal::new("A password, please."));
        }
        let head = line(&strings(&["ACL", "SETUSER", name, "resetpass"]));
        Ok(UserStatement::masked(
            format!("{head} {}", quoted(&hash(password))),
            format!("{head} #••••••••"),
        ))
    }

    fn offers(&self, action: UserAction, _user: &DatabaseUser) -> bool {
        action != UserAction::GrantRole
    }

    fn target(&self, kind: &GrantKind, fields: &[String]) -> GrantTarget {
        let first = fields.first().cloned().unwrap_or_default();
        match kind.title.as_str() {
            "Keys" => GrantTarget::Named { kind: "Keys".into(), name: first },
            "Channels" => GrantTarget::Named { kind: "Channels".into(), name: first },
            _ => GrantTarget::Server,
        }
    }

    fn privileges(&self, target: &GrantTarget) -> Vec<String> {
        match target {
            GrantTarget::Named { kind, .. } if kind == "Keys" => strings(&KEY_ACCESS),
            GrantTarget::Named { kind, .. } if kind == "Channels" => {
                vec!["subscribe and publish (&)".into()]
            }
            _ => strings(&COMMAND_CATEGORIES),
        }
    }

    fn grant(
        &self,
        privileges: &[String],
        target: &GrantTarget,
        user: &DatabaseUser,
        _grant_option: bool,
    ) -> Result<UserStatement, UserRefusal> {
        let name = checked(&user.name, "A name")?;
        let allowed = self.privileges(target);
        if privileges.is_empty() {
            return Err(UserRefusal::new("Pick what it may do."));
        }
        if let Some(privilege) = privileges.iter().find(|it| !allowed.contains(it)) {
            return Err(UserRefusal(format!("{privilege} isn't one of Redis's rules here.")));
        }
        let has = |it: &str| privileges.iter().any(|p| p == it);
        let rules: Vec<String> = match target {
            GrantTarget::Named { kind, name: pattern } if kind == "Keys" => {
                let pattern = checked(pattern, "A key pattern")?;
                let both = has(KEY_ACCESS[0]) || (has(KEY_ACCESS[1]) && has(KEY_ACCESS[2]));
                vec![if both {
                    format!("~{pattern}")
                } else if has(KEY_ACCESS[1]) {
                    format!("%R~{pattern}")
                } else {
                    format!("%W~{pattern}")
                }]
            }
            GrantTarget::Named { kind, name: pattern } if kind == "Channels" => {
                vec![format!("&{}", checked(pattern, "A channel pattern")?)]
            }
            _ => privileges.to_vec(),
        };
        let mut words = strings(&["ACL", "SETUSER", name]);
        words.extend(rules);
        Ok(UserStatement::new(line(&words)))
    }

    /// A row of rules taken back whole: its commands (nocommands), keys
    /// (resetkeys), channels (resetchannels), selectors (clearselectors).
    fn revoke(&self, grant: &DatabaseGrant, user: &DatabaseUser) -> Option<UserStatement> {
        let rule = match grant.kind.as_str() {
            "commands" => "nocommands",
            "keys" => "resetkeys",
            "channels" => "resetchannels",
            "selector" => "clearselectors",
            _ => return None,
        };
        let name = checked(&user.name, "A name").ok()?;
        Some(UserStatement::new(line(&strings(&["ACL", "SETUSER", name, rule]))))
    }

    fn role_candidates(&self, _user: &DatabaseUser, _users: &[DatabaseUser]) -> Vec<DatabaseUser> {
        Vec::new()
    }

    fn grant_role(
        &self,
        _role: &DatabaseUser,
        _user: &DatabaseUser,
    ) -> Result<UserStatement, UserRefusal> {
        Err(UserRefusal::new("Redis has no roles."))
    }

    fn drop(&self, user: &DatabaseUser) -> Result<UserStatement, UserRefusal> {
        Ok(UserStatement::new(line(&strings(&["ACL", "DELUSER", checked(&user.name, "A name")?]))))
    }
}
