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

    func testAStackOnPortsOfItsOwnGetsItsConnectionDerived() throws {
        let local = connection("shop")
        let derived = try XCTUnwrap(DatabaseCheckouts.derived(local, checkout: "/work/shop-fix", moves: [DatabasePortMove(from: 5432, to: 15432)]))
        XCTAssertEqual(derived.port, 15432)
        XCTAssertEqual(derived.name, "shop (shop-fix)")
        XCTAssertEqual(derived.derivedFrom, local.id)
        XCTAssertEqual(derived.secretsOwner, local.id, "the saved one's password, from the keychain")
        XCTAssertNotEqual(derived.id, local.id)
        XCTAssertEqual(derived.id, DatabaseCheckouts.derivedID(local.id, checkout: "/work/shop-fix"), "the same id every time")
        XCTAssertNil(DatabaseCheckouts.derived(local, checkout: "/work/shop-fix", moves: [DatabasePortMove(from: 6379, to: 16379)]), "its port didn't move")
        XCTAssertNil(DatabaseCheckouts.derived(connection("prod", host: "db.example.com"), checkout: "/w", moves: [DatabasePortMove(from: 5432, to: 1)]), "not on this Mac")
    }

    func testTheCheckoutsOwnComeFirst() {
        let main = connection("main db")
        let other = connection("analytics", port: 3306)
        let bound = connection("bound")
        let bindings = [bound.id: [DatabaseCheckouts.key("/work/shop-fix")]]
        let sections = DatabaseCheckouts.sections(
            [main, other, bound], checkout: "/work/shop-fix", bindings: bindings, moves: [DatabasePortMove(from: 5432, to: 15432)])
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
        DatabaseCheckouts.write([id: ["/work/shop"], UUID(): []], to: file)
        XCTAssertEqual(DatabaseCheckouts.load(from: file), [id: ["/work/shop"]])
    }

    func testOnlyTheCheckoutsStacksMovesCount() {
        let inside = ComposePortOverride(
            folder: "/work/shop-fix/deploy", project: "shop-fix", fileName: "shop", baseFiles: [],
            moves: [ComposePortMove(service: "db", target: 5432, proto: "tcp", from: 5432, to: 15432), ComposePortMove(service: "dns", target: 53, proto: "udp", from: 53, to: 10053)],
            made: Date())
        let elsewhere = ComposePortOverride(
            folder: "/work/shop-fix-2", project: "x", fileName: "x", baseFiles: [], moves: [ComposePortMove(service: "db", target: 5432, proto: "tcp", from: 5432, to: 25432)],
            made: Date())
        XCTAssertEqual(ComposePortStore.moves(of: [inside, elsewhere], in: "/work/shop-fix"), [DatabasePortMove(from: 5432, to: 15432)])
    }
}
