import AppKit

/// ⌘F's Tabs (TERM-N4): which tab, and which of its panes, printed it.
extension TerminalWindowController {
    /// Every pane of the window but `searched` (its own row is the
    /// Terminal one), in the strip's order — hidden islands' too. A pane
    /// that printed Terraform's secrets is counted, its lines never shown.
    package func spotlightPaneSources(besides searched: TerminalView) -> [PaneTextSearch.Source] {
        var sources: [PaneTextSearch.Source] = []
        for tab in store.tabs {
            let panes = tab.terminals
            for (index, pane) in panes.enumerated() where pane !== searched {
                guard let text = pane.scrollbackText, !text.isEmpty else { continue }
                sources.append(
                    PaneTextSearch.Source(
                        tabID: tab.id, paneIndex: index, tabTitle: tab.title, paneCount: panes.count, text: text,
                        hidesText: terraformSensitive(pane)))
            }
        }
        return sources
    }

    /// A match's tab brought into the strip and selected, the pane focused
    /// and the search started there with its bar.
    @discardableResult
    package func showSearchMatch(_ match: PaneMatch, needle: String) -> TerminalView? {
        guard let tab = store.tabs.first(where: { $0.id == match.tabID }), tab.terminals.indices.contains(match.paneIndex) else { return nil }
        let pane = tab.terminals[match.paneIndex]
        store.reveal(tab)
        if tab.zoomed != nil, tab.zoomed !== pane { tab.zoomed = nil }
        tab.focus(pane)
        refreshHost(tab)
        window?.makeFirstResponder(pane)
        pane.search.begin(needle: needle)
        pane.search.showBar()
        return pane
    }
}
