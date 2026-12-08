import AppKit

/// The clipboard history's hooks into the windows (docs/architecture.md,
/// Clipboard history): which pane a pick pastes into, and where Settings
/// opens.
extension TerminalWindowController {
    /// Set once at launch (the app delegate's); the history starts only
    /// when Settings ▸ Clipboard turns it on.
    package static func wireClipboardHistory(_ history: ClipboardHistory = .shared) {
        let panel = ClipboardPanelController(history: history)
        history.panel = { panel }
        history.focusedTerminal = { clipboardFocusedTerminal() }
        history.openSettings = {
            let front = NSApp.orderedWindows.compactMap { $0.windowController as? TerminalWindowController }.first
            front?.showWindow(nil)
            front?.openSettings(.clipboard, focus: "clipboard.hotkey")
        }
        history.start()
    }

    /// Edit ▸ Clipboard History (and the Command Palette's row): the panel,
    /// from inside the app; while the history is off, Settings ▸ Clipboard,
    /// where it is turned on.
    @objc package func showClipboardHistory(_ sender: Any?) {
        let history = ClipboardHistory.shared
        guard history.active, let panel = history.panel() else { return openSettings(.clipboard, focus: "clipboard.history") }
        panel.show()
    }

    /// The terminal pane with the keyboard in Overterm's key window: where
    /// a pick goes, through the pane's own paste, when Overterm is in front.
    private static func clipboardFocusedTerminal() -> TerminalView? {
        guard let window = NSApp.keyWindow, let controller = window.windowController as? TerminalWindowController,
            let responder = window.firstResponder as? NSView, let tab = controller.store.selected
        else { return nil }
        for pane in tab.terminals where responder === pane || responder.isDescendant(of: pane) { return pane }
        return nil
    }
}
