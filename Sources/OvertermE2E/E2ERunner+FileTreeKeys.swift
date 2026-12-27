#if E2E
import AppKit
import QuickLookUI

/// The file tree by keyboard (EDIT-U1): a click gives it the keyboard,
/// Space is Quick Look, ⌥↩ types a row's path in, F2 renames and ⌘⌫ asks before the Trash —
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
            let labels = await eventually(10) {
                let said = Set(Self.accessibilityElements(under: root).compactMap(\.label))
                return said.contains("README.md") && said.contains("src, folder, expanded")
            }
            check(
                "a row says its name, a folder whether it is open", labels,
                "\(Self.accessibilityElements(under: root).compactMap(\.label).filter { $0.contains("README") || $0.contains("src") }), "
                    + "the tree's rows \(app.tree.rows.map { "\($0.entry.name)\($0.isExpanded ? " (open)" : "")" })")
            Self.accessibilityTree(false)
        }

        // Focus the File Tree: Files shown, a row to stand on, the keyboard — from a closed sidebar too.
        app.sidebarPanel.panel = .git
        app.tree.selection = nil
        app.focusSelectedTerminal()
        if app.sidebarItem?.isCollapsed == false { app.toggleFileTree(nil) }
        _ = await eventually(3) { self.app.sidebarItem?.isCollapsed == true }
        app.focusFileTree(nil)
        check(
            "Focus the File Tree opens Files, on a row, with the keyboard",
            await eventually(3) { self.app.focusedColumn == .sidebar } && app.sidebarPanel.panel == .files && app.tree.selectedRow != nil,
            "\(app.focusedColumn) \(app.sidebarPanel.panel) \(app.tree.selection?.lastPathComponent ?? "none")")

        // Space: Quick Look on the row stood on, following the arrows, and away again.
        func treeKey(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = []) -> NSEvent? {
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
                characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
        }
        app.tree.selection = readme.id
        if let space = treeKey(49, " ") { check("Space is the tree's", app.sidebarKey(space)) }
        let previewed = await eventually(5) { self.app.quickLook.isShown && QLPreviewPanel.shared().currentPreviewItem?.previewItemURL?.lastPathComponent == "README.md" }
        check(
            "Space shows the file in Quick Look", previewed,
            "shown \(app.quickLook.isShown), item \(app.quickLook.item?.lastPathComponent ?? "none"), panel \(QLPreviewPanel.sharedPreviewPanelExists() ? "\(QLPreviewPanel.shared().isVisible) \(String(describing: QLPreviewPanel.shared().currentPreviewItem?.previewItemURL))" : "none")"
        )
        if previewed, let up = treeKey(126, "\u{F700}"), let space = treeKey(49, " ") {
            check("↑ in the panel moves the tree", app.quickLook.key(up) && app.tree.selectedRow?.entry.name != "README.md")
            let now = app.tree.selectedRow?.entry.name
            check(
                "and the panel follows it",
                await eventually(3) { QLPreviewPanel.shared().currentPreviewItem?.previewItemURL?.lastPathComponent == now }, now ?? "none")
            let taken = app.quickLook.key(space)
            // It fades out.
            check("Space in the panel puts it away", await eventually(5) { !self.app.quickLook.isShown } && taken)
        }
        check("nothing was typed for it", !(terminal.visibleText ?? "").contains("README.md"))
        app.focusColumn(.sidebar)
        app.tree.selection = readme.id

        // ⌥↩: its path typed into the terminal, not run.
        if let insert = treeKey(36, "\r", .option) { check("⌥↩ is the tree's", app.sidebarKey(insert)) }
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
