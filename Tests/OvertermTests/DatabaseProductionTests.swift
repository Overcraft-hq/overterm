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

    func testAutomaticFollowsItsNamesAndSaysWhy() {
        let prod = connection("orders-prod")
        XCTAssertEqual(prod.productionClass, .automatic)
        XCTAssertTrue(prod.isProduction)
        XCTAssertEqual(prod.productionReason, "Production: its name orders-prod says so.")
        XCTAssertEqual(prod.automaticProductionTitle, "Automatic — production, because its name orders-prod says so")
        let local = connection("orders-local")
        XCTAssertFalse(local.isProduction)
        XCTAssertNil(local.productionReason)
        XCTAssertTrue(local.automaticProductionTitle.hasPrefix("Automatic — not production"))
    }

    /// The person's choice wins both ways (the owner's decision over D-3).
    func testTheChoiceWinsBothWays() {
        var local = connection("orders-local")
        local.productionClass = .production
        XCTAssertTrue(local.isProduction, "raised by hand")
        XCTAssertEqual(local.productionReason, "Production: set so in its settings.")
        var prod = connection("PostgreSQL Prod", host: "db.prod.internal")
        prod.productionClass = .notProduction
        XCTAssertFalse(prod.isProduction, "lowered by hand, whatever its host says")
        XCTAssertNil(prod.productionReason)
        XCTAssertTrue(prod.isLoweredByHand)
        XCTAssertNil(DatabaseConnectionGroups.title(of: prod), "out of the Production group")
        XCTAssertNil(DatabaseProduction.guarded(SQLConsole.destructiveQuestion("DROP TABLE orders", why: "", on: prod), on: prod).typedName)
        prod.productionClass = .automatic
        XCTAssertTrue(prod.isProduction, "back to what its names say")
        XCTAssertEqual(DatabaseConnectionGroups.title(of: prod), DatabaseConnectionGroups.production)
    }

    /// Storage and observability carry the class as every kind does.
    func testABucketStoreOrPrometheusCanBeProduction() {
        for kind in [DatabaseKind.s3, .gcs, .prometheus, .loki, .tempo] {
            var named = DatabaseConnection(name: "\(kind.title) - Prod", kind: kind)
            XCTAssertFalse(named.isProduction, "\(kind): a space isn't a word break for the rule")
            named.productionClass = .production
            XCTAssertTrue(named.isProduction, "\(kind)")
            XCTAssertEqual(DatabaseConnectionGroups.title(of: named), DatabaseConnectionGroups.production, "\(kind)")
            XCTAssertEqual(named.effectiveAgentAccess, .ask, "\(kind): production's agents' default")
        }
        var media = DatabaseConnection(name: "S3 - Prod", kind: .s3)
        media.productionClass = .production
        let copy = StorageCopy.question("a/x.txt", to: "b/x.txt", move: false, exists: false, path: "s3://b/b/x.txt", on: media)
        XCTAssertEqual(copy?.typedName, "S3 - Prod")
    }

    /// Agents get no more from a lowering than a connection that isn't
    /// production starts with; what the person set stays.
    func testALoweringGivesAgentsTheNonProductionDefault() {
        var prod = connection("orders-prod")
        XCTAssertEqual(prod.effectiveAgentAccess, .ask)
        prod.productionClass = .notProduction
        XCTAssertEqual(prod.effectiveAgentAccess, DatabaseAgentAccess.standard(production: false))
        prod.agentAccess = .schema
        XCTAssertEqual(prod.effectiveAgentAccess, .schema)
        XCTAssertNil(DatabaseMCP.productionRefusal(prod, allowed: false), "writes as Settings ▸ Database says for any other")
    }

    func testLoweringIsAskedOnceAndRaisingNever() throws {
        var prod = connection("PostgreSQL Prod", host: "db.prod.internal")
        let saved = prod
        prod.productionClass = .notProduction
        let question = try XCTUnwrap(DatabaseProduction.loweringQuestion(prod, saved: saved))
        XCTAssertEqual(question.title, "Treat PostgreSQL Prod as not production?")
        XCTAssertTrue(question.detail.contains("Destructive statements will no longer ask for its name"), question.detail)
        XCTAssertTrue(question.destroys, "Return is Cancel's")
        XCTAssertNotNil(DatabaseProduction.loweringQuestion(prod, saved: nil), "a new one lowered asks too")
        XCTAssertNil(DatabaseProduction.loweringQuestion(prod, saved: prod), "saved lowered already: not again")
        var local = connection("orders-local")
        local.productionClass = .notProduction
        XCTAssertNil(DatabaseProduction.loweringQuestion(local, saved: connection("orders-local")), "nothing said production")
        local.productionClass = .production
        XCTAssertNil(DatabaseProduction.loweringQuestion(local, saved: connection("orders-local")), "a raise never asks")
    }

    func testKeptInConnectionsJSONWithoutASecret() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("connections.json")
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        var raised = connection("orders")
        raised.productionClass = .production
        var lowered = connection("orders-prod")
        lowered.productionClass = .notProduction
        try store.save(raised, password: "hunter2")
        try store.save(lowered)
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains("\"productionClass\" : \"production\""), text)
        XCTAssertTrue(text.contains("\"productionClass\" : \"notProduction\""), text)
        XCTAssertTrue(text.contains("\"production\" : true"), "an older version still reads it raised: \(text)")
        XCTAssertFalse(text.contains("hunter2"))
        let read = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets()).connections
        XCTAssertEqual(read.map(\.productionClass), [.production, .notProduction])
        XCTAssertEqual(read.map(\.isProduction), [true, false])
    }

    func testOlderFilesKeepWorking() throws {
        func read(_ fields: String) throws -> DatabaseConnection {
            let json = #"{"id":"\#(UUID().uuidString)","name":"x","kind":"postgres"\#(fields)}"#
            return try JSONDecoder().decode(DatabaseConnection.self, from: Data(json.utf8))
        }
        XCTAssertEqual(try read("").productionClass, .automatic, "no field: Automatic")
        XCTAssertEqual(try read(#","production":false"#).productionClass, .automatic)
        XCTAssertEqual(try read(#","production":true"#).productionClass, .production, "raised by an older version: Production")
        XCTAssertEqual(try read(#","productionClass":"notProduction","production":false"#).productionClass, .notProduction)
        XCTAssertEqual(try read(#","productionClass":"someday""#).productionClass, .automatic, "a later class: Automatic")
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
