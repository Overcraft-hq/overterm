//! MySQL's and MariaDB's users and roles (Swift's `MySQLDriver:
//! DatabaseUserManagement` and `MySQLOps`): the statements that list them,
//! and their answers read — SHOW GRANTS' lines with any password's hash cut
//! out before anything reads them. Never `authentication_string` (or
//! `Password`). Pure: the driver asks, these read; the statements that change
//! users are `overterm_database::users`'.

use std::collections::{BTreeSet, HashMap};

use overterm_database::dialect::TableName;
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;
use overterm_database::users::{DatabaseGrant, DatabaseUser, GrantTarget, UserDialect, account};

pub const MYSQL_USERS_SQL: &str = "SELECT User AS name, Host AS host, account_locked AS locked, password_expired AS expired, Super_priv AS super,
  max_user_connections AS max_connections, plugin
FROM mysql.user ORDER BY User, Host";

/// MariaDB's mysql.user is a view; whether an account is locked is in
/// global_priv's JSON.
pub const MARIA_USERS_SQL: &str = "SELECT u.User AS name, u.Host AS host, u.is_role, COALESCE(JSON_VALUE(g.Priv, '$.account_locked'), 'false') AS locked,
  u.password_expired AS expired, u.Super_priv AS super, u.max_user_connections AS max_connections, u.plugin
FROM mysql.user u LEFT JOIN mysql.global_priv g ON g.User = u.User AND g.Host = u.Host
ORDER BY u.is_role, u.User, u.Host";

pub const MYSQL_ROLES_SQL: &str = "SELECT FROM_USER AS role, FROM_HOST AS role_host, TO_USER AS member, TO_HOST AS member_host FROM mysql.role_edges";

pub const MARIA_ROLES_SQL: &str =
    "SELECT Role AS role, User AS member, Host AS member_host FROM mysql.roles_mapping";

/// A user's grants, as the server says them.
pub fn grants_sql(user: &DatabaseUser, dialect: UserDialect) -> String {
    format!("SHOW GRANTS FOR {}", account(user, dialect))
}

pub const USERS_UNREAD_FIX: &str = "GRANT SELECT ON mysql.* TO <this user>; (by an administrator)";

pub fn users_unread(message: &str) -> String {
    format!("This user may not read the users' catalog (mysql.user): {message}")
}

pub fn grants_unread(message: &str) -> String {
    format!("This user may not read another's grants: {message}")
}

pub fn users(result: &QueryResult, roles: &QueryResult) -> Vec<DatabaseUser> {
    let mut member_of: HashMap<String, Vec<String>> = HashMap::new();
    let mut role_accounts: BTreeSet<String> = BTreeSet::new();
    for row in ResultRow::rows(roles) {
        let (Some(role), Some(member)) = (row.get("role"), row.get("member")) else { continue };
        let role_name = match row.get("role_host") {
            Some(host) => format!("{role}@{host}"),
            None => role.to_string(),
        };
        role_accounts.insert(role_name.clone());
        member_of
            .entry(format!("{member}@{}", row.get("member_host").unwrap_or("%")))
            .or_default()
            .push(role_name);
    }
    ResultRow::rows(result)
        .iter()
        .map(|row| {
            let name = row.get("name").unwrap_or_default();
            let host = row.get("host").unwrap_or("%");
            let said_role = row.get("is_role").is_some();
            let is_role = if said_role {
                row.bool("is_role")
            } else {
                role_accounts.contains(&format!("{name}@{host}"))
            };
            let mut attributes = Vec::new();
            if row.bool("locked") {
                attributes.push("locked".to_string());
            }
            if row.bool("expired") {
                attributes.push("password expired".to_string());
            }
            if let Some(plugin) = row.get("plugin").filter(|it| !it.is_empty() && !is_role) {
                attributes.push(plugin.to_string());
            }
            let mut user = DatabaseUser::new(name);
            user.host = (!(is_role && said_role)).then(|| host.to_string());
            user.is_role = is_role;
            user.can_login = !is_role && !row.bool("locked");
            user.superuser = row.bool("super");
            user.attributes = attributes;
            user.connection_limit = row.int("max_connections").filter(|it| *it > 0);
            let mut roles = member_of.get(&format!("{name}@{host}")).cloned().unwrap_or_default();
            roles.sort();
            user.member_of = roles;
            user
        })
        .collect()
}

/// SHOW GRANTS' lines as grants — a password's hash (MariaDB's `IDENTIFIED
/// BY PASSWORD '*…'`, `IDENTIFIED VIA … USING '…'`) cut out first.
pub fn grants(lines: &[String]) -> Vec<DatabaseGrant> {
    lines
        .iter()
        .filter_map(|raw| {
            let line = redact(raw);
            if !line.to_uppercase().starts_with("GRANT ") {
                return None;
            }
            let body: String = line.chars().skip(6).collect();
            let outside = upper_outside(&body);
            let grantable =
                outside.contains(" WITH GRANT OPTION") || outside.contains(" WITH ADMIN OPTION");
            let to = find(" TO ", &body)?;
            let head = &body[..to.0];
            let Some(on) = find(" ON ", head) else {
                // A role: GRANT `r`@`%` TO …
                return Some(DatabaseGrant {
                    kind: "role".into(),
                    object: unquote(head),
                    privileges: vec!["MEMBER".into()],
                    grantable,
                    target: None,
                });
            };
            let privileges = split_top(&head[..on.0]);
            let object = head[on.1..].trim_matches(is_blank).to_string();
            let upper = object.to_uppercase();
            let kind = if object == "*.*" {
                "server"
            } else if object.ends_with(".*") {
                "database"
            } else if upper.starts_with("PROCEDURE ") || upper.starts_with("FUNCTION ") {
                "routine"
            } else {
                "table"
            };
            Some(DatabaseGrant {
                kind: kind.into(),
                object: unquote(&object),
                privileges,
                grantable,
                target: target(&object),
            })
        })
        .collect()
}

/// `*.*`, `` `db`.* ``, `` `db`.`t` `` as a target; `None` for a routine's.
pub fn target(object: &str) -> Option<GrantTarget> {
    if object == "*.*" {
        return Some(GrantTarget::Server);
    }
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = object.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '`' {
            if quoted && chars.peek() == Some(&'`') {
                current.push('`');
                chars.next();
            } else {
                quoted = !quoted;
            }
        } else if c == '.' && !quoted {
            parts.push(std::mem::take(&mut current));
        } else if c == ' ' && !quoted {
            return None;
        } else {
            current.push(c);
        }
    }
    parts.push(current);
    let [database, name] = parts.as_slice() else { return None };
    if database.is_empty() {
        return None;
    }
    Some(if name == "*" {
        GrantTarget::Database(database.clone())
    } else {
        GrantTarget::Table(TableName { schema: Some(database.clone()), name: name.clone() })
    })
}

/// A line with `IDENTIFIED …` (and whatever secret follows) removed, up to
/// the grant's own options (`WITH GRANT OPTION`, `WITH ADMIN OPTION`, `WITH
/// MAX_…`) or the end — scanned outside quoted names and strings. Never up to
/// any `WITH`: `IDENTIFIED WITH plugin AS '*hash'` has one.
pub fn redact(line: &str) -> String {
    let Some(identified) = find(" IDENTIFIED ", line) else { return line.to_string() };
    let kept = &line[..identified.0];
    let rest = &line[identified.0..];
    let first = [" WITH GRANT OPTION", " WITH ADMIN OPTION", " WITH MAX_"]
        .iter()
        .filter_map(|it| find(it, rest))
        .map(|it| it.0)
        .min();
    match first {
        Some(at) => format!("{kept}{}", &rest[at..]),
        None => kept.to_string(),
    }
}

/// Where `word` (upper-case) is in `text`, outside `…`, '…' and "…": its
/// start and end, as byte offsets.
fn find(word: &str, text: &str) -> Option<(usize, usize)> {
    let mut quote: Option<char> = None;
    let length = word.chars().count();
    for (at, c) in text.char_indices() {
        if let Some(open) = quote {
            if c == open {
                quote = None;
            }
        } else if c == '`' || c == '\'' || c == '"' {
            quote = Some(c);
        } else {
            let mut ahead = text[at..].char_indices();
            let upper: String = text[at..].chars().take(length).collect::<String>().to_uppercase();
            if upper == word {
                let end = ahead.nth(length).map_or(text.len(), |(it, _)| at + it);
                return Some((at, end));
            }
        }
    }
    None
}

fn upper_outside(text: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    for c in text.chars() {
        if let Some(open) = quote {
            if c == open {
                quote = None;
            }
            out.push(' ');
        } else if c == '`' || c == '\'' || c == '"' {
            quote = Some(c);
            out.push(' ');
        } else {
            out.extend(c.to_uppercase());
        }
    }
    out
}

/// `SELECT, INSERT (a, b)` → ["SELECT", "INSERT (a, b)"].
fn split_top(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i64;
    let mut current = String::new();
    for c in text.chars() {
        if c == '(' {
            depth += 1;
        }
        if c == ')' {
            depth -= 1;
        }
        if c == ',' && depth == 0 {
            parts.push(current.trim_matches(is_blank).to_string());
            current.clear();
        } else {
            current.push(c);
        }
    }
    let last = current.trim_matches(is_blank);
    if !last.is_empty() {
        parts.push(last.to_string());
    }
    parts
}

fn unquote(text: &str) -> String {
    text.replace('`', "").trim_matches(is_blank).to_string()
}

/// Swift's `CharacterSet.whitespaces`.
fn is_blank(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}
