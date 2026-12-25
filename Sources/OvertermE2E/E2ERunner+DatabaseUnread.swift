#if E2E
import AppKit
import SQLite3

/// A part of the Database panel's tree that couldn't be read: another
/// program holds the SQLite file locked, the row says so in SQLite's words,
/// and Retry — ↩ or its button — clears it once the lock is gone.
extension E2ERunner {
    func databaseUnreadChecks() async {
        let file = scratch.appendingPathComponent("locked.sqlite")
        try? FileManager.default.removeItem(at: file)
        var other: OpaquePointer?
        sqlite3_open(file.path, &other)
        defer { sqlite3_close(other) }
        sqlite3_exec(other, "CREATE TABLE invoices (id INTEGER PRIMARY KEY, total REAL);", nil, nil, nil)

        let model = DatabaseModel.shared
        var connection = DatabaseConnection(name: "Ledger", kind: .sqlite)
        connection.filePath = file.path
        do {
            try model.store.save(connection)
        } catch {
            return check("the Ledger connection is saved", false, "\(error)")
        }
        defer { try? model.delete(connection) }
        app.showDatabase(nil)
        app.focusColumn(.sidebar)
        let session = model.session(connection)
        let key = connection.id.uuidString
        let schemaKey = "\(key)/main"
        model.expanded.insert(key)
        await session.open()
        sqlite3_exec(other, "BEGIN EXCLUSIVE;", nil, nil, nil)
        model.keyRow = schemaKey
        _ = databaseSidebarKey(124, "\u{F703}")
        func unread() -> DatabaseTreeRow? { model.unreadRow(.tables("main"), of: connection) }
        // SQLite waits five seconds for the lock before it gives up.
        guard await eventually(20, { unread() != nil }), let row = unread(), case .unread(let words) = row.role else {
            return check("a schema that couldn't be read has a row for it", false, "\(session.gaps) \(session.tables)")
        }
        check("a schema that couldn't be read says why, in the server's words", words.text == "Not read: database is locked", words.text)
        check("and is not taken for an empty one", session.tables["main"] == nil && session.failed("main"))
        _ = databaseSidebarKey(124, "\u{F703}")
        check("→ steps onto the row", model.keyRow == row.key, model.keyRow ?? "none")
        var titles: [String] = []
        app.sidebarMenuRecorder = {
            titles = $0
            return true
        }
        _ = databaseSidebarKey(46, "m")
        app.sidebarMenuRecorder = nil
        check("m opens its menu", titles == ["Retry", "Copy Error"], "\(titles)")
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            check(
                "the panel draws it, with Retry",
                await eventually(5) {
                    Self.accessibilityElementTexts(sidebar).contains(words.text) && Self.accessibilityPress("databaseRetry", in: sidebar, press: false)
                }, Self.accessibilityElementTexts(sidebar).suffix(30).joined(separator: " / "))
            Self.accessibilityTree(false)
        }
        await capture("unread")
        let split = app.split.splitView
        let width = app.sidebarItem?.viewController.view.frame.width ?? 260
        split.setPosition(app.sidebarItem?.minimumThickness ?? 180, ofDividerAt: 0)
        Settings.shared.set("appearance.theme", .string("Claude Light"))
        await pause(1)
        await capture("unread-narrow-light")
        Settings.shared.set("appearance.theme", nil)
        split.setPosition(width, ofDividerAt: 0)

        sqlite3_exec(other, "COMMIT;", nil, nil, nil)
        _ = databaseSidebarKey(36, "\r")
        check(
            "↩ retries: the tables are listed and the row goes",
            await eventually(10) { unread() == nil && model.keyRows().contains { $0.key == "\(schemaKey)/invoices" } }, "\(session.gaps)")
        check("…the keyboard on the schema", await eventually(3) { model.keyRow == schemaKey }, model.keyRow ?? "none")

        // The same by its button.
        sqlite3_exec(other, "BEGIN EXCLUSIVE;", nil, nil, nil)
        await session.reloadCatalog()
        check("Refresh on a locked file says it again", unread() != nil, "\(session.gaps)")
        sqlite3_exec(other, "COMMIT;", nil, nil, nil)
        if let sidebar = app.sidebarItem?.viewController.view {
            Self.accessibilityTree(true)
            let pressed = await eventually(5) { Self.accessibilityPress("databaseRetry", in: sidebar) }
            check("Retry's button clears it", await eventually(10) { pressed && unread() == nil && session.tables["main"]?.count == 1 }, "\(session.gaps)")
            Self.accessibilityTree(false)
        }
    }
}
#endif
