import XCTest

@testable import OvertermDatabase

/// Elasticsearch's and OpenSearch's users, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): `SearchUserStatements`' requests and sheets (the
/// harness of `DatabaseUsersEnginesAnswerTests`), and `SearchOps`' users,
/// grants and security gaps read from the security APIs' answers.
final class DatabaseUsersSearchAnswerTests: XCTestCase {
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

    static func user(_ user: DatabaseUser) -> [String: Any] {
        [
            "name": user.name, "host": optional(user.host), "role": user.isRole, "login": user.canLogin, "superuser": user.superuser,
            "attributes": user.attributes, "valid-until": optional(user.validUntil), "limit": optional(user.connectionLimit), "member-of": user.memberOf,
        ]
    }

    static func grant(_ grant: DatabaseGrant) -> [String: Any] {
        ["kind": grant.kind, "object": grant.object, "privileges": grant.privileges, "grantable": grant.grantable, "target": grant.target.map(target) ?? NSNull()]
    }

    /// A user as the answers' input writes it.
    static func person(_ shape: [String: Any]) -> DatabaseUser {
        DatabaseUser(
            name: shape["name"] as? String ?? "", isRole: shape["role"] as? Bool ?? false, canLogin: shape["login"] as? Bool ?? true,
            attributes: shape["attributes"] as? [String] ?? [], memberOf: shape["member-of"] as? [String] ?? [])
    }

    static let elasticUsers: [String: [String: Any]] = [
        "elastic": ["roles": ["superuser"], "metadata": ["_reserved": true], "enabled": true],
        "ann": ["roles": ["writer", "reader"], "full_name": "Ann A", "email": "ann@x.io", "metadata": ["team": "a"], "enabled": false],
        "bob": ["roles": ["reader", 1], "full_name": "", "metadata": ["_private": 1]], "cem": [:],
    ]
    static let elasticRoles: [String: [String: Any]] = [
        "superuser": ["cluster": ["all"], "indices": [["names": ["*"], "privileges": ["all"]]], "metadata": ["_reserved": true]],
        "reader": ["cluster": ["monitor"], "indices": [["names": ["logs-*", "orders"], "privileges": ["read", "view_index_metadata"]], ["names": [], "privileges": []]]],
        "writer": ["indices": [["names": ["orders"], "privileges": ["write"]]]], "odd": ["cluster": "all", "indices": "x"],
    ]
    static let openUsers: [String: [String: Any]] = [
        "admin": ["opendistro_security_roles": [], "backend_roles": ["admin"], "reserved": true, "hash": ""],
        "ann": ["opendistro_security_roles": ["writer", "all_access"], "backend_roles": []], "bob": ["backend_roles": ["team-b", "ops"], "static": true],
        "ghost": ["hidden": true], "cem": [:],
    ]
    static let openRoles: [String: [String: Any]] = [
        "all_access": ["cluster_permissions": ["*"], "index_permissions": [["index_patterns": ["*"], "allowed_actions": ["*"]]], "reserved": true],
        "writer": ["index_permissions": [["index_patterns": ["orders*"], "allowed_actions": ["write", "read"]]]], "secret": ["hidden": true],
        "ops_role": ["cluster_permissions": ["cluster_monitor"], "static": true],
    ]
    static let openMapping: [String: [String: Any]] = [
        "all_access": ["backend_roles": ["admin"]], "ops_role": ["backend_roles": ["ops"], "users": ["cem"]], "writer": ["users": ["bob"]],
        "nobody": ["users": ["zed"]],
    ]

    func testSearch() {
        var cases: [SharedAnswers.Case] = []
        for opensearch in [false, true] {
            let maker = SearchUserStatements(opensearch: opensearch)
            for recorded in Self.record(opensearch ? "opensearch" : "elasticsearch", maker, create: { try maker.create($0) }, password: { try maker.password(of: $0, to: $1) }) {
                cases.append(SharedAnswers.Case(["opensearch": opensearch, "case": recorded.input], recorded.answer))
            }
            let people: [[String: Any]] = [
                ["name": "ann", "member-of": ["reader"], "attributes": ["name: Ann A", "email: ann@x.io", "built-in"]],
                ["name": "off", "login": false, "member-of": []], ["name": "meta", "attributes": ["has metadata"], "member-of": ["reader"]],
                ["name": "a/b", "member-of": ["reader", "writer"]], ["name": "reader", "role": true],
            ]
            for person in people {
                for role in ["writer", "reader", " "] {
                    let made = Self.made { Self.statement(try maker.grantRole(DatabaseUser(name: role, isRole: true, canLogin: false), to: Self.person(person))) }
                    cases.append(SharedAnswers.Case(["opensearch": opensearch, "grant-role": role, "to": person] as [String: Any], made))
                    let revoked = Self.made { Self.statement(try maker.revokeRole(DatabaseUser(name: role, isRole: true, canLogin: false), from: Self.person(person))) }
                    cases.append(SharedAnswers.Case(["opensearch": opensearch, "revoke-role": role, "from": person] as [String: Any], revoked))
                }
            }
            let gaps: [(Int, String)] = [
                (500, "Security must be explicitly enabled when using a [basic] license"), (400, "no handler found for uri"), (400, "bad"), (403, "denied"),
                (401, "who"), (500, "boom"),
            ]
            for (status, said) in gaps {
                for user in ["", "ann"] {
                    let gap = SearchOps.securityGap(status: status, said: said, kind: opensearch ? .opensearch : .elasticsearch, user: user)
                    cases.append(
                        SharedAnswers.Case(
                            ["opensearch": opensearch, "gap": status, "said": said, "user": user] as [String: Any], ["reason": gap.reason, "fix": Self.optional(gap.fix)]))
                }
            }
        }
        let elastic = SearchOps.elasticUsers(Self.elasticUsers, roles: Self.elasticRoles)
        cases.append(SharedAnswers.Case(["elastic-users": Self.elasticUsers, "roles": Self.elasticRoles], elastic.map(Self.user)))
        let open = SearchOps.openSearchUsers(Self.openUsers, roles: Self.openRoles, mapping: Self.openMapping)
        cases.append(SharedAnswers.Case(["opensearch-users": Self.openUsers, "roles": Self.openRoles, "mapping": Self.openMapping], open.map(Self.user)))
        for user in elastic {
            cases.append(SharedAnswers.Case(["grants": Self.user(user), "roles": Self.elasticRoles], SearchOps.grants(of: user, roles: Self.elasticRoles).map(Self.grant)))
        }
        for user in open {
            cases.append(SharedAnswers.Case(["grants": Self.user(user), "roles": Self.openRoles], SearchOps.grants(of: user, roles: Self.openRoles).map(Self.grant)))
        }
        SharedAnswers.check("database", "users-search", cases)
    }
}
