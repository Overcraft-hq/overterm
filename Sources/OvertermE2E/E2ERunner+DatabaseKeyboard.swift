#if E2E
import AppKit
import SQLite3

/// The keyboard's reach in a console, on a SQLite file: a failed statement
/// marked where it failed and gone to, F12 on a table's name to its
/// structure in the panel, ⌘K to a table's rows and to a new console.
extension E2ERunner {
    func databaseKeyboardChecks() async {
        let model = DatabaseModel.shared
        func made(_ name: String, _ sql: String) -> DatabaseConnection {
            let file = scratch.appendingPathComponent("\(name).sqlite")
            try? FileManager.default.removeItem(at: file)
            var db: OpaquePointer?
            sqlite3_open(file.path, &db)
            sqlite3_exec(db, sql, nil, nil, nil)
            sqlite3_close(db)
            var connection = DatabaseConnection(name: name, kind: .sqlite)
            connection.filePath = file.path
            try? model.store.save(connection)
            return connection
        }
        let reach = made(
            "Reach",
            """
            CREATE TABLE customers (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
            CREATE TABLE reach_orders (id INTEGER PRIMARY KEY, customer_id INTEGER REFERENCES customers (id), total REAL);
            CREATE INDEX orders_by_customer ON reach_orders (customer_id);
            INSERT INTO customers VALUES (1, 'ada@example.com'), (2, 'grace@example.com');
            INSERT INTO reach_orders VALUES (1, 1, 12.5), (2, 2, 30), (3, 1, 7);
            """)
        let closed = made("Never opened", "CREATE TABLE secrets_of_nobody (id INTEGER);")
        app.runInDatabaseConsole(reach, "SELECT count(*) FROM customers;")
        guard let editor = app.editor else { return check("the editor", false) }
        check("a console answers", await eventually(5) { editor.active?.sqlConsole?.connection?.id == reach.id && editor.active?.sqlConsole?.current?.result != nil })
        guard let console = editor.active?.sqlConsole, let buffer = editor.active else { return }
        func text() -> NSString { editor.textView.string as NSString }
        func write(_ sql: String) {
            editor.textView.setSelectedRange(NSRange(location: 0, length: text().length))
            editor.textView.insertText(sql, replacementRange: editor.textView.selectedRange())
        }
        func caret(_ word: String, _ offset: Int = 1) { editor.textView.setSelectedRange(NSRange(location: text().range(of: word).location + offset, length: 0)) }
        func marked() -> [String] { buffer.diagnostics.map { text().substring(with: $0.range) } }

        // An error at its place.
        write("SELECT 'şğ👍' AS note;\n\nSELECT o.id, nope\nFROM reach_orders o\nWHERE o.total > :least;\n\nSELECT * FROM customers;\n")
        let asks = console.askParameters
        console.askParameters = { _, _ in ["least": "a long 'value'"] }
        caret("nope", -9)
        editor.runConsoleStatement()
        check("a failed statement is marked where it failed", await eventually(5) { marked() == ["nope"] }, "\(marked()) \(console.current?.error ?? "no error")")
        check("the mark says the server's words", buffer.diagnostics.first?.message.contains("no such column: nope") == true)
        await databasePicture("keys-error")
        await keyboardLight("keys-error")
        caret("SELECT 'ş", 0)
        editor.perform("database.goToError")
        check("Go to the Statement's Error takes the caret there", editor.textView.selectedRange().location == text().range(of: "nope").location)
        check(
            "the keyboard in the text", window.firstResponder === editor.textView,
            "\(window.firstResponder.map { String(describing: type(of: $0)) } ?? "nobody"), key \(window.isKeyWindow)")
        // As the command shows it, where the run's window isn't key.
        editor.showHover(at: editor.textView.selectedRange().location, fromKeyboard: true, inKeyWindowOnly: false)
        check("the server's words over it", await eventually(3) { editor.hover?.isShown == true })
        check("which leave it there", window.firstResponder === editor.textView, "key \(window.isKeyWindow)")
        // Opened all the way.
        await pause(0.8)
        await databasePopoverPicture("keys-error-hover")
        editor.closeHover()
        caret("customers")
        editor.goToConsoleError(of: console.current?.id)
        check("and so does the result's button", editor.textView.selectedRange().location == text().range(of: "nope").location)
        editor.closeHover()
        // Another statement edited: the mark stays on its word; its own edited: gone.
        editor.textView.insertText("-- first\n", replacementRange: NSRange(location: 0, length: 0))
        check("text written before moves the mark with its word", await eventually(2) { marked() == ["nope"] }, "\(marked())")
        caret("nope", 4)
        editor.textView.insertText("s", replacementRange: editor.textView.selectedRange())
        check("the statement edited, it is gone", await eventually(2) { marked().isEmpty }, "\(marked())")
        editor.perform("database.goToError")
        check("and the command says there is none", editor.hover?.isShown == true)
        editor.closeHover()
        await pause(0.2)
        let nopes = text().range(of: "nopes")
        editor.textView.insertText("total", replacementRange: nopes)
        editor.runConsoleStatement()
        check("put right, it runs unmarked", await eventually(5) { console.current?.error == nil && console.current?.result != nil && marked().isEmpty }, console.current?.error ?? "-")
        console.askParameters = asks

        // F12.
        let panelKey = "\(reach.id.uuidString)/main/reach_orders"
        app.sidebarPanel.panel = .files
        model.expanded = []
        caret("o.id", 0)
        editor.perform("editor.goToDefinition")
        check("F12 on an alias opens its table in the panel", await eventually(5) { app.sidebarPanel.panel == .database && model.keyRow == panelKey }, model.keyRow ?? "-")
        check(
            "its columns and structure under it",
            await eventually(5) { model.expanded.contains(panelKey) && model.sessions[reach.id]?.columns["main"]?.contains { $0.table == "reach_orders" } == true })
        await pause(0.4)
        await databasePicture("keys-structure")
        await keyboardLight("keys-structure")
        editor.focus()
        model.keyRow = nil
        check("⌘-click goes there too", editor.codeTextView(editor.textView, commandClickAt: text().range(of: "customers").location + 2))
        check("to the table pressed", await eventually(5) { model.keyRow == "\(reach.id.uuidString)/main/customers" }, model.keyRow ?? "-")
        editor.focus()
        write("SELECT * FROM nowhere_at_all;\n")
        caret("nowhere")
        model.keyRow = nil
        editor.perform("editor.goToDefinition")
        check("an unknown one says so", await eventually(5) { editor.hover?.isShown == true } && model.keyRow == nil)
        // Opened all the way.
        await pause(0.8)
        await databasePopoverPicture("keys-unknown")
        editor.closeHover()

        // A narrow window.
        let frame = window.frame
        write("SELECT id,\n  nope\nFROM customers;\n")
        caret("nope")
        window.setContentSize(NSSize(width: 760, height: 620))
        editor.runConsoleStatement()
        await eventually(5) { marked() == ["nope"] }
        await pause(0.8)
        await databasePicture("keys-narrow")
        window.setFrame(frame, display: true)
        await pause(0.4)

        // ⌘K: the tables read, and a console on each connection.
        let runs = console.runs.count
        app.openPalette(countingTip: false)
        await pause(0.4)
        app.palette.query = "Go to Table"
        guard let row = app.palette.results.first(where: { $0.id == "db.goToTable" }) else { return check("⌘K has Go to Table…", false) }
        check("⌘K has Go to Table… once", app.palette.results.filter { $0.title.hasPrefix("Go to Table") }.count == 1 && row.unavailable == nil)
        _ = app.choosePaletteItem(row, run: true)
        app.palette.query = "reach orders"
        check("typed words match table and connection", app.palette.results.first?.title == "reach_orders", "\(app.palette.results.map(\.title))")
        check("told apart by schema and connection", app.palette.results.first?.subtitle?.hasPrefix("main · Reach") == true, app.palette.results.first?.subtitle ?? "-")
        await databasePicture("keys-tables")
        await keyboardLight("keys-tables")
        app.palette.query = "secrets_of_nobody"
        check("a connection never opened isn't asked", app.palette.results.isEmpty && model.sessions[closed.id]?.isOpen != true)
        app.palette.query = "reach_orders"
        if let table = app.palette.results.first { _ = app.choosePaletteItem(table, run: true) }
        check("a table picked shows its rows", await eventually(5) { console.runs.count > runs && console.current?.result?.rows.count == 3 }, console.current?.sql ?? "-")
        app.goToDatabaseTable(nil)
        check("the command opens ⌘K on the tables", app.paletteView?.isHidden == false && app.palette.choosing?.id == "db.goToTable")
        app.palette.query = "customers reach"
        if let table = app.palette.results.first { _ = app.choosePaletteItem(table, run: false) }
        check("its other key opens the structure", await eventually(5) { model.keyRow == "\(reach.id.uuidString)/main/customers" }, model.keyRow ?? "-")

        app.openPalette(countingTip: false)
        await pause(0.4)
        app.palette.query = "New Console never"
        let found = app.palette.results.first { $0.id.hasPrefix("db.") }
        check("⌘K has a console on each connection", found?.title == "New Console: Never opened", found?.title ?? "-")
        check("its row has no address", found.map { !"\($0.title) \($0.subtitle ?? "")".contains(".sqlite") } == true)
        check("and opened none to say so", model.sessions[closed.id]?.isOpen != true)
        await databasePicture("keys-consoles")
        if let found { _ = app.choosePaletteItem(found, run: true) }
        check("picked, it opens there", await eventually(5) { editor.active?.sqlConsole?.connection?.id == closed.id })
    }

    private func keyboardLight(_ name: String) async {
        Settings.shared.set("appearance.theme", .string("Catppuccin Latte"))
        await eventually(3) { self.app.theme?.isDark == false }
        await databasePicture(name + "-light")
        Settings.shared.set("appearance.theme", nil)
        await eventually(3) { self.app.theme?.isDark == true }
    }
}
#endif
