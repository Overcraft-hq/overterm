#if E2E
import AppKit

/// The database client's UX items (issue-tracker#89): checks the
/// `database` and `databaseOps` scenarios run on their SQLite files.
extension E2ERunner {
    /// A key as the sidebar's key view hands it on.
    func databaseSidebarKey(_ code: UInt16, _ characters: String) -> Bool {
        guard
            let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
                characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
        else { return false }
        return app.sidebarKey(event)
    }

    /// DB-U1: the panel's tree by keyboard — ↑↓ walk, → opens and steps
    /// in, ← closes and goes up, `m` opens the right click's menu.
    func databaseTreeKeyChecks(_ connection: DatabaseConnection) async {
        let model = DatabaseModel.shared
        app.showDatabase(nil)
        app.focusColumn(.sidebar)
        check("the Database panel takes the keyboard", app.focusedColumn == .sidebar)
        let key = connection.id.uuidString
        model.keyRow = nil
        _ = databaseSidebarKey(125, "\u{F701}")
        check("↓ picks the first row", model.keyRow != nil && model.keyRow == model.keyRows().first?.key, model.keyRow ?? "none")
        model.keyRow = key
        model.expanded.remove(key)
        _ = databaseSidebarKey(124, "\u{F703}")
        check("→ opens the connection", await eventually(5) { model.expanded.contains(key) && model.session(connection).isOpen })
        let schemaKey = "\(key)/main"
        model.expanded.remove(schemaKey)
        model.expanded.remove("\(key)/main/orders")
        model.keyRow = schemaKey
        _ = databaseSidebarKey(124, "\u{F703}")
        check("→ on a schema reads its tables", await eventually(5) { model.keyRows().contains { $0.key == "\(key)/main/orders" } }, "\(model.keyRows().map(\.key))")
        _ = databaseSidebarKey(124, "\u{F703}")
        check("…and → again steps into it", model.keyRow == "\(key)/main/orders", model.keyRow ?? "none")
        var titles: [String] = []
        app.sidebarMenuRecorder = {
            titles = $0
            return true
        }
        _ = databaseSidebarKey(46, "m")
        app.sidebarMenuRecorder = nil
        check("m opens the table's menu, the right click's list", titles.first == "Select Top 100", "\(titles)")
        _ = databaseSidebarKey(123, "\u{F702}")
        check("← on a closed table goes up to its schema", model.keyRow == schemaKey, model.keyRow ?? "none")
        _ = databaseSidebarKey(123, "\u{F702}")
        check("← on the open schema closes it", !model.expanded.contains(schemaKey))
        _ = databaseSidebarKey(53, "\u{1B}")
        check("Esc gives the keyboard back to the terminal", app.focusedColumn == .terminal)
    }

    /// DB-U3: Stop stops the statement on the server — SQLite's interrupt —
    /// and the tab says so.
    func databaseStopChecks(_ console: SQLConsole) async {
        console.run(["WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 2000000000) SELECT count(*) FROM c;"])
        check("a long statement runs", await eventually(5) { console.isRunning && console.session?.isRunning == true })
        await pause(0.3)
        let stoppedRun = console.current?.id
        console.stop()
        check(
            "Stop says it stopped on the server", await eventually(5) { console.runs.first { $0.id == stoppedRun }?.error == "Stopped on the server." },
            console.runs.first { $0.id == stoppedRun }?.error ?? "-")
        check("and the server is free again", await eventually(5) { console.session?.isRunning == false })
    }

    /// DB-U7: a connection closed under its session — a read is asked once
    /// more on a new one; a write is not, the tab and the row say it was
    /// lost, and Reconnect opens it again.
    func databaseLostChecks(_ connection: DatabaseConnection, console: SQLConsole) async {
        console.use(connection)
        guard let session = console.session else { return check("the console's session", false) }
        await session.open()
        await session.closeDriverUnderneath()
        console.run(["SELECT count(*) FROM orders"])
        check(
            "a read on a lost connection is asked again on a new one", await eventually(5) { !console.isRunning && console.current?.result?.rows == [["3"]] },
            console.current?.error ?? "-")
        await session.closeDriverUnderneath()
        let confirm = console.confirm
        console.confirm = { _, _ in true }
        // The write sent at once: counted first (DB-N8), its count is a
        // read, asked again on a new connection before the person answers.
        Settings.shared.set("database.countBeforeWrite", .bool(false))
        defer { Settings.shared.set("database.countBeforeWrite", nil) }
        console.run(["UPDATE orders SET note = note WHERE id = 1"])
        check(
            "a write is never sent again: the tab says the connection was lost",
            await eventually(5) { console.current?.error?.hasPrefix(DatabaseSession.lostPrefix) == true }, console.current?.error ?? "-")
        console.confirm = confirm
        check("the session is lost, not open", session.lost && !session.isOpen)
        check("its dot says so", DatabaseStatusDot.status(session.state)?.word == "Connection lost")
        await session.reconnect()
        check("Reconnect opens it again", session.isOpen && !session.lost, "\(session.state)")
    }

    /// DB-U10: a saved query's click — and ↩ on its row — puts it in the
    /// console at the caret, not run; ⌘K lists it.
    func databaseSavedQueryChecks(_ connection: DatabaseConnection, editor: EditorViewController) async {
        let model = DatabaseModel.shared
        let query = model.save("UX notes", text: "SELECT note FROM orders WHERE id = 1", on: connection.id)
        defer { model.remove(query) }
        let ran = model.history.count
        app.insertInDatabaseConsole(connection, query.text)
        check(
            "a saved query goes into its console, not run",
            await eventually(5) { editor.textView.string.contains(query.text) } && model.history.count == ran, editor.textView.string)
        check("…and the editor has the keyboard", await eventually(3) { editor.view.window?.firstResponder === editor.textView })
        let items = app.databasePaletteItems().map(\.title)
        check("⌘K lists it", items.contains("Saved Query: UX notes — \(connection.name)"), "\(items)")
        model.expanded.insert(connection.id.uuidString)
        model.expanded.insert("\(connection.id.uuidString)/saved")
        model.keyRow = DatabaseModel.savedQueryKey(query)
        app.showDatabase(nil)
        app.focusColumn(.sidebar)
        let before = editor.textView.string.components(separatedBy: query.text).count
        _ = databaseSidebarKey(36, "\r")
        check(
            "↩ on its row does the same", await eventually(5) { editor.textView.string.components(separatedBy: query.text).count > before },
            editor.textView.string)
    }

    /// DB-U11: the filter finds a column already read and opens the tree
    /// down to it; nothing matching shows nothing.
    func databaseFilterChecks(_ connection: DatabaseConnection) async {
        let model = DatabaseModel.shared
        let session = model.session(connection)
        await session.open()
        await session.loadTables("main")
        await session.loadColumns("main")
        let key = connection.id.uuidString
        model.collapse(key)
        model.filter = "note"
        let column = "\(key)/main/orders#note"
        check("a column already read is found, the tree opened to it", model.keyRows().contains { $0.key == column }, "\(model.keyRows().map(\.key))")
        model.filter = "nothing-is-called-this"
        check("nothing matching: no rows", model.keyRows().isEmpty, "\(model.keyRows().map(\.key))")
        model.filter = ""
        check("cleared: every connection again", model.keyRows().filter { $0.parent == nil }.count == model.store.connections.count)
    }

    /// DB-U9: an agent's statement is kept as an agent's, and the history
    /// is searched a connection at a time.
    func databaseHistoryChecks(_ connection: DatabaseConnection) async {
        let model = DatabaseModel.shared
        _ = try? await DatabaseMCP.call("db_query", ["connection": connection.name, "sql": "SELECT total FROM orders WHERE id = 2"], model: model)
        let agents = model.history(for: connection.id, matching: "total id = 2")
        check("an agent's statement is kept as an agent's", agents.first?.agent != nil, "\(agents.map { $0.agent ?? "you" })")
        check("…and the person's as theirs", model.history(for: connection.id).contains { $0.agent == nil })
        check("a search narrows to every word", model.history(for: connection.id, matching: "orders zzz-none").isEmpty)
    }

    /// DB-U1: the grid's keys and the console's bindable commands, on an
    /// editable result.
    func databaseGridKeyChecks(editor: EditorViewController, console: SQLConsole, rows: ResultEditor) async {
        check(
            "Focus Results gives the grid the keyboard",
            await eventually(3) { editor.perform("database.focusResults") && editor.view.window?.firstResponder is GridTableView })
        // The tab picked is drawn on the next update: until then the grid is
        // the last run's, a read that edits nothing. Its own grid waited for.
        var found: GridTableView?
        let editable = await eventually(3) {
            guard let grid = EditorViewController.grid(in: editor.view), let coordinator = grid.coordinator else { return false }
            coordinator.pick(row: 1, column: 2)
            found = grid
            return coordinator.editColumn(row: 1) == 2
        }
        guard let grid = found, let coordinator = grid.coordinator else { return check("the grid", false) }
        check("↩ and F2 edit the column last clicked", editable, "\(String(describing: coordinator.editColumn(row: 1)))")
        if let delete = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: editor.view.window?.windowNumber ?? 0, context: nil,
            characters: "\u{7F}", charactersIgnoringModifiers: "\u{7F}", isARepeat: false, keyCode: 51)
        {
            grid.keyDown(with: delete)
        }
        check("⌫ marks the selected row deleted", rows.edits.deleted.contains(1), "\(rows.edits)")
        // DB-U12: said to VoiceOver, not only tinted.
        check(
            "a deleted row's cells say so beyond their tint",
            await eventually(3) { (grid.view(atColumn: 0, row: 1, makeIfNecessary: true) as? GridCell)?.textField?.accessibilityLabel() == "Deleted on Save" })
        var asked = false
        let confirm = console.confirmWrite
        console.confirmWrite = { _ in
            asked = true
            return false
        }
        check("⌘S saves them, asked first", coordinator.perform(.save))
        check("…the question is Save's own", await eventually(3) { asked })
        console.confirmWrite = confirm
        rows.discard()
        let before = console.current?.id
        check("Next Result Tab moves to the next tab", editor.perform("database.nextResult") && console.current?.id != before)
        check("Previous Result Tab goes back", editor.perform("database.previousResult") && console.current?.id == before)
    }
}
#endif
