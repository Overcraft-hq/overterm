import AppKit
import UniformTypeIdentifiers

/// A pane's whole output in the editor, read only, or saved to a file
/// (TERM-N5): Edit ▸ Open Output in Editor and Save Output As…, and the
/// pane's menu. A pod's or a pinned tab's output scrubbed as ⌘L's
/// selection is (`askSelection`), every pane's token shapes masked
/// (`paneTextLeaving`); a pane that printed Terraform's secrets
/// refused, said in its header.
extension TerminalWindowController {
    @objc package func openPaneOutput(_ sender: Any?) {
        guard let pane = store.selected?.terminal else { return }
        openOutputInEditor(of: pane)
    }

    @objc package func savePaneOutput(_ sender: Any?) {
        guard let pane = store.selected?.terminal else { return }
        saveOutput(of: pane)
    }

    /// What goes out of `pane`, or why nothing does.
    package func paneOutput(of pane: TerminalView) -> PaneOutputExport.Decision {
        guard let tab = tab(containing: pane) else { return .refused("No pane") }
        return PaneOutputExport.decide(text: pane.scrollbackText, terraformSensitive: terraformSensitive(pane)) { text in
            paneTextLeaving(text, of: pane, in: tab)
        }
    }

    /// The output's file name: the pane's title and now.
    package func paneOutputName(of pane: TerminalView) -> String {
        PaneOutputExport.fileName(title: pane.title ?? tab(containing: pane)?.title ?? "", at: Date())
    }

    /// The output in the editor, in a read-only tab of its own.
    @discardableResult
    package func openOutputInEditor(of pane: TerminalView) -> EditorBuffer? {
        switch paneOutput(of: pane) {
        case .refused(let why):
            blocks(of: pane).say(why, done: false)
            return nil
        case .text(let text):
            guard let editor, let editorItem else { return nil }
            let buffer = editor.openReadOnly(text, name: paneOutputName(of: pane))
            if editorItem.isCollapsed { Motion.shared.setCollapsed(editorItem, false) }
            if Settings.shared.editorOpenZoomed { setEditorZoomed(true) }
            editor.focus()
            return buffer
        }
    }

    /// Save Output As…: the save panel, then the file.
    package func saveOutput(of pane: TerminalView) {
        guard let window else { return }
        if case .refused(let why) = paneOutput(of: pane) { return blocks(of: pane).say(why, done: false) }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = paneOutputName(of: pane)
        panel.allowedContentTypes = [.plainText]
        panel.canCreateDirectories = true
        panel.beginSheetModal(for: window) { [weak self, weak pane] response in
            guard response == .OK, let url = panel.url, let self, let pane else { return }
            MainActor.assumeIsolated { self.writeOutput(of: pane, to: url) }
        }
    }

    /// The output written to `url`, read again as the panel closes; said in the header.
    @discardableResult
    package func writeOutput(of pane: TerminalView, to url: URL) -> Bool {
        switch paneOutput(of: pane) {
        case .refused(let why):
            blocks(of: pane).say(why, done: false)
            return false
        case .text(let text):
            do {
                try text.write(to: url, atomically: true, encoding: .utf8)
                let lines = text.components(separatedBy: "\n").count - 1
                blocks(of: pane).say("Saved \(lines) lines to \(url.lastPathComponent)", done: true)
                return true
            } catch {
                blocks(of: pane).say("Not saved: \(error.localizedDescription)", done: false)
                return false
            }
        }
    }
}
