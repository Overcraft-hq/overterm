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

    // MARK: DB-G5

    func testExplainsStatementByKind() throws {
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1;  ", kind: .postgres, analyze: false), "EXPLAIN SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .postgres, analyze: true), "EXPLAIN (ANALYZE, BUFFERS) SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .mysql, analyze: false), "EXPLAIN FORMAT=TREE SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .mariadb, analyze: true), "ANALYZE SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .sqlite, analyze: false), "EXPLAIN QUERY PLAN SELECT 1")
        XCTAssertEqual(try QueryPlan.statement(for: "SELECT 1", kind: .clickhouse, analyze: false), "EXPLAIN SELECT 1")
        XCTAssertThrowsError(try QueryPlan.statement(for: "SELECT 1", kind: .sqlite, analyze: true), "SQLite has no Analyze")
        XCTAssertThrowsError(try QueryPlan.statement(for: "explain SELECT 1", kind: .postgres, analyze: false), "not twice")
        XCTAssertThrowsError(try QueryPlan.statement(for: "GET k", kind: .redis, analyze: false), "not a SQL kind of these")
        XCTAssertTrue(QueryPlan.fromSlowQuery("SELECT * FROM t WHERE id = $1").contains("$1 or ?"))
    }

    func testAPlanIsReadAsATree() {
        // SQLite: by parent.
        let sqlite = QueryResult(
            columns: ["id", "parent", "notused", "detail"],
            rows: [["2", "0", "0", "SCAN orders"], ["4", "2", "0", "SEARCH items USING INDEX i (id=?)"], ["7", "0", "0", "USE TEMP B-TREE FOR ORDER BY"]])
        XCTAssertEqual(QueryPlan.parse(sqlite, analyzed: false).nodes.map(\.depth), [0, 1, 0])
        // PostgreSQL: by indentation, `->` dropped.
        let postgres = QueryResult(
            columns: ["QUERY PLAN"],
            rows: [["Sort  (cost=1.05..1.06 rows=3)"], ["  Sort Key: total"], ["  ->  Seq Scan on orders  (cost=0.00..1.04 rows=3)"], ["        Filter: (total > 5)"]])
        let plan = QueryPlan.parse(postgres, analyzed: true)
        XCTAssertEqual(plan.nodes.map(\.depth), [0, 1, 1, 2])
        XCTAssertEqual(plan.nodes[2].text, "Seq Scan on orders  (cost=0.00..1.04 rows=3)")
        XCTAssertTrue(plan.analyzed)
        // MySQL's tree: one row, lines in it.
        let mysql = QueryResult(columns: ["EXPLAIN"], rows: [["-> Filter: (t.a > 1)\n    -> Table scan on t"]])
        XCTAssertEqual(QueryPlan.parse(mysql, analyzed: false).text, "Filter: (t.a > 1)\n  Table scan on t")
        // MariaDB's table: a row a line.
        let mariadb = QueryResult(columns: ["id", "table", "type"], rows: [["1", "t", "ALL"]])
        XCTAssertEqual(QueryPlan.parse(mariadb, analyzed: false).nodes.first?.text, "id: 1 · table: t · type: ALL")
    }

    func testExplainAnalyzeIsAskedAndAWriteSaysSo() {
        let connection = DatabaseConnection(name: "shop", kind: .postgres)
        let read = QueryPlan.analyzeQuestion("SELECT 1", writes: false, on: connection)
        XCTAssertFalse(read.destroys)
        let write = QueryPlan.analyzeQuestion("DELETE FROM t", writes: true, on: connection)
        XCTAssertTrue(write.destroys)
        XCTAssertTrue(write.detail.contains("it writes"), write.detail)
    }

    // MARK: DB-G6

    func testFetchedRowsAreSearchedByEveryWord() {
        let rows: [[String?]] = [["1", "Ada Quokka", nil], ["2", "Grace", "admin"], ["3", "ada", "admin"]]
        XCTAssertEqual(ResultSearch.matching(rows, ""), [0, 1, 2])
        XCTAssertEqual(ResultSearch.matching(rows, "ADA"), [0, 2])
        XCTAssertEqual(ResultSearch.matching(rows, "ada admin"), [2], "every word, in any of the row's cells")
        XCTAssertEqual(ResultSearch.matching(rows, "nobody"), [])
    }

    func testASelectionIsCountedAndItsNumbersSummed() {
        let columns = ["id", "total", "note"]
        let rows: [[String?]] = [["1", "9.5", "a"], ["2", "20", nil], ["3", nil, "c"]]
        XCTAssertNil(ResultSelection(columns: columns, rows: [], column: 1).summary)
        XCTAssertEqual(ResultSelection(columns: columns, rows: [rows[0]], column: 1).summary, "1 row selected")
        XCTAssertEqual(ResultSelection(columns: columns, rows: rows, column: 1).summary, "3 rows selected · total: Σ 29.5 · mean 14.75", "NULL left out")
        XCTAssertEqual(ResultSelection(columns: columns, rows: rows, column: 2).summary, "3 rows selected", "text isn't summed")
        XCTAssertEqual(ResultSelection.number(1234567), "1234567", "no locale's separators")
        XCTAssertEqual(ResultSelection.number(1.0 / 3.0), "0.3333")
    }

    func testAValueIsInspectedWhole() {
        let laid = ValueInspector.pretty(#"{"b":1,"a":[1,2]}"#)
        XCTAssertTrue(laid.contains("\n") && laid.contains("\"a\""), laid)
        XCTAssertLessThan(laid.range(of: "\"a\"")!.lowerBound, laid.range(of: "\"b\"")!.lowerBound, "keys sorted")
        XCTAssertEqual(ValueInspector.pretty("plain text"), "plain text")
        XCTAssertEqual(ValueInspector.pretty("{not json"), "{not json")
        XCTAssertTrue(ValueInspector.isJSON("[1]"))
    }

    func testACutReadIsRunAgainForAnotherLimitsWorth() {
        XCTAssertEqual(SQLConsole.nextLimit(after: nil, step: 500), 1000)
        XCTAssertEqual(SQLConsole.nextLimit(after: 1000, step: 500), 1500)
        XCTAssertEqual(SQLConsole.nextLimit(after: SQLConsole.allRowsCap, step: 500), SQLConsole.allRowsCap)
    }
}
