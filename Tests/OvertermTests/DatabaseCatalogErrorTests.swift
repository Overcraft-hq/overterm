import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// A catalog whose reads fail when told to.
private actor FailingDriver: DatabaseDriver {
    struct Refused: LocalizedError {
        var errorDescription: String?
    }

    var schemasError: Error?
    var tablesError: Error?
    var columnsError: Error?
    var executeError: Error?
    var reads: [String] = []
    private var gate: CheckedContinuation<Void, Never>?
    private var holds = false

    func set(schemas: Error? = nil, tables: Error? = nil, columns: Error? = nil, execute: Error? = nil) {
        (schemasError, tablesError, columnsError, executeError) = (schemas, tables, columns, execute)
    }
    func hold() { holds = true }
    var held: Bool { gate != nil }
    func release() {
        holds = false
        gate?.resume()
        gate = nil
    }

    func connect() async throws {}
    func close() async { release() }
    func execute(_ sql: String, limit: Int) async throws -> QueryResult {
        reads.append("execute")
        if let executeError { throw executeError }
        return QueryResult()
    }
    func schemas() async throws -> [String] {
        if let schemasError { throw schemasError }
        return ["public", "audit"]
    }
    func tables(in schema: String) async throws -> [CatalogTable] {
        reads.append("tables \(schema)")
        if holds { await withCheckedContinuation { gate = $0 } }
        if let tablesError { throw tablesError }
        return schema == "public" ? [CatalogTable(schema: schema, name: "orders")] : []
    }
    func columns(in schema: String) async throws -> [CatalogColumn] {
        reads.append("columns \(schema)")
        if let columnsError { throw columnsError }
        return [CatalogColumn(table: "orders", name: "id", type: "int4")]
    }
}

/// Nothing in the Database panel fails silently: a catalog read that
/// throws is kept with the server's words, never as an empty list, and the
/// next asker reads again.
@MainActor
final class DatabaseCatalogErrorTests: XCTestCase {
    private let denied = FailingDriver.Refused(errorDescription: "permission denied for schema public")

    private func opened(_ kind: DatabaseKind = .postgres) async -> (DatabaseSession, FailingDriver) {
        let driver = FailingDriver()
        let session = DatabaseSession(DatabaseConnection(name: "Shop", kind: kind), secrets: MemoryDatabaseSecrets(), driver: driver)
        await session.open()
        XCTAssertEqual(session.state, .open)
        return (session, driver)
    }

    func testATablesReadThatFailsIsSaidThenReadOnRetry() async {
        let (session, driver) = await opened()
        await driver.set(tables: denied)
        await session.loadSchema("public")
        XCTAssertNil(session.tables["public"], "not read is not empty")
        XCTAssertEqual(session.gaps[.tables("public")]?.words, "permission denied for schema public")
        XCTAssertTrue(session.failed("public"))
        XCTAssertFalse(session.failed("audit"), "another schema's own")
        let reads = await driver.reads
        XCTAssertFalse(reads.contains("columns public"), "no columns asked of tables that weren't read")

        await driver.set()
        await session.loadSchema("public")
        XCTAssertEqual(session.tables["public"]?.map(\.name), ["orders"])
        XCTAssertEqual(session.columns["public"]?.count, 1)
        XCTAssertTrue(session.gaps.isEmpty)
        await session.loadTables("audit")
        XCTAssertEqual(session.tables["audit"], [], "read, and empty")
        XCTAssertNil(session.gaps[.tables("audit")])
    }

    func testColumnsAndSchemasFailOnTheirOwn() async {
        let (session, driver) = await opened()
        await driver.set(schemas: denied, columns: denied)
        await session.loadSchema("public")
        XCTAssertNotNil(session.tables["public"])
        XCTAssertNil(session.columns["public"])
        XCTAssertNotNil(session.gaps[.columns("public")])
        await session.reloadCatalog()
        XCTAssertEqual(session.schemas, ["public", "audit"], "the list as it was")
        XCTAssertNotNil(session.gaps[.schemas]?.words)
        await driver.set()
        // Its row opened again reads the list again.
        await session.open()
        XCTAssertNil(session.gaps[.schemas])
    }

    func testACancelledReadIsNoError() async {
        let (session, driver) = await opened()
        await driver.set(tables: CancellationError(), columns: URLError(.cancelled))
        await session.loadTables("public")
        await session.loadColumns("public")
        XCTAssertNil(session.tables["public"])
        XCTAssertNil(session.gaps[.tables("public")]?.words)
        XCTAssertNil(session.gaps[.columns("public")]?.words)
        XCTAssertFalse(session.failed("public"))
        await driver.set()
        await session.loadSchema("public")
        XCTAssertTrue(session.gaps.isEmpty)
        XCTAssertNotNil(session.columns["public"])
    }

    func testAnAskerCancelledDoesNotStopTheReadOthersWaitFor() async {
        let (session, driver) = await opened()
        await driver.hold()
        let first = Task { await session.loadTables("public") }
        while await !driver.held { await Task.yield() }
        let second = Task { await session.loadTables("public") }
        first.cancel()
        await driver.release()
        await first.value
        await second.value
        XCTAssertEqual(session.tables["public"]?.count, 1)
        let reads = await driver.reads
        XCTAssertEqual(reads, ["tables public"], "read once for both")
    }

    func testAReadTheDisconnectEndsLeavesNothing() async {
        let (session, driver) = await opened()
        await driver.set(tables: DatabaseError.notConnected)
        await driver.hold()
        let read = Task { await session.loadTables("public") }
        while await !driver.held { await Task.yield() }
        await session.close()
        await read.value
        XCTAssertEqual(session.state, .closed, "disconnected by hand, not lost")
        XCTAssertFalse(session.lost)
        XCTAssertTrue(session.gaps.isEmpty)
    }

    func testAConnectionLostUnderAReadIsReconnected() async {
        let (session, driver) = await opened()
        await driver.set(tables: FailingDriver.Refused(errorDescription: "Broken pipe"))
        await session.loadTables("public")
        XCTAssertTrue(session.lost, "Retry on a dead driver would fail for good")
        await driver.set()
        await session.reconnect()
        XCTAssertTrue(session.isOpen)
        XCTAssertTrue(session.gaps.isEmpty)
        await session.loadTables("public")
        XCTAssertNotNil(session.tables["public"])
    }

    func testNoSecretIsShown() async {
        let (session, driver) = await opened()
        await driver.set(tables: FailingDriver.Refused(errorDescription: "can't reach postgres://ada:hunter2@db/shop: ALTER USER ada PASSWORD 'hunter2'"))
        await session.loadTables("public")
        let words = session.gaps[.tables("public")]?.words ?? ""
        XCTAssertTrue(words.contains("can't reach"), words)
        XCTAssertFalse(words.contains("hunter2"), words)
    }

    func testATablesStructureThatFailedIsReadAgain() async {
        let (session, driver) = await opened()
        await driver.set(execute: denied)
        let failed = await session.loadStructure("orders", in: "public")
        XCTAssertEqual(failed?.failure, "permission denied for schema public")
        await driver.set(execute: CancellationError())
        _ = await session.loadStructure("orders", in: "public")
        await driver.set()
        let read = await session.loadStructure("orders", in: "public")
        XCTAssertNotNil(read)
        XCTAssertNil(read?.failure)
    }

    func testUsersWhoseRolesWerentReadSaySo() {
        let users = [DatabaseUser(name: "ada", attributes: ["locked"])]
        XCTAssertEqual(users.rolesUnread(true).first?.attributes, ["roles not read", "locked"])
        XCTAssertEqual(users.rolesUnread(false), users)
    }

    /// The tree's row: what the keyboard walks, what ↩ retries.
    func testTheRowIsWalkedAndRetried() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("ot-unread-\(UUID().uuidString)")
        try Data("not a database, whatever its name says".utf8).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        let store = DatabaseStore(
            file: FileManager.default.temporaryDirectory.appendingPathComponent("c-\(UUID().uuidString)/connections.json"), secrets: MemoryDatabaseSecrets())
        var connection = DatabaseConnection(name: "Shop", kind: .sqlite)
        connection.filePath = file.path
        try store.save(connection)
        defer { try? FileManager.default.removeItem(at: store.file.deletingLastPathComponent()) }
        let model = DatabaseModel(store: store)
        let key = connection.id.uuidString
        model.expanded = [key, "\(key)/main"]
        let session = model.session(connection)
        await session.open()
        await session.loadSchema("main")
        let row = try XCTUnwrap(model.keyRows().last)
        guard case .unread(let unread) = row.role else { return XCTFail("\(row.role)") }
        XCTAssertEqual(row.parent, "\(key)/main")
        XCTAssertEqual(unread.text, "Not read: file is not a database")
        XCTAssertEqual(unread.verb, "Retry")
        let actions = DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in })
        XCTAssertEqual(RowMenuEntry.titles(DatabaseRowMenus.entries(row, model: model, actions: actions)), ["Retry", "Copy Error"])

        model.keyRow = row.key
        await session.close()
        try FileManager.default.removeItem(at: file)
        await session.open()
        await session.loadTables("main")
        XCTAssertEqual(session.tables["main"], [])
        XCTAssertNil(model.unreadRow(.tables("main"), of: connection))
        await session.close()
    }
}

/// A store whose listings fail when told to.
private actor FailingStorage: StorageClient {
    var error: Error?
    func set(_ error: Error?) { self.error = error }
    private func answer<Value>(_ value: Value) throws -> Value {
        if let error { throw error }
        return value
    }

    func connect() async throws {}
    func buckets() async throws -> [StorageBucket] { try answer([StorageBucket(name: "assets")]) }
    func createBucket(_ name: String) async throws {}
    func list(bucket: String, prefix: String, after token: String?) async throws -> StorageListing {
        try answer(
            token == nil
                ? StorageListing(objects: [StorageObject(key: "a.txt", size: 1)], next: "2") : StorageListing(objects: [StorageObject(key: "b.txt", size: 1)]))
    }
    func keys(bucket: String, prefix: String) async throws -> [String] { try answer(["\(prefix)a"]) }
    func read(bucket: String, key: String, range: ClosedRange<Int64>?) async throws -> Data { Data() }
    func head(bucket: String, key: String) async throws -> StorageMetadata { throw DatabaseError.notConnected }
    func exists(bucket: String, key: String) async throws -> Bool { false }
    func download(bucket: String, key: String, to destination: URL, progress: @escaping @Sendable (Double) -> Void) async throws {}
    func upload(bucket: String, key: String, file: URL, contentType: String?, progress: @escaping @Sendable (Double) -> Void) async throws {}
    func put(bucket: String, key: String, data: Data, contentType: String?) async throws {}
    func delete(bucket: String, keys: [String]) async throws {}
    func copy(bucket: String, key: String, toBucket: String, key newKey: String) async throws {}
    func link(bucket: String, key: String, expires: TimeInterval) async throws -> URL? { nil }
    nonisolated func path(bucket: String, key: String) -> String { "s3://\(bucket)/\(key)" }
}

@MainActor
final class StorageCatalogErrorTests: XCTestCase {
    func testAFolderNotReadIsNoEmptyFolder() async {
        let client = FailingStorage()
        let session = StorageSession(DatabaseConnection(name: "Files", kind: .s3), secrets: MemoryDatabaseSecrets(), client: client)
        await session.open()
        XCTAssertEqual(session.buckets.map(\.name), ["assets"])
        let denied = FailingDriver.Refused(errorDescription: "AccessDenied: s3:ListBucket")
        let key = StorageSession.key("assets", "")

        await client.set(denied)
        await session.load("assets", "")
        XCTAssertNil(session.listing("assets", ""), "never said to be empty")
        XCTAssertEqual(session.gaps[key]?.words, "AccessDenied: s3:ListBucket")

        await client.set(nil)
        await session.load("assets", "")
        XCTAssertEqual(session.listing("assets", "")?.objects.map(\.key), ["a.txt"])
        XCTAssertNil(session.gaps[key])

        // The next page: what is listed stays, and is gone on from.
        await client.set(denied)
        await session.load("assets", "", more: true)
        XCTAssertEqual(session.listing("assets", "")?.objects.count, 1)
        XCTAssertNotNil(session.gaps[key])
        let keys = await session.keys(for: "logs/", in: "assets")
        XCTAssertNil(keys, "a delete of what wasn't read asks nothing")
        XCTAssertEqual(session.lastError, "AccessDenied: s3:ListBucket")
        await client.set(nil)
        await session.load("assets", "", more: true)
        XCTAssertEqual(session.listing("assets", "")?.objects.map(\.key), ["a.txt", "b.txt"])

        // The bucket list as it was, and why it wasn't read again.
        await client.set(denied)
        await session.refresh()
        XCTAssertEqual(session.buckets.map(\.name), ["assets"])
        XCTAssertNotNil(session.bucketsGap)
        await client.set(CancellationError())
        await session.readBuckets()
        XCTAssertNil(session.bucketsGap?.words, "stopped is no error")
        await client.set(nil)
        await session.readBuckets()
        XCTAssertNil(session.bucketsGap)
    }
}
