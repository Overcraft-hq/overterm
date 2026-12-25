import Combine
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker

private func container(
    _ id: String, _ image: String = "postgres:16", port: Int? = nil, project: String? = nil, folder: String? = nil, state: ContainerState = .running,
    labels extra: [String: String] = [:], inside: Int = 5432
) -> ContainerSummary {
    var labels = extra
    if let project {
        labels["com.docker.compose.project"] = project
        labels["com.docker.compose.service"] = "db"
    }
    if let folder {
        labels["com.docker.compose.project.working_dir"] = folder
        labels["com.docker.compose.project.config_files"] = folder + "/compose.yaml"
    }
    let published = DockerPort(IP: port == nil ? nil : "0.0.0.0", PrivatePort: inside, PublicPort: port, Type: "tcp")
    return ContainerSummary(
        Id: id, Names: ["/" + id], Image: image, Created: 1, Ports: state == .running ? [published] : [], Labels: labels, State: state.rawValue, Status: "")
}

/// Found Here's rows: from the containers, the connections and the checkout. Pure.
final class DatabaseFoundTests: XCTestCase {
    private func rows(_ containers: [ContainerSummary], known: [DatabaseConnection] = [], opened: Set<String> = [], checkout: String? = nil) -> [String] {
        DatabaseDiscovery.listed(DockerDatabaseDiscovery.found(containers), known: known, opened: opened, checkout: checkout).map { "\($0.name): \($0.detail)" }
    }

    private func saved(_ name: String, port: Int, kind: DatabaseKind = .postgres) -> DatabaseConnection {
        var connection = DatabaseConnection(name: name, kind: kind)
        connection.host = "localhost"
        connection.port = port
        connection.user = "app"
        return connection
    }

    func testEachSaysItsKindNameAndState() {
        XCTAssertEqual(
            rows([
                container("a", port: 5432), container("b", state: .exited), container("c"), container("d", "redis:7", port: 6379, inside: 6379),
                container("e", "clickhouse/clickhouse-server:24", port: 9000, inside: 9000), container("f", state: .paused),
                container("g", "minio/minio", port: 9000, inside: 9000), container("web", "nginx:1", port: 80, inside: 80),
            ]),
            [
                "a: PostgreSQL · running", "d: Redis · running", "g: MinIO · running", "b: PostgreSQL · stopped", "c: PostgreSQL · port not published",
                "e: ClickHouse · port 8123 not published", "f: PostgreSQL · paused",
            ])
    }

    func testTheCheckoutsOwnStackIsFirst() {
        let all = [
            container("alone", port: 5433), container("x", port: 5434, project: "blog", folder: "/work/blog"),
            container("y", project: "shop", folder: "/work/shop/deploy", state: .exited), container("z", port: 5435, project: "shopping", folder: "/work/shopping"),
        ]
        XCTAssertEqual(
            rows(all, checkout: "/work/shop"),
            ["shop db: PostgreSQL · stopped", "alone: PostgreSQL · running", "blog db: PostgreSQL · running", "shopping db: PostgreSQL · running"])
        XCTAssertEqual(rows(all).first, "alone: PostgreSQL · running", "no checkout, none is its own")
    }

    func testWhatIsNobodysToConnectToIsLeftOut() {
        XCTAssertEqual(
            rows([
                container("run", port: 5432, project: "shop", labels: ["com.docker.compose.oneoff": "True"]),
                container("pod", labels: ["io.kubernetes.pod.name": "db-0"]), container("byid", "sha256:abcdef", port: 5432),
            ]), [])
    }

    func testOneAlreadySavedIsNotListedAgain() {
        let shop = container("s", port: 5432, project: "shop"), blog = container("b", port: 5432, project: "blog")
        XCTAssertEqual(rows([shop], known: [saved("Mine", port: 5432)]), [], "by its address, whatever its name")
        XCTAssertEqual(rows([shop], known: [saved("Mine", port: 5433)]).count, 1)
        XCTAssertEqual(rows([shop], known: [saved("Mine", port: 5432, kind: .mysql)]).count, 1)
        // Two projects taking turns on a port: the other's connection isn't this one's.
        let shopStopped = container("s", project: "shop", state: .exited)
        XCTAssertEqual(rows([shopStopped, blog], known: [saved("shop db", port: 5432)]), ["blog db: PostgreSQL · running"])
        XCTAssertEqual(rows([shopStopped], known: [saved("other", port: 5432)]).count, 1, "one stopped is known by its name alone")
        XCTAssertEqual(rows([shop, blog], opened: ["s"]), ["blog db: PostgreSQL · running"])
    }

    func testTheSameContainersAreTheSameList() {
        let one = [container("a", port: 5432)]
        XCTAssertEqual(DockerDatabaseDiscovery.found(one), DockerDatabaseDiscovery.found(one))
    }
}

/// When it is read, and what a connection not saved leaves. The engine is the fake one.
@MainActor
final class DatabaseFoundModelTests: XCTestCase {
    private func model(_ file: String = "ot-found-\(UUID().uuidString).json") -> DatabaseModel {
        DatabaseModel(store: DatabaseStore(file: FileManager.default.temporaryDirectory.appendingPathComponent(file), secrets: MemoryDatabaseSecrets()))
    }

    private func eventually(_ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(5)
        while !condition(), Date() < deadline { try? await Task.sleep(for: .milliseconds(20)) }
        return condition()
    }

    func testNothingIsReadWhileThePanelIsHiddenOrTheSettingOff() async throws {
        let socket = "/tmp/ot-found-\(UUID().uuidString.prefix(8)).sock"
        let fake = FakeDockerEngine(socket: socket)
        try fake.start()
        defer { fake.stop() }
        _ = fake.add(name: "shop-db-1", image: "postgres:16", ports: [DockerPort(IP: "0.0.0.0", PrivatePort: 5432, PublicPort: 5432, Type: "tcp")])
        let endpoint = DockerEndpoint(address: .unix(socket), context: nil, source: "test")
        let docker = DockerModel(endpoint: { endpoint }, retries: [.milliseconds(50)])
        defer { docker.stop() }
        let model = model()
        var on = false
        model.discovers = { on }
        model.discovery = { tell in DockerDatabaseDiscovery.follow(docker, tell) }
        let window = NSObject()

        model.updateDiscovery()
        XCTAssertFalse(docker.isWatching, "hidden")
        model.setPanelVisible(true, for: window)
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertFalse(docker.isWatching, "the setting off")
        XCTAssertEqual(fake.requests, [])

        on = true
        model.restartDiscovery()
        let listed = await eventually { model.listedFound().map(\.name) == ["shop-db-1"] }
        XCTAssertTrue(listed, "\(model.found)")
        XCTAssertEqual(docker.viewerCount, 0, "no poll of its own")
        XCTAssertFalse(fake.requests.contains { $0.contains("/containers/") && !$0.contains("/containers/json") }, "no inspect: \(fake.requests)")

        model.setPanelVisible(false, for: window)
        XCTAssertTrue(model.found.isEmpty)
        XCTAssertFalse(docker.isWatching, "watched for the panel alone")
        let before = fake.requests.count
        _ = fake.add(name: "blog-db-1", image: "postgres:16")
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(fake.requests.count, before)
    }

    func testAWatchOthersAskedForGoesOn() {
        let endpoint = DockerEndpoint(address: .unix("/tmp/ot-none-\(UUID().uuidString.prefix(8)).sock"), context: nil, source: "test")
        let docker = DockerModel(endpoint: { endpoint }, retries: [.seconds(30)])
        defer { docker.stop() }
        docker.look()
        docker.start()
        docker.endLook()
        XCTAssertTrue(docker.isWatching)
        // A remote engine's ssh is never opened to list its databases.
        let remote = DockerModel(endpoint: { DockerEndpoint(address: .ssh(.init(user: nil, host: "far", port: nil)), context: nil, source: "test") })
        remote.look()
        XCTAssertFalse(remote.isWatching)
        remote.endLook()
    }

    private func support(_ name: String) -> String {
        (try? String(contentsOf: AppEnvironment.supportDirectory.appendingPathComponent("Database/\(name)"), encoding: .utf8)) ?? ""
    }

    func testAConnectionNotSavedLeavesNothing() throws {
        let model = model()
        defer { DatabaseModel.removeRunConsoles() }
        var connection = DatabaseConnection(name: "shop db", kind: .postgres)
        connection.user = "app"
        let id = connection.id
        model.addUnsaved(connection, password: "hunter2-unsaved", origin: "s")
        XCTAssertEqual(model.panelSections().map(\.title), [DatabaseModel.unsavedTitle])
        XCTAssertEqual(model.anyConnection(id), connection)
        XCTAssertEqual(model.secrets(for: id).value(.password, for: id), "hunter2-unsaved")
        // Not an agent's to see: their tools list the store's and the checkout's.
        XCTAssertTrue(model.store.connections.isEmpty && model.here(for: "/work/shop").isEmpty)

        model.record("SELECT 'unsaved-marker'", on: id, rows: 1, error: nil)
        model.save("unsaved query", text: "SELECT 1", on: id)
        XCTAssertEqual(model.history(for: id).count, 1)
        XCTAssertEqual(model.saved(for: id).count, 1)
        let console = model.console(for: connection)
        XCTAssertTrue(DatabaseModel.isRunConsole(console))
        XCTAssertEqual(model.connection(for: console)?.id, id)
        // Another connection's write takes none of it along.
        model.record("SELECT 2", on: UUID(), rows: 1, error: nil)
        XCTAssertFalse(FileManager.default.fileExists(atPath: model.store.file.path))
        XCTAssertNil(model.store.secrets.value(.password, for: id))
        XCTAssertFalse(support("history.json").contains(id.uuidString) || support("history.json").contains("unsaved-marker"))
        XCTAssertFalse(support("saved.json").contains(id.uuidString))
        XCTAssertFalse("\(AppEnvironment.defaults.dictionary(forKey: "databaseFileConnections") ?? [:])".contains(id.uuidString))

        XCTAssertEqual(model.forget(connection), console)
        XCTAssertFalse(FileManager.default.fileExists(atPath: console.path))
        // A statement that answers after it.
        model.record("SELECT 'late'", on: id, rows: 1, error: nil)
        XCTAssertTrue(model.history(for: id).isEmpty && model.saved(for: id).isEmpty && !model.hasConnections)
        XCTAssertNil(model.secrets(for: id).value(.password, for: id))
    }

    func testSavedItIsAConnectionAsAnyOther() throws {
        let model = model()
        defer {
            DatabaseModel.removeRunConsoles()
            try? FileManager.default.removeItem(at: model.store.file)
        }
        var connection = DatabaseConnection(name: "shop db", kind: .postgres)
        connection.user = "app"
        model.addUnsaved(connection, password: "hunter2", origin: "s")
        let session = model.session(connection)
        model.record("SELECT 'kept-marker'", on: connection.id, rows: 1, error: nil)
        let console = model.console(for: connection)
        try model.store.save(connection, password: model.unsavedPassword(connection))
        let moved = try XCTUnwrap(model.keep(connection))
        XCTAssertEqual(moved.from, console)
        XCTAssertTrue(FileManager.default.fileExists(atPath: moved.to.path) && !DatabaseModel.isRunConsole(moved.to))
        XCTAssertEqual(model.connection(for: moved.to)?.id, connection.id)
        XCTAssertNil(model.connection(for: moved.from))
        XCTAssertTrue(model.session(connection) === session, "still the one that was open")
        XCTAssertFalse(model.isUnsaved(connection.id))
        XCTAssertNil(model.unsavedPassword(connection))
        XCTAssertEqual(model.store.secrets.value(.password, for: connection.id), "hunter2")
        XCTAssertTrue(support("history.json").contains("kept-marker"))
        try? FileManager.default.removeItem(at: moved.to)
    }

    func testAPasswordNotFoundSaysSaveForOneNotSaved() {
        let asks = DatabaseError.failed("authMechanismRequiresPassword")
        XCTAssertTrue(DatabaseSession.explain(asks, passwordGiven: false, readProblem: nil, unsaved: true).contains("Save…"))
        XCTAssertTrue(DatabaseSession.explain(asks, passwordGiven: false, readProblem: nil).contains("Edit Connection…"))
    }

    func testTheMenus() {
        let model = model()
        let actions = DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in })
        let found = DockerDatabaseDiscovery.found([container("a", port: 5439)])[0]
        XCTAssertEqual(
            RowMenuEntry.titles(DatabaseRowMenus.found(found, actions: actions)), ["New Connection…", "Connect Without Saving", "—", "Show in Docker", "Copy Name"])
        let connection = DatabaseConnection(name: "shop db", kind: .postgres)
        model.checkout = "/work/shop"
        model.addUnsaved(connection, password: nil)
        let titles = RowMenuEntry.titles(DatabaseRowMenus.connection(connection, session: model.session(connection), model: model, actions: actions))
        XCTAssertEqual(titles.suffix(2), ["Save…", "Forget…"])
        XCTAssertFalse(titles.contains { $0.contains("Bind") || $0.contains("Edit") || $0.contains("Duplicate") || $0.contains("Delete") }, "\(titles)")
        // The keyboard walks both.
        model.found = [found]
        XCTAssertEqual(model.keyRows().map(\.key), [connection.id.uuidString, found.key])
        model.collapsedGroups = [DatabaseDiscovery.sectionTitle]
        XCTAssertEqual(model.keyRows().map(\.key), [connection.id.uuidString])
    }
}
