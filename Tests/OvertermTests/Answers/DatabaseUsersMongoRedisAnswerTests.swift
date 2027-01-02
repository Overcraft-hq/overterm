import XCTest

@testable import OvertermDatabase

/// MongoDB's and Redis's users, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): `MongoUserStatements` and `RedisUserStatements`
/// asked what every engine's maker is asked (the harness of
/// `DatabaseUsersEnginesAnswerTests`, copied), each engine's own asks, and
/// their catalogs read — `MongoOps.users`/`.roles`/`.grants`, `RedisACLUser`.
final class DatabaseUsersMongoRedisAnswerTests: XCTestCase {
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
        case "config": DatabaseUser(name: "default", attributes: ["from users.xml — SQL can't change it, its config file does"])
        case "ldap": DatabaseUser(name: "ldapper", attributes: ["from LDAP — changed there, not here"])
        case "oracles": DatabaseUser(name: "DBA", isRole: true, canLogin: false, attributes: ["Oracle's own"])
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

    private static func user(_ user: DatabaseUser) -> [String: Any] {
        [
            "name": user.name, "host": optional(user.host), "role": user.isRole, "login": user.canLogin, "superuser": user.superuser,
            "attributes": user.attributes, "valid-until": optional(user.validUntil), "limit": optional(user.connectionLimit), "member-of": user.memberOf,
        ]
    }

    private static func grant(_ grant: DatabaseGrant) -> [String: Any] {
        [
            "kind": grant.kind, "object": grant.object, "privileges": grant.privileges, "grantable": grant.grantable,
            "target": grant.target.map(target) ?? NSNull(),
        ]
    }

    private static func documents(_ text: String) -> [BSONDocument] {
        var parser = MongoShellParser(text)
        return (try? parser.value())?.array?.compactMap(\.document) ?? []
    }

    func testMongo() {
        let maker = MongoUserStatements(signsInTo: "shop")
        var cases = Self.record("mongo", maker, create: { try maker.create($0) }, password: { try maker.password(of: $0, to: $1) })
        cases.append(SharedAnswers.Case(["form": "mongo-admin"], Self.form(MongoUserStatements().form)))
        let inShop = DatabaseUser(name: "ann", host: "shop")
        let roleInShop = DatabaseUser(name: "auditors", host: "shop", isRole: true, canLogin: false)
        for host in ["shop", " shop ", "%", "", "a\0b"] {
            cases.append(SharedAnswers.Case(["create-in": host], Self.made { try maker.create(NewUser(name: "ann", host: host, password: "pw\"x")).map(Self.statement) }))
        }
        cases.append(SharedAnswers.Case(["password-in": "shop"], Self.made { Self.statement(try maker.password(of: inShop, to: "n3w")) }))
        for (name, roles, database) in [
            ("one", ["readWrite"], "shop"), ("admin", ["root", "read"], "admin"), ("not-here", ["root"], "shop"), ("none", [], "shop"),
            ("blank-db", ["read"], " "),
        ] {
            for user in [("user", inShop), ("role", roleInShop)] {
                cases.append(
                    SharedAnswers.Case(
                        ["mongo-grant": name, "to": user.0], Self.made { Self.statement(try maker.grant(roles, on: .database(database), to: user.1, grantOption: false)) }))
            }
        }
        for object in ["readWrite@shop", "root@admin", "odd@name@db", "plain", "@admin"] {
            for kind in ["role", "database"] {
                let grant = DatabaseGrant(kind: kind, object: object, privileges: ["granted role"])
                for user in [("user", inShop), ("role", roleInShop)] {
                    cases.append(SharedAnswers.Case(["mongo-revoke": object, "kind": kind, "from": user.0], Self.optional(maker.revoke(grant, from: user.1).map(Self.statement))))
                }
            }
        }
        cases.append(SharedAnswers.Case(["mongo-grant-role": "in-shop"], Self.made { Self.statement(try maker.grantRole(roleInShop, to: inShop)) }))
        cases.append(SharedAnswers.Case(["mongo-drop": "role-in-shop"], Self.made { Self.statement(try maker.drop(roleInShop)) }))
        let found = Self.documents(
            "[{ user: 'zed', db: 'shop', roles: [{ role: 'readWrite', db: 'shop' }], mechanisms: ['SCRAM-SHA-256'] }, { user: 'admin', db: 'admin', roles: [{ role: 'root', db: 'admin' }, { role: 'read' }], mechanisms: ['SCRAM-SHA-1', 'SCRAM-SHA-256', 5], authenticationRestrictions: [{ clientSource: ['10.0.0.0/8'] }] }, { user: 'sys', roles: [{ role: '__system', db: 'admin' }], authenticationRestrictions: [] }, { db: 'x' }, { user: 'amy', db: 'shop', roles: 'none' }]"
        )
        cases.append(SharedAnswers.Case(["mongo-users": "several"], MongoOps.users(found).map(Self.user)))
        let roles = Self.documents(
            "[{ role: 'auditors', db: 'shop', isBuiltin: false, roles: [{ role: 'read', db: 'shop' }] }, { role: 'read', db: 'shop', isBuiltin: true }, { role: 'ops', roles: [] }, { role: 'flag', db: 'a', isBuiltin: 1 }, { db: 'nameless' }]"
        )
        cases.append(SharedAnswers.Case(["mongo-roles": "several"], MongoOps.roles(roles).map(Self.user)))
        let entries = Self.documents(
            "[{ user: 'ann', roles: [{ role: 'readWrite', db: 'shop' }, { role: 'clusterMonitor', db: 'admin' }], inheritedPrivileges: [{ resource: { db: 'shop', collection: '' }, actions: ['update', 'find', 'insert'] }, { resource: { db: 'shop', collection: 'orders' }, actions: ['remove'] }, { resource: { cluster: true }, actions: ['serverStatus'] }, { resource: { anyResource: true }, actions: ['anyAction'] }, { resource: { db: '', collection: '' }, actions: ['listDatabases'] }, { actions: ['x', 7] }], privileges: [{ resource: { db: 'never' }, actions: ['read'] }] }, { role: 'auditors', roles: [], privileges: [{ resource: { db: 'shop', collection: 'audit' }, actions: ['find'] }] }, { user: 'bare' }]"
        )
        for (index, entry) in entries.enumerated() {
            cases.append(SharedAnswers.Case(["mongo-grants": index], MongoOps.grants(entry).map(Self.grant)))
        }
        SharedAnswers.check("database", "users-mongo", cases)
    }

    func testRedis() {
        let maker = RedisUserStatements()
        var cases = Self.record("redis", maker, create: { try maker.create($0) }, password: { try maker.password(of: $0, to: $1) })
        for (name, user) in [
            ("super", NewUser(name: "ops", password: "pw", superuser: true)), ("off", NewUser(name: "idle", password: "pw", login: false)),
            ("spaced", NewUser(name: "a b", password: "p w")),
        ] {
            cases.append(SharedAnswers.Case(["redis-create": name], Self.made { try maker.create(user).map(Self.statement) }))
        }
        let keys: [(String, [String])] = [
            ("both", [RedisUserStatements.keyAccess[0]]), ("read", [RedisUserStatements.keyAccess[1]]), ("write", [RedisUserStatements.keyAccess[2]]),
            ("read-write", [RedisUserStatements.keyAccess[1], RedisUserStatements.keyAccess[2]]), ("none", []), ("odd", ["+@all"]),
        ]
        for pattern in ["cache:*", "a b", "", "*"] {
            for (name, privileges) in keys {
                cases.append(
                    SharedAnswers.Case(
                        ["redis-keys": name, "pattern": pattern],
                        Self.made { Self.statement(try maker.grant(privileges, on: .named(kind: "Keys", name: pattern), to: Self.person("ann"), grantOption: false)) }))
            }
            cases.append(
                SharedAnswers.Case(
                    ["redis-channels": pattern],
                    Self.made {
                        Self.statement(try maker.grant(["subscribe and publish (&)"], on: .named(kind: "Channels", name: pattern), to: Self.person("ann"), grantOption: false))
                    }))
        }
        cases.append(
            SharedAnswers.Case(
                ["redis-commands": "two"], Self.made { Self.statement(try maker.grant(["+@read", "+@write"], on: .server, to: Self.person("ann"), grantOption: false)) }))
        for kind in ["commands", "keys", "channels", "selector", "role"] {
            let grant = DatabaseGrant(kind: kind, object: "x", privileges: [])
            for name in ["ann", "blank", "quoted"] {
                cases.append(SharedAnswers.Case(["redis-revoke": kind, "from": name], Self.optional(maker.revoke(grant, from: Self.person(name)).map(Self.statement))))
            }
        }
        for password in ["", "secret", "ü"] { cases.append(SharedAnswers.Case(["redis-hash": password], RedisUserStatements.hash(password))) }
        let lines = [
            "user default on nopass ~* &* +@all", "user alice on #5e884898da28047151d0e56f8dc6292773603d0d6aabbdd62a11ef721d1542d8 ~cache:* resetchannels -@all +get +set",
            "user bob off >plain %R~logs:* &news:* allcommands -flushall sanitize-payload", "user carol on #a #b allkeys allchannels allcommands",
            "user dave on nopass (~logs:* +get) (%W~tmp:* +set) resetkeys", "user eve on resetpass nocommands", "user (x y) frank on", "role x", "user", "",
            "user gwen on #h (unclosed +get", "user  hal   on  nopass  ~*  +@all",
        ]
        for line in lines {
            let user = RedisACLUser(line)
            cases.append(SharedAnswers.Case(["acl": line], user.map { ["user": Self.user($0.user), "grants": $0.grants.map(Self.grant)] as [String: Any] } ?? NSNull()))
        }
        SharedAnswers.check("database", "users-redis", cases)
    }
}
