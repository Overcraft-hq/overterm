import XCTest

@testable import OvertermDatabase

/// Neo4j's, InfluxDB's (1.x and 2.x) and RabbitMQ's users, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): each kind's statements for
/// making, changing and dropping users and grants, what its sheets ask, and
/// its answers read — `Neo4jOps.user`, `InfluxOps.users1`/`grants1`/
/// `users2`/`tokens`, `RabbitOps.user`/`grants`. A password's random salt is
/// written `<hash>` in the statements; the hash itself is checked with a
/// salt given.
final class DatabaseUsersKindsAnswerTests: XCTestCase {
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

    /// The random part of a password's form, as `<hash>`.
    static func salted(_ text: String) -> String {
        text.replacingOccurrences(of: #"'1,[0-9a-f]{64},[0-9a-f]{64}'"#, with: "'<hash>'", options: .regularExpression)
            .replacingOccurrences(of: #""password_hash":"[A-Za-z0-9+/=]{48}""#, with: #""password_hash":"<hash>""#, options: .regularExpression)
    }

    static func statement(_ statement: UserStatement) -> [String: Any] { ["sql": salted(statement.sql), "shown": salted(statement.shown)] }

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

    static func user(_ user: DatabaseUser) -> [String: Any] {
        [
            "name": user.name, "host": optional(user.host), "role": user.isRole, "login": user.canLogin, "superuser": user.superuser,
            "attributes": user.attributes, "valid-until": optional(user.validUntil), "limit": optional(user.connectionLimit), "member-of": user.memberOf,
        ]
    }

    static func grant(_ grant: DatabaseGrant) -> [String: Any] {
        ["kind": grant.kind, "object": grant.object, "privileges": grant.privileges, "grantable": grant.grantable, "target": target(grant.target)]
    }

    /// The users every kind's statements are made for, by name.
    static func person(_ name: String) -> DatabaseUser {
        switch name {
        case "role": DatabaseUser(name: "readers", isRole: true, canLogin: false)
        case "admin-role": DatabaseUser(name: "admin", isRole: true, canLogin: false, superuser: true)
        case "public": DatabaseUser(name: "PUBLIC", isRole: true, canLogin: false)
        case "tagged": DatabaseUser(name: "ops", superuser: true, attributes: ["administrator", "monitoring"])
        case "quoted": DatabaseUser(name: "we\"i'rd`")
        case "slashed": DatabaseUser(name: "a/b c")
        case "blank": DatabaseUser(name: " ")
        case "nul": DatabaseUser(name: "a\0b")
        case "member": DatabaseUser(name: "ann", memberOf: ["readers"])
        default: DatabaseUser(name: name)
        }
    }

    static let people = ["ann", "mixed Case", "role", "admin-role", "public", "tagged", "quoted", "slashed", "blank", "nul", "member"]

    static let targets: [(String, GrantTarget)] = [
        ("server", .server), ("database", .database("shop")), ("empty-database", .database("")), ("odd-database", .database("a\"b\\c")),
        ("table", .table(TableName(schema: "shop", name: "orders"))), ("graph", .named(kind: "GRAPH", name: "movies")),
        ("all-graphs", .named(kind: "GRAPH", name: "*")), ("named-database", .named(kind: "DATABASE", name: "neo4j")),
        ("vhost", .named(kind: "Vhost", name: "/")), ("odd-vhost", .named(kind: "Vhost", name: "prod/eu")), ("topic", .named(kind: "Topic", name: "/")),
    ]

    static let newUsers: [(String, NewUser)] = [
        ("plain", NewUser(name: "ann", password: "s3cret'pass")), ("short", NewUser(name: "ann", password: "short")), ("no-password", NewUser(name: "ann")),
        ("role", NewUser(name: "readers", login: false)), ("admin", NewUser(name: "boss", password: "longenough", superuser: true)),
        ("quoted", NewUser(name: "a\"b`c", password: "x\\y'z\"12")), ("slashed", NewUser(name: "a/b", password: "12345678")),
        ("blank", NewUser(name: "  ", password: "12345678")), ("unicode", NewUser(name: "Ünal", password: "üüüüüüüü")), ("seven", NewUser(name: "ann", password: "ü234567")),
    ]

    static let grants: [DatabaseGrant] = [
        DatabaseGrant(kind: "role", object: "readers", privileges: ["member"]), DatabaseGrant(kind: "role", object: "we`ird", privileges: ["member"]),
        DatabaseGrant(
            kind: "privilege", object: "GRANT ACCESS ON DATABASE * TO readers", privileges: [],
            target: .named(kind: "command", name: "GRANT ACCESS ON DATABASE * TO readers")),
        DatabaseGrant(
            kind: "privilege", object: "DENY WRITE ON GRAPH * TO `mixed Case`", privileges: [],
            target: .named(kind: "command", name: "DENY WRITE ON GRAPH * TO `mixed Case`")),
        DatabaseGrant(kind: "privilege", object: "SET X TO readers", privileges: [], target: .named(kind: "command", name: "SET X TO readers")),
        DatabaseGrant(kind: "admin", object: "every database", privileges: ["ALL PRIVILEGES"], target: .server),
        DatabaseGrant(kind: "database", object: "shop", privileges: ["READ"], target: .database("shop")),
        DatabaseGrant(kind: "database", object: "shop", privileges: ["WRITE"], target: .database("shop")),
        DatabaseGrant(kind: "database", object: "shop", privileges: ["ALL PRIVILEGES"], target: .database("shop")),
        DatabaseGrant(kind: "token", object: "ci", privileges: ["read buckets"], target: .named(kind: "token", name: "0a1b2c")),
        DatabaseGrant(kind: "token", object: "odd", privileges: [], target: .named(kind: "token", name: "../x")),
        DatabaseGrant(kind: "vhost", object: "/", privileges: ["configure .*"], target: .named(kind: "Vhost", name: "/")),
        DatabaseGrant(kind: "topic", object: "/ · amq.topic", privileges: ["write .*"], target: .named(kind: "Topic", name: "prod/eu")),
        DatabaseGrant(kind: "table", object: "x", privileges: ["SELECT"]),
    ]

    static func record(_ name: String, _ maker: any UserStatementMaking) -> [SharedAnswers.Case] {
        var cases: [SharedAnswers.Case] = []
        cases.append(SharedAnswers.Case(["form": name], form(maker.form)))
        for (name, user) in newUsers {
            cases.append(SharedAnswers.Case(["create": name], made { try maker.create(user).map(statement) }))
        }
        let users = people.map(person)
        for name in people {
            let user = person(name)
            for to in ["n3w'pass\"word", "", "short"] {
                cases.append(SharedAnswers.Case(["password": name, "to": to], made { statement(try maker.password(of: user, to: to)) }))
            }
            cases.append(SharedAnswers.Case(["drop": name], made { statement(try maker.drop(user)) }))
            cases.append(SharedAnswers.Case(["grant-role": name], made { statement(try maker.grantRole(person("role"), to: user)) }))
            for (actionName, action) in [("password", UserAction.password), ("grant", .grant), ("grant-role", .grantRole), ("drop", .drop)] {
                cases.append(SharedAnswers.Case(["offers": actionName, "on": name], maker.offers(action, on: user)))
            }
            cases.append(SharedAnswers.Case(["role-candidates": name], maker.roleCandidates(for: user, among: users).map(\.display)))
            for (index, grant) in grants.enumerated() {
                cases.append(SharedAnswers.Case(["revoke": index, "from": name], optional(maker.revoke(grant, from: user).map(statement))))
            }
        }
        for kind in maker.form.grantKinds {
            for fields in [["shop", "orders"], [" / "], ["  "], []] {
                cases.append(SharedAnswers.Case(["target": kind.title, "fields": fields] as [String: Any], target(maker.target(kind, fields: fields))))
            }
        }
        for (name, on) in targets {
            cases.append(SharedAnswers.Case(["privileges": name], maker.privileges(on: on)))
            let all = maker.privileges(on: on)
            let asks: [[String]] = [Array(all.prefix(1)), Array(all.dropFirst().prefix(2)), ["READ", "WRITE"], ["ALL"], [], ["NOPE"]]
            for (index, privileges) in asks.enumerated() {
                for who in ["mixed Case", "role", "blank"] {
                    cases.append(
                        SharedAnswers.Case(
                            ["grant": index, "on": name, "to": who] as [String: Any],
                            made { statement(try maker.grant(privileges, on: on, to: person(who), grantOption: false)) }))
                }
            }
        }
        return cases
    }

    func testNeo4j() {
        var cases = Self.record("community", Neo4jUserStatements(enterprise: false))
        cases += Self.record("enterprise", Neo4jUserStatements(enterprise: true)).map { SharedAnswers.Case(["enterprise": $0.input], $0.answer) }
        for (password, salt) in [("pw", Data(repeating: 1, count: 32)), ("", Data()), ("ü'x", Data((0..<32).map { UInt8($0 * 7) }))] {
            cases.append(
                SharedAnswers.Case(
                    ["encrypted": password, "salt": salt.map { String(format: "%02x", $0) }.joined()], Neo4jUserStatements.encrypted(password, salt: salt)))
        }
        let rows: [[String: Any]] = [
            ["user": "neo4j", "roles": ["admin", "PUBLIC"], "passwordChangeRequired": false, "suspended": false, "home": "movies"],
            ["user": "ann", "roles": ["reader", 3, "PUBLIC"], "passwordChangeRequired": true], ["user": "gone", "suspended": true, "roles": "admin"],
            ["user": "c", "passwordChangeRequired": false], ["roles": ["admin"]], ["user": 5],
        ]
        for row in rows {
            cases.append(SharedAnswers.Case(["user-row": row], Self.optional(Neo4jOps.user(row).map(Self.user))))
        }
        SharedAnswers.check("database", "users-neo4j", cases)
    }

    static func series(_ columns: [String], _ values: [[String?]]) -> InfluxParse.Series { InfluxParse.Series(name: "", tags: [:], columns: columns, values: values) }

    static func shape(_ series: [InfluxParse.Series]) -> [[String: Any]] {
        series.map { ["columns": $0.columns, "values": $0.values.map { row in row.map { $0.map { $0 as Any } ?? NSNull() } }] }
    }

    func testInflux() {
        var cases = Self.record("influx", InfluxUserStatements())
        for text in ["plain", "a\"b\\c", "it's", ""] {
            cases.append(SharedAnswers.Case(["name": text], InfluxUserStatements.name(text)))
            cases.append(SharedAnswers.Case(["literal": text], InfluxUserStatements.literal(text)))
        }
        let users = [
            Self.series(["user", "admin"], [["root", "true"], ["ann", "false"], [nil, "true"], ["short"]]), Self.series(["admin"], [["true"]]),
        ]
        cases.append(SharedAnswers.Case(["users1": Self.shape(users)], InfluxOps.users1(users).map(Self.user)))
        let grants = [Self.series(["database", "privilege"], [["shop", "ALL PRIVILEGES"], ["logs", "READ"], ["empty", "NO PRIVILEGES"], [nil, "WRITE"], ["x", nil]])]
        cases.append(SharedAnswers.Case(["grants1": Self.shape(grants)], InfluxOps.grants1(grants).map(Self.grant)))
        SharedAnswers.check("database", "users-influx", cases)
    }

    func testInflux2() {
        var cases = Self.record("influx2", Influx2UserStatements())
        for body in [#"{"name":"ann","status":"active"}"#, #"{"name":5}"#, "not json", ""] {
            cases.append(SharedAnswers.Case(["new-name": body], Self.optional(Influx2UserStatements.newName(body))))
        }
        let users = [
            #"{"users":[{"id":"1","name":"ann","status":"active"},{"id":"2","name":"bob","status":"inactive"},{"id":"3","name":"cy"},{"id":"4"}]}"#,
            #"{"users":[{"name":"ann"},5]}"#, "not json", "{}",
        ]
        for data in users {
            cases.append(SharedAnswers.Case(["users2": data], InfluxOps.users2(Data(data.utf8)).map(Self.user)))
        }
        let tokens = [
            #"{"authorizations":[{"id":"0a1","description":"ci","status":"active","permissions":[{"action":"read","resource":{"type":"buckets","name":"metrics"}},{"action":"write","resource":{"type":"buckets"}},{"resource":{}}]},{"id":"0b2","description":"","status":"inactive","permissions":[]},{"description":"no id"},{"id":"0c3"}]}"#,
            #"{"authorizations":[{"id":"x","permissions":[5]}]}"#, "[]",
        ]
        for data in tokens {
            cases.append(SharedAnswers.Case(["tokens": data], InfluxOps.tokens(Data(data.utf8)).map(Self.grant)))
        }
        SharedAnswers.check("database", "users-influx2", cases)
    }

    func testRabbit() {
        var cases = Self.record("rabbit", RabbitUserStatements())
        for (password, salt) in [("pw", Data([1, 2, 3, 4])), ("", Data([0, 0, 0, 0])), ("ü'x", Data([255, 0, 128, 7]))] {
            cases.append(
                SharedAnswers.Case(["hash": password, "salt": salt.map { String(format: "%02x", $0) }.joined()], RabbitUserStatements.hash(password, salt: salt)))
        }
        let rows: [[String: Any]] = [
            ["name": "guest", "tags": ["administrator"]], ["name": "ops", "tags": "monitoring, management ,,"], ["name": "odd", "tags": [1, "x"]],
            ["name": "none"], ["tags": ["administrator"]],
        ]
        for row in rows {
            cases.append(SharedAnswers.Case(["user-row": row], Self.optional(RabbitOps.user(row).map(Self.user))))
        }
        let permissions: [[String: Any]] = [
            ["vhost": "/", "configure": ".*", "write": ".*", "read": ".*"], ["vhost": "prod", "configure": "^$", "write": "^logs"], ["configure": ".*"],
        ]
        let topics: [[String: Any]] = [
            ["vhost": "/", "exchange": "amq.topic", "write": ".*", "read": "^a"], ["vhost": "prod", "exchange": ""], ["exchange": "x"],
        ]
        cases.append(
            SharedAnswers.Case(["permissions": permissions, "topics": topics], RabbitOps.grants(permissions: permissions, topics: topics).map(Self.grant)))
        SharedAnswers.check("database", "users-rabbit", cases)
    }
}
