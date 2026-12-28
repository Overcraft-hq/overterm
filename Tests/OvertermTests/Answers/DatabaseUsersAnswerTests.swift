import XCTest

@testable import OvertermDatabase

/// Users and roles, for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// the statements that make, change and drop users and grants in each SQL
/// dialect, passwords never in the clear, what the sheets ask, and
/// PostgreSQL's and MySQL's catalogs read.
final class DatabaseUsersAnswerTests: XCTestCase {
    static let dialects: [(String, UserDialect)] = [("postgres", .postgres), ("redshift", .redshift), ("mysql", .mysql), ("mariadb", .mariadb)]
    static let salt = Data((0..<16).map { UInt8($0) })

    private static func optional(_ value: Any?) -> Any { value ?? NSNull() }

    static func statement(_ statement: UserStatement) -> [String: Any] { ["sql": statement.sql, "shown": statement.shown] }

    static func made(_ make: () throws -> Any) -> Any {
        do {
            return try make()
        } catch let refusal as UserStatements.Refusal {
            return ["refused": refusal.message]
        } catch {
            return ["refused": "\(error)"]
        }
    }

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

    /// The users the statements are made for.
    static let people: [String: DatabaseUser] = [
        "ann": DatabaseUser(name: "ann", host: "%"), "o'brien": DatabaseUser(name: "o'brien", host: "10.0.%"),
        "reader": DatabaseUser(name: "reader", host: "%", isRole: true, canLogin: false), "quoted\"name": DatabaseUser(name: "quoted\"name"),
        "blank": DatabaseUser(name: " \t"), "nul": DatabaseUser(name: "a\0b"), "nohost": DatabaseUser(name: "bob"),
    ]

    static let targets: [String: GrantTarget] = [
        "server": .server, "database": .database("shop"), "schema": .schema("public"), "all-tables": .allTables("sales"),
        "table": .table(TableName(schema: "shop", name: "or`ders")), "bare-table": .table(TableName(schema: nil, name: "t")), "empty-database": .database(" "),
        "named": .named(kind: "Vhost", name: "/"), "empty-table": .table(TableName(schema: "s", name: "")),
    ]

    func testStatements() {
        var cases: [SharedAnswers.Case] = []
        let newUsers: [(String, NewUser)] = [
            ("plain", NewUser(name: "ann", password: "s3cret'")), ("no-password", NewUser(name: "ann")),
            ("group", NewUser(name: "readers", login: false)),
            (
                "everything",
                NewUser(
                    name: "Ünïcode \"x\"", host: "", password: "p ä\u{00A0}ss", superuser: true, createDatabases: true, createRoles: true,
                    validUntil: " 2027-01-31 ")
            ),
            ("bad-date", NewUser(name: "ann", password: "x", validUntil: "2027-02-30")), ("leap", NewUser(name: "ann", password: "x", validUntil: "2028-02-29")),
            ("short-date", NewUser(name: "ann", password: "x", validUntil: "2027-1-5")), ("blank", NewUser(name: "  ", password: "x")),
            ("nul", NewUser(name: "a\0", password: "x")), ("host", NewUser(name: "ann", host: "localhost", password: "x\\y")),
            ("zero-year", NewUser(name: "ann", password: "x", validUntil: "0000-01-01")), ("month-13", NewUser(name: "ann", password: "x", validUntil: "2027-13-01")),
            ("words", NewUser(name: "ann", password: "x", validUntil: "tomorrow")), ("long-year", NewUser(name: "ann", password: "x", validUntil: "99999-01-01")),
        ]
        for (dialectName, dialect) in Self.dialects {
            for (name, user) in newUsers {
                cases.append(
                    SharedAnswers.Case(
                        ["dialect": dialectName, "create": name], Self.made { try UserStatements.create(user, dialect: dialect, salt: Self.salt).map(Self.statement) }))
            }
            for name in Self.people.keys.sorted() {
                let user = Self.people[name]!
                cases.append(SharedAnswers.Case(["dialect": dialectName, "account": name], UserStatements.account(user, dialect: dialect)))
                for password in ["n3w'", ""] {
                    cases.append(
                        SharedAnswers.Case(
                            ["dialect": dialectName, "password": name, "to": password],
                            Self.made { Self.statement(try UserStatements.password(of: user, to: password, dialect: dialect, salt: Self.salt)) }))
                }
                cases.append(SharedAnswers.Case(["dialect": dialectName, "drop": name], Self.made { Self.statement(try UserStatements.drop(user, dialect: dialect)) }))
                let role = Self.people["reader"]!
                cases.append(
                    SharedAnswers.Case(
                        ["dialect": dialectName, "grant-role": name], Self.made { Self.statement(try UserStatements.grantRole(user, to: role, dialect: dialect)) }))
                cases.append(
                    SharedAnswers.Case(
                        ["dialect": dialectName, "revoke-role": name], Self.made { Self.statement(try UserStatements.revokeRole(user, from: role, dialect: dialect)) }))
            }
            let asks: [([String], String, Bool)] = [
                (["SELECT"], "table", false), (["SELECT", "INSERT"], "table", true), (["SELECT", "ALL PRIVILEGES"], "table", false), (["ALL", "SELECT"], "schema", false),
                (["USAGE"], "schema", true), (["CONNECT"], "database", false), (["CREATE USER"], "server", false), ([], "database", false),
                (["DROP TABLE x; --"], "table", false), (["SELECT"], "bare-table", false), (["CREATE"], "empty-database", false), (["SELECT"], "named", false),
                (["SELECT"], "empty-table", false), (["TRUNCATE"], "all-tables", false), (["EVENT"], "database", false),
            ]
            for (privileges, target, option) in asks {
                let on = Self.targets[target]!
                let ann = Self.people["o'brien"]!
                cases.append(
                    SharedAnswers.Case(
                        ["dialect": dialectName, "grant": privileges, "on": target, "option": option] as [String: Any],
                        Self.made { Self.statement(try UserStatements.grant(privileges, on: on, to: ann, dialect: dialect, grantOption: option)) }))
                if !option {
                    cases.append(
                        SharedAnswers.Case(
                            ["dialect": dialectName, "revoke": privileges, "on": target] as [String: Any],
                            Self.made { Self.statement(try UserStatements.revoke(privileges, on: on, from: ann, dialect: dialect)) }))
                }
            }
            for name in Self.targets.keys.sorted() {
                cases.append(SharedAnswers.Case(["dialect": dialectName, "privileges": name], UserStatements.privileges(on: Self.targets[name]!, dialect: dialect)))
            }
            cases.append(SharedAnswers.Case(["dialect": dialectName, "target-kinds": true], UserStatements.targetKinds(dialect)))
        }
        for name in Self.targets.keys.sorted() {
            cases.append(SharedAnswers.Case(["title": name], Self.targets[name]!.title))
        }
        SharedAnswers.check("database", "users-statements", cases)
    }

    func testPasswordsNeverInTheClear() {
        var cases: [SharedAnswers.Case] = []
        for (password, salt, iterations) in [
            ("pencil", "W22ZaJ0SNY7soEsUEjb6gQ==", 4096), ("", "AAAA", 1), ("p ä\u{00A0}ss\u{00AD}", "c2FsdA==", 4096), ("ﬁ", "c2FsdA==", 2),
        ] {
            cases.append(
                SharedAnswers.Case(
                    ["scram": password, "salt": salt, "iterations": iterations] as [String: Any],
                    UserStatements.scramVerifier(password, salt: Data(base64Encoded: salt)!, iterations: iterations)))
        }
        for (password, user) in [("secret", "ann"), ("", ""), ("ä", "ü")] {
            cases.append(SharedAnswers.Case(["md5": password, "user": user], UserStatements.redshiftMD5(password, user: user)))
        }
        let scrubs: [(String, String, String)] = [
            ("ALTER USER 'a'@'%' IDENTIFIED BY 'hunter2'", "ALTER USER 'a'@'%' IDENTIFIED BY '••••••••'", "near 'hunter2' at line 1: hunter2 is bad"),
            ("CREATE ROLE \"x\" PASSWORD 'ab'", "CREATE ROLE \"x\" PASSWORD '••••••••'", "'ab' and ab"), ("DROP USER x", "DROP USER x", "DROP USER x failed"),
            ("A 'xyz' B", "A '••••••••' B", "said xyz and 'xyz'"), ("same", "same", "nothing"),
        ]
        for (sql, shown, message) in scrubs {
            cases.append(SharedAnswers.Case(["scrub": message, "sql": sql, "shown": shown], UserStatement(sql, shown: shown).scrub(message)))
        }
        cases.append(SharedAnswers.Case(["mask": true], UserStatements.mask))
        SharedAnswers.check("database", "users-passwords", cases)
    }

    func testTheSheets() {
        var cases: [SharedAnswers.Case] = []
        let users = Self.people.keys.sorted().map { Self.people[$0]! } + [DatabaseUser(name: "admins", isRole: true, canLogin: false)]
        for (dialectName, dialect) in Self.dialects {
            let maker = SQLUserStatements(dialect: dialect)
            let form = maker.form
            cases.append(
                SharedAnswers.Case(
                    ["dialect": dialectName, "form": true],
                    [
                        "account": Self.optional(form.account), "account-fill": Self.optional(form.accountFill), "login": form.login,
                        "superuser": Self.optional(form.superuser), "create-databases": form.createDatabases, "create-roles": form.createRoles,
                        "valid-until": form.validUntil, "password-note": form.passwordNote,
                        "grant-kinds": form.grantKinds.map { kind in
                            [
                                "title": kind.title,
                                "fields": kind.fields.map { field -> [Any] in
                                    switch field.fill {
                                    case .empty: [field.title, "empty"]
                                    case .database: [field.title, "database"]
                                    case .schema: [field.title, "schema"]
                                    case .text(let text): [field.title, "text", text]
                                    }
                                },
                            ] as [String: Any]
                        },
                        "grant-option": form.grantOption, "grants-note": Self.optional(form.grantsNote), "no-grants": form.noGrants, "noun": form.noun,
                        "sql": form.sql,
                    ] as [String: Any]))
            for name in ["ann", "reader"] {
                let user = Self.people[name]!
                for (actionName, action) in [("password", UserAction.password), ("grant", .grant), ("grant-role", .grantRole), ("drop", .drop)] {
                    cases.append(SharedAnswers.Case(["dialect": dialectName, "offers": actionName, "on": name], maker.offers(action, on: user)))
                }
            }
            for kind in form.grantKinds {
                for fields in [["shop", "orders"], ["only"], []] {
                    cases.append(SharedAnswers.Case(["dialect": dialectName, "target": kind.title, "fields": fields] as [String: Any], Self.target(maker.target(kind, fields: fields))))
                }
            }
            let grants: [DatabaseGrant] = [
                DatabaseGrant(kind: "role", object: "reader@%", privileges: ["MEMBER"]), DatabaseGrant(kind: "role", object: "admins", privileges: ["MEMBER"]),
                DatabaseGrant(kind: "server", object: "*.*", privileges: ["SELECT", "PROCESS", "NOPE"]),
                DatabaseGrant(kind: "database", object: "shop.*", privileges: ["SELECT", "EVENT"]), DatabaseGrant(kind: "database", object: "shop", privileges: ["CONNECT"]),
                DatabaseGrant(kind: "schema", object: "public", privileges: ["USAGE", "CREATE"]),
                DatabaseGrant(kind: "table", object: "s.t", privileges: ["SELECT"], target: .table(TableName(schema: "s", name: "t"))),
                DatabaseGrant(kind: "table", object: "s.t", privileges: ["SELECT"]), DatabaseGrant(kind: "owner", object: "table s.t", privileges: ["OWNER"]),
                DatabaseGrant(kind: "schema", object: "public", privileges: ["NOPE"]),
            ]
            for (index, grant) in grants.enumerated() {
                cases.append(
                    SharedAnswers.Case(
                        ["dialect": dialectName, "revoke-grant": index, "grant": Self.grant(grant)] as [String: Any],
                        Self.optional(maker.revoke(grant, from: Self.people["ann"]!).map(Self.statement))))
                cases.append(
                    SharedAnswers.Case(
                        ["dialect": dialectName, "revoke-target": index, "grant": Self.grant(grant)] as [String: Any],
                        Self.target(GrantTargets.target(of: grant, dialect: dialect))))
            }
            var member = Self.people["ann"]!
            member.memberOf = ["reader@%", "admins"]
            for who in [Self.people["ann"]!, member, Self.people["reader"]!] {
                cases.append(
                    SharedAnswers.Case(
                        ["dialect": dialectName, "role-candidates": Self.user(who)], maker.roleCandidates(for: who, among: users).map(\.display)))
            }
        }
        var roles = [DatabaseUser(name: "a"), DatabaseUser(name: "b", host: "h")]
        cases.append(SharedAnswers.Case(["roles-unread": true], roles.rolesUnread(true).map(Self.user)))
        roles[0].attributes = ["x"]
        cases.append(SharedAnswers.Case(["roles-unread": false], roles.rolesUnread(false).map(Self.user)))
        SharedAnswers.check("database", "users-sheets", cases)
    }

    func testRequests() {
        var cases: [SharedAnswers.Case] = []
        for text in [
            "PUT /api/users/ann {\"password\":\"x\"}", "NEW PUT /api/users/ann {\"a\": 1}", "DELETE /api/users/ann", "GET  /api/x   body with  spaces",
            "POST /notapi/x", "FETCH /api/x", "PUT", "", "NEW ", "new PUT /api/x", " PUT /api/x", "PATCH /api/x ", "NEW NEW PUT /api/x",
        ] {
            let request = UserRequest(text)
            cases.append(
                SharedAnswers.Case(
                    ["request": text],
                    request.map { ["new": $0.onlyNew, "method": $0.method, "path": $0.path, "body": Self.optional($0.body)] as [String: Any] } ?? NSNull()))
        }
        for object in [["password": "x\"y", "tags": "a/b"], [:], ["b": "2", "a": "1", "ä": "ü"]] {
            cases.append(SharedAnswers.Case(["json": object], UserRequest.json(object)))
        }
        SharedAnswers.check("database", "users-requests", cases)
    }

    func testPostgres() {
        var cases: [SharedAnswers.Case] = []
        cases.append(SharedAnswers.Case(["sql": "users"], PostgresOps.usersSQL))
        cases.append(SharedAnswers.Case(["sql": "redshift-users"], PostgresOps.redshiftUsersSQL))
        cases.append(SharedAnswers.Case(["sql": "redshift-groups"], PostgresOps.redshiftGroupsSQL))
        cases.append(SharedAnswers.Case(["sql": "grants"], PostgresOps.grantsSQL(DatabaseDrivers.literal("o'brien"))))
        cases.append(SharedAnswers.Case(["sql": "redshift-grants"], PostgresOps.redshiftGrantsSQL(DatabaseDrivers.literal("o'brien"))))
        let users = Self.result(
            [
                "name", "rolsuper", "rolinherit", "rolcreaterole", "rolcreatedb", "rolcanlogin", "rolreplication", "rolbypassrls", "rolconnlimit", "valid_until",
                "member_of",
            ],
            [
                ["postgres", "t", "t", "t", "t", "t", "t", "t", "-1", nil, "[]"], ["ann", "f", "f", "f", "t", "t", "f", "f", "5", "2027-01-31 00:00:00+00", "[\"readers\",\"writers\"]"],
                ["readers", "f", "t", "f", "f", "f", "f", "f", "-1", "infinity", "not json"], ["x", nil, nil, nil, nil, nil, nil, nil, nil, nil, nil],
                [nil, "f", "t", "f", "f", "f", "f", "f", "0", nil, "[1, \"a\"]"],
            ])
        cases.append(SharedAnswers.Case(["users": Self.shape(users)], PostgresOps.users(users).map(Self.user)))
        let redshift = Self.result(
            ["name", "rolsuper", "rolcreatedb", "valid_until"], [["rdsdb", "true", "true", "infinity"], ["ann", "false", "true", "2027-01-01"], ["bob", "f", "f", nil]])
        let groups = Self.result(["role", "member"], [["writers", "ann"], ["analysts", "ann"], ["analysts", "bob"], ["empty", nil], [nil, "bob"]])
        cases.append(
            SharedAnswers.Case(["redshift-users": Self.shape(redshift), "groups": Self.shape(groups)], PostgresOps.redshiftUsers(redshift, groups: groups).map(Self.user)))
        let grants = Self.result(
            ["kind", "object", "schema_name", "object_name", "privileges", "grantable"],
            [
                ["database", "shop", nil, "shop", "CONNECT, CREATE, TEMPORARY", "f"], ["owner", "database shop", nil, nil, "OWNER", "false"],
                ["schema", "public", nil, "public", "USAGE", "t"], ["table", "public.orders", "public", "orders", "DELETE, INSERT, SELECT", "true"],
                ["role", "readers", nil, nil, "MEMBER", "t"], ["table", "x", nil, "x", ",,SELECT, ,", "f"], [nil, nil, nil, nil, nil, nil],
            ])
        cases.append(SharedAnswers.Case(["grants": Self.shape(grants)], PostgresOps.grants(grants).map(Self.grant)))
        SharedAnswers.check("database", "users-postgres", cases)
    }

    func testMySQL() {
        var cases: [SharedAnswers.Case] = []
        cases.append(SharedAnswers.Case(["sql": "mysql-users"], MySQLOps.mysqlUsersSQL))
        cases.append(SharedAnswers.Case(["sql": "maria-users"], MySQLOps.mariaUsersSQL))
        cases.append(SharedAnswers.Case(["sql": "mysql-roles"], MySQLOps.mysqlRolesSQL))
        cases.append(SharedAnswers.Case(["sql": "maria-roles"], MySQLOps.mariaRolesSQL))
        let mysqlUsers = Self.result(
            ["name", "host", "locked", "expired", "super", "max_connections", "plugin"],
            [
                ["root", "localhost", "N", "N", "Y", "0", "caching_sha2_password"], ["app", "%", "Y", "Y", "N", "10", "mysql_native_password"],
                ["reader", "%", "Y", "N", "N", "0", "caching_sha2_password"], ["x", nil, nil, nil, nil, nil, ""],
            ])
        let mysqlRoles = Self.result(
            ["role", "role_host", "member", "member_host"], [["reader", "%", "app", "%"], ["admin", "%", "app", "%"], ["reader", "%", "x", nil], [nil, "%", "y", "%"]])
        cases.append(SharedAnswers.Case(["users": Self.shape(mysqlUsers), "roles": Self.shape(mysqlRoles)], MySQLOps.users(mysqlUsers, roles: mysqlRoles).map(Self.user)))
        let mariaUsers = Self.result(
            ["name", "host", "is_role", "locked", "expired", "super", "max_connections", "plugin"],
            [["root", "localhost", "N", "false", "N", "Y", "0", "mysql_native_password"], ["editor", "", "Y", "false", "N", "N", "0", ""], ["app", "%", "N", "true", "N", "N", "3", ""]])
        let mariaRoles = Self.result(["role", "member", "member_host"], [["editor", "app", "%"], ["editor", "root", "localhost"]])
        cases.append(SharedAnswers.Case(["users": Self.shape(mariaUsers), "roles": Self.shape(mariaRoles)], MySQLOps.users(mariaUsers, roles: mariaRoles).map(Self.user)))
        let lines = [
            "GRANT USAGE ON *.* TO `app`@`%`", "GRANT SELECT, INSERT, UPDATE (`a`, `b`) ON `shop`.* TO `app`@`%` WITH GRANT OPTION",
            "GRANT SELECT ON `shop`.`or``ders` TO `app`@`%`", "GRANT EXECUTE ON PROCEDURE `shop`.`p` TO `app`@`%`", "GRANT `reader`@`%`,`admin`@`%` TO `app`@`%`",
            "GRANT `editor` TO `app`@`%` WITH ADMIN OPTION", "GRANT ALL PRIVILEGES ON *.* TO `root`@`localhost` IDENTIFIED BY PASSWORD '*ABCDEF' WITH GRANT OPTION",
            "GRANT USAGE ON *.* TO `u`@`%` IDENTIFIED VIA ed25519 USING 'secret-hash'", "GRANT PROXY ON ''@'' TO 'root'@'localhost' WITH GRANT OPTION",
            "REVOKE SELECT ON *.* FROM x", "grant select on `a b`.* to x", "GRANT SELECT ON `x`.`y` TO 'it''s'@'%'",
            "GRANT SELECT ON `db`.`t` TO `u`@`%` IDENTIFIED WITH plugin AS '*h' WITH MAX_QUERIES_PER_HOUR 5",
            "GRANT SELECT", "GRANT ' TO ' ON x TO y",
        ]
        for line in lines {
            cases.append(SharedAnswers.Case(["grants": line], MySQLOps.grants([line]).map(Self.grant)))
            cases.append(SharedAnswers.Case(["redact": line], MySQLOps.redact(line)))
        }
        for object in ["*.*", "`shop`.*", "`shop`.`t`", "`a.b`.`c`", "shop.t", "`shop`", "PROCEDURE `shop`.`p`", ".t", "`x``y`.`z`", "a.b.c", "`open"] {
            cases.append(SharedAnswers.Case(["target": object], Self.target(MySQLOps.target(object))))
        }
        SharedAnswers.check("database", "users-mysql", cases)
    }
}
