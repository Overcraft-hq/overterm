import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// ⌘K's Go to Table…: what is typed against the tables read.
final class DatabaseTableFinderTests: XCTestCase {
    private let (local, live) = (UUID(), UUID())

    private func entry(_ schema: String, _ name: String, live isLive: Bool = false) -> DatabaseTableFinder.Entry {
        .init(connection: isLive ? live : local, connectionName: isLive ? "Shop live" : "Local", table: CatalogTable(schema: schema, name: name))
    }

    private func names(_ query: String, _ finder: DatabaseTableFinder) -> [String] {
        finder.find(query, limit: 50).found.map { "\($0.connectionName)/\($0.table.schema).\($0.table.name)" }
    }

    func testWordsMatchTableAndSchema() {
        let finder = DatabaseTableFinder([
            entry("public", "order_items"), entry("public", "orders"), entry("shop", "orders"), entry("public", "reorders"), entry("shop", "customers"),
            entry("public", "orders", live: true),
        ])
        XCTAssertEqual(
            names("orders", finder), ["Local/public.orders", "Local/shop.orders", "Shop live/public.orders", "Local/public.reorders", "Local/public.order_items"],
            "the name itself first, in the order given; its letters alone last")
        XCTAssertEqual(names("orders shop", finder).first, "Local/shop.orders", "a schema's word, in any order")
        XCTAssertEqual(names("shop.ord", finder).first, "Local/shop.orders", "as it is written in SQL")
        XCTAssertEqual(names("orders live", finder), ["Shop live/public.orders"], "the connection's name")
        XCTAssertEqual(names("ITEMS", finder), ["Local/public.order_items"], "a word inside, whatever its case")
        XCTAssertEqual(names("ordit", finder), ["Local/public.order_items"], "its letters in order")
        XCTAssertEqual(names("nope", finder), [])
        XCTAssertEqual(names("", finder).count, 6)
        XCTAssertEqual(names("  ", finder).first, "Local/public.order_items")
        XCTAssertEqual(finder.find("orders", limit: 2).total, 5, "how many there are, past what is drawn")
    }

    func testOtherLetters() {
        let finder = DatabaseTableFinder([entry("public", "Müşteri"), entry("public", "sipariş"), entry("public", "a")])
        XCTAssertEqual(names("musteri", finder), ["Local/public.Müşteri"])
        XCTAssertEqual(names("SIPARIS", finder), ["Local/public.sipariş"])
    }

    /// A key typed over ten thousand tables: the time of each, printed; the
    /// bound is loose, for a debug build on a busy Mac.
    func testTenThousandTables() {
        let nouns = ["orders", "customers", "invoices", "shipments", "products", "audit_log", "sessions", "payments", "events", "metrics"]
        let entries = (0..<10_000).map { entry("tenant_\($0 % 50)", "\(nouns[$0 % 10])_\($0)", live: $0 % 3 == 0) }
        let clock = ContinuousClock()
        var finder = DatabaseTableFinder([])
        let made = clock.measure { finder = DatabaseTableFinder(entries) }
        var worst = Duration.zero
        for query in ["o", "or", "ord", "orde", "orders", "orders t", "orders tenant_7", "zzz", "pymnts", ""] {
            var found = 0
            let took = clock.measure { found = finder.find(query, limit: 200).total }
            print("go to table: “\(query)” \(found) in \(took)")
            worst = max(worst, took)
        }
        print("go to table: 10,000 folded in \(made), worst key \(worst)")
        XCTAssertLessThan(worst, .milliseconds(250))
        XCTAssertLessThan(made, .seconds(2))
    }

    /// The palette asks the row for its list, and never ranks it itself.
    @MainActor
    func testAPaletteRowsOwnSearch() {
        let model = PaletteModel()
        var asked: [String] = []
        func row(_ title: String) -> PaletteItem { PaletteItem(id: title, group: .action, title: title, subtitle: nil, symbol: "tablecells") { _, _ in } }
        var item = row("Go to Table…")
        item.search = { query in
            asked.append(query)
            return query == "shop orders" ? [row("orders")] : [row("a"), row("b")]
        }
        model.reset(with: [row("New Tab"), item])
        model.query = "table"
        XCTAssertEqual(model.results.map(\.id), ["Go to Table…"])
        model.choose(item)
        XCTAssertEqual(model.results.map(\.id), ["a", "b"])
        model.query = "shop orders"
        XCTAssertEqual(model.results.map(\.id), ["orders"], "its words, not the palette's letters")
        XCTAssertTrue(asked.contains("shop orders"))
        XCTAssertTrue(model.stopChoosing())
        XCTAssertEqual(model.query, "table")
        XCTAssertEqual(model.selected?.id, "Go to Table…")
    }

    /// The checkout's connections first; only what an open session has read.
    @MainActor
    func testOnlyWhatIsReadAndNothingAsked() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = DatabaseStore(file: folder.appendingPathComponent("connections.json"), secrets: MemoryDatabaseSecrets())
        var first = DatabaseConnection(name: "Shop", kind: .sqlite)
        first.filePath = ":memory:"
        var second = DatabaseConnection(name: "Never opened", kind: .sqlite)
        second.filePath = folder.appendingPathComponent("none.sqlite").path
        try store.save(first)
        try store.save(second)
        let model = DatabaseModel(store: store)
        XCTAssertFalse(model.hasReadTables(for: nil))
        let session = model.session(first)
        await session.open()
        XCTAssertTrue(model.readTables(for: nil).isEmpty, "opened, its tables not read")
        session.tables["main"] = [CatalogTable(schema: "main", name: "orders")]
        let reads = session.catalogReads
        XCTAssertEqual(model.readTables(for: nil).map(\.table.name), ["orders"])
        XCTAssertTrue(model.hasReadTables(for: nil))
        XCTAssertEqual(session.catalogReads, reads, "nothing asked")
        XCTAssertFalse(model.session(second).isOpen, "and none opened")
        XCTAssertFalse(FileManager.default.fileExists(atPath: second.filePath))
        // F12's way in: the panel open down to the table, what hid it gone.
        model.filter = "zzz"
        model.reveal(CatalogTable(schema: "main", name: "orders"), on: first, checkout: nil)
        let key = first.id.uuidString
        XCTAssertEqual(model.filter, "")
        XCTAssertTrue(model.expanded.isSuperset(of: [key, "\(key)/main", "\(key)/main/orders"]))
        for _ in 0..<200 where model.keyRow == nil { try await Task.sleep(for: .milliseconds(5)) }
        XCTAssertEqual(model.keyRow, "\(key)/main/orders")
    }
}
