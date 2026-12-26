import AppKit
import SwiftUI

extension EditorBuffer {
    /// A `.sql` file: the console under it (connection, results).
    package var sqlConsole: SQLConsole? {
        get { consolePart as? SQLConsole }
        set { consolePart = newValue }
    }
}

extension SQLConsole: EditorConsole {
    package func unsavedEdits() -> Int { unsavedEdits(in: nil) }

    package func closeQuestion() -> String? { openTransactionNote() }

    package var goesToDefinitions: Bool { connection.flatMap { SQLParameters.dialect($0.kind) } != nil }

    package static func askDiscardRowEdits(_ edits: Int, on window: NSWindow) async -> Bool {
        await EditorViewController.askDiscardRowEdits(edits, on: window)
    }
}

/// The SQL console's part in the editor, set once (`OvertermFeatures`).
package enum DatabaseEditor {
    package static func install() {
        EditorViewController.hooksStorage.attach.append { editor, buffer in editor.attachConsole(buffer) }
        EditorViewController.hooksStorage.show.append { editor, buffer in editor.showConsole(buffer) }
        // The console of a connection of this run only: no session keeps it.
        EditorViewController.hooksStorage.ephemeral.append { _, buffer in DatabaseModel.isRunConsole(buffer.url) }
        // A CSV's, a TSV's or a JSON Lines file's rows in the editor (EDIT-N4): the results' grid, read only.
        EditorViewController.hooksStorage.fileTable.append { editor, table, name in
            AnyView(ResultGrid(result: QueryResult(table), theme: editor.chrome, table: name))
        }
        // ⌘↩ in a console runs, as DataGrip's does.
        EditorViewController.hooksStorage.command.append { editor, id, buffer in
            id == "editor.insertLineBelow" && buffer.sqlConsole?.connection != nil ? editor.runConsoleStatement() : nil
        }
        // The console's bindable commands (DB-U1): Run All, the result tabs, the grid.
        EditorViewController.hooksStorage.command.append { editor, id, buffer in
            guard id.hasPrefix("database.") else { return nil }
            guard let console = buffer.sqlConsole else { return false }
            switch id {
            case "database.runAll":
                guard console.connection != nil, !console.isRunning else { return false }
                editor.runConsoleAll()
                return true
            case "database.nextResult": return console.selectResult(by: 1)
            case "database.previousResult": return console.selectResult(by: -1)
            case "database.focusResults": return editor.focusConsoleResults()
            case "database.goToError": return editor.goToConsoleError()
            case "database.filterRows", "database.columns", "database.record":
                guard console.current?.result?.hasRows == true else { return false }
                if id == "database.filterRows" { console.openFilter() } else if id == "database.columns" { console.browse.listingColumns = true } else { console.toggleRecord() }
                return true
            default: return nil
            }
        }
        // F12 on a table's name: its structure in the panel.
        EditorViewController.hooksStorage.definition.append { editor, buffer, index in editor.goToConsoleTable(buffer, at: index) }
        EditorViewController.hooksStorage.typed.append { editor, buffer, text in
            guard buffer.sqlConsole?.session?.isOpen == true else { return false }
            if text.count == 1, text == "." || text.unicodeScalars.allSatisfy({ EditorViewController.isWordUnit(unichar(min($0.value, 0xFFFF))) }),
                editor.updateSQLCompletion()
            {
                return true
            }
            editor.dismissCompletion()
            return true
        }
        EditorViewController.hooksStorage.refilter.append { editor, state in
            guard state.isSQL else { return false }
            if !editor.updateSQLCompletion() { editor.dismissCompletion() }
            return true
        }
    }
}
