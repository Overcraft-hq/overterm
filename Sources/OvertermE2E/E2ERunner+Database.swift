#if E2E
import AppKit
import SQLite3

/// The database client, on a SQLite file — no server needed.
extension E2ERunner {
    package func databaseScenario() async {
        // With nothing saved yet: what the panel finds by itself.
        await databaseFoundChecks()
        let file = scratch.appendingPathComponent("shop.sqlite")
        try? FileManager.default.removeItem(at: file)
        var db: OpaquePointer?
        sqlite3_open(file.path, &db)
        sqlite3_exec(
            db, "CREATE TABLE orders (id INTEGER PRIMARY KEY, total REAL, note TEXT); INSERT INTO orders VALUES (1, 9.5, 'first'), (2, 20, NULL), (3, 7, 'third');",
            nil, nil, nil)
        sqlite3_close(db)

        let model = DatabaseModel.shared
        var connection = DatabaseConnection(name: "Shop", kind: .sqlite)
        connection.filePath = file.path
        do {
            try model.store.save(connection, password: "never-written")
        } catch {
            return check("a connection is saved", false, "\(error)")
        }
        let saved = (try? String(contentsOf: model.store.file, encoding: .utf8)) ?? ""
        check("a connection is saved in Overterm's folder", saved.contains("Shop") && model.store.file.path.contains(AppEnvironment.supportDirectory.path))
        check("and its secret is not", !saved.contains("never-written"))

        app.showDatabase(nil)
        check("View ▸ Database opens the panel", app.sidebarPanel.panel == .database && app.sidebarItem?.isCollapsed == false)
        let session = model.session(connection)
        await session.open()
        check("the connection opens", session.state == .open, "\(session.state)")
        await session.loadTables("main")
        check("its tables are listed", session.tables["main"]?.map(\.name) == ["orders"])
        await session.loadColumns("main")
        check("with their columns", session.columns(of: "orders", in: "main").map(\.name) == ["id", "total", "note"])

        // Select Top 100, from the panel: written in the console and run there.
        app.runInDatabaseConsole(connection, "SELECT * FROM orders LIMIT 100;")
        guard let editor = app.editor else { return check("the editor", false) }
        check("the connection's console opens", await eventually(5) { editor.active?.sqlConsole?.connection?.id == connection.id })
        guard let console = editor.active?.sqlConsole else { return }
        check("and runs the query", await eventually(5) { console.current?.result?.rows.count == 3 }, "\(String(describing: console.current))")
        check("its rows, NULL kept", console.current?.result?.rows[1] == ["2", "20.0", nil], "\(console.current?.result?.rows ?? [])")
        check("the console makes room for them", await eventually(3) { editor.consoleHeight.constant > 100 }, "\(editor.consoleHeight.constant)")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(0.8)
            app.captureWindow(to: png)
        }

        // ⌘↩: the statement at the caret.
        editor.replaceText(of: editor.active!, with: "SELECT count(*) AS n FROM orders;\n\nSELECT note FROM orders WHERE id = 3;\n")
        editor.textView.setSelectedRange(NSRange(location: 40, length: 0))
        // The first run over: one asked while it runs is ignored.
        _ = await eventually(5) { !console.isRunning }
        _ = editor.runConsoleStatement()
        check("⌘↩ runs the statement at the caret", await eventually(5) { console.current?.result?.rows == [["third"]] }, "\(String(describing: console.current?.result))")

        // Completion from the catalog: tables after FROM, an alias's columns.
        editor.replaceText(of: editor.active!, with: "SELECT * FROM ord")
        editor.textView.setSelectedRange(NSRange(location: 17, length: 0))
        _ = editor.updateSQLCompletion()
        let tables = editor.completion.map { state in state.shown.map { state.candidates[$0].label } } ?? []
        check("FROM completes the schema's tables", tables.first == "orders", "\(tables)")
        editor.acceptCompletion(at: 0)
        check("and accepting writes the name", editor.textView.string == "SELECT * FROM orders", editor.textView.string)
        editor.replaceText(of: editor.active!, with: "SELECT o.to FROM orders o")
        editor.textView.setSelectedRange(NSRange(location: 11, length: 0))
        _ = editor.updateSQLCompletion()
        let columns = editor.completion.map { state in state.shown.map { state.candidates[$0].label } } ?? []
        check("an alias completes its table's columns", columns == ["total"], "\(columns)")
        editor.dismissCompletion()

        // A statement that destroys is asked about, the rows it takes
        // counted first (DB-N8); refused, it isn't sent. The editor's own
        // answer is a sheet nobody presses here: the console's is the scenario's.
        console.confirm = { _, _ in false }
        var counted: [WriteConfirmation] = []
        console.confirmWrite = { question in
            counted.append(question)
            return false
        }
        // ⌘↩'s result comes before the console is done: a run asked meanwhile is ignored.
        _ = await eventually(5) { !console.isRunning }
        console.run(["DELETE FROM orders"])
        check(
            "a DELETE is asked with the rows it takes",
            await eventually(10) { !console.isRunning } && counted.count == 1
                && counted.last?.detail.hasPrefix("This deletes 3 rows of orders on “Shop”") == true, counted.last?.detail ?? "none")
        console.run(["SELECT count(*) FROM orders"])
        check("a refused DELETE without WHERE isn't sent", await eventually(5) { console.current?.result?.rows == [["3"]] })

        // History: what ran on this connection, back into the console.
        let ran = model.history.filter { $0.connection == connection.id }.map(\.sql)
        check("what was run is in the connection's history", ran.contains("SELECT count(*) FROM orders"), "\(ran)")
        editor.replaceText(of: editor.active!, with: "SELECT 1;")
        editor.textView.setSelectedRange(NSRange(location: 3, length: 0))
        editor.insertIntoConsole("SELECT note FROM orders")
        check(
            "a query from the history goes in after the caret's statement",
            editor.textView.string == "SELECT 1;\n\nSELECT note FROM orders;\n", editor.textView.string.debugDescription)

        // Read-only: refused before it is sent.
        var reader = connection
        reader.id = UUID()
        reader.name = "Shop (read-only)"
        reader.readOnly = true
        try? model.store.save(reader)
        console.use(reader)
        console.confirm = { _, _ in true }
        // One thing at a time: a result shows a moment before its run ends.
        _ = await eventually(10) { !console.isRunning }
        console.run(["INSERT INTO orders VALUES (4, 1, 'x')"])
        check(
            "a read-only connection refuses a write", await eventually(5) { console.current?.error?.contains("only reads") == true },
            console.current?.error ?? "-")

        // A11Y-U5: the connection's dot in the panel says its state to
        // VoiceOver, and keeps saying it as a shape, with Differentiate
        // Without Colour.
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            func said() -> [String] { Self.accessibilityElementTexts(sidebar) }
            func labelled() -> Bool {
                let words = said()
                guard let name = words.firstIndex(of: "Shop") else { return false }
                return words[name...].prefix(3).contains("Connected")
            }
            check("the connection's dot is labelled with its state", await eventually(5) { labelled() }, said().prefix(30).joined(separator: " / "))
            StatusShapes.shared.override = true
            check(
                "and still is as a shape, with Differentiate Without Colour",
                await eventually(5) { StatusShapes.shared.differentiate && labelled() }, said().prefix(30).joined(separator: " / "))
            StatusShapes.shared.override = nil
            Self.accessibilityTree(false)
        } else {
            check("the sidebar", false)
        }

        await databaseProductionChecks(connection, console: console, editor: editor)
        await databaseStopChecks(console)
        await databaseLostChecks(connection, console: console)
        await databaseTreeKeyChecks(connection)
        await databaseUnreadChecks()
        await databaseSavedQueryChecks(connection, editor: editor)
        await databaseFilterChecks(connection)
        await databaseHistoryChecks(connection)
        await databaseGapChecks(connection, console: console, editor: editor)
        await databaseSchemaChangeChecks(connection)
        await databaseBrowseChecks()
        await databaseKeyboardChecks()
        await duckdbChecks()
        await kafkaRESTChecks()
        await kafkaChecks()
    }
}
#endif
