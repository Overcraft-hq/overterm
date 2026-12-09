#if E2E
import AppKit

/// The file tree by keyboard (EDIT-U1): a click gives it the keyboard,
/// Space types a row's path in, F2 renames and ⌘⌫ asks before the Trash —
/// the window asked as the sidebar's key view asks it, never the system's
/// input; the rows said to VoiceOver; nothing taken while the terminal has
/// the keyboard.
extension E2ERunner {
    func fileTreeKeyChecks(repo: URL, terminal: TerminalView, keys: NSView) async {
        app.sidebarPanel.panel = .files
        app.focusSelectedTerminal()
        check(
            "with the terminal focused, the tree's key view hasn't the keyboard",
            app.window?.firstResponder === terminal && app.window?.firstResponder !== keys && app.focusedColumn == .terminal)

        guard let readme = app.tree.visibleRows.first(where: { $0.entry.name == "README.md" }) else {
            return check("README.md in the tree", false, "\(app.tree.visibleRows.map(\.entry.name))")
        }
        // A click picks it and gives the tree the keyboard.
        app.tree.clicked(readme)
        check("a clicked row takes the keyboard to the tree", app.focusedColumn == .sidebar && app.tree.selection == readme.id)

        // The rows say what they are.
        if let root = window.contentView {
            Self.accessibilityTree(true)
            let labels = await eventually(3) {
                Self.accessibilityElements(under: root).contains { $0.label == "README.md" }
            }
            check(
                "a row says its name, a folder whether it is open", labels && Self.accessibilityElements(under: root).contains { $0.label == "src, folder, expanded" },
                "\(Self.accessibilityElements(under: root).compactMap(\.label).filter { $0.contains("README") || $0.contains("src") }), "
                    + "the tree's rows \(app.tree.rows.map { "\($0.entry.name)\($0.isExpanded ? " (open)" : "")" })")
            Self.accessibilityTree(false)
        }

        // Space: its path typed into the terminal, not run.
        check("Space is the tree's", app.fileTreeKey(.insertPath))
        check(
            "and types the row's path into the terminal",
            await eventually(5) { (terminal.visibleText ?? "").contains("README.md") }, String((terminal.visibleText ?? "").suffix(80)).debugDescription)
        terminal.pressControlC()

        // F2: Rename…, asked for a name.
        app.focusColumn(.sidebar)
        app.tree.selection = readme.id
        app.fileTreeKey(.rename)
        check("F2 asks for a new name", await eventually(3) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet {
            window.endSheet(sheet, returnCode: .alertSecondButtonReturn)
            _ = await eventually(2) { self.window.attachedSheet == nil }
        }

        // ⌘⌫: Move to Trash…, asked; Cancel leaves it.
        app.focusColumn(.sidebar)
        app.tree.selection = readme.id
        app.fileTreeKey(.trash)
        check("⌘⌫ asks before the Trash", await eventually(3) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet {
            window.endSheet(sheet, returnCode: .alertSecondButtonReturn)
            _ = await eventually(2) { self.window.attachedSheet == nil }
        }
        check(
            "and Cancel leaves the file where it was", FileManager.default.fileExists(atPath: repo.appendingPathComponent("README.md").path))

        // Nothing picked: a beep, nothing done.
        app.tree.selection = nil
        check("with nothing picked a key does nothing", app.fileTreeKey(.trash) && window.attachedSheet == nil)
        app.focusSelectedTerminal()
    }
}
#endif
