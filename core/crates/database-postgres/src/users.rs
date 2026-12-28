//! PostgreSQL's and Redshift's users and roles (Swift's `PostgresDriver:
//! DatabaseUserManagement` and `PostgresOps`): the statements that list them
//! and their grants, and their answers read. `pg_roles`, never `pg_authid`;
//! no password column is asked for. Pure: the driver asks, these read; the
//! statements that change users are `overterm_database::users`'.

use overterm_database::dialect::TableName;
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;
use overterm_database::users::{DatabaseGrant, DatabaseUser, GrantTarget, json_strings};

pub const USERS_SQL: &str = "SELECT r.rolname AS name, r.rolsuper, r.rolinherit, r.rolcreaterole, r.rolcreatedb, r.rolcanlogin, r.rolreplication, r.rolbypassrls,
  r.rolconnlimit, r.rolvaliduntil::text AS valid_until,
  COALESCE((SELECT array_to_json(array_agg(b.rolname ORDER BY b.rolname))::text
     FROM pg_auth_members m JOIN pg_roles b ON b.oid = m.roleid WHERE m.member = r.oid), '[]') AS member_of
FROM pg_roles r WHERE r.rolname !~ '^pg_' ORDER BY r.rolcanlogin DESC, r.rolname";

pub const REDSHIFT_USERS_SQL: &str = "SELECT usename AS name, usesuper AS rolsuper, usecreatedb AS rolcreatedb, valuntil::text AS valid_until FROM pg_user ORDER BY usename";

pub const REDSHIFT_GROUPS_SQL: &str = "SELECT g.groname AS role, u.usename AS member FROM pg_group g LEFT JOIN pg_user u ON u.usesysid = ANY(g.grolist)";

/// What a role may do, from the catalog's ACLs (readable by anyone), and what
/// it owns — in the connection's database, plus every database's. `name` is
/// a literal.
pub fn grants_sql(name: &str) -> String {
    let system =
        "n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\\_%'";
    let privileges = "string_agg(a.privilege_type, ', ' ORDER BY a.privilege_type) AS privileges, bool_or(a.is_grantable) AS grantable";
    format!(
        "WITH r AS (SELECT oid FROM pg_roles WHERE rolname = {name})
SELECT 'database' AS kind, d.datname AS object, NULL::text AS schema_name, d.datname::text AS object_name, {privileges}
  FROM pg_database d, aclexplode(d.datacl) a, r WHERE a.grantee = r.oid GROUP BY d.datname
UNION ALL SELECT 'owner', 'database ' || d.datname, NULL, NULL, 'OWNER', false FROM pg_database d, r WHERE d.datdba = r.oid
UNION ALL SELECT 'schema', n.nspname, NULL, n.nspname::text, {privileges}
  FROM pg_namespace n, aclexplode(n.nspacl) a, r WHERE a.grantee = r.oid GROUP BY n.nspname
UNION ALL SELECT 'owner', 'schema ' || n.nspname, NULL, NULL, 'OWNER', false FROM pg_namespace n, r WHERE n.nspowner = r.oid AND {system}
UNION ALL SELECT 'table', n.nspname || '.' || c.relname, n.nspname::text, c.relname::text, {privileges}
  FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace, aclexplode(c.relacl) a, r
  WHERE a.grantee = r.oid AND c.relkind IN ('r', 'v', 'm', 'p', 'f') GROUP BY n.nspname, c.relname
UNION ALL SELECT 'owner', 'table ' || n.nspname || '.' || c.relname, NULL, NULL, 'OWNER', false
  FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace, r
  WHERE c.relowner = r.oid AND c.relkind IN ('r', 'v', 'm', 'p', 'f') AND {system}
UNION ALL SELECT 'role', b.rolname, NULL, NULL, 'MEMBER', m.admin_option FROM pg_auth_members m JOIN pg_roles b ON b.oid = m.roleid, r
  WHERE m.member = r.oid
ORDER BY 1, 2"
    )
}

/// Redshift's table privileges; `name` is a literal.
pub fn redshift_grants_sql(name: &str) -> String {
    format!(
        "SELECT 'table' AS kind, namespace_name || '.' || relation_name AS object, namespace_name AS schema_name, relation_name AS object_name,
  LISTAGG(privilege_type, ', ') WITHIN GROUP (ORDER BY privilege_type) AS privileges, bool_or(admin_option) AS grantable
FROM svv_relation_privileges WHERE identity_name = {name} GROUP BY namespace_name, relation_name ORDER BY 2"
    )
}

/// What a Redshift grants read that failed says.
pub fn redshift_grants_unread(message: &str) -> String {
    format!("Redshift's svv_relation_privileges couldn't be read: {message}")
}

fn valid_until(row: &ResultRow) -> Option<String> {
    row.get("valid_until").filter(|it| *it != "infinity").map(str::to_string)
}

pub fn users(result: &QueryResult) -> Vec<DatabaseUser> {
    ResultRow::rows(result)
        .iter()
        .map(|row| {
            let mut attributes = Vec::new();
            for (column, words) in [
                ("rolcreatedb", "creates databases"),
                ("rolcreaterole", "creates roles"),
                ("rolreplication", "replication"),
                ("rolbypassrls", "bypasses row security"),
            ] {
                if row.bool(column) {
                    attributes.push(words.to_string());
                }
            }
            if row.get("rolinherit").is_some() && !row.bool("rolinherit") {
                attributes.push("doesn't inherit".into());
            }
            let login = row.bool("rolcanlogin");
            let mut user = DatabaseUser::new(row.get("name").unwrap_or_default());
            user.is_role = !login;
            user.can_login = login;
            user.superuser = row.bool("rolsuper");
            user.attributes = attributes;
            user.valid_until = valid_until(row);
            user.connection_limit = row.int("rolconnlimit").filter(|it| *it >= 0);
            user.member_of = row.get("member_of").map(json_strings).unwrap_or_default();
            user
        })
        .collect()
}

pub fn redshift_users(users: &QueryResult, groups: &QueryResult) -> Vec<DatabaseUser> {
    let mut memberships: std::collections::HashMap<String, Vec<String>> = Default::default();
    let mut group_names: Vec<String> = Vec::new();
    for row in ResultRow::rows(groups) {
        let Some(group) = row.get("role") else { continue };
        if !group_names.iter().any(|it| it == group) {
            group_names.push(group.to_string());
        }
        if let Some(member) = row.get("member") {
            memberships.entry(member.to_string()).or_default().push(group.to_string());
        }
    }
    let mut out: Vec<DatabaseUser> = ResultRow::rows(users)
        .iter()
        .map(|row| {
            let name = row.get("name").unwrap_or_default();
            let mut user = DatabaseUser::new(name);
            user.superuser = row.bool("rolsuper");
            if row.bool("rolcreatedb") {
                user.attributes.push("creates databases".into());
            }
            user.valid_until = valid_until(row);
            let mut member_of = memberships.get(name).cloned().unwrap_or_default();
            member_of.sort();
            user.member_of = member_of;
            user
        })
        .collect();
    group_names.sort();
    out.extend(group_names.into_iter().map(|name| {
        let mut group = DatabaseUser::new(name);
        group.is_role = true;
        group.can_login = false;
        group
    }));
    out
}

/// Swift's `CharacterSet.whitespaces`, as a privilege's words are trimmed.
fn is_blank(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

pub fn grants(result: &QueryResult) -> Vec<DatabaseGrant> {
    ResultRow::rows(result)
        .iter()
        .map(|row| {
            let kind = row.get("kind").unwrap_or_default().to_string();
            let target = row.get("object_name").and_then(|name| match kind.as_str() {
                "database" => Some(GrantTarget::Database(name.into())),
                "schema" => Some(GrantTarget::Schema(name.into())),
                "table" => Some(GrantTarget::Table(TableName {
                    schema: row.get("schema_name").map(str::to_string),
                    name: name.into(),
                })),
                _ => None,
            });
            DatabaseGrant {
                kind,
                object: row.get("object").unwrap_or_default().into(),
                // Swift's `split(separator: ",")`: empty parts left out.
                privileges: row
                    .get("privileges")
                    .unwrap_or_default()
                    .split(',')
                    .filter(|it| !it.is_empty())
                    .map(|it| it.trim_matches(is_blank).to_string())
                    .collect(),
                grantable: row.bool("grantable"),
                target,
            }
        })
        .collect()
}
