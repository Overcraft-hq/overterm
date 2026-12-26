#if E2E
import AppKit
import SQLite3

/// A table browsed from its console's result, on a SQLite file with more
/// rows than a page: the filter bar, the header's sort on the server,
/// Filter by This Value, columns hidden, the row as a record.
extension E2ERunner {
    /// A key as the grid gets it from the window.
    private func gridKey(_ grid: GridTableView, _ code: UInt16, _ characters: String, _ held: NSEvent.ModifierFlags = []) {
        guard
            let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: held, timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: characters,
                charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
        else { return check("a key event", false) }
        grid.keyDown(with: event)
    }

    /// The text field under the keyboard, as its field editor.
    private var typing: NSTextView? { window.firstResponder as? NSTextView }

    func databaseBrowseChecks() async {
        let file = scratch.appendingPathComponent("browse.sqlite")
        try? FileManager.default.removeItem(at: file)
        var db: OpaquePointer?
        sqlite3_open(file.path, &db)
        sqlite3_exec(
            db,
            """
            CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT NOT NULL, total REAL, status TEXT, note TEXT, address TEXT, created_at TEXT);
            WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 1200)
            INSERT INTO orders SELECT x, 'customer ' || (x % 40), x * 1.25, CASE x % 4 WHEN 0 THEN 'paid' WHEN 1 THEN 'open' WHEN 2 THEN 'refunded' END,
              CASE WHEN x % 7 = 0 THEN '{"gift":true,"wrap":"red","message":"Many happy returns"}' END, x || ' Long Street, Springfield', '2026-01-01 10:00:00' FROM c;
            """, nil, nil, nil)
        sqlite3_close(db)
        let model = DatabaseModel.shared
        var connection = DatabaseConnection(name: "Browse", kind: .sqlite)
        connection.filePath = file.path
        try? model.store.save(connection)
        app.runInDatabaseConsole(connection, "SELECT * FROM orders LIMIT 100;")
        guard let editor = app.editor else { return check("the editor", false) }
        check("a table's first page shows", await eventually(5) { editor.active?.sqlConsole?.current?.result?.rows.count == 100 })
        guard let console = editor.active?.sqlConsole, let run = console.current else { return }
        await eventually(3) { EditorViewController.grid(in: editor.view)?.numberOfRows == 100 }
        guard let grid = EditorViewController.grid(in: editor.view), let coordinator = grid.coordinator else { return check("its grid", false) }
        check("no bar until asked for", !console.showsBar(run))
        func rows() -> [[String?]] { console.current?.result?.rows ?? [] }
        func text() -> String { editor.textView.string }
        let original = text()

        // The header sorts on the server: the greatest total was on no first page.
        guard let total = grid.tableColumns.first(where: { $0.title == "total" }) else { return check("the total column", false) }
        coordinator.tableView(grid, didClick: total)
        check("a header click writes ORDER BY", await eventually(5) { text().contains(#"ORDER BY "total" LIMIT 100"#) }, text())
        coordinator.tableView(grid, didClick: total)
        check("a second sorts descending, past the first page", await eventually(5) { rows().first?.first == "1200" }, "\(rows().first ?? [])")
        check("the header says the server sorts", await eventually(3) { total.headerToolTip?.contains("descending by the server") == true }, total.headerToolTip ?? "-")

        // The bar: /, a condition, ↩.
        window.makeFirstResponder(grid)
        gridKey(grid, 44, "/")
        check("/ opens the bar, the keyboard in it", await eventually(3) { self.typing?.delegate is NSTextField && console.showsBar(run) })
        await pause(0.2)
        typing?.insertText("status = 'paid' AND tot", replacementRange: NSRange(location: NSNotFound, length: 0))
        await databasePicture("browse-completion")
        typing?.doCommand(by: #selector(NSResponder.insertTab(_:)))
        check("a column is completed", typing?.string == "status = 'paid' AND total", typing?.string ?? "-")
        await databaseUndoStep()
        typing?.insertText(" < 1000", replacementRange: NSRange(location: NSNotFound, length: 0))
        typing?.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        check("↩ filters on the server", await eventually(5) { rows().first?.first == "796" && rows().allSatisfy { $0[3] == "paid" } }, "\(rows().first ?? [])")
        check(
            "and the console has the statement", text().contains(#"SELECT * FROM orders WHERE status = 'paid' AND total < 1000 ORDER BY "total" DESC LIMIT 100;"#), text())
        await databasePicture("browse-filter")
        // One undo step each: the sort's isn't the filter's.
        await databaseUndoStep()
        let level = editor.active?.undo.groupingLevel ?? -1
        editor.undo()
        check("Undo takes back the filter alone", !text().contains("WHERE") && text().contains("DESC"), "\(level): \(text())")
        editor.redo()
        await databaseBrowseLight("browse-filter")

        await databaseUndoStep()
        // Refused, then the server's error: the rows stay.
        let before = rows()
        await console.filter(run.id, by: "1 = 1; DROP TABLE orders")
        check("a second statement is never sent", console.browse.bars[run.id]?.error == BrowseRefusal.semicolon.message && rows() == before)
        await console.filter(run.id, by: "nope = 1")
        check("the server's error shows at the bar, the rows kept", console.browse.bars[run.id]?.error?.contains("nope") == true && rows() == before)
        await databasePicture("browse-error")
        await console.filter(run.id, by: "")
        check("cleared, the filter is gone from the statement", !text().contains("WHERE"), text())

        // Undo gives the statements back.
        await databaseUndoStep()
        editor.undo()
        check("Undo gives the old statement back", await eventually(2) { text().contains("WHERE status = 'paid'") }, text())
        editor.redo()
        check("and Redo the new one", await eventually(2) { !text().contains("WHERE") }, text())
        check("the rest of the file is as it was", text().components(separatedBy: "\n").count == original.components(separatedBy: "\n").count, text())

        // From a cell, by keys.
        window.makeFirstResponder(grid)
        coordinator.pick(row: 1, column: coordinator.columns.firstIndex(of: "status"))
        await pause(0.2)
        let value = rows()[1][3]
        gridKey(grid, 24, "=")
        check("= filters by the cell's value", await eventually(5) { rows().allSatisfy { $0[3] == value } && text().contains(#"WHERE "status""#) }, text())
        coordinator.pick(row: 0, column: coordinator.columns.firstIndex(of: "note"))
        gridKey(grid, 24, "=")
        check("NULL is asked as IS NULL", await eventually(5) { text().contains(#"AND "note" IS NULL"#) && rows().allSatisfy { $0[4] == nil } }, text())
        await console.filter(run.id, by: "")

        // Columns.
        window.makeFirstResponder(grid)
        coordinator.pick(row: 0, column: coordinator.columns.firstIndex(of: "address"))
        gridKey(grid, 4, "h")
        check("h hides the column", await eventually(3) { grid.tableColumns.first { $0.title == "address" }?.isHidden == true })
        let copied = NSPasteboard.general.pasteboardItems?.compactMap { $0.string(forType: .string) }
        coordinator.copy(.csv)
        let header = NSPasteboard.general.string(forType: .string)?.split(whereSeparator: \.isNewline).first.map(String.init)
        check("a copy has the columns shown", header == "id,customer,total,status,note,created_at", header ?? "-")
        NSPasteboard.general.clearContents()
        if let copied = copied?.first { NSPasteboard.general.setString(copied, forType: .string) }
        gridKey(grid, 8, "c")
        await pause(0.6)
        check("c lists the columns", console.browse.listingColumns)
        await databasePopoverPicture("browse-columns")
        console.browse.listingColumns = false
        await pause(0.4)

        // The record.
        window.makeFirstResponder(grid)
        coordinator.pick(row: 0, column: coordinator.columns.firstIndex(of: "note"))
        await console.filter(run.id, by: "note IS NOT NULL")
        gridKey(grid, 49, " ")
        check("Space shows the row as a record", await eventually(3) { console.browse.inspecting })
        gridKey(grid, 48, "\t")
        check("⇥ goes into it", await eventually(3) { self.typing?.delegate is NSTextField })
        check(
            "the record's row is in view, marked",
            await eventually(3) {
                let note = grid.tableColumns.firstIndex { $0.title == "note" } ?? 0
                return grid.rows(in: grid.visibleRect).contains(0) && grid.rowView(atRow: 0, makeIfNecessary: false)?.isSelected == true
                    && (grid.view(atColumn: note, row: 0, makeIfNecessary: false) as? GridCell)?.isCurrent == true
            }, "\(grid.rows(in: grid.visibleRect)) \(grid.selectedRowIndexes.map { $0 })")
        await databasePicture("browse-record")
        await databaseBrowseLight("browse-record")
        typing?.insertText("tot", replacementRange: NSRange(location: NSNotFound, length: 0))
        typing?.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        check(
            "a field found by name, ↩ goes to its column",
            await eventually(3) { self.window.firstResponder === grid && coordinator.keyColumn == coordinator.columns.firstIndex(of: "total") })

        // A narrow pane.
        let frame = window.frame
        window.setContentSize(NSSize(width: 760, height: 620))
        await pause(0.8)
        await databasePicture("browse-narrow")
        window.setFrame(frame, display: true)
        await pause(0.4)
        gridKey(grid, 53, "\u{1B}")
        check("Esc closes the record", !console.browse.inspecting)

        // Edits not saved are asked about.
        if let rows = console.current.flatMap(console.editor(for:)), await eventually(5, { rows.editable != nil }) {
            rows.set(row: 0, column: 4, to: .text("mine"))
            var asked = 0
            console.confirmDiscard = { _ in
                asked += 1
                return false
            }
            let sql = console.current?.sql
            coordinator.tableView(grid, didClick: total)
            check("a sort over unsaved edits asks, and Cancel runs nothing", await eventually(3) { asked == 1 } && console.current?.sql == sql)
            rows.discard()
        } else {
            check("the rows are editable", false)
        }

        // A result of no one table: sorted here, said so, no bar.
        console.run(["SELECT status, max(id) AS n FROM orders GROUP BY status"])
        check("a grouped result runs", await eventually(5) { console.current?.result?.rows.count == 4 })
        await pause(0.3)
        if let grouped = console.current, let grid = EditorViewController.grid(in: editor.view), let coordinator = grid.coordinator {
            check("it has no bar", console.browsed(grouped) == nil)
            coordinator.sort(1, .descending)
            let statement = console.current?.sql
            await databasePicture("browse-local-sort")
            let maxima = coordinator.order.compactMap { coordinator.source[$0][1] }
            check("its rows sort here, the statement as it was", console.current?.sql == statement && maxima == ["1200", "1199", "1198", "1197"], "\(maxima)")
            window.makeFirstResponder(grid)
            gridKey(grid, 44, "/")
            check("/ says why there is none", console.browse.said != nil)
        }
    }

    private func databaseBrowseLight(_ name: String) async {
        Settings.shared.set("appearance.theme", .string("Catppuccin Latte"))
        await eventually(3) { self.app.theme?.isDark == false }
        await databasePicture(name + "-light")
        Settings.shared.set("appearance.theme", nil)
        await eventually(3) { self.app.theme?.isDark == true }
    }

    /// An event through the app's queue, as every press is: it ends the undo manager's group.
    private func databaseUndoStep() async {
        if let event = NSEvent.otherEvent(
            with: .applicationDefined, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0)
        {
            NSApp.postEvent(event, atStart: false)
        }
        await pause(0.2)
    }

    /// The popover's own window, where pictures are asked for.
    private func databasePopoverPicture(_ name: String) async {
        guard let folder = ProcessInfo.processInfo.environment["OVERTERM_E2E_READ_DIR"], !folder.isEmpty else { return }
        guard let shown = window.childWindows?.first(where: { $0.isVisible && $0.frame.width > 200 }) else { return check("the popover's window", false) }
        app.captureWindow(to: (folder as NSString).appendingPathComponent("docker-db-\(name).png"), window: shown)
    }
}
#endif
