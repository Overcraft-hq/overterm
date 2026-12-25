import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes

private func row(
    _ image: String, _ ports: [DockerPort] = [], project: String? = nil, service: String? = nil, state: ContainerState = .running, name: String = "shop-db-1"
) -> ContainerSummary {
    var labels: [String: String] = [:]
    if let project { labels["com.docker.compose.project"] = project }
    if let service { labels["com.docker.compose.service"] = service }
    return ContainerSummary(Id: "x", Names: ["/" + name], Image: image, Created: 1, Ports: ports, Labels: labels, State: state.rawValue, Status: "")
}

private func tcp(_ inside: Int, _ outside: Int? = nil) -> DockerPort {
    DockerPort(IP: outside == nil ? nil : "0.0.0.0", PrivatePort: inside, PublicPort: outside, Type: "tcp")
}

private func inspect(_ image: String = "", env: [String] = [], cmd: [String] = [], exposed: [Int] = [], network: String = "bridge") -> ContainerDetail {
    ContainerDetail(
        Id: "x", Name: "/shop-db-1", State: .init(Status: "running", Running: true),
        Config: .init(Image: image, Env: env, Cmd: cmd, ExposedPorts: Dictionary(uniqueKeysWithValues: exposed.map { ("\($0)/tcp", EmptyObject()) })),
        HostConfig: .init(NetworkMode: network))
}

/// Why a container opens in no database, a sentence each; what makes one
/// known; what its env says. Pure.
final class DockerOpenInDatabaseTests: XCTestCase {
    private func refusal(_ container: ContainerSummary, env: [(key: String, value: String)] = [], endpoint: DockerEndpoint? = nil, detail: ContainerDetail? = nil)
        -> DockerDatabaseGuess.Refusal?
    {
        switch DockerDatabaseGuess.find(container, env: env, endpoint: endpoint, detail: detail) {
        case .success: nil
        case .failure(let refusal): refusal
        }
    }

    // MARK: The reasons

    func testAStoppedOneSaysStart() {
        let stopped = row("postgres:16", state: .exited)
        XCTAssertEqual(refusal(stopped), .notRunning(.exited))
        XCTAssertEqual(refusal(stopped)?.said(of: stopped), "shop-db-1 isn't running, so its database can't be reached: start it (s), then open it again.")
        XCTAssertEqual(refusal(stopped)?.steps(for: stopped), [.start])
        let paused = row("postgres:16", [tcp(5432, 55432)], state: .paused)
        XCTAssertEqual(refusal(paused)?.steps(for: paused), [.unpause])
        let restarting = row("postgres:16", state: .restarting)
        XCTAssertEqual(refusal(restarting)?.said(of: restarting).contains("keeps restarting"), true)
        XCTAssertEqual(refusal(restarting)?.steps(for: restarting), [])
    }

    func testAPortNotPublishedGivesTheComposeLine() throws {
        let service = row("postgres:16", [tcp(5432)], project: "shop", service: "db")
        let why = try XCTUnwrap(refusal(service))
        XCTAssertEqual(why, .notPublished(.postgres, port: 5432, instead: []))
        XCTAssertEqual(
            why.said(of: service, client: .postgres),
            "PostgreSQL listens on 5432 in shop-db-1, and that port isn't published on this Mac. "
                + #"In its compose file, give the service db ports: ["5432:5432"], then up again. Or press q: psql runs in the container itself."#)
        XCTAssertEqual(why.steps(for: service, client: .postgres), [.client(.postgres), .copyPorts(#"ports: ["5432:5432"]"#)])
        XCTAssertTrue(why.said(of: service, place: "box").contains("isn't published on box"), "a remote engine's host")
        let loose = row("postgres:16")
        XCTAssertEqual(refusal(loose)?.said(of: loose).hasSuffix("Run it again with -p 5432:5432."), true, "no compose file to change")
        XCTAssertEqual(refusal(loose)?.steps(for: loose), [])
    }

    func testAnotherPortIsNamed() throws {
        let clickhouse = row("clickhouse/clickhouse-server:24", [tcp(8123), tcp(9000, 59000)], project: "shop", service: "ch")
        let why = try XCTUnwrap(refusal(clickhouse))
        XCTAssertEqual(why, .notPublished(.clickhouse, port: 8123, instead: [9000]))
        let said = why.said(of: clickhouse)
        XCTAssertTrue(said.contains("only 9000 is") && said.contains("native protocol"), said)
        XCTAssertEqual(why.steps(for: clickhouse), [.copyPorts(#"- "8123:8123""#)], "one more entry under its ports")
        let neo4j = row("neo4j:5", [tcp(7687, 7687)])
        XCTAssertEqual(refusal(neo4j)?.said(of: neo4j).contains("Bolt"), true)
        let rabbit = row("rabbitmq:3", [tcp(5672, 5672)])
        XCTAssertEqual(refusal(rabbit)?.said(of: rabbit).contains("-management tag"), true)
        // The server moved, the published port didn't.
        let moved = row("postgres:16", [tcp(5432, 5432)])
        XCTAssertEqual(refusal(moved, env: [("PGPORT", "5433")]), .notPublished(.postgres, port: 5433, instead: [5432]))
        XCTAssertEqual(refusal(row("postgres:16", [tcp(5433, 5433)])), .notPublished(.postgres, port: 5432, instead: [5433]), "nothing says it listens there")
    }

    func testTheServersOwnPortIsFollowed() {
        func port(_ image: String, _ inside: Int, env: [(key: String, value: String)] = [], cmd: [String] = []) -> Int? {
            try? DockerDatabaseGuess.find(row(image, [tcp(inside, 51000)]), env: env, detail: inspect(image, cmd: cmd)).get().connection.port
        }
        XCTAssertEqual(port("postgres:16", 5433, env: [("PGPORT", "5433")]), 51000)
        XCTAssertEqual(port("bitnami/redis:7", 6380, env: [("REDIS_PORT_NUMBER", "6380")]), 51000)
        XCTAssertEqual(port("postgres:16", 5433, cmd: ["postgres", "-p", "5433"]), 51000)
        XCTAssertEqual(port("postgres:16", 5433, cmd: ["postgres", "-c", "port=5433"]), 51000)
        XCTAssertEqual(port("mysql:8", 3307, cmd: ["--port=3307"]), 51000)
        XCTAssertEqual(port("redis:7", 6380, cmd: ["sh", "-c", "redis-server --port 6380 --save 60 1"]), 51000)
        XCTAssertEqual(port("prom/prometheus", 9099, cmd: ["--config.file=/p.yml", "--web.listen-address=0.0.0.0:9099"]), 51000)
        XCTAssertEqual(port("minio/minio", 9100, cmd: ["server", "/data", "--console-address", ":9001", "--address", ":9100"]), 51000)
        XCTAssertNil(port("postgres:16", 5433))
    }

    func testNetworksThatPublishNothing() {
        let one = row("postgres:16", project: "shop", service: "db")
        for (mode, words) in [("host", "host's own network"), ("none", "has no network"), ("container:abc", "shares another container's network")] {
            let why = refusal(one, detail: inspect("postgres:16", network: mode))
            XCTAssertEqual(why, .network(mode, .postgres, port: 5432))
            XCTAssertEqual(why?.said(of: one).contains(words), true, why?.said(of: one) ?? "")
            XCTAssertEqual(why?.steps(for: one, client: .postgres), [.client(.postgres)], "a ports: line would be refused")
        }
        XCTAssertEqual(refusal(one, detail: inspect("postgres:16", network: "shop_default")), .notPublished(.postgres, port: 5432, instead: []))
    }

    func testARemoteHostsLoopback() {
        let bound = row("postgres:16", [DockerPort(IP: "127.0.0.1", PrivatePort: 5432, PublicPort: 15432, Type: "tcp")])
        let remote = DockerEndpoint(address: .tcp(host: "10.0.0.7", port: 2375), context: nil, source: "test")
        XCTAssertEqual(refusal(bound, endpoint: remote), .hostLoopback(.postgres, port: 15432, host: "10.0.0.7"))
        // Storage goes through no tunnel.
        let ssh = DockerEndpoint(address: .ssh(DockerSSHTarget(user: "me", host: "box")), context: nil, source: "test")
        let minio = row("minio/minio", [DockerPort(IP: "127.0.0.1", PrivatePort: 9000, PublicPort: 19000, Type: "tcp")])
        XCTAssertEqual(refusal(minio, endpoint: ssh), .hostLoopback(.s3, port: 19000, host: "box"))
        let open = try? DockerDatabaseGuess.find(row("minio/minio", [tcp(9000, 19000)]), env: [], endpoint: ssh).get()
        XCTAssertEqual(open?.connection.host, "box")
        XCTAssertEqual(open?.connection.sshEnabled, false)
    }

    func testWhatIsNoDatabaseNamesEveryKind() throws {
        let web = row("nginx:1.27", [tcp(80, 8080)])
        let why = try XCTUnwrap(refusal(web))
        let said = why.said(of: web)
        for (image, title) in [
            ("postgres", "PostgreSQL"), ("mysql", "MySQL"), ("mariadb", "MariaDB"), ("mongo", "MongoDB"), ("redis", "Redis"), ("clickhouse", "ClickHouse"),
            ("neo4j", "Neo4j"), ("elasticsearch", "Elasticsearch"), ("opensearch", "OpenSearch"), ("rabbitmq", "RabbitMQ"), ("influxdb", "InfluxDB"),
            ("prometheus", "Prometheus"), ("loki", "Loki"), ("tempo", "Tempo"), ("minio", "MinIO"), ("kafka", "Apache Kafka"),
        ] {
            XCTAssertNotNil(DockerDatabaseGuess.kind(of: image), image)
            XCTAssertTrue(said.contains(title), "\(title) in: \(said)")
        }
        XCTAssertEqual(DockerDatabaseGuess.spoken.count, Set(DockerDatabaseGuess.spoken).count)
        let mssql = row("mcr.microsoft.com/mssql/server:2022-latest", [tcp(1433, 1433)])
        XCTAssertEqual(refusal(mssql), .notADatabase(.mssql))
        XCTAssertEqual(refusal(mssql)?.steps(for: mssql), [.client(.mssql)], "its own client is there")
        XCTAssertEqual(refusal(mssql)?.said(of: mssql).contains("sqlcmd opens in its container with q"), true)
    }

    // MARK: Which kind

    func testOnlyTheLastComponentMakesAnImageATool() {
        for image in ["registry.example.com/platform-tools/postgres:16", "ghcr.io/acme/web/postgres:15"] {
            XCTAssertEqual(DockerDatabaseGuess.kind(of: image)?.0, .postgres, image)
            XCTAssertEqual(DockerClient.kind(of: image), .postgres, image)
        }
        XCTAssertNil(DockerDatabaseGuess.kind(of: "acme/redis-tools/api"), "a tool's folder names no database")
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "acme/control/kafka")?.0, .kafka)
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "acme/mongo-app/postgres")?.0, .postgres, "its own name first")
        XCTAssertNil(DockerDatabaseGuess.kind(of: "acme/postgres-exporter"))
    }

    func testTheKindsThePanelHad() throws {
        for (image, kind, port) in [
            ("prom/prometheus:v3", DatabaseKind.prometheus, 9090), ("grafana/loki:3", .loki, 3100), ("grafana/tempo:2.6", .tempo, 3200),
            ("minio/minio", .s3, 9000), ("quay.io/minio/minio:latest", .s3, 9000), ("bitnami/minio:2025", .s3, 9000), ("citusdata/citus:12", .postgres, 5432),
            ("paradedb/paradedb", .postgres, 5432), ("docker.dragonflydb.io/dragonflydb/dragonfly", .redis, 6379), ("eqalpha/keydb", .redis, 6379),
        ] {
            XCTAssertEqual(DockerDatabaseGuess.kind(of: image)?.0, kind, image)
            XCTAssertEqual(DockerDatabaseGuess.kind(of: image)?.port, port, image)
        }
        for image in [
            "minio/mc", "minio/console", "minio/operator", "prom/alertmanager", "prom/pushgateway", "prom/node-exporter", "prometheus/adapter",
            "grafana/loki-canary", "grafana/tempo-query", "grafana/promtail", "grafana/grafana", "localstack/localstack", "cockroachdb/cockroach",
            "quay.io/prometheus-operator/prometheus-config-reloader",
        ] {
            XCTAssertNil(DockerDatabaseGuess.kind(of: image), image)
        }
        let minio = try DockerDatabaseGuess.find(
            row("minio/minio", [tcp(9000, 59000), tcp(9001, 59001)]), env: [("MINIO_ROOT_USER", "ot"), ("MINIO_ROOT_PASSWORD", "pw")]
        ).get()
        XCTAssertEqual(minio.connection.provider, .minio)
        XCTAssertTrue(minio.connection.pathStyle)
        XCTAssertEqual(minio.connection.host, "127.0.0.1")
        XCTAssertEqual(minio.connection.port, 59000)
        XCTAssertEqual(minio.connection.user, "ot")
        XCTAssertEqual(minio.password, "pw")
        XCTAssertNil(minio.connection.problem)
        let loki = try DockerDatabaseGuess.find(row("grafana/loki:3", [tcp(3100, 53100)]), env: []).get()
        XCTAssertEqual(loki.connection.kind, .loki)
        XCTAssertEqual(loki.connection.sslMode, .disable)
        XCTAssertEqual(loki.connection.user, "")
    }

    func testAComposeBuiltDatabaseIsKnownByItsServiceEnvAndPort() {
        func kind(_ service: String, _ ports: [DockerPort], _ detail: ContainerDetail? = nil, image: String? = nil, project: String = "shop") -> DatabaseKind? {
            DockerDatabaseGuess.kind(of: row(image ?? "\(project)-\(service)", ports, project: project, service: service), detail: detail)?.0
        }
        XCTAssertEqual(kind("db", [tcp(5432, 5432)]), .postgres, "its service and port")
        XCTAssertEqual(kind("db", [tcp(3306)]), .mysql, "exposed is enough: whether it is published is another question")
        XCTAssertEqual(kind("db", [tcp(3306)], inspect(env: ["MARIADB_VERSION=1:11.4"])), .mariadb, "its env says which")
        XCTAssertEqual(kind("orders", [tcp(5432)], inspect(env: ["PGDATA=/var/lib/postgresql/data"])), .postgres, "its env and port")
        XCTAssertEqual(kind("db", [], inspect(env: ["PG_MAJOR=16"], exposed: [5432])), .postgres, "stopped: what inspect says it exposes")
        XCTAssertEqual(kind("db", [tcp(5432)], image: "shop_db"), .postgres, "Compose v1's name")
        // What is none.
        XCTAssertNil(kind("orders", [tcp(5432)]), "the port alone says nothing")
        XCTAssertNil(kind("db", [tcp(8080)]))
        XCTAssertNil(kind("api", [tcp(3000, 3000)], inspect(env: ["POSTGRES_PASSWORD=x", "POSTGRES_USER=y"])), "an API has its database's password")
        XCTAssertNil(kind("db-admin", [tcp(5432)]), "a tool")
        XCTAssertNil(kind("db", [tcp(5432, 5432)], image: "acme/orders"), "an image of its own name, not Compose's")
        XCTAssertNil(kind("api", [tcp(5432, 5432)], project: "shop-wt-postgres-upgrade"), "a branch named after postgres")
        XCTAssertNil(kind("api", [tcp(8080, 8080)], inspect(env: ["PATH=/bin"]), project: "postgres"), "a project named after postgres")
        let built = row("shop-db", [tcp(5432)], project: "shop", service: "db")
        XCTAssertEqual(DockerClient.kind(of: built), .postgres, "so its client opens too")
        XCTAssertTrue(DockerClient.isBuiltUnnamed(built))
        XCTAssertFalse(DockerClient.isBuiltUnnamed(row("shop-postgres", project: "shop", service: "postgres")), "its name says it")
        XCTAssertFalse(DockerClient.isBuiltUnnamed(row("nginx", project: "shop", service: "web")))
    }

    // MARK: What the env says

    func testBitnamisPostgresAndASecretsFile() throws {
        let port = [tcp(5432, 55432)]
        let bitnami = try DockerDatabaseGuess.find(
            row("bitnami/postgresql:16", port), env: [("POSTGRESQL_USERNAME", "app"), ("POSTGRESQL_PASSWORD", "pw"), ("POSTGRESQL_DATABASE", "shop")]
        ).get()
        XCTAssertEqual([bitnami.connection.user, bitnami.connection.database, bitnami.password], ["app", "shop", "pw"])
        XCTAssertNil(bitnami.note)
        let unnamed = try DockerDatabaseGuess.find(row("bitnami/postgresql:16", port), env: [("POSTGRESQL_USERNAME", "app")]).get()
        XCTAssertEqual(unnamed.connection.database, "postgres", "Bitnami's database whoever the user")
        let secret = try DockerDatabaseGuess.find(
            row("postgres:16", port), env: [("POSTGRES_USER", "shop"), ("POSTGRES_PASSWORD_FILE", "/run/secrets/pg")]
        ).get()
        XCTAssertNil(secret.password)
        XCTAssertEqual(secret.note, "Its password is in a secret file (POSTGRES_PASSWORD_FILE), which Overterm doesn't read: type it.")
        XCTAssertEqual(secret.connection.database, "shop")
        let both = try DockerDatabaseGuess.find(
            row("postgres:16", port), env: [("POSTGRES_USER_FILE", "/run/secrets/u"), ("POSTGRES_PASSWORD_FILE", "/run/secrets/p")]
        ).get()
        XCTAssertEqual(both.connection.user, "", "not guessed as postgres")
        XCTAssertEqual(both.note?.contains("user and password are in secret files (POSTGRES_USER_FILE, POSTGRES_PASSWORD_FILE)"), true, both.note ?? "")
        let mysql = try DockerDatabaseGuess.find(
            row("mysql:8", [tcp(3306, 53306)]), env: [("MYSQL_USER", "app"), ("MYSQL_PASSWORD_FILE", "/s"), ("MYSQL_ROOT_PASSWORD", "r00t")]
        ).get()
        XCTAssertEqual(mysql.connection.user, "app")
        XCTAssertNil(mysql.password, "never root's for the app's user")
        XCTAssertNotNil(mysql.note)
    }

    /// The guess, the client in the container and a pod's form read the
    /// same names: each one alone is found by all three.
    func testTheThreeReadTheSameNames() throws {
        let kinds: [(DockerClient.Kind, String)] = [
            (.postgres, "postgres:16"), (.mysql, "mysql:8"), (.mariadb, "mariadb:11"), (.redis, "redis:7"), (.valkey, "valkey/valkey:8"),
            (.clickhouse, "clickhouse/clickhouse-server"),
        ]
        for (kind, image) in kinds {
            let table = DatabaseImageEnv.of(kind)
            let inside = try XCTUnwrap(kind.database?.port)
            for name in table.password {
                // MySQL's app user is one only with its password.
                let user = table.user.first.map { [$0: "app"] } ?? [:]
                let env = user.merging([name: "s3cret"]) { $1 }
                let guess = try DockerDatabaseGuess.find(row(image, [tcp(inside, 50000)]), env: env.map { ($0.key, $0.value) }).get()
                XCTAssertEqual(guess.password, "s3cret", "\(image) \(name)")
                let script = DockerClient.arguments(kind, env: Set(env.keys)).joined(separator: " ")
                if name != "CLICKHOUSE_PASSWORD" { XCTAssertTrue(script.contains("$" + name), "\(image) \(name): \(script)") }
                let pod: [String: Any] = ["spec": ["containers": [["name": "db", "image": image, "env": env.map { ["name": $0.key, "value": $0.value] }]]]]
                XCTAssertEqual(try XCTUnwrap(KubeDatabase.detect(pod)).password, [.literal("s3cret")], "\(image) \(name)")
            }
        }
    }

    // MARK: The one saved already

    @MainActor
    func testTheConnectionSavedAlreadyIsFound() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-saved-\(UUID().uuidString.prefix(6))")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = DatabaseStore(file: folder.appendingPathComponent("connections.json"), secrets: MemoryDatabaseSecrets())
        let guess = try DockerDatabaseGuess.find(row("postgres:16", [tcp(5432, 55432)]), env: [("POSTGRES_USER", "shop")]).get().connection
        XCTAssertNil(store.saved(like: guess))
        var byHand = DatabaseConnection(name: "mine", kind: .postgres)
        byHand.port = 55432
        byHand.user = "admin"
        try store.save(byHand)
        XCTAssertNil(store.saved(like: guess), "another project's on the same port isn't this one")
        var own = guess
        own.id = UUID()
        own.name = "renamed"
        try store.save(own)
        XCTAssertEqual(store.saved(like: guess)?.id, own.id)
        own.host = "localhost"
        try store.save(own)
        XCTAssertEqual(store.saved(like: guess)?.id, own.id, "localhost is 127.0.0.1")
        var other = guess
        other.port = 55433
        XCTAssertEqual(store.saved(like: other)?.id, own.id, "the same container, its port moved")
        other.origin = nil
        XCTAssertNil(store.saved(like: other))
        other = guess
        other.kind = .mysql
        XCTAssertNil(store.saved(like: other))
        other = guess
        other.origin = nil
        other.sshEnabled = true
        other.sshHost = "box"
        XCTAssertNil(store.saved(like: other), "a tunnel's 127.0.0.1 is another machine's")
    }
}

/// The verb itself, against the fake engine: every failure said, on the
/// page or over the window.
@MainActor
final class DockerOpenInDatabaseVerbTests: XCTestCase {
    private var fake: FakeDockerEngine!
    private var model: DockerModel!
    private var page: DockerPageModel!
    private var alerts: [String] = []
    private var choices: [(why: String, buttons: [String], pick: (Int) -> Void)] = []
    private var opened: [DockerDatabaseGuess.Guess] = []
    private var copied: [String] = []

    override func setUp() async throws {
        let socket = "/tmp/ot-docker-\(UUID().uuidString.prefix(8)).sock"
        fake = FakeDockerEngine(socket: socket)
        try fake.start()
        let endpoint = DockerEndpoint(address: .unix(socket), context: nil, source: "test")
        model = DockerModel(endpoint: { endpoint }, retries: [.milliseconds(50)], poll: .milliseconds(200))
        page = DockerPageModel(docker: model)
        page.actions = DockerActions(run: { _, _ in }, confirm: { _, _, _, then in then() }, open: { _ in }, copy: { [weak self] in self?.copied.append($0) }, settings: {})
        page.actions?.alert = { [weak self] _, why in self?.alerts.append(why) }
        page.actions?.choose = { [weak self] _, why, buttons, then in self?.choices.append((why, buttons, then)) }
        page.actions?.openDatabase = { [weak self] in self?.opened.append($0) }
    }

    override func tearDown() async throws {
        Settings.shared.set("database.enabled", nil)
        model.stop()
        fake.stop()
    }

    private func eventually(_ what: String, _ condition: () -> Bool) async throws {
        for _ in 0..<250 {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTFail(what)
    }

    private func listed(_ id: String) async throws -> ContainerSummary {
        model.start()
        try await eventually("listed") { model.container(id) != nil }
        return try XCTUnwrap(model.container(id))
    }

    func testOffThePageItIsSaidOverTheWindow() async throws {
        let db = try await listed(fake.add(name: "shop-db-1", image: "postgres:16", project: "shop", service: "db"))
        page.openInDatabase(db)
        try await eventually("said") { choices.count == 1 }
        XCTAssertEqual(choices[0].buttons, ["Open psql", "Copy ports: Line"])
        choices[0].pick(1)
        XCTAssertEqual(copied, [#"ports: ["5432:5432"]"#])
        XCTAssertNil(page.error, "nothing left on a page nobody sees")
        page.visible = true
        page.openInDatabase(db)
        try await eventually("on the page") { page.error != nil }
        XCTAssertEqual(page.errorSteps.text, page.error)
        XCTAssertEqual(page.errorSteps.steps.map(\.title), ["Open psql", "Copy ports: Line"])
        XCTAssertEqual(choices.count, 1)
        page.errorSteps.steps[1].perform()
        XCTAssertNotNil(page.error, "the line copied, the reason still there to follow")
    }

    func testAnInspectThatFailsIsSaid() async throws {
        let db = try await listed(fake.add(name: "shop-db-1", image: "postgres:16"))
        try await model.remove(db.Id, force: true)
        page.openInDatabase(db)
        try await eventually("said") { alerts.count == 1 }
        XCTAssertTrue(alerts[0].hasPrefix("Couldn't read shop-db-1: "), alerts[0])
        model.stop()
        let none = DockerPageModel(docker: DockerModel(endpoint: { DockerEndpoint(address: .unix("/tmp/ot-none.sock"), context: nil, source: "test") }))
        none.actions = page.actions
        none.openInDatabase(db)
        try await eventually("no engine") { alerts.count == 2 }
        XCTAssertTrue(alerts[1].contains("Docker isn't answering"), alerts[1])
    }

    func testAStoppedOneStartsByWhoeverActs() async throws {
        let id = fake.add(name: "shop-db-1", image: "postgres:16", state: .exited)
        let db = try await listed(id)
        var acted: [DockerEngine.ContainerAction] = []
        let verb = page.verbs(for: db, act: { acted.append($0) }).first { $0.key == "d" }
        XCTAssertNil(verb?.unavailable, "offered: it says what to do")
        verb?.perform()
        try await eventually("said") { choices.first?.buttons == ["Start"] }
        choices[0].pick(0)
        XCTAssertEqual(acted, [.start], "the panel's own start")
        // An engine set read-only refuses that Start as it does every other.
        model.engineSettings = { [weak self] in [self?.model.endpoint?.host ?? "": DockerEngineSettings(writable: false)] }
        XCTAssertNotNil(page.engineGuard?.readOnlyReason)
        choices[0].pick(0)
        XCTAssertEqual(acted, [.start], "not past the engine's guard")
        XCTAssertEqual(alerts, [page.engineGuard?.readOnlyReason].compactMap { $0 })
    }

    func testABuiltServiceIsReadWhenPressed() async throws {
        let port = DockerPort(IP: "0.0.0.0", PrivatePort: 5432, PublicPort: 55432, Type: "tcp")
        let id = fake.add(name: "shop-orders-1", image: "shop-orders", project: "shop", service: "orders", ports: [port], env: ["PGDATA=/data", "POSTGRES_PASSWORD=pw"])
        let web = fake.add(name: "web", image: "nginx:1.27")
        _ = try await listed(id)
        page.visible = true
        page.selection = [id]
        XCTAssertTrue(page.press("d"))
        try await eventually("the form") { opened.first?.connection.port == 55432 }
        XCTAssertEqual(opened.first?.password, "pw")
        try await eventually("web listed") { model.container(web) != nil }
        page.selection = [web]
        page.press("d")
        XCTAssertEqual(page.error?.contains("web isn't a database the Database client speaks"), true, page.error ?? "nothing")
        XCTAssertFalse(fake.requests.contains { $0.contains("/containers/\(web)/json") }, "nothing read for an image that says what it is")
    }

    func testTheVerbIsGreyedWithTheClientOff() async throws {
        let db = try await listed(fake.add(name: "shop-db-1", image: "postgres:16"))
        XCTAssertNil(page.verbs(for: db).first { $0.key == "d" }?.unavailable)
        Settings.shared.set("database.enabled", .bool(false))
        let why = "The Database client is off: Settings ▸ Database turns it on."
        XCTAssertEqual(page.verbs(for: db).first { $0.key == "d" }?.unavailable, why)
        page.visible = true
        page.selection = [db.Id]
        page.press("d")
        XCTAssertEqual(page.keySaid, why)
        XCTAssertTrue(opened.isEmpty)
    }
}
