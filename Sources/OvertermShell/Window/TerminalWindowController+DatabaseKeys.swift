import AppKit

/// The Database panel by keyboard (DB-U1): ↑↓ (k j) walk the rows, → (l)
/// opens a connection, schema, table or folder and steps into it, ← (h)
/// closes it or goes up, ↩ does what a click on the row does, `m` (⇧F10)
/// opens the right click's own menu (docs/vocabulary.md, rule 16).
extension TerminalWindowController {
    @discardableResult
    package func databasePanelKey(_ key: SidebarKey) -> Bool {
        let model = DatabaseModel.shared
        switch key {
        case .down: model.moveKey(by: 1)
        case .up: model.moveKey(by: -1)
        case .right: model.expandKey()
        case .left: model.collapseKey()
        case .open:
            guard let row = model.keyedRow else {
                NSSound.beep()
                return true
            }
            openDatabaseRow(row)
        case .menu:
            guard let row = model.keyedRow else { return sidebarRowMenu(nil) }
            let entries = DatabaseRowMenus.entries(row, model: model, actions: databaseActions)
            guard !entries.isEmpty else { return sidebarRowMenu(nil) }
            if let recorder = sidebarMenuRecorder { return recorder(RowMenuEntry.titles(entries)) }
            // The model is the app's: its anchor may be another window's row.
            if let anchor = model.keyAnchor.view, anchor.window === window {
                RowMenuEntry.menu(entries).popUp(positioning: nil, at: NSPoint(x: 24, y: anchor.bounds.maxY), in: anchor)
            } else {
                return sidebarRowMenu(entries)
            }
        case .escape, .toggle, .commitMessage:
            return false
        }
        return true
    }

    /// ↩ on a row: its click — a folder opened or closed, a saved query
    /// into its console, a file in the right slot, a part that couldn't be
    /// read asked for again, a database found its form. A column has none.
    package func openDatabaseRow(_ row: DatabaseTreeRow) {
        let model = DatabaseModel.shared
        switch row.role {
        case .connection, .saved, .schema, .table, .folder:
            model.setOpen(row, !model.isOpen(row.key))
        case .savedQuery(let query):
            insertInDatabaseConsole(row.connection, query.text)
        case .column:
            NSSound.beep()
        case .unread:
            model.retry(row)
        case .found(let found):
            openFoundDatabase(found)
        case .object(let bucket, let object, _):
            openStorageObject(model.storage(row.connection), bucket, object)
        }
    }
}
