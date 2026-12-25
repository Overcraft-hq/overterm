import AppKit
import SwiftUI
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// DB-G2 (issue #20): a connection marked production, its questions, and
/// the agents' gate. Only the mark makes one: a name never does.
@MainActor
final class DatabaseProductionTests: XCTestCase {
    private func connection(_ name: String, host: String = "localhost", database: String = "", production: Bool = false) -> DatabaseConnection {
        var connection = DatabaseConnection(name: name, kind: .postgres)
        connection.isProduction = production
        connection.host = host
        connection.database = database
        return connection
    }

    // MARK: The mark

    /// No name, host, database, project, bucket, profile or bastion makes a
    /// connection production, of any kind: no label, no group, no name to
    /// type, and agents get what any other connection gives them.
    func testANameMakesNothingProduction() {
        for kind in DatabaseKind.allCases {
            var named = DatabaseConnection(name: "orders-prod", kind: kind)
            named.host = "db1.prod.internal"
            named.database = "production"
            named.project = "acme-prod"
            named.filePath = "/tmp/live.sqlite"
            named.awsProfile = "acme-prod-admin"
            named.sshEnabled = true
            named.sshHost = "bastion-prod"
            XCTAssertFalse(named.isProduction, "\(kind)")
            XCTAssertNil(DatabaseConnectionGroups.title(of: named), "\(kind)")
            XCTAssertEqual(named.effectiveAgentAccess, .read, "\(kind)")
            XCTAssertNil(DatabaseMCP.productionRefusal(named, allowed: false), "\(kind)")
        }
        let named = connection("orders-prod", host: "db.prod.internal")
        XCTAssertFalse(DatabaseMCP.describe([named], storage: false).contains("production"))
        XCTAssertNil(DatabaseProduction.guarded(SQLConsole.destructiveQuestion("DROP TABLE orders", why: "", on: named), on: named).typedName)
        XCTAssertNil(DatabaseMCP.question("DELETE FROM orders WHERE id = 1", on: named, asker: nil).typedName, "an agent's write is asked as any other's")
    }

    /// Every kind can be marked, storage and observability too.
    func testAMarkMakesAnyKindProduction() {
        for kind in DatabaseKind.allCases {
            var marked = DatabaseConnection(name: "media", kind: kind)
            marked.isProduction = true
            XCTAssertEqual(DatabaseConnectionGroups.title(of: marked), DatabaseConnectionGroups.production, "\(kind)")
            XCTAssertEqual(marked.effectiveAgentAccess, .ask, "\(kind): production's agents' default")
            marked.agentAccess = .schema
            XCTAssertEqual(marked.effectiveAgentAccess, .schema, "what the person set stays")
        }
        var media = DatabaseConnection(name: "media", kind: .s3)
        media.isProduction = true
        let copy = StorageCopy.question("a/x.txt", to: "b/x.txt", move: false, exists: false, path: "s3://b/b/x.txt", on: media)
        XCTAssertEqual(copy?.typedName, "media")
    }

    func testKeptInConnectionsJSONWithoutASecret() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("connections.json")
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        try store.save(connection("orders", production: true), password: "hunter2")
        try store.save(connection("orders-prod"))
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains("\"production\" : true"), "an older version still reads it marked: \(text)")
        XCTAssertFalse(text.contains("hunter2"))
        let read = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets()).connections
        XCTAssertEqual(read.map(\.isProduction), [true, false])
    }

    func testOlderFilesKeepWorking() throws {
        func read(_ fields: String) throws -> DatabaseConnection {
            let json = #"{"id":"\#(UUID().uuidString)","name":"x","kind":"postgres"\#(fields)}"#
            return try JSONDecoder().decode(DatabaseConnection.self, from: Data(json.utf8))
        }
        XCTAssertFalse(try read("").isProduction)
        XCTAssertFalse(try read(#","production":false"#).isProduction)
        XCTAssertTrue(try read(#","production":true"#).isProduction, "marked by a version before the class")
        XCTAssertTrue(try read(#","productionClass":"production","production":true"#).isProduction, "set Production by 2.0.1")
        XCTAssertFalse(try read(#","productionClass":"notProduction","production":false"#).isProduction)
        XCTAssertFalse(try read(#","productionClass":"automatic","production":false"#).isProduction, "Automatic is simply not production")
    }

    // MARK: Its row

    /// The panel's list is one: a connection marked or unmarked while shown
    /// moves to another group and is the same row, its label redrawn at once.
    func testMarkingMovesTheSameRow() {
        let shop = connection("shop")
        var orders = connection("orders")
        func rows() -> [DatabaseConnectionGroups.Row] { DatabaseConnectionGroups.rows(DatabaseConnectionGroups.sections([orders, shop]), collapsed: [], shows: { _ in true }) }
        XCTAssertEqual(rows(), [.connection(orders), .connection(shop)])
        orders.isProduction = true
        XCTAssertEqual(rows(), [.connection(shop), .header("Production", count: 1, production: true), .connection(orders)])
        XCTAssertEqual(Set(rows().map(\.id)).count, 3)
        orders.isProduction = false
        orders.group = "Production"
        XCTAssertEqual(rows().last { $0 != .connection(orders) }, .header("Production", count: 1, production: false), "a group the person named so isn't red")
    }

    func testARowsLabelFollowsItsMarkWhileShown() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = DatabaseStore(file: folder.appendingPathComponent("connections.json"), secrets: MemoryDatabaseSecrets())
        // One marked throughout keeps the group there, as the row leaves it.
        var orders = connection("orders")
        try store.save(orders)
        try store.save(connection("shop", production: true))
        let model = DatabaseModel(store: store)
        let host = NSHostingView(
            rootView: DatabasePanelView(
                model: model, store: store, theme: ChromeTheme(background: .black, foreground: .white),
                actions: DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in })))
        host.frame = CGRect(x: 0, y: 0, width: 300, height: 400)
        let window = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        /// The labels' red, as many pixels of it as are drawn.
        func red() -> Int {
            host.layoutSubtreeIfNeeded()
            guard let image = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return -1 }
            host.cacheDisplay(in: host.bounds, to: image)
            var count = 0
            for x in 0..<image.pixelsWide {
                for y in 0..<image.pixelsHigh {
                    guard let color = image.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                    if color.redComponent > 0.7, color.greenComponent < 0.35, color.blueComponent < 0.35 { count += 1 }
                }
            }
            return count
        }
        func settled(_ holds: (Int) -> Bool) async throws -> Int {
            for _ in 0..<100 {
                if holds(red()) { return red() }
                try await Task.sleep(for: .milliseconds(20))
            }
            return red()
        }
        let one = try await settled { $0 > 100 }
        XCTAssertGreaterThan(one, 100, "the marked one's label and its group's header")
        orders.isProduction = true
        try store.save(orders)
        let both = try await settled { $0 > one + 100 }
        XCTAssertGreaterThan(both, one + 100, "marked while shown: labelled at once")
        orders.isProduction = false
        try store.save(orders)
        let after = try await settled { $0 == one }
        XCTAssertEqual(after, one, "unmarked while shown: its label gone at once")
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
        let prod = connection("orders-prod", host: "db.internal", production: true)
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
        kafka.isProduction = true
        let question = DatabaseProduction.guarded(SQLConsole.namedQuestion("DELETE TOPIC orders", name: "orders", why: nil, on: kafka), on: kafka)
        XCTAssertEqual(question.typedName, "orders", "the topic's name, as before")
        XCTAssertTrue(question.production)
    }

    func testASessionsEndIsTypedOnProduction() {
        let stop = SessionStop(terminate: true, menu: "Terminate Session…", title: "End session 42?", command: "pg_terminate_backend(42)", effect: "It ends.", button: "End")
        let prod = DatabaseServerModel.stopQuestion(stop, on: connection("orders-prod", production: true))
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
        let prod = UsersConfirm.question("Revoke from app?", revoke, button: "Revoke", sql: true, on: connection("orders-prod", production: true))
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
        let prod = connection("orders-prod", production: true)
        let refusal = DatabaseMCP.productionRefusal(prod, allowed: false)
        XCTAssertTrue(refusal?.contains("“orders-prod” is marked production") == true, refusal ?? "")
        XCTAssertTrue(refusal?.contains("Settings ▸ Database") == true)
        XCTAssertNil(DatabaseMCP.productionRefusal(prod, allowed: true))
        XCTAssertNil(DatabaseMCP.productionRefusal(connection("orders-local"), allowed: false))
        XCTAssertEqual(SettingsSchema.all.first { $0.key == "database.agentWritesOnProduction" }?.defaultValue, .bool(false))
        XCTAssertTrue(SettingsSchema.all.first { $0.key == "database.agentWritesOnProduction" }?.heldWhenEditedOutside == true)
    }

    func testAnAllowedAgentWriteNamesTabAgentAndConnection() {
        let asker = MCPAsker.line(tab: "shop", agent: "Claude Code")
        let question = DatabaseMCP.question("DELETE FROM orders WHERE id = 1", on: connection("orders-prod", production: true), asker: asker)
        XCTAssertEqual(question.asker, "Asked through MCP by Claude Code in the tab “shop”")
        XCTAssertTrue(question.title.contains("“orders-prod”"))
        XCTAssertEqual(question.typedName, "orders-prod")
        XCTAssertTrue(question.scope?.hasPrefix(WriteConfirmation.productionMark) == true)
        let local = DatabaseMCP.question("DELETE FROM orders WHERE id = 1", on: connection("orders-local"), asker: asker)
        XCTAssertNil(local.typedName, "off production: asked as before, no name")
        XCTAssertFalse(local.production)
    }

    func testTheAgentsListSaysProduction() {
        XCTAssertTrue(DatabaseMCP.describe([connection("orders-prod", production: true)], storage: false).contains("(production)"))
        XCTAssertFalse(DatabaseMCP.describe([connection("orders-local")], storage: false).contains("production"))
    }
}
