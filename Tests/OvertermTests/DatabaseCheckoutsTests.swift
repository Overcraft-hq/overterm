import XCTest

@testable import Overterm
@testable import OvertermDatabase
@testable import OvertermDocker

/// Connections bound to a checkout, and derived for its stack's moved ports (DB-N5).
final class DatabaseCheckoutsTests: XCTestCase {
    private func connection(_ name: String, port: Int = 5432, host: String = "localhost") -> DatabaseConnection {
        var connection = DatabaseConnection(name: name, kind: .postgres)
        connection.port = port
        connection.host = host
        return connection
    }

    private let repository: Set<String> = [DatabaseCheckouts.key("/work/shop"), DatabaseCheckouts.key("/work/shop-fix")]

    private func boundToMain(_ connection: DatabaseConnection) -> [UUID: [String]] { [connection.id: [DatabaseCheckouts.key("/work/shop")]] }

    func testAStackOnPortsOfItsOwnGetsItsConnectionDerived() throws {
        let local = connection("shop")
        let moved = [DatabasePortMove(from: 5432, to: 15432)]
        let derived = try XCTUnwrap(
            DatabaseCheckouts.derived(local, checkout: "/work/shop-fix", moves: moved, repository: repository, bindings: boundToMain(local)))
        XCTAssertEqual(derived.port, 15432)
        XCTAssertEqual(derived.name, "shop (shop-fix)")
        XCTAssertEqual(derived.derivedFrom, local.id)
        XCTAssertEqual(derived.secretsOwner, local.id, "the saved one's password, from the keychain — asked before it is lent")
        XCTAssertNotEqual(derived.id, local.id)
        XCTAssertEqual(derived.id, DatabaseCheckouts.derivedID(local.id, checkout: "/work/shop-fix"), "the same id every time")
        XCTAssertNil(
            DatabaseCheckouts.derived(
                local, checkout: "/work/shop-fix", moves: [DatabasePortMove(from: 6379, to: 16379)], repository: repository, bindings: boundToMain(local)),
            "its port didn't move")
        let remote = connection("remote", host: "db.example.com")
        XCTAssertNil(
            DatabaseCheckouts.derived(
                remote, checkout: "/w", moves: [DatabasePortMove(from: 5432, to: 1)], repository: repository, bindings: boundToMain(remote)), "not on this Mac")
    }

    @MainActor func testOnlyABoundNonProductionConnectionOfTheSameRepositoryIsDerived() throws {
        let moved = [DatabasePortMove(from: 5432, to: 15432)]
        let local = connection("shop")
        XCTAssertNil(DatabaseCheckouts.derived(local, checkout: "/work/shop-fix", moves: moved, repository: repository, bindings: [:]), "bound to no checkout")
        XCTAssertNil(
            DatabaseCheckouts.derived(
                local, checkout: "/work/shop-fix", moves: moved, repository: repository, bindings: [local.id: [DatabaseCheckouts.key("/work/other")]]),
            "another repository's database on the same port")
        var production = connection("shop")
        production.isProduction = true
        XCTAssertNil(DatabaseCheckouts.derived(production, checkout: "/work/shop-fix", moves: moved, repository: repository, bindings: boundToMain(production)))
        var defaultPort = connection("shop")
        defaultPort.port = nil
        defaultPort.agentSeesSecrets = true
        defaultPort.sshUser = "me"
        let derived = DatabaseCheckouts.derived(defaultPort, checkout: "/work/shop-fix", moves: moved, repository: repository, bindings: boundToMain(defaultPort))
        XCTAssertEqual(derived?.port, 15432, "no port said: the kind's")
        XCTAssertEqual(derived?.agentSeesSecrets, false)
        XCTAssertEqual(derived?.sshUser, "")
        let question = DatabaseCheckouts.reuseQuestion(try XCTUnwrap(derived), from: "shop")
        XCTAssertTrue(question.title.contains("localhost:15432"), question.title)
    }

    func testAnAgentNamingNoConnectionNeverGetsADerivedOne() {
        let saved = connection("shop")
        var derived = connection("shop (fix)")
        derived.derivedFrom = saved.id
        XCTAssertNil(DatabaseCheckouts.agentDefault([derived], here: [derived]))
        XCTAssertEqual(DatabaseCheckouts.agentDefault([saved, derived], here: [saved, derived])?.id, saved.id)
        XCTAssertNil(DatabaseCheckouts.agentDefault([saved, derived], here: []), "two to choose from: named")
    }

    func testTheCheckoutsOwnComeFirst() {
        let main = connection("main db")
        let other = connection("analytics", port: 3306)
        let bound = connection("bound")
        let bindings = [bound.id: [DatabaseCheckouts.key("/work/shop-fix")], main.id: [DatabaseCheckouts.key("/work/shop")]]
        let sections = DatabaseCheckouts.sections(
            [main, other, bound], checkout: "/work/shop-fix", bindings: bindings, moves: [DatabasePortMove(from: 5432, to: 15432)], repository: repository)
        XCTAssertEqual(sections.first?.title, DatabaseCheckouts.sectionTitle)
        XCTAssertEqual(sections.first?.connections.map(\.name), ["bound", "main db (shop-fix)"], "bound first, then derived; a port that didn't move isn't")
        XCTAssertEqual(sections.dropFirst().flatMap(\.connections).map(\.name), ["main db", "analytics"])
        XCTAssertEqual(DatabaseCheckouts.sections([main], checkout: nil, bindings: [:], moves: []).map(\.title), [nil], "no checkout: as before")
        XCTAssertEqual(
            DatabaseCheckouts.forAgent([main, bound], checkout: "/work/shop-fix", bindings: bindings, moves: []).map(\.name), ["bound", "main db"],
            "an agent's list: its pane's checkout's first")
    }

    func testTheBindingIsKeptInTheSupportFolderNotTheRepository() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("bindings-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let id = UUID()
        var kept = DatabaseKeptFile(file, one: "binding", many: "bindings")
        kept.write([id: ["/work/shop"]])
        XCTAssertEqual(kept.map(of: [String].self), [id: ["/work/shop"]])
        XCTAssertNil(kept.note)
    }

    func testOnlyTheCheckoutsStacksMovesCount() {
        let inside = ComposePortOverride(
            folder: "/work/shop-fix/deploy", project: "shop-fix", fileName: "shop", baseFiles: [],
            moves: [ComposePortMove(service: "db", target: 5432, proto: "tcp", from: 5432, to: 15432), ComposePortMove(service: "dns", target: 53, proto: "udp", from: 53, to: 10053)],
            made: Date())
        let elsewhere = ComposePortOverride(
            folder: "/work/shop-fix-2", project: "x", fileName: "x", baseFiles: [], moves: [ComposePortMove(service: "db", target: 5432, proto: "tcp", from: 5432, to: 25432)],
            made: Date())
        XCTAssertEqual(ComposePortStore.moves(of: [inside, elsewhere], in: "/work/shop-fix").map(\.to), [15432])
        XCTAssertEqual(ComposePortStore.moves(of: [inside], in: "/work/shop-fix").first?.origin?.said, "shop-fix db")
        let tmp = ComposePortOverride(
            folder: "/private/tmp/shop-fix", project: "t", fileName: "t", baseFiles: [], moves: [ComposePortMove(service: "db", target: 5432, proto: "tcp", from: 5432, to: 35432)],
            made: Date())
        XCTAssertEqual(ComposePortStore.moves(of: [tmp], in: "/tmp/shop-fix").map(\.to), [35432], "/tmp is /private/tmp")
    }
}
