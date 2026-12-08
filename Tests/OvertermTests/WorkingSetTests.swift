import XCTest

@testable import Overterm

/// FLOW-N5's first slice: what a checkout's working set keeps — pages
/// without anything secret in their address —, a local address following
/// the stack's moved port, and the store's file.
final class WorkingSetTests: XCTestCase {
    func testPagesAreKeptWithoutTheirQueryOrUser() {
        XCTAssertEqual(WorkingSet.kept(URL(string: "http://me:pw@localhost:3000/orders?token=abc#top")!), "http://localhost:3000/orders")
        XCTAssertEqual(WorkingSet.kept(URL(string: "https://app.example.com/orders/42/token-abc")!), "https://app.example.com/orders")
        XCTAssertEqual(WorkingSet.kept(URL(string: "http://localhost:3000/")!), "http://localhost:3000")
        XCTAssertEqual(WorkingSet.kept(URL(string: "http://localhost:3000")!), "http://localhost:3000")
        XCTAssertNil(WorkingSet.kept(URL(string: "file:///etc/hosts")!))
        XCTAssertNil(WorkingSet.kept(URL(string: "about:blank")!))
        let pages = (0..<12).map { URL(string: "http://localhost:3000/p\($0 % 10)")! }
        let set = WorkingSet(checkout: "/c", pages: pages)
        XCTAssertEqual(set.pages.count, WorkingSet.maxPages, "each once, capped")
        XCTAssertEqual(set.pages.first, "http://localhost:3000/p0")
        XCTAssertTrue(WorkingSet(checkout: "/c").isEmpty)
        XCTAssertEqual(WorkingSet(checkout: "/c", apiEnvironment: "local", composeProject: "shop").lines, ["API environment: local", "Compose project: shop, shown on the Docker page"])
    }

    func testALocalAddressFollowsTheStacksPort() {
        let moves = [8080: 18080, 5432: 15432]
        XCTAssertEqual(WorkingSet.followed("http://localhost:8080/v1", moves: moves), "http://localhost:18080/v1")
        XCTAssertEqual(WorkingSet.followed("http://127.0.0.1:8080", moves: moves), "http://127.0.0.1:18080")
        XCTAssertNil(WorkingSet.followed("https://api.example.test:8080/v1", moves: moves), "not this Mac's")
        XCTAssertNil(WorkingSet.followed("http://localhost:3000", moves: moves), "its port didn't move")
        XCTAssertNil(WorkingSet.followed("{{host}}/v1", moves: moves))
    }

    @MainActor
    func testTheStoreKeepsOneACheckout() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("working-sets-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let checkout = URL(fileURLWithPath: "/tmp/shop")
        let store = WorkingSetStore(url: file)
        XCTAssertNil(store.workingSet(for: checkout))
        store.remember(WorkingSet(checkout: checkout.path, apiEnvironment: "local"), for: checkout)
        store.remember(WorkingSet(checkout: checkout.path, apiEnvironment: "dev"), for: checkout)
        XCTAssertEqual(WorkingSetStore(url: file).workingSet(for: checkout)?.apiEnvironment, "dev", "read back from its file, the last kept")
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)
    }

    /// Written 0600 from its first byte, renamed over the one before —
    /// even one that was readable by others — and nothing left beside it.
    func testWrittenPrivatelyOverAReadableFile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("working-sets-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("sets.json")
        try Data("old".utf8).write(to: file)
        try FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: file.path)
        XCTAssertTrue(WorkingSetStore.writePrivately(Data("new".utf8), to: file))
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "new")
        XCTAssertEqual(try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int, 0o600)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path), ["sets.json"])
    }

    func testTheConnectionIsFoundByItsIdNameOnlyWithoutOne() {
        let kept = UUID()
        let other = UUID()
        let connections = [(id: other, name: "shop"), (id: kept, name: "shop renamed")]
        XCTAssertEqual(WorkingSet(checkout: "/c", database: kept, databaseName: "shop").databaseConnection(among: connections), kept)
        XCTAssertNil(
            WorkingSet(checkout: "/c", database: UUID(), databaseName: "shop").databaseConnection(among: connections),
            "a removed connection's name taken by another isn't it")
        XCTAssertEqual(WorkingSet(checkout: "/c", databaseName: "shop").databaseConnection(among: connections), other, "kept without an id")
    }
}
