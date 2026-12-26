import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker

private func container(
    _ id: String, _ image: String = "postgres:16", port: Int? = nil, project: String? = nil, folder: String? = nil, state: ContainerState = .running,
    created: Int = 1
) -> ContainerSummary {
    var labels: [String: String] = [:]
    if let project {
        labels["com.docker.compose.project"] = project
        labels["com.docker.compose.service"] = "db"
        labels["com.docker.compose.project.working_dir"] = folder
    }
    let published = DockerPort(IP: port == nil ? nil : "0.0.0.0", PrivatePort: 5432, PublicPort: port, Type: "tcp")
    return ContainerSummary(
        Id: id, Names: ["/" + id], Image: image, Created: created, Ports: state == .running ? [published] : [], Labels: labels, State: state.rawValue, Status: "")
}

private func saved(_ name: String, port: Int = 5432, from place: DatabaseOrigin.Place? = nil, kind: DatabaseKind = .postgres) -> DatabaseConnection {
    var connection = DatabaseConnection(name: name, kind: kind)
    connection.host = "localhost"
    connection.port = port
    connection.user = "app"
    connection.origin = place.map { DatabaseOrigin($0) }
    return connection
}

private func shop(_ folder: String = "/work/shop") -> DatabaseOrigin.Place { .compose(project: "shop", service: "db", folder: folder) }

/// What a saved connection keeps of where it came from, and what follows from it. Pure.
final class DatabaseOriginTests: XCTestCase {
    private func roundTrip(_ json: String) throws -> (DatabaseConnection, [String: Any]) {
        let read = try JSONDecoder().decode(DatabaseConnection.self, from: Data(json.utf8))
        let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(read)) as? [String: Any]
        return (read, try XCTUnwrap(written))
    }

    func testEachPlaceIsReadAsItWasWritten() throws {
        let pod = DatabaseOrigin.Pod(context: "dev", namespace: "shop", owner: .statefulset, name: "db", pod: "db-0", port: 5432)
        for place in [shop(), shop(""), .container(name: "ledger"), .pod(pod)] as [DatabaseOrigin.Place] {
            let connection = saved("c", from: place)
            let read = try JSONDecoder().decode(DatabaseConnection.self, from: JSONEncoder().encode(connection))
            XCTAssertEqual(read, connection)
            XCTAssertEqual(read.origin?.place, place)
        }
        let far = DatabaseOrigin(.container(name: "db"), engine: "build-box")
        XCTAssertEqual(try JSONDecoder().decode(DatabaseOrigin.self, from: JSONEncoder().encode(far)).engine, "build-box")
    }

    func testAnOlderFileReadsAndAConnectionWithoutOneWritesNone() throws {
        let (read, written) = try roundTrip(#"{"id":"6F0A1F0E-7E0B-4B57-9C0B-0C9B3C1D2E3F","name":"old","kind":"postgres","host":"localhost","port":5432,"user":"app"}"#)
        XCTAssertNil(read.origin)
        XCTAssertNil(written["origin"])
    }

    func testOneThisVersionCantReadIsKeptAsItWasWritten() throws {
        for origin in [
            #"{"kind":"vm","name":"box","deep":{"list":[1,2.5,true,null]}}"#, #"{"kind":"pod","context":"dev","namespace":"n","owner":"rollout","name":"db","port":5432}"#,
            #""later""#,
        ] {
            let (read, written) = try roundTrip(#"{"id":"6F0A1F0E-7E0B-4B57-9C0B-0C9B3C1D2E3F","name":"new","kind":"postgres","host":"localhost","port":5432,"origin":\#(origin)}"#)
            XCTAssertNotNil(read.origin)
            XCTAssertNil(read.origin?.place)
            let before = try JSONSerialization.jsonObject(with: Data(origin.utf8), options: .fragmentsAllowed) as? NSObject
            XCTAssertEqual(written["origin"] as? NSObject, before)
        }
        // A field of a newer version's beside those read here stays too.
        let (_, written) = try roundTrip(
            #"{"id":"6F0A1F0E-7E0B-4B57-9C0B-0C9B3C1D2E3F","name":"new","kind":"postgres","origin":{"kind":"container","name":"db","digest":"abc"}}"#)
        XCTAssertEqual((written["origin"] as? [String: Any])?["digest"] as? String, "abc")
    }

    @MainActor func testTheFileHoldsNoSecretOfTheContainers() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("ot-origin-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        let made = DockerDatabaseGuess.find(
            container("shop-db-1", port: 5432, project: "shop", folder: "/work/shop"), env: [("POSTGRES_USER", "app"), ("POSTGRES_PASSWORD", "hunter2-origin")], endpoint: nil)
        guard case .success(let guess) = made else { return XCTFail("\(made)") }
        XCTAssertEqual(guess.connection.origin?.said, "shop db")
        XCTAssertEqual(guess.password, "hunter2-origin")
        try store.save(guess.connection, password: guess.password)
        let written = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(written.contains("\"compose\""))
        XCTAssertFalse(written.contains("hunter2-origin"))
    }

    func testAnotherHostOrPortLetsItGo() {
        let original = saved("shop db", from: shop())
        var edited = original
        edited.name = "Mine"
        edited.user = "other"
        XCTAssertEqual(edited.edited(from: original).origin, original.origin, "a name or a user is no other address")
        edited.port = 6000
        XCTAssertNil(edited.edited(from: original).origin)
        edited = original
        edited.host = "db.example.com"
        XCTAssertNil(edited.edited(from: original).origin)
    }

    // MARK: Found Here

    func testARenamedOneOnAnotherPortIsntListedAgain() {
        let found = DockerDatabaseDiscovery.found([
            container("a", port: 15432, project: "shop", folder: "/work/shop"), container("b", port: 5432, project: "blog", folder: "/work/blog"),
        ])
        func listed(_ known: [DatabaseConnection]) -> [String] { DatabaseDiscovery.listed(found, known: known, opened: [], checkout: nil).map(\.name) }
        XCTAssertEqual(listed([saved("Mine", from: shop())]), ["blog db"], "shop's by where it came from; blog's, on its old port, is its own")
        XCTAssertEqual(listed([saved("Mine")]), ["shop db"], "without one, by the address as before")
    }

    // MARK: This Checkout

    private let repository: Set<String> = ["/work/shop", "/work/shop-fix"]

    private func sections(_ all: [DatabaseConnection], _ checkout: String, bindings: [UUID: [String]] = [:], found: [ContainerSummary] = []) -> [String] {
        DatabaseCheckouts.sections(
            all, checkout: checkout, bindings: bindings, moves: [], repository: repository, found: DockerDatabaseDiscovery.found(found)
        ).first { $0.title == DatabaseCheckouts.sectionTitle }?.connections.map(\.name) ?? []
    }

    func testAConnectionOfTheCheckoutsStackIsItsWithoutBind() {
        let main = saved("main db", from: shop("/work/shop/deploy"))
        let other = saved("blog", from: .compose(project: "blog", service: "db", folder: "/work/shopping"))
        XCTAssertEqual(sections([other, main], "/work/shop"), ["main db"])
        XCTAssertEqual(sections([other, main], "/work/shop-fix"), [], "no stack of its own: main's isn't its")
        // Bind wins, both ways.
        XCTAssertEqual(sections([main], "/work/shop-fix", bindings: [main.id: ["/work/shop-fix"]]), ["main db"])
        XCTAssertEqual(sections([main], "/work/shop", bindings: [main.id: ["/work/shop-fix"]]), [])
    }

    func testAWorktreesOwnStackIsItsOwnDatabase() throws {
        let main = saved("main db", from: shop("/work/shop/deploy"))
        let own = container("w", port: 15432, project: "shop-fix", folder: "/work/shop-fix/deploy")
        let running = [container("m", port: 5432, project: "shop", folder: "/work/shop/deploy"), own]
        XCTAssertEqual(sections([main], "/work/shop-fix", found: running), ["main db (shop-fix)"])
        XCTAssertEqual(sections([main], "/work/shop", found: running), ["main db"])
        let derived = try XCTUnwrap(
            DatabaseCheckouts.derived(main, checkout: "/work/shop-fix", repository: repository, found: DockerDatabaseDiscovery.found(running)))
        XCTAssertEqual(derived.origin?.place, .compose(project: "shop-fix", service: "db", folder: "/work/shop-fix/deploy"))
        XCTAssertEqual(derived.derivedFrom, main.id)
        XCTAssertEqual(DockerDatabaseOrigin.container(of: try XCTUnwrap(derived.origin), in: running)?.Id, "w")
        // Its own saved: no copy of main's beside it.
        let mine = saved("fix db", from: .compose(project: "shop-fix", service: "db", folder: "/work/shop-fix/deploy"))
        XCTAssertEqual(sections([main, mine], "/work/shop-fix", found: running), ["fix db"])
        var production = main
        production.isProduction = true
        XCTAssertEqual(sections([production], "/work/shop-fix", found: running), [])
    }

    func testAnAgentIsToldOfNoneByWhereItCameFrom() {
        let main = saved("main db", from: shop())
        XCTAssertEqual(DatabaseCheckouts.here([main], checkout: "/work/shop", bindings: [:], moves: [], repository: repository).map(\.name), [])
    }

    // MARK: Which container

    func testTheContainerIsFoundByItsServiceAndFolder() {
        let origin = DatabaseOrigin(shop())
        func found(_ containers: [ContainerSummary]) -> String? { DockerDatabaseOrigin.container(of: origin, in: containers)?.Id }
        XCTAssertEqual(found([container("old", project: "shop", folder: "/work/shop", state: .exited, created: 9), container("new", port: 7, project: "shop", folder: "/work/shop")]), "new")
        XCTAssertNil(found([container("blog", port: 5432, project: "blog", folder: "/work/blog")]))
        let copy = container("copy", port: 5432, project: "shop", folder: "/work/shop-fix")
        XCTAssertNil(found([copy]), "the same project's name in another folder")
        XCTAssertTrue(DockerDatabaseOrigin.gone(origin, in: [copy]).contains("/work/shop-fix's"), DockerDatabaseOrigin.gone(origin, in: [copy]))
        XCTAssertEqual(DockerDatabaseOrigin.container(of: DatabaseOrigin(.container(name: "x")), in: [container("x", port: 1)])?.Id, "x")
    }
}

/// Where a connection opens: against the fake engine, with a driver that
/// answers nothing — the address asked is what is checked.
@MainActor
final class DatabaseOriginDockerTests: XCTestCase {
    private var fake: FakeDockerEngine!
    private var docker: DockerModel!
    private var resolver: DatabaseOrigin.Resolver?

    override func setUp() async throws {
        let socket = "/tmp/ot-origin-\(UUID().uuidString.prefix(8)).sock"
        fake = FakeDockerEngine(socket: socket)
        try fake.start()
        let endpoint = DockerEndpoint(address: .unix(socket), context: nil, source: "test")
        let docker = DockerModel(endpoint: { endpoint }, retries: [.milliseconds(50)])
        self.docker = docker
        resolver = DatabaseOrigin.containerResolver
        DatabaseOrigin.containerResolver = { try await DockerDatabaseOrigin.address(of: $0, docker: docker, byPerson: $1) }
    }

    override func tearDown() async throws {
        DatabaseOrigin.containerResolver = resolver
        docker.stop()
        fake.stop()
    }

    @discardableResult private func add(
        _ project: String, port: Int?, folder: String? = nil, image: String = "postgres:16", inside: Int = 5432, state: ContainerState = .running
    ) -> String {
        fake.add(
            name: "\(project)-db-1", image: image, state: state, project: project, workingDir: folder ?? "/work/\(project)", service: "db",
            ports: [DockerPort(IP: port == nil ? nil : "0.0.0.0", PrivatePort: inside, PublicPort: port, Type: "tcp")])
    }

    private func address(_ connection: DatabaseConnection, byPerson: Bool = true) async throws -> Int? {
        try await DatabaseOrigin.resolved(connection, byPerson: byPerson).port
    }

    private func refused(_ connection: DatabaseConnection, byPerson: Bool = true) async -> DatabaseOriginRefusal? {
        do {
            let port = try await address(connection, byPerson: byPerson)
            XCTFail("resolved to \(String(describing: port))")
            return nil
        } catch { return error as? DatabaseOriginRefusal }
    }

    func testThePortNowNotTheOneSavedAndNeverAnotherProjectsOnIt() async throws {
        let connection = saved("shop db", from: shop())
        let first = add("shop", port: 5432)
        var port = try await address(connection)
        XCTAssertEqual(port, 5432)
        fake.removeContainer(first)
        add("blog", port: 5432)
        let gone = await refused(connection)
        XCTAssertTrue(gone?.words.contains("shop has no db container now") == true, gone?.words ?? "")
        add("shop", port: 15432)
        port = try await address(connection)
        XCTAssertEqual(port, 15432)
        port = try await address(connection, byPerson: false)
        XCTAssertEqual(port, 15432, "looking it up starts nothing: anyone's")
        port = try await address(saved("mine"))
        XCTAssertEqual(port, 5432, "one without an origin goes where it says")
    }

    func testOneStoppedOrUnpublishedSaysSoWithWhatCanBeDone() async throws {
        let id = add("shop", port: nil, state: .exited)
        let acted = DockerDatabaseOrigin.act
        defer { DockerDatabaseOrigin.act = acted }
        DockerDatabaseOrigin.act = { _, _, _ in XCTFail("nothing is started by itself") }
        add("blog", port: 5432)
        let stopped = await refused(saved("shop db", from: shop()))
        XCTAssertTrue(stopped?.words.contains("isn't running") == true, stopped?.words ?? "")
        XCTAssertEqual(stopped?.steps.first?.title, "Start")
        fake.removeContainer(id)
        add("shop", port: nil)
        let unpublished = await refused(saved("shop db", from: shop()))
        XCTAssertTrue(unpublished?.words.contains("5432") == true, unpublished?.words ?? "")
        XCTAssertFalse(fake.requests.contains { $0.hasPrefix("POST") }, "\(fake.requests)")
    }

    func testEachWorktreesStackIsItsOwn() async throws {
        add("shop", port: 5432)
        add("shop-fix", port: 15432, folder: "/work/shop-fix")
        let own = try await address(saved("fix", from: .compose(project: "shop-fix", service: "db", folder: "/work/shop-fix")))
        XCTAssertEqual(own, 15432)
        let main = try await address(saved("main", port: 15432, from: shop()))
        XCTAssertEqual(main, 5432)
    }

    func testDockerNotAnsweringIsSaid() async throws {
        fake.stop()
        let down = await refused(saved("shop db", from: shop()))
        XCTAssertTrue(down?.words.contains("shop db") == true && down?.words.contains("start") == true, down?.words ?? "")
    }

    func testAnotherEnginesIsntLookedForHere() async throws {
        add("shop", port: 5432)
        var connection = saved("shop db", from: nil)
        connection.origin = DatabaseOrigin(shop(), engine: "build-box")
        let refusal = await refused(connection)
        XCTAssertTrue(refusal?.words.contains("build-box") == true, refusal?.words ?? "")
    }

    private actor Answers: DatabaseDriver {
        var closed = false
        func connect() async throws {}
        func close() async { closed = true }
        func execute(_ sql: String, limit: Int) async throws -> QueryResult { QueryResult(columns: [], rows: []) }
        func schemas() async throws -> [String] { [] }
        func tables(in schema: String) async throws -> [CatalogTable] { [] }
        func columns(in schema: String) async throws -> [CatalogColumn] { [] }
    }

    /// A ClickHouse open over HTTP: its container made again on another
    /// port while another project took the old one.
    func testAnOpenClickHouseFollowsItsContainer() async throws {
        let first = add("shop", port: 8123, image: "clickhouse/clickhouse-server:24", inside: 8123)
        let session = DatabaseSession(saved("events", port: 8123, from: shop(), kind: .clickhouse), secrets: MemoryDatabaseSecrets(), driver: Answers())
        await session.open()
        XCTAssertEqual(session.address.port, 8123)
        fake.removeContainer(first)
        add("blog", port: 8123, image: "clickhouse/clickhouse-server:24", inside: 8123)
        let second = add("shop", port: 18123, image: "clickhouse/clickhouse-server:24", inside: 8123)
        await session.run(["SELECT 1"], limit: 1) { _, _ in }
        XCTAssertEqual(session.state, .open)
        XCTAssertEqual(session.address.port, 18123)
        fake.set(second, state: .exited)
        var failed = false
        await session.run(["SELECT 1"], limit: 1) { _, result in if case .failure = result { failed = true } }
        XCTAssertTrue(failed, "stopped: nothing is asked of blog's")
    }

    /// An agent's query on one that is stopped: told, nothing started.
    func testAnAgentStartsNothing() async throws {
        add("shop", port: nil, state: .exited)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("ot-origin-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let model = DatabaseModel(store: DatabaseStore(file: file, secrets: MemoryDatabaseSecrets()))
        var connection = saved("Shop", from: shop())
        connection.agentAccess = .read
        try model.store.save(connection, password: nil)
        let answer = try await DatabaseMCP.call("db_query", ["connection": "Shop", "sql": "SELECT 1"], model: model)
        XCTAssertTrue("\(answer)".contains("running, so its database can"), "\(answer)")
        XCTAssertFalse(fake.requests.contains { $0.hasPrefix("POST") || $0.hasPrefix("DELETE") }, "\(fake.requests)")
    }
}
