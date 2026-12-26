import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// A console's result browsed, on a real SQLite file: filtered and sorted on
/// the server, its columns hidden — and copies and edits that never mistake
/// one column for another.
@MainActor
final class TableBrowsingTests: XCTestCase {
    nonisolated(unsafe) private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("db-browse-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: folder) }

    private func makeConsole(readOnly: Bool = false) async throws -> SQLConsole {
        var connection = DatabaseConnection(name: "Browse", kind: .sqlite)
        connection.filePath = folder.appendingPathComponent("b.sqlite").path
        let store = DatabaseStore(file: folder.appendingPathComponent("connections.json"), secrets: MemoryDatabaseSecrets())
        try store.save(connection)
        let model = DatabaseModel(store: store)
        let console = SQLConsole(file: folder.appendingPathComponent("b.sql"), model: model)
        console.use(connection)
        await console.session?.run(
            [
                "CREATE TABLE orders (id INTEGER PRIMARY KEY, total REAL, note TEXT, password TEXT)",
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 300) INSERT INTO orders SELECT x, x * 1.5, CASE WHEN x % 3 = 0 THEN NULL ELSE 'n' || (x % 5) END, 'p' FROM c",
            ], limit: 10
        ) { _, _ in }
        if readOnly {
            connection.id = UUID()
            connection.readOnly = true
            try store.save(connection)
            console.use(connection)
        }
        addTeardownBlock { @MainActor in
            await console.session?.close()
            model.attach(console.file, to: nil)
        }
        return console
    }

    private func run(_ sql: String, on console: SQLConsole) async throws -> SQLConsole.Run {
        console.run([sql])
        for _ in 0..<500 where console.isRunning || console.current?.result == nil { try await Task.sleep(for: .milliseconds(10)) }
        return try XCTUnwrap(console.current)
    }

    private func grid(_ console: SQLConsole, _ run: SQLConsole.Run, editable: EditableResult? = nil, editor: ResultEditor? = nil) throws -> (
        NSTableView, ResultGrid.Coordinator
    ) {
        let coordinator = ResultGrid.Coordinator()
        let table = GridTableView()
        coordinator.table = table
        coordinator.console = console
        coordinator.run = run
        coordinator.kind = .sqlite
        table.dataSource = coordinator
        table.delegate = coordinator
        table.coordinator = coordinator
        coordinator.update(try XCTUnwrap(run.result), editor: editor, edits: editor?.edits ?? PendingEdits(), editable: editable)
        return (table, coordinator)
    }

    private let top = "SELECT * FROM orders LIMIT 100"

    // MARK: On the server

    func testAFilterAndASortReachPastTheFirstPage() async throws {
        let console = try await makeConsole()
        var rewritten: [(old: [String], new: String)] = []
        console.rewrite = { rewritten.append(($0, $1)) }
        let id = try await run(top, on: console).id
        XCTAssertEqual(console.current?.result?.rows.count, 100)
        await console.sortByHeader(id, column: "total")
        await console.sortByHeader(id, column: "total")
        XCTAssertEqual(console.current?.sql, #"SELECT * FROM orders ORDER BY "total" DESC LIMIT 100"#)
        XCTAssertEqual(console.current?.result?.rows.first?.first, "300", "a row the first page never had")
        await console.filter(id, by: "id < 250")
        XCTAssertEqual(console.current?.result?.rows.first?.first, "249")
        XCTAssertEqual(console.runs.count, 1, "in the same tab")
        XCTAssertEqual(rewritten.map(\.new).last, #"SELECT * FROM orders WHERE id < 250 ORDER BY "total" DESC LIMIT 100"#)
        XCTAssertEqual(rewritten.last?.old.last, top, "an earlier form is known, for after an Undo")
        await console.filter(id, column: "note", value: nil, type: "TEXT", excluding: false)
        XCTAssertEqual(console.current?.result?.rows.allSatisfy { $0[2] == nil }, true)
        XCTAssertEqual(console.browsed(try XCTUnwrap(console.current))?.filter, #"id < 250 AND "note" IS NULL"#)
        XCTAssertFalse(console.isRunning)
        XCTAssertTrue(console.model.history.contains { $0.sql.contains("IS NULL") })
        // A header's next column takes the last one's place.
        await console.sortByHeader(id, column: "id")
        XCTAssertEqual(console.browsed(try XCTUnwrap(console.current))?.sort.map(\.text), [#""id""#])
    }

    func testExcludingAValueKeepsTheRowsWithNone() async throws {
        let console = try await makeConsole()
        let id = try await run("SELECT * FROM orders", on: console).id
        await console.filter(id, column: "note", value: "n1", type: "TEXT", excluding: true)
        let notes = try XCTUnwrap(console.current?.result?.rows.map { $0[2] })
        XCTAssertFalse(notes.contains("n1"))
        XCTAssertTrue(notes.contains(nil))
        await console.filter(id, by: "")
        await console.filter(id, column: "total", value: "4.5", type: "REAL", excluding: false)
        XCTAssertEqual(console.current?.result?.rows.map { $0[0] }, ["3"])
    }

    func testARefusalAndAServersErrorKeepTheRows() async throws {
        let console = try await makeConsole()
        var rewrites = 0
        console.rewrite = { _, _ in rewrites += 1 }
        let id = try await run(top, on: console).id
        let rows = console.current?.result?.rows
        await console.filter(id, by: "id = 1; DELETE FROM orders")
        XCTAssertEqual(console.browse.bars[id]?.error, BrowseRefusal.semicolon.message)
        await console.filter(id, by: "nope = 1")
        XCTAssertTrue(console.browse.bars[id]?.error?.contains("nope") == true, console.browse.bars[id]?.error ?? "none")
        XCTAssertEqual(console.browse.bars[id]?.draft, "nope = 1", "still there to correct")
        XCTAssertEqual(console.current?.result?.rows, rows)
        XCTAssertNil(console.current?.error)
        XCTAssertEqual(console.current?.sql, top)
        XCTAssertEqual(rewrites, 0, "the text only follows what ran")
        let all = try await console.allRows(of: "SELECT count(*) FROM orders")
        XCTAssertEqual(all.rows, [["300"]])
    }

    func testAReadOnlyConnectionIsFilteredAndStaysSo() async throws {
        let console = try await makeConsole(readOnly: true)
        let id = try await run(top, on: console).id
        await console.filter(id, by: "id = 7")
        XCTAssertEqual(console.current?.result?.rows.count, 1)
        await console.filter(id, by: "id IN (DELETE FROM orders RETURNING id)")
        XCTAssertEqual(console.browse.bars[id]?.error, BrowseRefusal.writes.message)
        XCTAssertEqual(console.current?.result?.rows.count, 1)
    }

    func testEditsAreAskedAboutBeforeTheirRowsGo() async throws {
        let console = try await makeConsole()
        let first = try await run(top, on: console)
        let editor = try XCTUnwrap(console.editor(for: first))
        await editor.resolve()
        editor.set(row: 0, column: 2, to: .text("mine"))
        var asked: [Int] = []
        console.confirmDiscard = {
            asked.append($0)
            return false
        }
        await console.filter(first.id, by: "id = 7")
        await console.sortByHeader(first.id, column: "id")
        XCTAssertEqual(asked, [1, 1])
        XCTAssertEqual(console.current?.sql, top, "Cancel runs nothing")
        XCTAssertEqual(console.unsavedEdits(), 1)
        // A filter that fails keeps them, though they were given up.
        console.confirmDiscard = { _ in true }
        await console.filter(first.id, by: "nope = 1")
        XCTAssertEqual(console.unsavedEdits(), 1)
        await console.filter(first.id, by: "id = 7")
        XCTAssertEqual(console.current?.result?.rows.count, 1)
        XCTAssertEqual(console.unsavedEdits(), 0)
    }

    func testMoreRowsAreTheFilteredOnes() async throws {
        let limit = Settings.shared.databaseRowLimit
        Settings.shared.set("database.rowLimit", .int(100))
        defer { Settings.shared.set("database.rowLimit", .int(limit)) }
        let console = try await makeConsole()
        let id = try await run("SELECT * FROM orders", on: console).id
        await console.filter(id, by: "id > 50")
        XCTAssertEqual(console.current?.result?.truncated, true)
        console.loadMore(id)
        for _ in 0..<300 where console.isRunning { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(console.current?.result?.rows.count, 200)
        XCTAssertEqual(console.current?.result?.rows.first?.first, "51")
        let all = try await console.allRows(of: try XCTUnwrap(console.current?.sql))
        XCTAssertEqual(all.rows.count, 250, "Save All Rows has the filter too")
    }

    func testAnothersConnectionIsNeverAsked() async throws {
        let console = try await makeConsole()
        let first = try await run(top, on: console)
        console.use(nil)
        XCTAssertNil(console.browsed(first))
        let grouped = SQLConsole.Run(sql: "SELECT note, count(*) FROM orders GROUP BY note", result: first.result)
        XCTAssertNil(console.browsed(grouped))
    }

    // MARK: The text

    func testTheStatementsPlaceInTheText() {
        let text = "SELECT 1;\nSELECT * FROM t;\nSELECT 2;\nSELECT * FROM t;"
        let all = SQLText.statements(in: text)
        XCTAssertEqual(SQLConsole.place(of: ["SELECT * FROM t"], in: text, statements: all, caret: 0), all[1])
        XCTAssertEqual(SQLConsole.place(of: ["SELECT * FROM t"], in: text, statements: all, caret: (text as NSString).length), all[3], "the nearest to the caret")
        XCTAssertEqual(SQLConsole.place(of: ["SELECT * FROM t WHERE a", "SELECT * FROM t"], in: text, statements: all, caret: 0), all[1], "undone: an earlier form")
        XCTAssertNil(SQLConsole.place(of: ["SELECT * FROM u"], in: text, statements: all, caret: 0))
    }

    // MARK: Columns

    func testHiddenColumnsAreLeftOutOfCopiesAndKeptForTheTable() async throws {
        let console = try await makeConsole()
        let first = try await run("SELECT * FROM orders LIMIT 2", on: console)
        let (table, grid) = try grid(console, first)
        grid.hide(1)
        XCTAssertEqual(grid.visible, [0, 2, 3])
        table.moveColumn(2, toColumn: 0)
        XCTAssertEqual(grid.visible, [2, 0, 3])
        XCTAssertEqual(console.shown(first), [2, 0, 3], "the order on screen is the one saved")
        grid.copy(.csv)
        XCTAssertEqual(NSPasteboard.general.string(forType: .string)?.split(whereSeparator: \.isNewline).first, "note,id,password")
        grid.copy(.insert)
        let insert = try XCTUnwrap(NSPasteboard.general.string(forType: .string))
        XCTAssertTrue(insert.contains(#"("note", "id", "password") VALUES ('n1', 1, 'p')"#), "each value under its own type: \(insert)")
        XCTAssertEqual(first.result?.only(console.shown(first)).types, ["TEXT", "INTEGER", "TEXT"])

        // Another result of the same table keeps it; another table's doesn't.
        let second = try await run("SELECT * FROM orders ORDER BY id DESC LIMIT 2", on: console)
        XCTAssertEqual(console.shown(second), [2, 0, 3])
        console.browse.showAll(key: console.layoutKey(second))
        XCTAssertEqual(console.shown(first), [2, 0, 1, 3])
        for index in 0..<4 { console.browse.setHidden(true, index, of: first.result?.columns ?? [], key: console.layoutKey(first)) }
        XCTAssertEqual(console.shown(first).count, 1, "the last one stays")
        XCTAssertNotNil(console.browse.said)
    }

    func testAnEditNeverGoesToAnotherColumn() async throws {
        let console = try await makeConsole()
        let first = try await run("SELECT * FROM orders LIMIT 3", on: console)
        let editor = try XCTUnwrap(console.editor(for: first))
        await editor.resolve()
        let (table, grid) = try grid(console, first, editable: editor.editable, editor: editor)
        grid.hide(1)
        table.moveColumn(3, toColumn: 0)
        table.selectRowIndexes([0], byExtendingSelection: false)
        // ↩ with the hidden column picked last edits one that shows.
        grid.pick(row: 0, column: 1)
        XCTAssertNotEqual(grid.editColumn(row: 0), 1)
        XCTAssertEqual(grid.editColumn(row: 0).map(grid.visible.contains), true)
        for (index, name) in ["id", "total", "note", "password"].enumerated() where index != 1 {
            let at = try XCTUnwrap(table.tableColumns.firstIndex { $0.title == name })
            XCTAssertEqual(table.tableColumns[at].identifier.rawValue, "\(index)", "a moved column still says whose values it has")
        }
        editor.set(row: 0, column: try XCTUnwrap(grid.visible.first { grid.columns[$0] == "note" }), to: .text("mine"))
        let preview = await editor.preview()
        XCTAssertEqual(preview, #"UPDATE "main"."orders" SET "note" = 'mine' WHERE "id" = '1';"#)
    }

    func testTheRowsOfAFileSortHereAndSaySo() throws {
        let coordinator = ResultGrid.Coordinator()
        let table = NSTableView()
        coordinator.table = table
        table.dataSource = coordinator
        table.delegate = coordinator
        coordinator.show(QueryResult(columns: ["a", "a"], rows: [["2", "x"], ["10", "y"], ["1", "z"]]))
        coordinator.sort(0)
        XCTAssertEqual(coordinator.order, [2, 0, 1])
        coordinator.sort(0)
        XCTAssertEqual(coordinator.order, [1, 0, 2])
        coordinator.sort(0)
        XCTAssertEqual(coordinator.order, [0, 1, 2], "none: as they came")
        let titles = coordinator.headerMenu(0).items.map(\.title)
        XCTAssertEqual(titles.first, "Sort the Fetched Rows Ascending")
        XCTAssertFalse(titles.contains("Columns…"), "a file's rows have no console to keep them")
        XCTAssertEqual(ResultBrowse.names(["a", "b", "a"]), ["a", "b", "a#2"])
        XCTAssertEqual(SQLConsoleView.sortWords(nil, here: GridSort(column: "a", ascending: false)), "a ↓, fetched rows only")
        let read = TableBrowse.parse("SELECT * FROM t ORDER BY b DESC, c", dialect: .sqlite)
        XCTAssertEqual(SQLConsoleView.sortWords(read, here: nil), "b ↓ and 1 more, server-sorted")
        XCTAssertNil(SQLConsoleView.columnsWords(shown: 3, of: 3))
    }

    func testTheHeaderSaysTheServerSorts() async throws {
        let console = try await makeConsole()
        let first = try await run("SELECT * FROM orders ORDER BY total DESC LIMIT 3", on: console)
        let (table, grid) = try grid(console, first)
        XCTAssertNil(table.tableColumns[1].sortDescriptorPrototype)
        XCTAssertNotNil(table.indicatorImage(in: table.tableColumns[1]))
        XCTAssertNil(table.indicatorImage(in: table.tableColumns[0]))
        XCTAssertTrue(table.tableColumns[1].headerToolTip?.contains("by the server") == true)
        XCTAssertEqual(grid.headerMenu(1).items.first?.title, "Sort Ascending on the Server")
    }

    // MARK: Keys

    func testTheBrowsingKeys() {
        func key(_ code: UInt16, _ characters: String, _ held: NSEvent.ModifierFlags = []) -> GridKey? { GridKey(keyCode: code, modifiers: held, characters: characters) }
        XCTAssertEqual(key(44, "/"), .filter)
        XCTAssertEqual(key(26, "/", .shift), .filter, "a keyboard whose / is shifted")
        XCTAssertEqual(key(1, "s"), .sort)
        XCTAssertEqual(key(24, "="), .only)
        XCTAssertEqual(key(18, "!", .shift), .exclude)
        XCTAssertEqual(key(13, "W", .shift), .fitAll)
        XCTAssertEqual(key(49, " "), .record)
        XCTAssertEqual(key(123, "\u{F702}", [.function, .numericPad]), .left)
        XCTAssertNil(key(8, "c", .command), "⌘C copies")
        XCTAssertNil(key(49, " ", .control))
    }

    func testTheKeysOnARow() async throws {
        let console = try await makeConsole()
        let first = try await run(top, on: console)
        let (table, grid) = try grid(console, first)
        XCTAssertTrue(grid.perform(.only))
        XCTAssertNotNil(console.browse.said, "no cell picked: said")
        table.selectRowIndexes([0], byExtendingSelection: false)
        grid.perform(.right)
        grid.perform(.right)
        XCTAssertEqual(grid.keyColumn, 1)
        grid.perform(.hide)
        XCTAssertEqual(grid.visible, [0, 2, 3])
        XCTAssertEqual(grid.keyColumn, 2, "the next column is the current one")
        grid.perform(.filter)
        XCTAssertTrue(console.showsBar(first))
        XCTAssertEqual(console.browse.focus, .filter)
        grid.perform(.record)
        XCTAssertTrue(console.browse.inspecting)
        grid.perform(.close)
        XCTAssertFalse(console.browse.inspecting)
        XCTAssertFalse(grid.perform(.close), "nothing to close: Esc goes on")
    }

    func testTheBarsCompletion() {
        let columns = ["id", "total", "order", "paid_total"]
        func offered(_ text: String) -> [String]? { TableBrowse.completion(before: text, columns: columns, dialect: .postgres)?.columns }
        XCTAssertEqual(offered("id = 1 AND to"), ["total", "paid_total"])
        XCTAssertNil(offered("note = 'to"), "in a string")
        XCTAssertNil(offered("total"), "written whole: ↩ runs it")
        XCTAssertEqual(offered("order"), ["order"], "a keyword still wants its quotes")
        XCTAssertNil(offered("total "))
    }
}
