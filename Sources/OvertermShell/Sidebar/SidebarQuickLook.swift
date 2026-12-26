import AppKit
import QuickLookUI

/// Quick Look on the row a sidebar list stands on (EDIT-U1): the system's
/// one panel, which the sidebar's key view hands to this while it has the
/// keyboard. The arrows go on moving the list under it, Space and Esc put
/// it away.
@MainActor
package final class SidebarQuickLook: NSObject {
    private weak var window: TerminalWindowController?
    /// A row's menu asked for this one, whatever row the keyboard stands on.
    private var asked: URL?

    package init(window: TerminalWindowController) {
        self.window = window
        super.init()
    }

    /// What the panel shows: the row asked for, else the one stood on — nil
    /// for a file that went, or a link to nothing.
    package var item: URL? {
        guard let url = asked ?? standing, FileManager.default.fileExists(atPath: url.path) else { return nil }
        return url
    }

    private var standing: URL? {
        guard let window else { return nil }
        switch window.sidebarPanel.panel {
        case .files: return window.tree.selectedRow?.entry.url
        case .notes: return window.panelNotes.keyItem?.url
        default: return nil
        }
    }

    /// The panel, if it is up and this window's.
    package var isShown: Bool {
        QLPreviewPanel.sharedPreviewPanelExists() && QLPreviewPanel.shared().isVisible && QLPreviewPanel.shared().dataSource === self
    }

    package func show(_ url: URL, from window: TerminalWindowController) {
        asked = url
        guard item != nil, window.focusColumn(.sidebar) else {
            asked = nil
            return NSSound.beep()
        }
        if isShown { QLPreviewPanel.shared().reloadData() } else { open() }
    }

    package func toggle(from window: TerminalWindowController) {
        if isShown { return close() }
        asked = nil
        guard item != nil else { return NSSound.beep() }
        open()
    }

    package func close() {
        guard isShown else { return }
        QLPreviewPanel.shared().orderOut(nil)
    }

    private func open() {
        guard let panel = QLPreviewPanel.shared() else { return }
        panel.updateController()
        // The panel asks the key window's responders; with Overterm behind
        // another app there is none, and this list asked for it all the same.
        if panel.dataSource !== self { begin() }
        panel.makeKeyAndOrderFront(nil)
        panel.reloadData()
    }

    func begin() {
        guard let panel = QLPreviewPanel.shared() else { return }
        panel.dataSource = self
        panel.delegate = self
    }

    func end() {
        asked = nil
        guard let panel = QLPreviewPanel.shared(), panel.dataSource === self else { return }
        panel.dataSource = nil
        panel.delegate = nil
    }

    /// A key pressed in the panel: the list's arrows move it, and what it
    /// shows with it; Space closes. The rest is the panel's own.
    package func key(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.isDisjoint(with: [.command, .control, .option]) else { return false }
        if event.keyCode == 49 {
            close()
            return true
        }
        switch SidebarKey(event) {
        case .up, .down, .left, .right:
            asked = nil
            guard window?.sidebarKey(event) == true else { return false }
            QLPreviewPanel.shared().reloadData()
            return true
        default: return false
        }
    }
}

extension SidebarQuickLook: @preconcurrency QLPreviewPanelDataSource, @preconcurrency QLPreviewPanelDelegate {
    package func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int { item == nil ? 0 : 1 }

    package func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> (any QLPreviewItem)! { item as NSURL? }

    package func previewPanel(_ panel: QLPreviewPanel!, handle event: NSEvent!) -> Bool {
        guard let event, event.type == .keyDown else { return false }
        return key(event)
    }
}

extension TerminalWindowController {
    /// Quick Look from a row's menu.
    package func showQuickLook(_ url: URL) { quickLook.show(url, from: self) }
}
