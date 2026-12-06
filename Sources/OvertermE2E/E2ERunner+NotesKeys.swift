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

    /// NOTE-U12: Find… in the reading view — the menu's own action sent
    /// to the page's web view, as the responder chain does, and a word
    /// typed into its bar as AppKit hands it on.
    func readerFindChecks(_ reader: NoteReaderView) async {
        let item = NSMenuItem(title: "Find…", action: #selector(NSResponder.performTextFinderAction(_:)), keyEquivalent: "")
        item.tag = NSTextFinder.Action.showFindInterface.rawValue
        reader.webView.performTextFinderAction(item)
        guard let bar = reader.findBar else { return check("Find… in the reading view shows its find bar", false) }
        check("Find… in the reading view shows its find bar", !bar.isHidden)
        bar.field.stringValue = "footnote"
        bar.field.delegate?.controlTextDidChange?(Notification(name: NSControl.textDidChangeNotification, object: bar.field))
        check("the page finds a word in it", await eventually(3) { reader.findFound == true }, "\(String(describing: reader.findFound))")
        bar.field.stringValue = "zzqx-nowhere"
        bar.field.delegate?.controlTextDidChange?(Notification(name: NSControl.textDidChangeNotification, object: bar.field))
        check("and says when it doesn't", await eventually(3) { reader.findFound == false }, "\(String(describing: reader.findFound))")
        _ = bar.field.delegate?.control?(bar.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        check("Esc closes the bar", bar.isHidden && reader.findFound == nil)
    }

    /// NOTE-U9: the graph's filter — typed into its field as AppKit hands
    /// it on, Return through the field's own command.
    func notesGraphFilterChecks() async {
        guard let pane = app.diffItem?.viewController.view else { return check("the right-hand pane is there", false) }
        _ = await eventually(3) {
            Self.find(NSTextField.self, in: pane, where: { $0.placeholderAttributedString?.string == NotesGraphView.filterPlaceholder }) != nil
        }
        guard let field = Self.find(NSTextField.self, in: pane, where: { $0.placeholderAttributedString?.string == NotesGraphView.filterPlaceholder })
        else { return check("the graph has a filter", false) }
        field.stringValue = "Sta"
        field.delegate?.controlTextDidChange?(Notification(name: NSControl.textDidChangeNotification, object: field))
        Self.accessibilityTree(true)
        check(
            "the graph's filter says what it found",
            await eventually(3) { Self.accessibilityElement("notesGraphFound", in: pane)?.text.contains("1 found") == true },
            Self.accessibilityElement("notesGraphFound", in: pane)?.text ?? "not shown")
        check(
            "the folders' colours are said",
            Self.accessibilityElement("notesGraphLegend", in: pane)?.text.contains("Projects") == true,
            Self.accessibilityElement("notesGraphLegend", in: pane)?.text ?? "not shown")
        check(
            "each note is its own element to VoiceOver",
            Self.accessibilityElementTexts(pane).contains { $0.hasPrefix("Plan, in Projects") }, "\(Self.accessibilityElementTexts(pane).prefix(20))")
        Self.accessibilityTree(false)
        _ = field.delegate?.control?(field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertNewline(_:)))
        check(
            "Return opens the note it found",
            await eventually(3) { self.app.editor?.active?.url?.lastPathComponent == "Start.md" }, app.editor?.active?.url?.lastPathComponent ?? "none")
        _ = field.delegate?.control?(field, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        check("Esc clears it", await eventually(2) { field.stringValue.isEmpty }, field.stringValue)
    }
}
#endif
