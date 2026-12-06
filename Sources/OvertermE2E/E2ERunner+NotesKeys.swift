#if E2E
import AppKit

/// NOTE-U3: the Notes tree by keyboard — the keys handed to the window's
/// own sidebar handler and the filter's field commands to its delegate,
/// never the system's input.
extension E2ERunner {
    func notesKeyboardChecks(notes: NotesModel, plan: URL) async {
        func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = []) -> Bool {
            guard
                let event = NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
                    characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
            else { return false }
            return app.sidebarKey(event)
        }
        notes.collapseAll()
        notes.keyRow = nil
        app.focusColumn(.sidebar)
        check("the Notes panel takes the keyboard", app.focusedColumn == .sidebar)
        _ = key(125, "\u{F701}")
        check("↓ stands on the first row", notes.keyItem?.name == "Projects", notes.keyItem?.name ?? "none")
        _ = key(124, "\u{F703}")
        check("→ opens the folder", notes.panelRows.map(\.item.name) == ["Projects", "Plan", "Welcome"], "\(notes.panelRows.map(\.item.name))")
        _ = key(124, "\u{F703}")
        check("→ again steps into it", notes.keyItem?.name == "Plan", notes.keyItem?.name ?? "none")
        _ = key(123, "\u{F702}")
        check("← steps out to its folder", notes.keyItem?.name == "Projects", notes.keyItem?.name ?? "none")
        _ = key(38, "j")
        // m: the row's menu, the right click's own list (rule 16).
        var menu: [String]?
        app.sidebarMenuRecorder = {
            menu = $0
            return true
        }
        _ = key(46, "m")
        app.sidebarMenuRecorder = nil
        check(
            "m opens a note's menu — its right click's",
            menu?.first == "New Note" && menu?.contains("Copy Link") == true && menu?.last == "Move to Trash…", "\(menu ?? [])")
        _ = key(36, "\r")
        check(
            "↩ opens the note in the editor",
            await eventually(3) { self.app.editor?.active?.url?.standardizedFileURL == plan.standardizedFileURL },
            app.editor?.active?.url?.path ?? "none")

        // The filter: ↓ walks the rows, ↩ opens the first match, Esc clears.
        guard
            let sidebar = app.sidebarItem?.viewController.view,
            let field = Self.find(NSTextField.self, in: sidebar, where: { $0.placeholderAttributedString?.string == NotesPanelView.filterPlaceholder })
        else { return check("the filter is a field", false) }
        func command(_ selector: Selector) {
            _ = field.delegate?.control?(field, textView: NSTextView(), doCommandBy: selector)
        }
        app.openNote(notes.vault.root.appendingPathComponent("Welcome.md"))
        _ = await eventually(3) { self.app.editor?.active?.url?.lastPathComponent == "Welcome.md" }
        notes.keyRow = nil
        notes.query = "pla"
        command(#selector(NSResponder.insertNewline(_:)))
        check(
            "↩ in the filter opens the first note it names",
            await eventually(3) { self.app.editor?.active?.url?.standardizedFileURL == plan.standardizedFileURL },
            app.editor?.active?.url?.path ?? "none")
        notes.keyRow = nil
        command(#selector(NSResponder.moveDown(_:)))
        check("↓ in the filter stands on a row", notes.keyItem?.name == "Projects", notes.keyItem?.name ?? "none")
        command(#selector(NSResponder.cancelOperation(_:)))
        check("Esc clears the filter", notes.query.isEmpty && notes.keyRow == nil, notes.query)
        app.focusSelectedTerminal()
    }
}
#endif
