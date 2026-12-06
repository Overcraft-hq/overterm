import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// A table's keys, defaults, indexes and DDL (DB-G4) read from real
/// catalogs: SQLite always; PostgreSQL, MySQL and MariaDB when
/// OVERTERM_DB_TESTS=1 and Scripts/database-test-servers.sh has them running.
final class TableStructureDriverTests: XCTestCase {
    private var servers: Bool { ProcessInfo.processInfo.environment["OVERTERM_DB_TESTS"] == "1" }

    private func connection(_ kind: DatabaseKind, port: Int) -> DatabaseConnection {
        var connection = DatabaseConnection(name: kind.title, kind: kind)
        connection.host = "127.0.0.1"
        connection.port = port
        connection.user = "ot"
        connection.database = "shop"
        connection.sslMode = .disable
        return connection
    }

    /// Two tables, a key each, a foreign key, a unique column, a default
    /// and an index; read back and checked the same on every kind.
    private func exercise(_ driver: any DatabaseDriver, kind: DatabaseKind, schema: String, file: StaticString = #filePath, line: UInt = #line)
        async throws
    {
        try await driver.connect()
        _ = try? await driver.execute("DROP TABLE ot_items", limit: 1)
        _ = try? await driver.execute("DROP TABLE ot_orders", limit: 1)
        _ = try await driver.execute("CREATE TABLE ot_orders (id INTEGER PRIMARY KEY, email VARCHAR(80) UNIQUE, total INTEGER DEFAULT 7)", limit: 1)
        _ = try await driver.execute(
            "CREATE TABLE ot_items (id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL, FOREIGN KEY (order_id) REFERENCES ot_orders(id))", limit: 1)
        _ = try await driver.execute("CREATE INDEX ot_items_order ON ot_items (order_id)", limit: 1)
        func read(_ table: String) async throws -> TableStructure {
            let queries = try XCTUnwrap(TableStructure.queries(kind: kind, schema: schema, table: table, isView: false))
            var results: [QueryResult] = []
            for query in queries { results.append(try await driver.execute(query, limit: 1000)) }
            return TableStructure.parse(kind: kind, schema: schema, table: table, isView: false, results: results)
        }
        let orders = try await read("ot_orders")
        XCTAssertEqual(orders.columns["id"]?.primary, true, "\(orders)", file: file, line: line)
        XCTAssertEqual(orders.columns["email"]?.unique, true, "\(orders)", file: file, line: line)
        XCTAssertEqual(orders.columns["total"]?.defaultValue?.contains("7"), true, "\(orders)", file: file, line: line)
        XCTAssertTrue(orders.ddl?.contains("ot_orders") == true, orders.ddl ?? "-", file: file, line: line)
        let items = try await read("ot_items")
        XCTAssertEqual(items.columns["order_id"]?.references?.hasPrefix("ot_orders"), true, "\(items)", file: file, line: line)
        XCTAssertTrue(items.indexes.contains { $0.name == "ot_items_order" && $0.columns == "order_id" }, "\(items.indexes)", file: file, line: line)
        _ = try await driver.execute("DROP TABLE ot_items", limit: 1)
        _ = try await driver.execute("DROP TABLE ot_orders", limit: 1)
        await driver.close()
    }

    func testSQLite() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("ot-structure-\(UUID().uuidString).sqlite")
        defer { try? FileManager.default.removeItem(at: file) }
        var connection = DatabaseConnection(name: "local", kind: .sqlite)
        connection.filePath = file.path
        try await exercise(SQLiteDriver(connection), kind: .sqlite, schema: "main")
    }

    func testPostgres() async throws {
        guard servers else { throw XCTSkip("OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh") }
        try await exercise(PostgresDriver(connection(.postgres, port: 55432), password: "otpass"), kind: .postgres, schema: "public")
    }

    func testMySQL() async throws {
        guard servers else { throw XCTSkip("OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh") }
        try await exercise(MySQLDriver(connection(.mysql, port: 53306), password: "otpass"), kind: .mysql, schema: "shop")
    }

    func testMariaDB() async throws {
        guard servers else { throw XCTSkip("OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh") }
        try await exercise(MySQLDriver(connection(.mariadb, port: 53307), password: "otpass"), kind: .mariadb, schema: "shop")
    }
}
