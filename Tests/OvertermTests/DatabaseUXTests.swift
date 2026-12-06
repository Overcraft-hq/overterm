import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// The database client's UX items (issue-tracker#89, DB-U*), as far as a
/// unit test reaches: the tree's and the grid's keys, and the pure parts.
@MainActor
final class DatabaseUXTests: XCTestCase {
    nonisolated(unsafe) private var file: URL!

    override func setUpWithError() throws {
        file = FileManager.default.temporaryDirectory.appendingPathComponent("db-ux-\(UUID().uuidString)/connections.json")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
    }

    // MARK: DB-U1

    func testTheTreesKeysMoveWithinTheRowsShown() {
        XCTAssertNil(DatabaseTreeKeys.move(from: nil, by: 1, in: []))
        XCTAssertEqual(DatabaseTreeKeys.move(from: nil, by: 1, in: ["a", "b"]), "a", "none picked: the first")
        XCTAssertEqual(DatabaseTreeKeys.move(from: nil, by: -1, in: ["a", "b"]), "b", "…or the last")
        XCTAssertEqual(DatabaseTreeKeys.move(from: "a", by: 1, in: ["a", "b"]), "b")
        XCTAssertEqual(DatabaseTreeKeys.move(from: "b", by: 1, in: ["a", "b"]), "b", "it stops at the end")
        XCTAssertEqual(DatabaseTreeKeys.move(from: "gone", by: 1, in: ["a", "b"]), "a", "a row no longer shown: from the top")
    }

    func testTheRowsAreThePanelsAsFarAsItIsOpen() throws {
        let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
        let shop = DatabaseConnection(name: "Shop", kind: .postgres)
        let logs = DatabaseConnection(name: "Logs", kind: .loki)
        try store.save(shop, password: nil)
        try store.save(logs, password: nil)
        let model = DatabaseModel(store: store)
        for query in model.saved { model.remove(query) }
        defer { for query in model.saved { model.remove(query) } }
        let query = model.save("orders", text: "SELECT * FROM orders", on: shop.id)

        let closed = model.keyRows().map(\.key)
        XCTAssertEqual(closed, store.connections.map(\.id.uuidString), "closed connections are a row each, and nothing is read for them")

        // Opened as a click leaves it: →'s own open connects, and a unit test reaches no server.
        model.keyRow = shop.id.uuidString
        model.expanded.insert(shop.id.uuidString)
        let savedKey = "\(shop.id.uuidString)/saved"
        XCTAssertTrue(model.keyRows().contains { $0.key == savedKey }, "its Saved folder is a row")
        model.expandKey()
        XCTAssertEqual(model.keyRow, savedKey, "→ on an open one steps into it")
        model.expandKey()
        model.moveKey(by: 1)
        XCTAssertEqual(model.keyRow, DatabaseModel.savedQueryKey(query), "↓ walks into the open folder")
        guard case .savedQuery(let picked)? = model.keyedRow?.role else { return XCTFail("a saved query's row") }
        XCTAssertEqual(picked.name, "orders")
        model.collapseKey()
        XCTAssertEqual(model.keyRow, savedKey, "← on a leaf goes up")
        model.collapseKey()
        XCTAssertFalse(model.expanded.contains(savedKey), "← on an open folder closes it")
    }

    func testARowsMenuIsTheRightClicksList() throws {
        let connection = DatabaseConnection(name: "Shop", kind: .postgres)
        let table = CatalogTable(schema: "public", name: "orders")
        let actions = DatabaseActions(edit: { _, _ in }, delete: { _ in }, console: { _ in }, run: { _, _ in })
        XCTAssertEqual(
            RowMenuEntry.titles(DatabaseRowMenus.table(table, connection: connection, actions: actions)),
            ["Select Top 100", "New Console", "—", "Copy Name", "Copy Qualified Name", "Copy SELECT"])
        var kafka = DatabaseConnection(name: "Events", kind: .kafka)
        kafka.readOnly = true
        let topic = CatalogTable(schema: KafkaText.topicsSchema, name: "events")
        XCTAssertTrue(
            RowMenuEntry.titles(DatabaseRowMenus.table(topic, connection: kafka, actions: actions)).contains("(Delete Topic…)"),
            "a write a read-only connection refuses is greyed")
        XCTAssertEqual(DatabaseRowMenus.qualified(CatalogTable(schema: "public", name: "Order Items"), on: DatabaseConnection(name: "x", kind: .postgres)), #"public."Order Items""#)
    }

    func testTheGridsKeys() {
        XCTAssertEqual(GridKey(keyCode: 36, modifiers: [], characters: "\r"), .edit)
        XCTAssertEqual(GridKey(keyCode: 120, modifiers: [.function], characters: nil), .edit, "F2, fn ignored")
        XCTAssertEqual(GridKey(keyCode: 51, modifiers: [], characters: nil), .delete)
        XCTAssertEqual(GridKey(keyCode: 1, modifiers: [.command], characters: "s"), .save)
        XCTAssertNil(GridKey(keyCode: 1, modifiers: [.command, .shift], characters: "s"), "⇧⌘S is Save As")
        XCTAssertNil(GridKey(keyCode: 36, modifiers: [.command], characters: "\r"), "⌘↩ is the console's Run")
    }

    func testTheConsolesCommandsAreBindableAndUnbound() {
        for id in ["database.runAll", "database.nextResult", "database.previousResult", "database.focusResults"] {
            let command = KeyCommands.byID[id]
            XCTAssertEqual(command?.editor, true, id)
            XCTAssertNil(command?.defaultKey, "\(id) is bound by the person, never by default")
        }
    }
}
