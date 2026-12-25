import AppKit

/// A pane read by VoiceOver (A11Y-G1): its text scrubbed where ⌘L's
/// selection is — a pinned tab's, a pod's, a pane that printed Terraform's
/// secrets (`askSelection`) — and named by its tab.
extension TerminalWindowController {
    package static func installPaneAccessibility() {
        TerminalView.accessibilityText = { pane, text in
            guard let controller = pane.window?.windowController as? TerminalWindowController, let tab = controller.tab(containing: pane) else {
                return nil
            }
            return controller.askSelection(text, of: pane, in: tab).text
        }
        TerminalView.accessibilityTitle = { pane in
            guard let controller = pane.window?.windowController as? TerminalWindowController, let tab = controller.tab(containing: pane) else {
                return nil
            }
            let title = pane.givenName ?? tab.title
            return tab.isSplit ? "\(title), pane \((tab.terminals.firstIndex { $0 === pane } ?? 0) + 1) of \(tab.terminals.count)" : title
        }
    }
}
