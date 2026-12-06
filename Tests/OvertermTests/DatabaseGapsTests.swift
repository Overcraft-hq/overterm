import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// The database client's gaps (Overcraft-hq/issue-tracker#105), each held
/// by a check. Pure: no server is reached.
@MainActor
final class DatabaseGapsTests: XCTestCase {
    // MARK: DB-G3

    func testAgentAccessDefaultsByClass() {
        let local = DatabaseConnection(name: "orders-local", kind: .postgres)
        XCTAssertEqual(local.effectiveAgentAccess, .read)
        let production = DatabaseConnection(name: "orders-prod", kind: .postgres)
        XCTAssertEqual(production.effectiveAgentAccess, .ask, "production asks unless set")
        var set = production
        set.agentAccess = .schema
        XCTAssertEqual(set.effectiveAgentAccess, .schema)
        XCTAssertEqual(DatabaseAgentAccess.read.gate(reading: "a query", on: "x"), .allowed)
        XCTAssertEqual(DatabaseAgentAccess.ask.gate(reading: "a query", on: "x"), .asked)
        guard case .refused(let words) = DatabaseAgentAccess.schema.gate(reading: "a query", on: "x") else {
            return XCTFail("schema only refuses rows")
        }
        XCTAssertTrue(words.contains("schema only"), words)
    }

    func testAgentsNeitherListNorNameAClosedConnection() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("db-gaps-\(UUID().uuidString)/connections.json")
        defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        var closed = DatabaseConnection(name: "Payroll", kind: .postgres)
        closed.agentAccess = .off
        var schema = DatabaseConnection(name: "Orders", kind: .postgres)
        schema.agentAccess = .schema
        try store.save(closed)
        try store.save(schema)
        let model = DatabaseModel(store: store)
        let listed = try await DatabaseMCP.call("db_connections", [:], model: model)
        let text = ((listed["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        XCTAssertFalse(text.contains("Payroll"), text)
        XCTAssertTrue(text.contains("Orders") && text.contains("schema only"), text)
        do {
            _ = try await DatabaseMCP.call("db_query", ["connection": "Payroll", "sql": "SELECT 1"], model: model)
            XCTFail("a closed connection is refused")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("closed to agents"), error.message)
        }
        do {
            _ = try await DatabaseMCP.call("db_query", ["connection": "Orders", "sql": "SELECT 1"], model: model)
            XCTFail("schema only refuses a query")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("schema only"), error.message)
        }
    }

    func testSecretColumnsAreMaskedAndTheGuessIsSaid() {
        let result = QueryResult(columns: ["id", "password_hash"], rows: [["1", "$2b$12$abcdefghijkl"]])
        let masked = DatabaseMCP.report(result)
        XCTAssertFalse(masked.contains("abcdefghijkl"), masked)
        XCTAssertTrue(masked.contains("A guess"), masked)
        let shown = DatabaseMCP.report(result, revealSecrets: true)
        XCTAssertTrue(shown.contains("abcdefghijkl"), "the connection allows it")
        XCTAssertFalse(shown.contains("A guess"), shown)
    }
}
