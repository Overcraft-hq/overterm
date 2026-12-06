import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// DB-G2 (issue #20): a connection's production class, its questions, and
/// the agents' gate.
@MainActor
final class DatabaseProductionTests: XCTestCase {
    private func connection(_ name: String, host: String = "localhost", database: String = "") -> DatabaseConnection {
        var connection = DatabaseConnection(name: name, kind: .postgres)
        connection.host = host
        connection.database = database
        return connection
    }

    // MARK: The class

    func testSuggestedByItsNamesThroughTheSharedRule() {
        XCTAssertEqual(connection("orders-prod").suggestedProduction, "name orders-prod")
        XCTAssertEqual(connection("orders", host: "db1.prd.internal").suggestedProduction, "host db1.prd.internal")
        XCTAssertEqual(connection("orders", database: "shop_production").suggestedProduction, "database shop_production")
        XCTAssertNil(connection("orders-local").suggestedProduction)
        XCTAssertNil(connection("product-api", host: "delivery.internal").suggestedProduction)
        var tunnelled = connection("orders")
        tunnelled.sshEnabled = true
        tunnelled.sshHost = "bastion-prod"
        XCTAssertEqual(tunnelled.suggestedProduction, "SSH host bastion-prod")
        var file = DatabaseConnection(name: "Shop", kind: .sqlite)
        file.filePath = "/tmp/live.sqlite"
        XCTAssertTrue(file.isProduction)
    }

    func testAHandChangeOnlyRaises() {
        var local = connection("orders-local")
        XCTAssertFalse(local.isProduction)
        local.production = true
        XCTAssertTrue(local.isProduction, "set by hand: production")
        XCTAssertEqual(local.productionReason, "Production: set so in its settings.")
        var prod = connection("orders-prod")
        prod.production = false
        XCTAssertTrue(prod.isProduction, "its name says production: unsetting the hand flag doesn't lower it")
    }

    func testKeptInConnectionsJSONWithoutASecret() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("connections.json")
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        var raised = connection("orders")
        raised.production = true
        try store.save(raised, password: "hunter2")
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains("\"production\" : true"), text)
        XCTAssertFalse(text.contains("hunter2"))
        XCTAssertEqual(DatabaseStore(file: file, secrets: MemoryDatabaseSecrets()).connections.first?.production, true)
        // A file written before the field existed opens as not set.
        let old = #"{"version":1,"connections":[{"id":"\#(UUID().uuidString)","name":"x","kind":"postgres"}]}"#
        try old.write(to: file, atomically: true, encoding: .utf8)
        XCTAssertEqual(DatabaseStore(file: file, secrets: MemoryDatabaseSecrets()).connections.first?.production, false)
    }

    // MARK: The questions

    /// DB-U2: the console's question names the connection and its server,
    /// and shows all of the statement — what the agent's shows.
    func testTheDestructiveQuestionNamesTheConnection() {
        let local = connection("orders-local", host: "127.0.0.1", database: "shop")
        let long = "DROP TABLE orders; -- " + String(repeating: "x", count: 900)
        let question = SQLConsole.destructiveQuestion(long, why: "DROP removes the table.", on: local)
        XCTAssertTrue(question.title.contains("orders-local"))
        XCTAssertEqual(question.scope, "PostgreSQL · 127.0.0.1:5432/shop")
        XCTAssertTrue(question.detail.contains(String(repeating: "x", count: 900)), "all of it, not the first 400")
        XCTAssertNil(question.typedName, "not production: no name to type")
        XCTAssertEqual(DatabaseProduction.guarded(question, on: local).typedName, nil, "and guarding it changes nothing")
        let agent = DatabaseMCP.question("DROP TABLE orders", on: local, asker: nil)
        XCTAssertEqual(agent.scope, question.scope, "the agent's names the same server")
    }

    func testOnProductionTheNameIsTyped() {
        let prod = connection("orders-prod", host: "db.internal")
        let question = DatabaseProduction.guarded(SQLConsole.destructiveQuestion("DROP TABLE orders", why: "DROP removes the table.", on: prod), on: prod)
        XCTAssertEqual(question.typedName, "orders-prod")
        XCTAssertTrue(question.production && question.critical && question.destroys)
        XCTAssertEqual(question.scope, "PRODUCTION · PostgreSQL · db.internal:5432")
        XCTAssertTrue(question.detail.contains("type its name"))
        XCTAssertFalse(DatabaseProduction.accepts(nil, for: question), "cancelled")
        XCTAssertFalse(DatabaseProduction.accepts("", for: question), "pressed with nothing typed")
        XCTAssertFalse(DatabaseProduction.accepts("orders-pro", for: question))
        XCTAssertTrue(DatabaseProduction.accepts(" orders-prod ", for: question))
        // Off production, any answer goes, as before.
        let plain = SQLConsole.destructiveQuestion("DROP TABLE orders", why: "", on: connection("orders-local"))
        XCTAssertTrue(DatabaseProduction.accepts("", for: plain))
    }

    func testANameAlreadyAskedStays() {
        var kafka = DatabaseConnection(name: "events-prod", kind: .kafka)
        kafka.host = "broker:9092"
        let question = DatabaseProduction.guarded(SQLConsole.namedQuestion("DELETE TOPIC orders", name: "orders", why: nil, on: kafka), on: kafka)
        XCTAssertEqual(question.typedName, "orders", "the topic's name, as before")
        XCTAssertTrue(question.production)
    }

    func testASessionsEndIsTypedOnProduction() {
        let stop = SessionStop(terminate: true, menu: "Terminate Session…", title: "End session 42?", command: "pg_terminate_backend(42)", effect: "It ends.", button: "End")
        let prod = DatabaseServerModel.stopQuestion(stop, on: connection("orders-prod"))
        XCTAssertEqual(prod.typedName, "orders-prod")
        XCTAssertEqual(prod.scope, "PRODUCTION · orders-prod")
        let local = DatabaseServerModel.stopQuestion(stop, on: connection("orders-local"))
        XCTAssertNil(local.typedName)
        XCTAssertEqual(local.scope, "orders-local")
    }

    /// The Users page's statements — a grant, a revoke, a password — are
    /// asked as production's other writes are.
    func testAUsersPageStatementIsTypedOnProduction() {
        let revoke = [UserStatement("REVOKE SELECT ON orders FROM app")]
        let prod = UsersConfirm.question("Revoke from app?", revoke, button: "Revoke", sql: true, on: connection("orders-prod"))
        XCTAssertEqual(prod.typedName, "orders-prod")
        XCTAssertTrue(prod.production)
        XCTAssertEqual(prod.scope, "PRODUCTION · orders-prod")
        XCTAssertTrue(prod.detail.hasPrefix("REVOKE SELECT ON orders FROM app;"), prod.detail)
        XCTAssertFalse(DatabaseProduction.accepts("", for: prod))
        XCTAssertTrue(DatabaseProduction.accepts("orders-prod", for: prod))
        let local = UsersConfirm.question("Revoke from app?", revoke, button: "Revoke", sql: true, on: connection("orders-local"))
        XCTAssertNil(local.typedName)
        XCTAssertEqual(local.scope, "orders-local")
        XCTAssertTrue(DatabaseProduction.accepts("", for: local))
    }

    // MARK: Agents

    func testAnAgentsWriteOnProductionIsOffByDefault() {
        let prod = connection("orders-prod")
        let refusal = DatabaseMCP.productionRefusal(prod, allowed: false)
        XCTAssertTrue(refusal?.contains("“orders-prod” is production") == true, refusal ?? "")
        XCTAssertTrue(refusal?.contains("Settings ▸ Database") == true)
        XCTAssertNil(DatabaseMCP.productionRefusal(prod, allowed: true))
        XCTAssertNil(DatabaseMCP.productionRefusal(connection("orders-local"), allowed: false))
        XCTAssertEqual(SettingsSchema.all.first { $0.key == "database.agentWritesOnProduction" }?.defaultValue, .bool(false))
        XCTAssertTrue(SettingsSchema.all.first { $0.key == "database.agentWritesOnProduction" }?.heldWhenEditedOutside == true)
    }

    func testAnAllowedAgentWriteNamesTabAgentAndConnection() {
        let asker = MCPAsker.line(tab: "shop", agent: "Claude Code")
        let question = DatabaseMCP.question("DELETE FROM orders WHERE id = 1", on: connection("orders-prod"), asker: asker)
        XCTAssertEqual(question.asker, "Asked through MCP by Claude Code in the tab “shop”")
        XCTAssertTrue(question.title.contains("“orders-prod”"))
        XCTAssertEqual(question.typedName, "orders-prod")
        XCTAssertTrue(question.scope?.hasPrefix(WriteConfirmation.productionMark) == true)
        let local = DatabaseMCP.question("DELETE FROM orders WHERE id = 1", on: connection("orders-local"), asker: asker)
        XCTAssertNil(local.typedName, "off production: asked as before, no name")
        XCTAssertFalse(local.production)
    }

    func testTheAgentsListSaysProduction() {
        XCTAssertTrue(DatabaseMCP.describe([connection("orders-prod")], storage: false).contains("(production)"))
        XCTAssertFalse(DatabaseMCP.describe([connection("orders-local")], storage: false).contains("production"))
    }
}
