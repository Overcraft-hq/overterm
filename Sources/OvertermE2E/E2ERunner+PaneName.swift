#if E2E
import AppKit

/// Rename Pane and Split Best Fit, in the `splits` scenario: the header says
/// the name, the session keeps it, and a split goes along the longer side.
extension E2ERunner {
    func paneNameChecks() async {
        app.newTab(in: scratch)
        guard let tab = app.store.selected, let host = app.host(of: tab) else { return check("a tab to name a pane in", false) }
        let first = tab.terminal
        // A header's words are read through the accessibility tree.
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        _ = await eventually(10) { first.shellReported }
        let size = host.bounds.size
        app.splitPaneBestFit(nil)
        guard await eventually(5, { tab.terminals.count == 2 }) else { return check("Split Best Fit: a second pane", false) }
        let second = tab.terminals[1]
        check(
            "Split Best Fit: along the longer side",
            await eventually(3) { size.width >= size.height ? first.frame.maxX <= second.frame.minX : first.frame.maxY <= second.frame.minY },
            "\(size) \(first.frame) \(second.frame)")

        guard let model = app.showPaneRename(for: first) else { return check("Rename Pane opens", false) }
        check("Rename Pane: under its header", await eventually(3) { model.popover.isShown })
        await photo("rename-pane", of: model.popover.contentViewController?.view)
        model.draft = "  server "
        model.commit()
        func said(_ pane: TerminalView) -> String { host.header(of: pane).flatMap { Self.accessibilityElement("pane.program", in: $0) }?.text ?? "" }
        check("its header says the name", await eventually(3) { said(first).contains("server") }, said(first))
        check("the other's doesn't", !said(second).isEmpty && !said(second).contains("server"), said(second))
        check("the popover is gone, the keyboard back in the pane", await eventually(3) { !model.popover.isShown && self.window.firstResponder === first })
        check("the session keeps it", app.sessionState.tabs.contains { $0.paneNames == ["server", nil] })
        await photo("named-pane")
        app.setName("", of: first)
        check("an empty name: what runs again", await eventually(3) { !said(first).isEmpty && !said(first).contains("server") }, said(first))
        app.removePane(second, from: tab)
    }
}
#endif
