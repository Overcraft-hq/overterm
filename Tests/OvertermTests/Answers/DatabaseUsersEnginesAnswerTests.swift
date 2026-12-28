import XCTest

@testable import OvertermDatabase

/// ClickHouse's and Oracle's user statements, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): each engine's own SQL for making,
/// changing and dropping users and grants, and what its sheets ask.
final class DatabaseUsersEnginesAnswerTests: XCTestCase {
    static let salt = Data((0..<16).map { UInt8($0 * 3) })

    private static func optional(_ value: Any?) -> Any { value ?? NSNull() }

    static func made(_ make: () throws -> Any) -> Any {
        do {
            return try make()
        } catch let refusal as UserStatements.Refusal {
            return ["refused": refusal.message]
        } catch {
            return ["refused": "\(error)"]
        }
    }

    static func statement(_ statement: UserStatement) -> [String: Any] { ["sql": statement.sql, "shown": statement.shown] }

    static func target(_ target: GrantTarget) -> Any {
        switch target {
        case .server: ["server"]
        case .database(let name): ["database", name]
        case .schema(let name): ["schema", name]
        case .allTables(let name): ["all-tables", name]
        case .table(let table): ["table", optional(table.schema), table.name]
        case .named(let kind, let name): ["named", kind, name]
        }
    }

    static func form(_ form: UserForm) -> [String: Any] {
        [
            "account": optional(form.account), "account-fill": optional(form.accountFill), "login": form.login, "superuser": optional(form.superuser),
            "create-databases": form.createDatabases, "create-roles": form.createRoles, "valid-until": form.validUntil, "password-note": form.passwordNote,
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
            "grant-option": form.grantOption, "grants-note": optional(form.grantsNote), "no-grants": form.noGrants, "noun": form.noun, "sql": form.sql,
        ]
    }

    /// The users every engine's statements are made for, by name.
    static func person(_ name: String) -> DatabaseUser {
        switch name {
        case "role": DatabaseUser(name: "readers", isRole: true, canLogin: false)
        case "config": DatabaseUser(name: "default", attributes: [ClickHouseOps.configUser])
        case "ldap": DatabaseUser(name: "ldapper", attributes: [ClickHouseOps.ldapUser])
        case "oracles": DatabaseUser(name: "DBA", isRole: true, canLogin: false, attributes: [OracleOps.maintained])
        case "quoted": DatabaseUser(name: "we\"ird")
        case "blank": DatabaseUser(name: " ")
        case "member": DatabaseUser(name: "ann", memberOf: ["readers"])
        default: DatabaseUser(name: name)
        }
    }

    static let people = ["ann", "mixed Case", "role", "config", "ldap", "oracles", "quoted", "blank", "member"]

    static let targets: [(String, GrantTarget)] = [
        ("server", .server), ("database", .database("shop")), ("table", .table(TableName(schema: "shop", name: "orders"))),
        ("bare-table", .table(TableName(schema: " ", name: "orders"))), ("odd-table", .table(TableName(schema: "app user", name: "my`t\""))),
        ("schema", .schema("public")), ("empty-database", .database("")),
    ]

    static let newUsers: [(String, NewUser)] = [
        ("plain", NewUser(name: "ann", password: "s3cret'")), ("mixed", NewUser(name: " Ann_1$# ", password: "p\\w")), ("no-password", NewUser(name: "ann")),
        ("role", NewUser(name: "readers", login: false)), ("role-password", NewUser(name: "readers", password: "x", login: false)),
        ("dated", NewUser(name: "ann", password: "x", validUntil: "2027-01-31")), ("bad-date", NewUser(name: "ann", password: "x", validUntil: "2027-02-30")),
        ("quoted", NewUser(name: "a\"b", password: "x")), ("quoted-password", NewUser(name: "ann", password: "x\"y")), ("blank", NewUser(name: "  ", password: "x")),
        ("unicode", NewUser(name: "Ünal", password: "ü")), ("digit", NewUser(name: "1st", password: "x")),
    ]

    static let grants: [DatabaseGrant] = [
        DatabaseGrant(kind: "role", object: "readers", privileges: ["MEMBER"]), DatabaseGrant(kind: "role", object: "we\"ird", privileges: ["MEMBER"]),
        DatabaseGrant(kind: "system", object: "CREATE SESSION", privileges: ["CREATE SESSION"]), DatabaseGrant(kind: "system", object: "drop; x", privileges: []),
        DatabaseGrant(kind: "table", object: "SHOP.ORDERS", privileges: ["SELECT", "UPDATE", "odd()"], target: .table(TableName(schema: "SHOP", name: "ORDERS"))),
        DatabaseGrant(kind: "table", object: "ORDERS", privileges: ["SELECT"], target: .table(TableName(schema: nil, name: "ORDERS"))),
        DatabaseGrant(
            kind: "table", object: "shop.orders", privileges: ["SELECT", "ALTER UPDATE", "revoked INSERT", "SELECT(a)", "dictGet"],
            target: .table(TableName(schema: "shop", name: "orders"))),
        DatabaseGrant(kind: "database", object: "shop", privileges: ["SHOW"], target: .database("shop")),
        DatabaseGrant(kind: "server", object: "*.*", privileges: ["ALL"], target: .server), DatabaseGrant(kind: "table", object: "x", privileges: ["SELECT"]),
        DatabaseGrant(kind: "table", object: "shop.orders", privileges: ["revoked SELECT"], target: .table(TableName(schema: "shop", name: "orders"))),
    ]

    static func record(_ engine: String, _ maker: any UserStatementMaking, create: (NewUser) throws -> [UserStatement], password: (DatabaseUser, String) throws -> UserStatement) -> [SharedAnswers
        .Case]
    {
        var cases: [SharedAnswers.Case] = []
        cases.append(SharedAnswers.Case(["form": engine], form(maker.form)))
        for (name, user) in newUsers {
            cases.append(SharedAnswers.Case(["create": name], made { try create(user).map(statement) }))
        }
        let users = people.map(person)
        for name in people {
            let user = person(name)
            for to in ["n3w'", ""] {
                cases.append(SharedAnswers.Case(["password": name, "to": to], made { statement(try password(user, to)) }))
            }
            cases.append(SharedAnswers.Case(["drop": name], made { statement(try maker.drop(user)) }))
            cases.append(SharedAnswers.Case(["grant-role": name], made { statement(try maker.grantRole(person("role"), to: user)) }))
            cases.append(SharedAnswers.Case(["role-of": name], made { statement(try maker.grantRole(user, to: person("ann"))) }))
            for (actionName, action) in [("password", UserAction.password), ("grant", .grant), ("grant-role", .grantRole), ("drop", .drop)] {
                cases.append(SharedAnswers.Case(["offers": actionName, "on": name], maker.offers(action, on: user)))
            }
            cases.append(SharedAnswers.Case(["role-candidates": name], maker.roleCandidates(for: user, among: users).map(\.display)))
            for (index, grant) in grants.enumerated() {
                cases.append(SharedAnswers.Case(["revoke": index, "from": name], optional(maker.revoke(grant, from: user).map(statement))))
            }
        }
        for kind in maker.form.grantKinds {
            for fields in [["shop", "orders"], ["only"], []] {
                cases.append(SharedAnswers.Case(["target": kind.title, "fields": fields] as [String: Any], target(maker.target(kind, fields: fields))))
            }
        }
        for (name, on) in targets {
            cases.append(SharedAnswers.Case(["privileges": name], maker.privileges(on: on)))
            let all = maker.privileges(on: on)
            let asks: [[String]] = [Array(all.prefix(1)), Array(all.dropFirst().prefix(2)), ["SELECT", "ALL"], [], ["NOPE"]]
            for (index, privileges) in asks.enumerated() {
                for option in [false, true] {
                    cases.append(
                        SharedAnswers.Case(
                            ["grant": index, "on": name, "option": option] as [String: Any],
                            made { statement(try maker.grant(privileges, on: on, to: person("mixed Case"), grantOption: option)) }))
                }
            }
        }
        return cases
    }

    func testClickHouse() {
        let maker = ClickHouseUserStatements()
        var cases = Self.record(
            "clickhouse", maker, create: { try maker.create($0, salt: Self.salt) }, password: { try maker.password(of: $0, to: $1, salt: Self.salt) })
        for (password, salt) in [("", ""), ("secret", "00ff"), ("ü", "salt")] {
            cases.append(SharedAnswers.Case(["hash": password, "salt": salt], ClickHouseUserStatements.hash(password, salt: salt)))
        }
        cases.append(SharedAnswers.Case(["words": "config"], ClickHouseOps.configUser))
        cases.append(SharedAnswers.Case(["words": "ldap"], ClickHouseOps.ldapUser))
        SharedAnswers.check("database", "users-clickhouse", cases)
    }

    func testOracle() {
        let maker = OracleUserStatements(owner: "APP")
        var cases = Self.record("oracle", maker, create: { try maker.create($0) }, password: { try maker.password(of: $0, to: $1) })
        cases.append(SharedAnswers.Case(["form": "oracle-no-owner"], Self.form(OracleUserStatements().form)))
        for typed in ["ann", " Ann_1$# ", "1st", "a b", "Ünal", "", "a\"b", "a\0", "x\t"] {
            cases.append(SharedAnswers.Case(["name": typed], Self.made { try OracleUserStatements.name(typed) }))
        }
        cases.append(SharedAnswers.Case(["words": "maintained"], OracleOps.maintained))
        SharedAnswers.check("database", "users-oracle", cases)
    }
}
