import AppKit

/// Back and Forward (`tabs.back`, `tabs.forward`): the tabs and panes you
/// were in, in the order you were in them — the app's one history, so a
/// jump to another window's tab is come back from too.
extension TerminalWindowController {
    /// Where you have been, whichever window it was in.
    package static var history = TabHistory()

    /// The selected tab's focused pane is where you are now: only in the
    /// window in front — another's selection moves without you — and never
    /// while a session is being rebuilt.
    package func noteTabVisit() {
        guard !store.restoring, WindowList.front === self, let tab = store.selected else { return }
        Self.history.visit(.init(tab: tab.id, pane: tab.terminal.processTag))
    }

    @objc package func goBackInTabs(_ sender: Any?) { stepInTabs(-1) }
    @objc package func goForwardInTabs(_ sender: Any?) { stepInTabs(1) }

    package func canStepInTabs(_ offset: Int) -> Bool { Self.history.canStep(offset, open: Self.openPlace) }

    private func stepInTabs(_ offset: Int) {
        // From a page (Settings, a review) Back is the tab it covers.
        if offset < 0, store.pageShowing {
            hideOverlay(focus: false)
            hideReviewPage(focus: false)
            return focusSelectedTerminal()
        }
        guard let place = Self.history.step(offset, open: Self.openPlace), let owner = WindowList.owner(ofTab: place.tab),
            let tab = owner.store.tabs.first(where: { $0.id == place.tab }), let pane = tab.terminals.first(where: { $0.processTag == place.pane })
        else { return NSSound.beep() }
        owner.hideOverlay(focus: false)
        owner.hideReviewPage(focus: false)
        if let zoomed = tab.zoomed, zoomed !== pane { tab.zoomed = nil }
        // The pane first, so the tab comes up on it.
        tab.focus(pane)
        owner.refreshHost(tab)
        let selected = owner.store.selectedID == tab.id
        owner.store.reveal(tab)
        if selected { owner.window?.makeFirstResponder(pane) }
        if owner !== self { owner.window?.makeKeyAndOrderFront(nil) }
    }

    /// A place as it is now: nil when its tab closed; its tab's focused
    /// pane when only the pane did.
    private static func openPlace(_ place: TabHistory.Place) -> TabHistory.Place? {
        guard let tab = WindowList.tabs().first(where: { $0.id == place.tab }) else { return nil }
        guard tab.terminals.contains(where: { $0.processTag == place.pane }) else { return .init(tab: tab.id, pane: tab.terminal.processTag) }
        return place
    }
}
