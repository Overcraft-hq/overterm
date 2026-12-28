//! Oracle's users, roles and grants as its dictionary lists them (Swift's
//! `OracleOps.users`, `.grants` and their statements): `dba_users` without a
//! password column, the roles made here and Oracle's few a user is usually
//! given, who is granted which; a user's system privileges, roles and object
//! grants — `dba_*`, else this user's own through `user_*`. Pure: the driver
//! asks, these read.

use std::collections::HashMap;

use overterm_database::dialect::TableName;
use overterm_database::monitoring::{MonitorGap, ResultRow};
use overterm_database::result::QueryResult;
use overterm_database::users::{DatabaseGrant, DatabaseUser, GrantTarget};

use crate::users::MAINTAINED;

/// Users that aren't Oracle's own; no password column is asked for.
pub const USERS_SQL: &str =
    "SELECT username AS name, account_status, expiry_date, profile, authentication_type, common
FROM dba_users WHERE oracle_maintained = 'N' ORDER BY username";

/// The roles made here, and Oracle's few a user is usually given.
pub const ROLES_SQL: &str = "SELECT role AS name, authentication_type, oracle_maintained FROM dba_roles
WHERE oracle_maintained = 'N' OR role IN ('CONNECT', 'RESOURCE', 'DBA', 'SELECT_CATALOG_ROLE', 'EXECUTE_CATALOG_ROLE', 'DB_DEVELOPER_ROLE')
ORDER BY role";

pub const ROLE_GRANTS_SQL: &str = "SELECT grantee, granted_role FROM dba_role_privs";

/// A user's or role's grants; `name` is a literal.
pub fn grants_sql(name: &str) -> String {
    format!(
        "SELECT 'system' AS kind, privilege, admin_option AS grantable, NULL AS owner, NULL AS object_name FROM dba_sys_privs WHERE grantee = {name}
UNION ALL SELECT 'role', granted_role, admin_option, NULL, NULL FROM dba_role_privs WHERE grantee = {name}
UNION ALL SELECT LOWER(type), privilege, grantable, owner, table_name FROM dba_tab_privs WHERE grantee = {name}
ORDER BY 1, 4, 5, 2"
    )
}

/// This user's own, which every user may read.
pub const OWN_GRANTS_SQL: &str = "SELECT 'system' AS kind, privilege, admin_option AS grantable, NULL AS owner, NULL AS object_name FROM user_sys_privs
UNION ALL SELECT 'role', granted_role, admin_option, NULL, NULL FROM user_role_privs
UNION ALL SELECT LOWER(type), privilege, grantable, owner, table_name FROM user_tab_privs WHERE grantee = USER
ORDER BY 1, 4, 5, 2";

fn grant_fix(user: &str) -> String {
    let who = if user.is_empty() { "<this user>".to_string() } else { user.to_uppercase() };
    format!("GRANT SELECT_CATALOG_ROLE TO {who}; (by a DBA)")
}

/// The users that couldn't be read, and the grant that reads them.
pub fn users_unread(error: &str, user: &str) -> MonitorGap {
    MonitorGap {
        reason: format!("This user may not read Oracle's users (dba_users): {error}"),
        fix: Some(grant_fix(user)),
    }
}

/// Another's grants that couldn't be read, and the grant that reads them.
pub fn grants_unread(error: &str, user: &str) -> MonitorGap {
    MonitorGap {
        reason: format!(
            "This user may not read another's grants (dba_sys_privs, dba_tab_privs): {error}"
        ),
        fix: Some(grant_fix(user)),
    }
}

/// The users, then the roles, each with the roles it is granted.
pub fn users(
    users: &QueryResult,
    roles: &QueryResult,
    memberships: &QueryResult,
) -> Vec<DatabaseUser> {
    let mut member_of: HashMap<String, Vec<String>> = HashMap::new();
    for row in ResultRow::rows(memberships) {
        let (Some(grantee), Some(role)) = (row.get("grantee"), row.get("granted_role")) else {
            continue;
        };
        member_of.entry(grantee.to_string()).or_default().push(role.to_string());
    }
    let roles_of = |name: &str| {
        let mut roles = member_of.get(name).cloned().unwrap_or_default();
        roles.sort();
        roles
    };
    let mut out: Vec<DatabaseUser> = ResultRow::rows(users)
        .into_iter()
        .map(|row| {
            let name = row.get("name").unwrap_or_default();
            let status = row.get("account_status").unwrap_or("OPEN");
            let authentication =
                row.get("authentication_type").unwrap_or("PASSWORD").to_uppercase();
            let mut attributes = Vec::new();
            if status != "OPEN" {
                attributes.push(status.to_lowercase());
            }
            if authentication == "NONE" {
                attributes.push("schema only — no password".to_string());
            } else if authentication != "PASSWORD" {
                attributes.push(authentication.to_lowercase());
            }
            if let Some(profile) = row.get("profile").filter(|it| *it != "DEFAULT") {
                attributes.push(format!("profile {profile}"));
            }
            if row.get("common") == Some("YES") {
                attributes.push("common".into());
            }
            let mut user = DatabaseUser::new(name);
            user.can_login = status == "OPEN" && authentication != "NONE";
            user.attributes = attributes;
            user.valid_until = row.get("expiry_date").map(str::to_string);
            user.member_of = roles_of(name);
            user
        })
        .collect();
    out.extend(ResultRow::rows(roles).into_iter().map(|row| {
        let name = row.get("name").unwrap_or_default();
        let mut attributes = Vec::new();
        if row.get("oracle_maintained") == Some("Y") {
            attributes.push(MAINTAINED.to_string());
        }
        if let Some(authentication) =
            row.get("authentication_type").filter(|it| !["NONE", ""].contains(it))
        {
            attributes.push(format!("needs {}", authentication.to_lowercase()));
        }
        let mut role = DatabaseUser::new(name);
        role.is_role = true;
        role.can_login = false;
        role.attributes = attributes;
        role.member_of = roles_of(name);
        role
    }));
    out
}

/// A system privilege a grant each; a role each; an object's privileges together.
pub fn grants(result: &QueryResult) -> Vec<DatabaseGrant> {
    let mut out: Vec<DatabaseGrant> = Vec::new();
    let mut objects: HashMap<String, usize> = HashMap::new();
    for row in ResultRow::rows(result) {
        let (Some(kind), Some(privilege)) = (row.get("kind"), row.get("privilege")) else {
            continue;
        };
        let grantable = row.get("grantable") == Some("YES");
        match kind {
            "system" => out.push(DatabaseGrant {
                kind: "system".into(),
                object: privilege.into(),
                privileges: vec![privilege.into()],
                grantable,
                target: Some(GrantTarget::Server),
            }),
            "role" => out.push(DatabaseGrant {
                kind: "role".into(),
                object: privilege.into(),
                privileges: vec!["MEMBER".into()],
                grantable,
                target: None,
            }),
            _ => {
                let owner = row.get("owner").unwrap_or_default();
                let name = row.get("object_name").unwrap_or_default();
                let object =
                    if owner.is_empty() { name.to_string() } else { format!("{owner}.{name}") };
                let id = format!("{kind} {object}");
                if let Some(at) = objects.get(&id) {
                    out[*at].privileges.push(privilege.into());
                    out[*at].grantable |= grantable;
                } else {
                    objects.insert(id, out.len());
                    let target = matches!(kind, "table" | "view").then(|| {
                        GrantTarget::Table(TableName {
                            schema: Some(owner.to_string()),
                            name: name.to_string(),
                        })
                    });
                    out.push(DatabaseGrant {
                        kind: kind.into(),
                        object,
                        privileges: vec![privilege.into()],
                        grantable,
                        target,
                    });
                }
            }
        }
    }
    out
}
