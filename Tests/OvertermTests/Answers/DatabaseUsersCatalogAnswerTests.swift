import XCTest

@testable import OvertermDatabase

/// ClickHouse's and Oracle's users, roles and grants as their catalogs list
/// them, for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// `ClickHouseOps.users`/`.grants`, `OracleOps.users`/`.grants` and the
/// statements that read them.
final class DatabaseUsersCatalogAnswerTests: XCTestCase {
    private static func optional(_ value: Any?) -> Any { value ?? NSNull() }

    static func user(_ user: DatabaseUser) -> [String: Any] {
        [
            "name": user.name, "host": optional(user.host), "role": user.isRole, "login": user.canLogin, "superuser": user.superuser,
            "attributes": user.attributes, "valid-until": optional(user.validUntil), "limit": optional(user.connectionLimit), "member-of": user.memberOf,
        ]
    }

    static func target(_ target: GrantTarget?) -> Any {
        guard let target else { return NSNull() }
        switch target {
        case .server: return ["server"]
        case .database(let name): return ["database", name]
        case .schema(let name): return ["schema", name]
        case .allTables(let name): return ["all-tables", name]
        case .table(let table): return ["table", optional(table.schema), table.name]
        case .named(let kind, let name): return ["named", kind, name]
        }
    }

    static func grant(_ grant: DatabaseGrant) -> [String: Any] {
        ["kind": grant.kind, "object": grant.object, "privileges": grant.privileges, "grantable": grant.grantable, "target": target(grant.target)]
    }

    static func result(_ columns: [String], _ rows: [[String?]]) -> QueryResult { QueryResult(columns: columns, rows: rows) }

    static func shape(_ result: QueryResult) -> [String: Any] {
        ["columns": result.columns, "rows": result.rows.map { row in row.map { $0.map { $0 as Any } ?? NSNull() } }]
    }

    func testOracleCatalog() {
        var cases: [SharedAnswers.Case] = []
        cases.append(SharedAnswers.Case(["sql": "users"], OracleOps.usersSQL))
        cases.append(SharedAnswers.Case(["sql": "roles"], OracleOps.rolesSQL))
        cases.append(SharedAnswers.Case(["sql": "role-grants"], OracleOps.roleGrantsSQL))
        cases.append(SharedAnswers.Case(["sql": "grants"], OracleOps.grantsSQL(DatabaseDrivers.literal("o'brien"))))
        cases.append(SharedAnswers.Case(["sql": "own-grants"], OracleOps.ownGrantsSQL))
        let users = Self.result(
            ["name", "account_status", "expiry_date", "profile", "authentication_type", "common"],
            [
                ["APP", "OPEN", "2027-01-31", "DEFAULT", "PASSWORD", "NO"], ["LOCKED_ONE", "LOCKED(TIMED)", nil, "APP_PROFILE", "password", "YES"],
                ["SCHEMA_ONLY", "OPEN", nil, "DEFAULT", "NONE", "NO"], ["EXT", "EXPIRED & LOCKED", nil, nil, "EXTERNAL", nil], ["X", nil, nil, nil, nil, nil],
                [nil, "OPEN", nil, "DEFAULT", "GLOBAL", "NO"],
            ])
        let roles = Self.result(
            ["name", "authentication_type", "oracle_maintained"],
            [["APP_ROLE", "NONE", "N"], ["DBA", "NONE", "Y"], ["SECURE", "PASSWORD", "N"], ["ODD", "", nil], [nil, nil, nil]])
        let memberships = Self.result(
            ["grantee", "granted_role"],
            [["APP", "CONNECT"], ["APP", "APP_ROLE"], ["APP_ROLE", "RESOURCE"], ["LOCKED_ONE", "DBA"], [nil, "X"], ["APP", nil]])
        cases.append(
            SharedAnswers.Case(
                ["users": Self.shape(users), "roles": Self.shape(roles), "memberships": Self.shape(memberships)],
                OracleOps.users(users, roles: roles, memberships: memberships).map(Self.user)))
        cases.append(
            SharedAnswers.Case(
                ["users": Self.shape(users), "roles": Self.shape(roles), "memberships": Self.shape(QueryResult())],
                OracleOps.users(users, roles: roles, memberships: QueryResult()).map(Self.user)))
        let grants = Self.result(
            ["kind", "privilege", "grantable", "owner", "object_name"],
            [
                ["system", "CREATE SESSION", "NO", nil, nil], ["system", "CREATE TABLE", "YES", nil, nil], ["role", "CONNECT", "NO", nil, nil],
                ["role", "DBA", "YES", nil, nil], ["table", "SELECT", "NO", "SHOP", "ORDERS"], ["table", "UPDATE", "YES", "SHOP", "ORDERS"],
                ["view", "SELECT", "NO", "SHOP", "RECENT"], ["procedure", "EXECUTE", "NO", "SHOP", "TIDY"], ["table", "SELECT", "NO", nil, "LOOSE"],
                ["table", "INSERT", "NO", "", "LOOSE"], [nil, "SELECT", "NO", nil, nil], ["table", nil, "NO", "SHOP", "ORDERS"],
            ])
        cases.append(SharedAnswers.Case(["grants": Self.shape(grants)], OracleOps.grants(grants).map(Self.grant)))
        SharedAnswers.check("database", "users-oracle-read", cases)
    }

    func testClickHouseCatalog() {
        var cases: [SharedAnswers.Case] = []
        cases.append(SharedAnswers.Case(["sql": "users"], ClickHouseOps.usersSQL))
        let users = Self.result(
            ["name", "storage", "auth", "hosts", "default_database"],
            [
                ["ann", "local_directory", "sha256_password", "::/0", "shop"], ["default", "users_xml", "no_password", "", ""],
                ["ldapper", "ldap", "ldap", "10.0.0.0/8, localhost", nil], ["bare", nil, nil, nil, nil], [nil, "replicated", "plaintext_password", "::1", "x"],
            ])
        let roles = Self.result(["name", "storage"], [["readers", "local_directory"], ["xml_role", "users_xml"], ["ldap_role", "ldap"], [nil, nil]])
        let memberships = Self.result(
            ["user_name", "role_name", "granted_role_name"],
            [["ann", nil, "readers"], ["ann", nil, "writers"], [nil, "readers", "base"], [nil, nil, "orphan"], ["bare", nil, nil], ["ann", nil, "admin"]])
        cases.append(
            SharedAnswers.Case(
                ["users": Self.shape(users), "roles": Self.shape(roles), "memberships": Self.shape(memberships)],
                ClickHouseOps.users(users, roles: roles, memberships: memberships).map(Self.user)))
        let grants = Self.result(
            ["access_type", "database", "table", "column", "is_partial_revoke", "grant_option"],
            [
                ["SHOW USERS", nil, nil, nil, "0", "0"], ["SELECT", "shop", nil, nil, "0", "1"], ["INSERT", "shop", nil, nil, "0", "0"],
                ["SELECT", "shop", "orders", "price", "0", "0"], ["SELECT", "shop", "orders", nil, "1", "0"], ["ALTER UPDATE", "shop", "orders", "", "0", "true"],
                ["SELECT", "", "orders", nil, "0", "0"], [nil, "shop", nil, nil, "0", "0"], ["DROP", "shop", "", nil, "false", "0"],
            ])
        let granted = Self.result(["granted_role_name", "with_admin_option"], [["readers", "0"], ["admin", "1"], [nil, "1"]])
        cases.append(SharedAnswers.Case(["grants": Self.shape(grants), "roles": Self.shape(granted)], ClickHouseOps.grants(grants, roles: granted).map(Self.grant)))
        cases.append(SharedAnswers.Case(["grants": Self.shape(QueryResult()), "roles": Self.shape(QueryResult())], ClickHouseOps.grants(QueryResult(), roles: QueryResult()).map(Self.grant)))
        SharedAnswers.check("database", "users-clickhouse-read", cases)
    }
}
