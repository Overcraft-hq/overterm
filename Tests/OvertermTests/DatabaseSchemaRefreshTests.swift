import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// The catalog after a statement changed it, on a SQLite file:
/// exactly what it touched dropped at once, what the panel shows read
/// again once, after the last of many.
@MainActor
final class DatabaseSchemaRefreshTests: XCTestCase {
    private var file: URL!
    private var session: DatabaseSession!
    /// What the panel shows, as the model would say it.
    private var shown: Set<String> = []
    private var delay: Duration = .zero

    override func setUp() async throws {
        file = FileManager.default.temporaryDirectory.appendingPathComponent("ot-ddl-\(UUID().uuidString).sqlite")
        var connection = DatabaseConnection(name: "local", kind: .sqlite)
        connection.filePath = file.path
        session = DatabaseSession(connection, secrets: MemoryDatabaseSecrets())
        delay = DatabaseSession.rereadDelay
        DatabaseSession.rereadDelay = .milliseconds(150)
        session.shownInPanel = { [unowned self] schema, table in
            self.shown.contains([schema, table].compactMap { $0 }.joined(separator: "/"))
        }
        await session.open()
        XCTAssertEqual(session.state, .open)
        await run("CREATE TABLE orders (id INTEGER PRIMARY KEY, note TEXT)", "CREATE TABLE users (id INTEGER, name TEXT)")
        await session.loadTables("main")
        await session.loadColumns("main")
    }

    override func tearDown() async throws {
        await session.close()
        DatabaseSession.rereadDelay = delay
        try? FileManager.default.removeItem(at: file)
    }

    private func run(_ statements: String...) async {
        await session.run(statements, limit: 100) { _, result in
            if case .failure(let error) = result { XCTFail("\(error)") }
        }
    }

    private func settle() async {
        try? await Task.sleep(for: .milliseconds(450))
    }

    func testARowWrittenKeepsTheCatalog() async {
        let reads = session.catalogReads
        await run("INSERT INTO orders VALUES (1, 'a')", "UPDATE orders SET note = 'b'", "SELECT * FROM orders")
        XCTAssertEqual(session.tables["main"]?.map(\.name), ["orders", "users"])
        XCTAssertFalse(session.columns["main"]?.isEmpty ?? true)
        await settle()
        XCTAssertEqual(session.catalogReads, reads)
    }

    func testATableMadeIsDroppedAtOnceAndReadLazilyWhenNotShown() async {
        _ = await session.loadStructure("orders", in: "main")
        XCTAssertNotNil(session.structures["main.orders"])
        await run("-- a migration\nALTER TABLE orders ADD COLUMN total REAL")
        XCTAssertNil(session.tables["main"])
        XCTAssertNil(session.columns["main"])
        XCTAssertNil(session.structures["main.orders"])
        let reads = session.catalogReads
        await settle()
        XCTAssertEqual(session.catalogReads, reads, "nothing shown, nothing read")
        // Completion or an agent's db_schema asks: read afresh.
        await session.loadColumns("main")
        XCTAssertEqual(session.columns(of: "orders", in: "main").map(\.name), ["id", "note", "total"])
    }

    /// Completion reading a schema's columns while an agent's db_schema
    /// asks for them: the second waits for the read, never goes on without
    /// — it answered every table with no columns.
    func testASecondAskerOfTheColumnsWaitsForTheFirstsRead() async {
        await run("ALTER TABLE orders ADD COLUMN total REAL")
        XCTAssertNil(session.columns["main"])
        let reads = session.catalogReads
        let first = Task { await session.loadColumns("main") }
        while session.catalogReads == reads { await Task.yield() }
        await session.loadColumns("main")
        XCTAssertEqual(session.columns(of: "orders", in: "main").map(\.name), ["id", "note", "total"])
        await first.value
        XCTAssertEqual(session.catalogReads, reads + 1, "read once for both")
    }

    func testOnlyWhatTheStatementTouchedIsDropped() async {
        await run("ATTACH DATABASE '\(file.path)-other' AS other", "CREATE TABLE other.logs (a)")
        await session.loadTables("main")
        await session.loadColumns("main")
        await session.loadTables("other")
        _ = await session.loadStructure("users", in: "main")
        await run("DROP TABLE other.logs")
        XCTAssertNotNil(session.tables["main"], "another schema's table: main kept")
        XCTAssertNotNil(session.structures["main.users"])
        XCTAssertNil(session.tables["other"])
        await run("CREATE INDEX users_name ON users (name)")
        XCTAssertNil(session.tables["main"])
        XCTAssertNil(session.structures["main.users"])
        try? FileManager.default.removeItem(atPath: file.path + "-other")
    }

    func testWhatThePanelShowsIsReadAgainOnceAfterAMigration() async {
        shown = ["", "main", "main/orders"]
        _ = await session.loadStructure("orders", in: "main")
        let reads = session.catalogReads
        for index in 0..<40 {
            await run("CREATE TABLE t\(index) (a INTEGER)")
        }
        // Each statement dropped it: nothing old was served meanwhile.
        XCTAssertNil(session.tables["main"])
        await settle()
        XCTAssertEqual(session.tables["main"]?.count, 42)
        XCTAssertTrue(session.tables["main"]?.contains { $0.name == "t39" } == true)
        XCTAssertNotNil(session.structures["main.orders"], "the open table's structure is read again")
        XCTAssertEqual(session.catalogReads - reads, 2, "one read of the tables, one of the columns — not forty")
    }

    func testASchemaAttachedIsListedWhenTheConnectionShows() async {
        await run("ATTACH DATABASE ':memory:' AS scratch")
        XCTAssertTrue(session.schemasStale)
        XCTAssertFalse(session.schemas.contains("scratch"))
        shown = [""]
        await session.rereadShown()
        XCTAssertTrue(session.schemas.contains("scratch"))
        XCTAssertFalse(session.schemasStale)
    }

    func testAFailedStatementChangesNothing() async {
        await session.run(["CREATE TABLE orders (a)"], limit: 10) { _, _ in }
        XCTAssertNotNil(session.tables["main"])
    }

    func testANonSQLKindStillDropsEverythingOnAWrite() {
        // Its statements aren't read: a write drops the whole catalog, as before.
        session.schemaChanged(after: ["SELECT 1"])
        XCTAssertNotNil(session.tables["main"])
        session.schemaChanged(.all)
        XCTAssertNil(session.tables["main"])
        XCTAssertTrue(session.schemasStale)
    }

    func testTheModelSaysWhatThePanelShows() throws {
        let store = DatabaseStore(file: FileManager.default.temporaryDirectory.appendingPathComponent("c-\(UUID().uuidString).json"), secrets: MemoryDatabaseSecrets())
        let model = DatabaseModel(store: store)
        let id = UUID()
        model.expanded = [id.uuidString, "\(id.uuidString)/main"]
        XCTAssertFalse(model.shows(id, schema: "main", table: nil), "no window shows the panel")
        let window = NSObject()
        model.setPanelVisible(true, for: window)
        XCTAssertTrue(model.shows(id, schema: nil, table: nil))
        XCTAssertTrue(model.shows(id, schema: "main", table: nil))
        XCTAssertFalse(model.shows(id, schema: "main", table: "orders"))
        XCTAssertFalse(model.shows(id, schema: "other", table: nil))
        model.setPanelVisible(false, for: window)
        XCTAssertFalse(model.panelVisible)
    }
}
