import XCTest

@testable import OvertermDatabase
@testable import OvertermDocker

/// The Database panel's Found Here, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): which running containers are found databases
/// (`DockerDatabaseDiscovery.found`), their rows (`FoundDatabase`), and
/// which of them the panel lists beside its connections, in what order
/// (`DatabaseDiscovery`).
final class DatabaseFoundAnswerTests: XCTestCase {
    typealias Answers = DockerDatabaseAnswerTests

    static func found(_ one: FoundDatabase) -> [String: Any] {
        [
            "id": one.id, "name": one.name, "kind": one.kind.rawValue, "title": one.title, "state": one.state.word, "folders": one.folders,
            "address": one.address.map { address -> Any in
                var described = Answers.connection(address)
                described["id"] = address.id.uuidString
                return described
            } ?? NSNull(),
            "origin": one.origin.map { origin -> Any in
                let data = try! JSONEncoder().encode(origin)
                return try! JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
            } ?? NSNull(),
            "detail": one.detail, "key": one.key, "help": "\(one.name) — \(one.detail). Click for its connection, filled in.",
        ]
    }

    /// Beside the guesses' containers: the states and labels only Found Here reads.
    static var more: [(String, [String: Any])] {
        let compose = Answers.compose
        let published = Answers.published
        return [
            ("paused", ["State": "paused", "Ports": published]),
            ("restarting", ["State": "restarting", "Ports": published]),
            ("created", ["State": "created"]),
            ("dead", ["State": "dead"]),
            ("exited, compose", ["State": "exited", "Labels": compose]),
            ("one-off", ["Ports": published, "Labels": compose.merging(["com.docker.compose.oneoff": "True"]) { $1 }]),
            ("one-off, lower", ["Ports": published, "Labels": compose.merging(["com.docker.compose.oneoff": "true"]) { $1 }]),
            ("not a one-off", ["Ports": published, "Labels": compose.merging(["com.docker.compose.oneoff": "False"]) { $1 }]),
            ("a pod's", ["Ports": published, "Labels": ["io.kubernetes.pod.name": "db-0"]]),
            ("a pod's, empty", ["Ports": published, "Labels": ["io.kubernetes.pod.name": ""]]),
            (
                "compose files",
                [
                    "Ports": published,
                    "Labels": compose.merging(["com.docker.compose.project.config_files": "/repo/shop/compose.yaml,/repo/shop/compose.override.yaml"]) { $1 },
                ]
            ),
            (
                "compose files, empty parts",
                [
                    "Ports": published,
                    "Labels": compose.merging(["com.docker.compose.project.config_files": ",/repo/shop/./db/../compose.yaml,,"]) { $1 },
                ]
            ),
            (
                "compose files, no folder",
                [
                    "Ports": published,
                    "Labels": ["com.docker.compose.project": "shop", "com.docker.compose.service": "db", "com.docker.compose.project.config_files": "/repo/shop/compose.yaml"],
                ]
            ),
            ("compose, empty folder", ["Ports": published, "Labels": compose.merging(["com.docker.compose.project.working_dir": ""]) { $1 }]),
            ("files of no project", ["Ports": published, "Labels": ["com.docker.compose.project.config_files": "/repo/shop/compose.yaml"]]),
            ("compose, folder with dots", ["Ports": published, "Labels": compose.merging(["com.docker.compose.project.working_dir": "/repo//shop/./x/.."]) { $1 }]),
            ("other port", ["Ports": Answers.ports([(5433, 5433, nil)])]),
            ("others, two", ["Ports": Answers.ports([(8080, 8080, nil), (9187, 9187, nil)])]),
            ("unpublished, exposed", ["Ports": Answers.ports([(5432, nil, nil)])]),
            ("udp only", ["Ports": [["PrivatePort": 5432, "PublicPort": 5432, "Type": "udp"]]]),
            ("no ports", [:]),
            ("redis, paused", ["Image": "redis:7", "State": "paused"]),
            ("nginx, paused", ["Image": "nginx", "State": "paused"]),
            ("cassandra, running", ["Image": "cassandra:5", "Ports": Answers.ports([(9042, 9042, nil)])]),
            ("minio named", ["Image": "minio/minio", "Names": ["/files"], "Ports": Answers.ports([(9000, 9000, nil)])]),
        ]
    }

    func testFoundAmongContainers() {
        var cases: [SharedAnswers.Case] = []
        let all = Answers.guessCases.map { ($0.name, $0.fields, $0.engine) } + Self.more.map { ($0.0, $0.1, nil as String?) }
        for (name, fields, engine) in all {
            let row = Answers.row(fields)
            let found = DockerDatabaseDiscovery.found([Answers.decoded(row)], endpoint: Answers.endpoint(engine))
            cases.append(
                SharedAnswers.Case(
                    ["case": name, "containers": [row], "engine": engine as Any? ?? NSNull()], found.map { Self.found($0) as Any }))
        }
        // Several at once: in the list's order, those that aren't databases left out.
        let rows = Self.more.map { Answers.row($0.1.merging(["Id": $0.0]) { $1 }) }
        let found = DockerDatabaseDiscovery.found(rows.map(Answers.decoded), endpoint: Answers.endpoint("tcp://10.0.0.5:2375"))
        cases.append(SharedAnswers.Case(["case": "all", "containers": rows, "engine": "tcp://10.0.0.5:2375"], found.map { Self.found($0) as Any }))
        SharedAnswers.check("docker", "database-found", cases)
    }

    // MARK: Listed

    /// A found database as a case writes it: `state` is a word — `notPublished:5432` with its port.
    static func found(spec: [String: Any]) -> FoundDatabase {
        let kind = DatabaseKind(rawValue: spec["kind"] as? String ?? "postgres")!
        let state: FoundDatabase.State =
            switch spec["state"] as? String ?? "running" {
            case "stopped": .stopped
            case "paused": .paused
            case "restarting": .restarting
            case "notPublished": .notPublished(nil)
            case let word where word.hasPrefix("notPublished:"): .notPublished(Int(word.dropFirst("notPublished:".count)))
            default: .running
            }
        return FoundDatabase(
            id: spec["id"] as! String, name: spec["name"] as! String, kind: kind, title: kind.title, state: state, folders: spec["folders"] as? [String] ?? [],
            address: (spec["address"] as? [String: Any]).map { connection(spec: $0, kind: kind, name: spec["name"] as! String) },
            origin: origin(spec["origin"] as? String))
    }

    static func origin(_ text: String?) -> DatabaseOrigin? {
        text.flatMap { try? JSONDecoder().decode(DatabaseOrigin.self, from: Data($0.utf8)) }
    }

    /// A connection as a case writes it: name, kind, host, port, tunnel, origin.
    static func connection(spec: [String: Any], kind: DatabaseKind? = nil, name: String? = nil) -> DatabaseConnection {
        var connection = DatabaseConnection(
            name: spec["name"] as? String ?? name ?? "", kind: (spec["kind"] as? String).flatMap(DatabaseKind.init(rawValue:)) ?? kind ?? .postgres)
        connection.host = spec["host"] as? String ?? "127.0.0.1"
        connection.port = spec["port"] as? Int
        if let tunnel = spec["ssh"] as? String {
            connection.sshEnabled = true
            connection.sshHost = tunnel
            connection.sshPort = spec["sshPort"] as? Int
        }
        connection.origin = origin(spec["origin"] as? String)
        return connection
    }

    static let shopDB = #"{"kind":"compose","project":"shop","service":"db","folder":"/repo/shop"}"#
    static let shopDBElsewhere = #"{"kind":"compose","project":"shop","service":"db","folder":"/elsewhere/shop"}"#
    static let shopCache = #"{"kind":"compose","project":"shop","service":"cache","folder":"/repo/shop"}"#
    static let blogDB = #"{"kind":"compose","project":"blog","service":"db","folder":"/repo/blog"}"#
    static let pg = #"{"kind":"container","name":"pg"}"#
    static let unreadable = #"{"kind":"vm","name":"x"}"#

    struct ListedCase {
        var name: String
        var found: [[String: Any]]
        var known: [[String: Any]] = []
        var opened: [String] = []
        var checkout: String? = nil
    }

    static var listedCases: [ListedCase] {
        let shop: [String: Any] = [
            "id": "shop-db", "name": "shop db", "folders": ["/repo/shop"], "address": ["port": 5432], "origin": shopDB,
        ]
        let blog: [String: Any] = [
            "id": "blog-db", "name": "blog db", "folders": ["/repo/blog", "/repo/blog/compose.yaml"], "address": ["port": 5432], "origin": blogDB,
        ]
        let cache: [String: Any] = [
            "id": "shop-cache", "name": "shop cache", "kind": "redis", "folders": ["/repo/shop"], "address": ["port": 6379], "origin": shopCache,
        ]
        let pgFound: [String: Any] = ["id": "pg", "name": "pg", "address": ["port": 5433], "origin": pg]
        let stopped: [String: Any] = ["id": "old", "name": "old", "state": "stopped", "origin": #"{"kind":"container","name":"old"}"#]
        func with(_ base: [String: Any], _ changes: [String: Any]) -> [String: Any] { base.merging(changes) { $1 } }
        return [
            ListedCase(name: "nothing", found: []),
            ListedCase(name: "alone", found: [shop]),
            ListedCase(
                name: "by name, numbers and case",
                found: [
                    with(pgFound, ["id": "a", "name": "db10"]), with(pgFound, ["id": "b", "name": "db2"]), with(pgFound, ["id": "c", "name": "Alpha"]),
                    with(pgFound, ["id": "d", "name": "beta"]), with(pgFound, ["id": "e", "name": "café"]), with(pgFound, ["id": "f", "name": "cafe"]),
                    with(pgFound, ["id": "g", "name": "db-1"]), with(pgFound, ["id": "h", "name": "db_1"]), with(pgFound, ["id": "i", "name": "db 1"]),
                    with(pgFound, ["id": "j", "name": "DB2"]), with(pgFound, ["id": "k", "name": "db02"]),
                ]),
            ListedCase(
                name: "running first",
                found: [
                    stopped, pgFound, with(stopped, ["id": "a", "name": "a", "state": "paused"]),
                    with(pgFound, ["id": "z", "name": "z", "state": "notPublished:5432"]),
                ]),
            ListedCase(name: "the checkout's first", found: [pgFound, blog, shop, cache, stopped], checkout: "/repo/shop"),
            ListedCase(name: "the checkout's, stopped", found: [pgFound, with(shop, ["state": "stopped"]), stopped], checkout: "/repo/shop"),
            ListedCase(name: "a file in the checkout", found: [pgFound, blog], checkout: "/repo/blog"),
            ListedCase(name: "a prefix isn't the checkout", found: [shop, pgFound], checkout: "/repo/sh"),
            ListedCase(name: "a folder below", found: [with(shop, ["folders": ["/repo/shop/services/db"]]), pgFound], checkout: "/repo/shop"),
            ListedCase(name: "a folder above", found: [shop, pgFound], checkout: "/repo/shop/services"),
            ListedCase(name: "the top isn't a checkout", found: [shop, pgFound], checkout: "/"),
            ListedCase(name: "an empty checkout", found: [shop, pgFound], checkout: ""),
            ListedCase(name: "a one-letter checkout", found: [with(shop, ["folders": ["é/x"]]), pgFound], checkout: "é"),
            ListedCase(name: "two letters, one grapheme", found: [with(shop, ["folders": ["e\u{301}/x"]]), pgFound], checkout: "e\u{301}"),
            ListedCase(name: "opened", found: [shop, blog, pgFound], opened: ["blog-db", "nobody"]),
            ListedCase(name: "known by origin, renamed", found: [shop, blog], known: [["name": "orders", "port": 15432, "origin": shopDB]]),
            ListedCase(name: "known by origin, another kind", found: [shop], known: [["name": "shop db", "kind": "mysql", "port": 5432, "origin": shopDB]]),
            ListedCase(name: "from elsewhere, same name", found: [shop], known: [["name": "shop db", "port": 5432, "origin": shopDBElsewhere]]),
            ListedCase(name: "from elsewhere, same address", found: [shop], known: [["name": "x", "port": 5432, "origin": blogDB]]),
            ListedCase(name: "by name, no origin", found: [shop, blog], known: [["name": "blog db", "port": 9999]]),
            ListedCase(name: "by name, unreadable origin", found: [shop], known: [["name": "shop db", "port": 9999, "origin": unreadable]]),
            ListedCase(name: "by address", found: [pgFound], known: [["name": "local", "host": "localhost", "port": 5433]]),
            ListedCase(name: "by address, ::1", found: [pgFound], known: [["name": "local", "host": "::1", "port": 5433]]),
            ListedCase(name: "by address, upper", found: [pgFound], known: [["name": "local", "host": "LOCALHOST", "port": 5433]]),
            ListedCase(name: "another port", found: [pgFound], known: [["name": "local", "port": 5434]]),
            ListedCase(name: "through a tunnel", found: [pgFound], known: [["name": "local", "port": 5433, "ssh": "build.example.com"]]),
            ListedCase(
                name: "both through a tunnel", found: [with(pgFound, ["address": ["port": 5433, "ssh": "Build.example.com"]])],
                known: [["name": "local", "port": 5433, "ssh": "build.example.com", "sshPort": 22]]),
            ListedCase(
                name: "tunnels on other ports", found: [with(pgFound, ["address": ["port": 5433, "ssh": "build.example.com", "sshPort": 2222]])],
                known: [["name": "local", "port": 5433, "ssh": "build.example.com"]]),
            ListedCase(name: "named after another found", found: [shop, blog], known: [["name": "blog db", "port": 5432]]),
            ListedCase(name: "the address taken turns", found: [shop, blog], known: [["name": "shop db", "port": 5432]]),
            ListedCase(
                name: "named after another, another kind", found: [shop, with(blog, ["kind": "mysql"])], known: [["name": "blog db", "port": 5432]]),
            ListedCase(name: "unreachable, by name", found: [stopped], known: [["name": "old", "port": 5432]]),
            ListedCase(name: "unreachable, another name", found: [stopped], known: [["name": "older", "port": 5432]]),
            ListedCase(
                name: "every rule", found: [shop, blog, cache, pgFound, stopped],
                known: [
                    ["name": "orders", "origin": shopDB], ["name": "cache", "kind": "redis", "port": 6379], ["name": "x", "port": 5433, "origin": blogDB],
                ], opened: ["old"], checkout: "/repo/shop"),
        ]
    }

    func testListed() {
        SharedAnswers.check(
            "database", "found-listed",
            Self.listedCases.map { item in
                let found = item.found.map(Self.found(spec:))
                let known = item.known.map { Self.connection(spec: $0) }
                let listed = DatabaseDiscovery.listed(found, known: known, opened: Set(item.opened), checkout: item.checkout)
                let input: [String: Any] = [
                    "case": item.name, "found": item.found, "known": item.known, "opened": item.opened, "checkout": item.checkout as Any? ?? NSNull(),
                ]
                return SharedAnswers.Case(
                    input,
                    [
                        "listed": listed.map(\.id), "here": found.map { DatabaseDiscovery.isHere($0, checkout: item.checkout) },
                        "stands": known.map { connection in found.map { DatabaseDiscovery.stands(connection, for: $0, among: found) } },
                        "rows": found.map { ["detail": $0.detail, "key": $0.key] },
                    ])
            })
    }
}
