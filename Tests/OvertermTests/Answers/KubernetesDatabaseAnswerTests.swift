import Foundation
import XCTest

@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes

/// `d` on a database pod as Overterm reads it, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): which container is a database
/// and where its user, database and password come from (`KubeDatabase.detect`,
/// `env(of:)`, `secretKeys`), the port a forward goes to (`port`), a field's
/// value from its sources and what was read of the Secrets the person agreed
/// to (`resolve`, `take`), the connection made of it (`connection`), and what
/// keeps a pod (`controller(of:)`, `podLike`, `KubeDatabaseOrigin.isMember`).
/// Every name and password is made up.
final class KubernetesDatabaseAnswerTests: XCTestCase {
    private typealias Case = SharedAnswers.Case

    // MARK: Pods

    private static func secretRef(_ secret: String, _ key: String) -> [String: Any] {
        ["valueFrom": ["secretKeyRef": ["name": secret, "key": key]]]
    }

    private static func env(_ name: String, _ value: String) -> [String: Any] { ["name": name, "value": value] }

    private static func env(_ name: String, secret: String, key: String) -> [String: Any] {
        ["name": name].merging(secretRef(secret, key)) { a, _ in a }
    }

    private static func container(
        _ name: String = "db", image: Any? = "postgres:16", env: [[String: Any]]? = nil, envFrom: [[String: Any]]? = nil, ports: [[String: Any]]? = nil
    ) -> [String: Any] {
        var container: [String: Any] = ["name": name]
        if let image { container["image"] = image }
        if let env { container["env"] = env }
        if let envFrom { container["envFrom"] = envFrom }
        if let ports { container["ports"] = ports }
        return container
    }

    private static func pod(_ containers: [[String: Any]]) -> [String: Any] {
        ["kind": "Pod", "metadata": ["name": "db-0", "namespace": "shop"], "spec": ["containers": containers]]
    }

    private static var pods: [[String: Any]] {
        let pgEnv: [[String: Any]] = [env("POSTGRES_USER", "shop"), env("POSTGRES_DB", "orders"), env("POSTGRES_PASSWORD", secret: "pg-auth", key: "password")]
        var all: [[String: Any]] = []
        // PostgreSQL: the official image's names, Bitnami's, written, from Secrets, from envFrom.
        all += [
            pod([container()]), pod([container(env: pgEnv)]),
            pod([container(env: [env("POSTGRES_PASSWORD", "made-up-pw"), env("POSTGRES_USER", secret: "pg-auth", key: "user")])]),
            pod([container(image: "bitnami/postgresql:16", env: [env("POSTGRESQL_USERNAME", "app"), env("POSTGRESQL_PASSWORD", secret: "pg", key: "app-pw")])]),
            pod([container(env: [env("POSTGRES_USER", ""), env("POSTGRES_DB", "orders")])]),
            pod([container(env: [["name": "POSTGRES_USER", "valueFrom": ["configMapKeyRef": ["name": "cfg", "key": "user"]]]])]),
            pod([container(env: [["name": "POSTGRES_USER", "valueFrom": ["fieldRef": ["fieldPath": "metadata.name"]]]])]),
            pod([container(env: [["name": "POSTGRES_USER"]])]), pod([container(env: [["value": "nameless"]])]),
            pod([container(env: [["name": "POSTGRES_USER", "valueFrom": ["secretKeyRef": ["name": "pg-auth"]]]])]),
            pod([container(envFrom: [["secretRef": ["name": "pg-env"]]])]),
            pod([container(env: [env("POSTGRES_PASSWORD", "made-up-pw")], envFrom: [["secretRef": ["name": "pg-env"]]])]),
            pod([container(envFrom: [["prefix": "POSTGRES_", "secretRef": ["name": "pg-env"]]])]),
            pod([container(envFrom: [["prefix": "POSTGRES_PASSWORD", "secretRef": ["name": "pg-env"]]])]),
            pod([container(envFrom: [["configMapRef": ["name": "pg-config"]], ["secretRef": ["name": "pg-env"]], ["secretRef": ["name": "pg-more"]]])]),
            pod([container(envFrom: [["secretRef": [:]]])]),
            pod([container(env: [env("POSTGRES_USER", "first"), env("POSTGRES_USER", "second")])]),
        ]
        // MySQL and MariaDB: the app's user only with its password, else root.
        all += [
            pod([container(image: "mysql:8", env: [env("MYSQL_USER", "shop"), env("MYSQL_PASSWORD", secret: "my", key: "pw"), env("MYSQL_ROOT_PASSWORD", secret: "my", key: "root")])]),
            pod([container(image: "mysql:8", env: [env("MYSQL_USER", "shop"), env("MYSQL_ROOT_PASSWORD", secret: "my", key: "root"), env("MYSQL_DATABASE", "orders")])]),
            pod([container(image: "mysql:8", env: [env("MYSQL_ROOT_PASSWORD", "made-up-pw")])]), pod([container(image: "mysql:8")]),
            pod([container(image: "mariadb:11", env: [env("MARIADB_USER", "shop"), env("MARIADB_PASSWORD", "made-up-pw")])]),
            pod([container(image: "mysql:8", envFrom: [["secretRef": ["name": "my-env"]]])]),
            pod([container(image: "mysql:8", env: [env("MYSQL_USER", "shop")], envFrom: [["secretRef": ["name": "my-env"]]])]),
            pod([container(image: "bitnami/mysql:8", env: [env("MYSQL_USER", "shop"), env("MYSQL_PASSWORD", secret: "my", key: "pw")])]),
            pod([container(image: "percona:8", ports: [["containerPort": 33060], ["containerPort": 3306]])]),
            pod([container(image: "mysql:8", ports: [["containerPort": 33060]])]),
        ]
        // ClickHouse, Redis, Valkey, MongoDB.
        all += [
            pod([container(image: "clickhouse/clickhouse-server:24", env: [env("CLICKHOUSE_USER", "app"), env("CLICKHOUSE_PASSWORD", secret: "ch", key: "pw")])]),
            pod([container(image: "clickhouse/clickhouse-server:24", ports: [["containerPort": 9000]])]),
            pod([container(image: "clickhouse/clickhouse-server:24", ports: [["containerPort": 8124]])]),
            pod([container(image: "redis:7")]), pod([container(image: "bitnami/redis:7", env: [env("REDIS_PASSWORD", secret: "redis", key: "redis-password")])]),
            pod([container(image: "valkey/valkey:8", ports: [["containerPort": 6380, "protocol": "TCP"]])]),
            pod([container(image: "mongo:7", env: [env("MONGO_INITDB_ROOT_USERNAME", "root"), env("MONGO_INITDB_ROOT_PASSWORD", secret: "mongo", key: "pw")])]),
            pod([container(image: "mongo:7")]), pod([container(image: "bitnami/mongodb:7", envFrom: [["secretRef": ["name": "mongo-env"]]])]),
        ]
        // Ports: declared, several, UDP, as text, none.
        all += [
            pod([container(ports: [["containerPort": 5433]])]), pod([container(ports: [["containerPort": 5432]])]),
            pod([container(ports: [["containerPort": 5433], ["containerPort": 9187]])]), pod([container(ports: [["containerPort": 5433, "protocol": "UDP"]])]),
            pod([container(ports: [["containerPort": "5433"]])]), pod([container(ports: [["name": "pg"]])]),
            pod([container(ports: [["containerPort": 5433, "protocol": "tcp"]])]),
        ]
        // Which container: the first whose image is a database the client speaks.
        all += [
            pod([container("app", image: "acme/shop:1"), container(image: "postgres:16")]),
            pod([container("exporter", image: "prometheuscommunity/postgres-exporter"), container("db", image: "postgres:16")]),
            pod([container("neo", image: "neo4j:5"), container("cache", image: "redis:7")]), pod([container("cass", image: "cassandra:4")]),
            pod([container(image: nil)]), pod([container(image: 7)]), pod([]), ["kind": "Pod"], ["spec": ["containers": "none"]],
            pod([container(image: "registry.acme.example:5000/platform/postgres:16@sha256:abc")]), pod([container(image: "POSTGRES")]),
            pod([container(image: "docker.io/library/mongo-express")]),
        ]
        return all
    }

    // MARK: Saying it

    private static func orNull(_ value: Any?) -> Any { value ?? NSNull() }

    private static func said(_ value: KubeEnvValue) -> Any {
        switch value {
        case .literal(let text): ["literal": text]
        case .secret(let name, let key): ["secret": [name, key]]
        case .secretIfHeld(let name, let key): ["secret-if-held": [name, key]]
        case .elsewhere: "elsewhere"
        }
    }

    private static func source(_ value: Any) -> KubeEnvValue? {
        if let text = value as? String, text == "elsewhere" { return .elsewhere }
        guard let object = value as? [String: Any] else { return nil }
        if let text = object["literal"] as? String { return .literal(text) }
        if let pair = object["secret"] as? [String], pair.count == 2 { return .secret(name: pair[0], key: pair[1]) }
        if let pair = object["secret-if-held"] as? [String], pair.count == 2 { return .secretIfHeld(name: pair[0], key: pair[1]) }
        return nil
    }

    private static func said(_ target: KubeDatabaseTarget) -> [String: Any] {
        [
            "kind": target.kind.rawValue, "container": target.container, "image": target.image, "port": target.port, "user": target.user.map(said),
            "database": target.database.map(said), "password": target.password.map(said), "root-password": target.rootPassword.map(said),
            "default-user": target.defaultUser, "default-database": orNull(target.defaultDatabase),
            "secret-keys": target.secretKeys.map { ["secret": $0.secret, "keys": $0.keys, "if-held": $0.ifHeld, "all": $0.all, "said": $0.said] },
            "password-in-secret": target.passwordInSecret,
        ]
    }

    private static func said(_ guess: DockerDatabaseGuess.Guess) -> [String: Any] {
        let connection = guess.connection
        return [
            "name": connection.name, "kind": connection.kind.rawValue, "host": connection.host, "port": connection.port ?? NSNull(), "user": connection.user,
            "database": connection.database, "ssl-mode": connection.sslMode.rawValue, "auth-source": connection.authSource, "password": orNull(guess.password),
        ]
    }

    // MARK: The cases

    func testADatabasePodIsReadAsOvertermReadsIt() {
        let cases = Self.pods.map { pod in Case(pod, KubeDatabase.detect(pod).map(Self.said) ?? NSNull()) }
        SharedAnswers.check("kubernetes", "database-detect", cases)
    }

    func testAContainersEnvIsMergedAsOvertermMergesIt() {
        var containers: [[String: Any]] = []
        for pod in Self.pods {
            for container in (pod["spec"] as? [String: Any])?["containers"] as? [[String: Any]] ?? [] {
                guard !containers.contains(where: { NSDictionary(dictionary: $0).isEqual(to: container) }) else { continue }
                containers.append(container)
            }
        }
        let cases = containers.map { container in Case(container, KubeDatabase.env(of: container).mapValues(Self.said)) }
        SharedAnswers.check("kubernetes", "database-env", cases)
    }

    func testTheForwardsPortIsOverterms() {
        var cases: [Case] = []
        for (kind, inside) in [(DatabaseKind.postgres, 5432), (.mysql, 3306), (.mariadb, 3306), (.clickhouse, 8123), (.redis, 6379), (.mongodb, 27017)] {
            for declared in [[], [inside], [inside + 1], [inside + 1, inside + 2], [inside, inside + 1], [9000], [33060], [9440], [9009], [0], [-1]] {
                cases.append(Case(["kind": kind.rawValue, "inside": inside, "declared": declared], KubeDatabase.port(kind, inside: inside, declared: declared)))
            }
        }
        SharedAnswers.check("kubernetes", "database-port", cases)
    }

    private static let reads: [KubeSecretValues] = [
        KubeSecretValues(),
        KubeSecretValues(values: ["pg-auth/password": "made-up-pw", "pg-auth/user": "shop-user"], read: ["pg-auth"]),
        KubeSecretValues(values: ["pg-env/POSTGRES_USER": "env-user"], read: ["pg-env"]),
        KubeSecretValues(values: [:], read: ["pg-env", "my-env"]),
        KubeSecretValues(values: ["my/pw": "made-up-pw", "my/root": "made-up-root"], read: ["my"]),
        KubeSecretValues(values: ["my/root": "made-up-root"], read: ["my"]),
        KubeSecretValues(values: ["my-env/MYSQL_PASSWORD": "made-up-pw", "my-env/MYSQL_ROOT_PASSWORD": "made-up-root"], read: ["my-env"]),
        KubeSecretValues(values: ["mongo/pw": "made-up-pw", "mongo-env/MONGODB_ROOT_PASSWORD": "made-up-root"], read: ["mongo", "mongo-env"]),
        KubeSecretValues(values: ["pg-env/POSTGRES_PASSWORD": ""], read: ["pg-env"]),
    ]

    private static func said(_ read: KubeSecretValues) -> [String: Any] { ["values": read.values, "read": read.read.sorted()] }

    func testAFieldIsResolvedAsOvertermResolvesIt() {
        let sources: [[KubeEnvValue]] = [
            [], [.literal("shop")], [.literal("")], [.secret(name: "pg-auth", key: "user")], [.secret(name: "pg-auth", key: "missing")],
            [.secretIfHeld(name: "pg-env", key: "POSTGRES_USER"), .literal("next")], [.secretIfHeld(name: "pg-env", key: "POSTGRESQL_USERNAME"), .literal("next")],
            [.secretIfHeld(name: "my-env", key: "MYSQL_USER"), .secretIfHeld(name: "pg-env", key: "POSTGRES_USER")],
            [.secretIfHeld(name: "pg-env", key: "A"), .secretIfHeld(name: "pg-env", key: "B")], [.elsewhere, .literal("never")],
            [.secretIfHeld(name: "pg-env", key: "POSTGRES_PASSWORD")],
        ]
        var cases: [Case] = []
        for source in sources {
            for (index, read) in Self.reads.enumerated() where index < 4 || index == 8 {
                for literal in [true, false] {
                    let (given, value) = KubeDatabase.resolve(source, read, literal: literal)
                    cases.append(Case(["sources": source.map(Self.said), "read": Self.said(read), "literal": literal], ["given": given, "value": Self.orNull(value)]))
                }
            }
        }
        SharedAnswers.check("kubernetes", "database-resolve", cases)
    }

    func testTheConnectionIsOverterms() {
        var cases: [Case] = []
        for pod in Self.pods {
            guard let target = KubeDatabase.detect(pod) else { continue }
            let read: [KubeSecretValues] = target.secretKeys.isEmpty ? [KubeSecretValues()] : Self.reads
            for values in read {
                let guess = KubeDatabase.connection(target, pod: "db-0", context: "kind-fake", namespace: "shop", localPort: 15_432, read: values)
                cases.append(Case(["pod": pod, "read": Self.said(values)], Self.said(guess)))
            }
        }
        SharedAnswers.check("kubernetes", "database-connection", cases)
    }

    func testWhatIsTakenOfASecretIsOverterms() {
        let values: [String: Data] = [
            "password": Data("made-up-pw".utf8), "user": Data("shop".utf8), "multi": Data("line one\nline\ttwo\r\n".utf8), "binary": Data([0xFF, 0xFE]),
            "nul": Data([0x41, 0x00]), "bell": Data([0x07]), "delete": Data([0x7F]), "empty": Data(), "accents": Data("şifre ğ 名前".utf8), "cut": Data([0xC3]),
        ]
        let read = KubeSecretRead(stripped: Data(), type: "Opaque", entries: [], values: values)
        var cases: [Case] = []
        for keys in [[], ["password"], ["password", "user", "missing"], Array(values.keys).sorted(), ["password", "password"]] {
            let input: [String: Any] = ["values": values.mapValues { Array($0) }, "keys": keys]
            cases.append(Case(input, KubeDatabase.take(read, keys: keys)))
        }
        SharedAnswers.check("kubernetes", "database-take", cases)
    }

    func testWhatKeepsAPodIsOverterms() {
        func pod(_ owners: Any?, hash: Any? = nil) -> [String: Any] {
            var metadata: [String: Any] = ["name": "db-0"]
            if let owners { metadata["ownerReferences"] = owners }
            if let hash { metadata["labels"] = ["pod-template-hash": hash] }
            return ["metadata": metadata]
        }
        func owner(_ kind: Any, _ name: Any, controller: Any? = true) -> [String: Any] {
            var owner: [String: Any] = ["kind": kind, "name": name]
            if let controller { owner["controller"] = controller }
            return owner
        }
        let pods: [[String: Any]] = [
            pod(nil), pod([owner("StatefulSet", "db")]), pod([owner("ReplicaSet", "web-7d9f8c", controller: true)], hash: "7d9f8c"),
            pod([owner("ReplicaSet", "web-7d9f8c")], hash: "abc"), pod([owner("ReplicaSet", "web-7d9f8c")]), pod([owner("ReplicaSet", "-7d9f8c")], hash: "7d9f8c"),
            pod([owner("ReplicaSet", "7d9f8c")], hash: "7d9f8c"), pod([owner("StatefulSet", "db", controller: false)]), pod([owner("StatefulSet", "db", controller: nil)]),
            pod([owner("StatefulSet", "db", controller: "true")]), pod([owner("StatefulSet", "")]), pod([owner("Job", "migrate")]), pod([owner("Rollout", "web")]),
            pod([owner("StatefulSet", "db", controller: false), owner("ReplicaSet", "web-1", controller: true)], hash: "1"),
            pod([owner("ReplicaSet", "web-1", controller: true), owner("StatefulSet", "db", controller: true)], hash: "1"), pod("none"), pod([owner(7, "db")]),
            pod([owner("StatefulSet", 7)]), pod([owner("ReplicaSet", "web-x-y")], hash: "x-y"), pod([owner("ReplicaSet", "web-x")], hash: 7),
        ]
        let cases = pods.map { pod -> Case in
            let controller = KubeDatabase.controller(of: pod)
            return Case(pod, controller.map { [$0.0.rawValue, $0.1] } ?? NSNull())
        }
        SharedAnswers.check("kubernetes", "database-controller", cases)
    }

    func testATemplateIsReadAsAPod() {
        let objects: [[String: Any]] = [
            ["kind": "Pod", "spec": ["containers": [["name": "db"]]]], ["kind": "Deployment", "spec": ["template": ["spec": ["containers": [["name": "db"]]]]]],
            ["kind": "StatefulSet", "spec": ["template": "none"]], ["kind": "Deployment", "spec": "none"], [:],
        ]
        SharedAnswers.check("kubernetes", "database-pod-like", objects.map { Case($0, KubeDatabase.podLike($0)) })
    }

    func testAStatefulSetsMembersAreOverterms() {
        var cases: [Case] = []
        for (pod, set) in [
            ("db-0", "db"), ("db-12", "db"), ("db-", "db"), ("db", "db"), ("db-a", "db"), ("db-0-1", "db"), ("db-0", "db-0"), ("db-db-0", "db"), ("dbx-0", "db"),
            ("db-٣", "db"), ("db-+1", "db"), ("db-00", "db"), ("-0", ""), ("db-0", ""),
        ] {
            cases.append(Case(["pod": pod, "set": set], KubeDatabaseOrigin.isMember(pod, of: set)))
        }
        SharedAnswers.check("kubernetes", "database-member", cases)
    }
}
