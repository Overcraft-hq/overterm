import AppKit

/// Changing a split tab's layout once it is made (TERM-G7): two panes
/// trade places, the split around a pane turns, a pane goes to a tab of
/// its own. Each acts on the focused pane; no pane is closed or made — the
/// views move with whatever runs in them.
extension TerminalWindowController {
    /// The focused pane of `source`'s tab, or of the selected one.
    private func layoutPane(_ source: TerminalView?) -> (Tab, TerminalView)? {
        guard let tab = tab(containing: source) ?? store.selected, tab.isSplit else { return nil }
        return (tab, source.flatMap { tab.splits.contains($0) ? $0 : nil } ?? tab.terminal)
    }

    /// The pane and the next in reading order trade places; the keyboard
    /// stays with the pane, in its new place.
    package func swapPane(_ source: TerminalView?) {
        guard let (tab, pane) = layoutPane(source), let next = tab.splits.neighbor(of: pane, .next) else { return }
        tab.zoomed = nil
        tab.setSplits(tab.splits.swapping(pane, with: next))
        refreshHost(tab)
        if store.selectedID == tab.id { window?.makeFirstResponder(pane) }
    }

    /// The split right around the pane turns: side by side to stacked,
    /// and back.
    package func rotateSplit(_ source: TerminalView?) {
        guard let (tab, pane) = layoutPane(source) else { return }
        tab.zoomed = nil
        tab.setSplits(tab.splits.rotating(at: pane))
        refreshHost(tab)
        if store.selectedID == tab.id { window?.makeFirstResponder(pane) }
    }

    /// The pane out of its split into a new tab, placed as any new tab is
    /// (`NewTabGroup`). Reparented, never recreated: its shell and its text
    /// go with it.
    @discardableResult
    package func movePaneOut(_ source: TerminalView?) -> Tab? {
        guard let (tab, pane) = layoutPane(source), let rest = tab.splits.removing(pane) else { return nil }
        let resume = tab.resume(of: pane)
        tab.paneResumes[ObjectIdentifier(pane)] = nil
        pane.removeFromSuperview()
        tab.zoomed = nil
        tab.setSplits(rest)
        refreshHost(tab)
        addTab(pane, after: tab, in: pane.workingDirectory)
        guard let moved = self.tab(containing: pane), moved !== tab else { return nil }
        if let resume { moved.paneResumes[ObjectIdentifier(pane)] = resume }
        window?.makeFirstResponder(pane)
        return moved
    }

    @objc package func swapPanes(_ sender: Any?) { swapPane(nil) }
    @objc package func rotatePanes(_ sender: Any?) { rotateSplit(nil) }
    @objc package func movePaneToNewTab(_ sender: Any?) { movePaneOut(nil) }

    /// The three only for a split tab.
    package var canChangePaneLayout: Bool { store.selected?.isSplit == true }
}
