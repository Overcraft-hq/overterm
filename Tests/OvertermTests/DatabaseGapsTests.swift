import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// The database client's gaps (Overcraft-hq/issue-tracker#105), each held
/// by a check. Pure: no server is reached.
@MainActor
final class DatabaseGapsTests: XCTestCase {
    // MARK: DB-G2

    func testProductionIsSuggestedByWhatAConnectionNames() {
        for name in ["orders-prod", "orders_prd", "prod", "db.prod2.example.com", "admin@live", "Orders-Production"] {
            XCTAssertTrue(DatabaseClassifier.looksProduction(name), name)
        }
        for name in ["product-api", "delivery", "liveness", "orders-local", "", "reproduce"] {
            XCTAssertFalse(DatabaseClassifier.looksProduction(name), name)
        }
        var local = DatabaseConnection(name: "orders-local", kind: .postgres)
        XCTAssertFalse(local.isProduction)
        local.host = "orders.prod.internal"
        XCTAssertEqual(DatabaseClassifier.suggestion(for: local), "its host")
        XCTAssertTrue(local.isProduction)
        var bucket = DatabaseConnection(name: "assets", kind: .s3)
        bucket.database = "assets-prod"
        XCTAssertEqual(DatabaseClassifier.suggestion(for: bucket), "its bucket")
    }

    func testProductionIsOnlyRaisedByHand() {
        var connection = DatabaseConnection(name: "orders", kind: .mysql)
        XCTAssertFalse(connection.isProduction)
        connection.markedProduction = true
        XCTAssertTrue(connection.isProduction, "raised by hand")
        var named = DatabaseConnection(name: "orders-prod", kind: .mysql)
        named.markedProduction = false
        XCTAssertTrue(named.isProduction, "a production name isn't lowered by the switch")
    }

    func testAnOlderFileOpensAndTheMarkIsKept() throws {
        let old = #"{"id":"\#(UUID().uuidString)","name":"orders","kind":"postgres"}"#
        let decoded = try JSONDecoder().decode(DatabaseConnection.self, from: Data(old.utf8))
        XCTAssertFalse(decoded.markedProduction)
        var marked = decoded
        marked.markedProduction = true
        let again = try JSONDecoder().decode(DatabaseConnection.self, from: JSONEncoder().encode(marked))
        XCTAssertTrue(again.markedProduction)
    }

    func testAProductionWriteIsAskedWithItsNameTyped() {
        var connection = DatabaseConnection(name: "orders", kind: .postgres)
        let plain = SQLConsole.destructiveQuestion("DROP TABLE t", why: "Drops it.", on: connection)
        XCTAssertNil(plain.typedName)
        XCTAssertFalse(plain.production)
        XCTAssertTrue(DatabaseProduction.accepts("", for: plain))
        XCTAssertFalse(DatabaseProduction.accepts(nil, for: plain), "a cancel")

        connection.markedProduction = true
        let asked = SQLConsole.destructiveQuestion("DROP TABLE t", why: "Drops it.", on: connection)
        XCTAssertEqual(asked.typedName, "orders")
        XCTAssertTrue(asked.production)
        XCTAssertTrue(asked.destroys)
        XCTAssertTrue(asked.scope?.hasPrefix(WriteConfirmation.productionMark + "orders") == true, asked.scope ?? "")
        XCTAssertFalse(DatabaseProduction.accepts("", for: asked))
        XCTAssertFalse(DatabaseProduction.accepts("order", for: asked))
        XCTAssertTrue(DatabaseProduction.accepts(" orders ", for: asked))

        // A write that already asks a name keeps that one.
        let named = SQLConsole.namedQuestion("DELETE TOPIC t", name: "t", why: nil, on: connection)
        XCTAssertEqual(named.typedName, "t")
        XCTAssertTrue(named.production)
    }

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
