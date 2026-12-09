#if E2E
import AppKit

/// A split's layout changed after it is made (TERM-G7), in the `splits`
/// scenario: two panes trade places, the split turns, a pane goes to a tab
/// of its own with its shell — and the commands are offered only on a split.
extension E2ERunner {
    func paneLayoutChecks() async {
        app.newTab(from: nil)
        guard let tab = app.store.selected, let host = app.host(of: tab) else { return check("a tab for the layout", false) }
        let left = tab.terminal
        _ = await eventually(10) { left.shellReported }
        let swap = NSMenuItem(title: "", action: #selector(TerminalWindowController.swapPanes(_:)), keyEquivalent: "")
        check("not offered on a single pane", !app.validateMenuItem(swap))

        app.splitRight(nil)
        guard tab.terminals.count == 2 else { return check("a second pane", false) }
        let right = tab.terminals[1]
        await eventually(2) { right.frame.width > 0 && left.frame.width > 0 }
        check("offered on a split", app.validateMenuItem(swap))
        // A short prompt for what follows: moved to a wider tab, zsh draws
        // its prompt again, clearing the lines it took at the old width —
        // CI's prompt (its long hostname) wrapped in the half-width pane,
        // and the redraw cleared the output above it. The shell's, not
        // the move's.
        right.insertText("PS1='%% '; echo moved-pane-$((6*7))")
        right.pressReturn()
        check("the right pane prints", await eventually(8) { (right.scrollbackText ?? "").contains("moved-pane-42") })

        app.swapPanes(nil)
        check("Swap with Next Pane: they trade places", await eventually(2) { tab.terminals.first === right && right.frame.maxX <= left.frame.minX }, "\(right.frame) | \(left.frame)")
        check("the keyboard stays with the pane", await eventually(2) { self.window.firstResponder === right })

        app.rotatePanes(nil)
        check(
            "Rotate Split: stacked now", await eventually(2) { right.frame.maxY <= left.frame.minY || left.frame.maxY <= right.frame.minY },
            "\(right.frame) / \(left.frame)")
        check("each the host's full width", await eventually(2) { abs(right.frame.width - left.frame.width) <= 1 && right.frame.width > host.bounds.width / 2 })
        app.rotatePanes(nil)
        check("and back side by side", await eventually(2) { abs(right.frame.minY - left.frame.minY) <= 1 })

        let tabs = app.store.tabs.count
        app.movePaneToNewTab(nil)
        guard let moved = app.tab(containing: right), moved !== tab else { return check("Move Pane to New Tab gives it a tab", false) }
        check("Move Pane to New Tab: a tab of its own", app.store.tabs.count == tabs + 1 && moved.terminals == [right], "\(app.store.tabs.count) tabs")
        let keyed = await eventually(2) { self.window.firstResponder === right }
        check("selected, with the keyboard", app.store.selectedID == moved.id && keyed)
        check("the old tab keeps the other pane, whole", tab.terminals == [left] && !tab.isSplit)
        // Its text is read off the surface, which is put in its new tab's host first: wait for it.
        check(
            "its shell and text came with it", await eventually(2) { (right.scrollbackText ?? "").contains("moved-pane-42") },
            String((right.scrollbackText ?? "").suffix(120)).debugDescription)
        right.insertText("echo still-alive-$((6*7))")
        right.pressReturn()
        check("and it still runs", await eventually(8) { (right.scrollbackText ?? "").contains("still-alive-42") })
        check("not offered once nothing is split", !app.validateMenuItem(swap))
        app.closeTabsWithoutAsking([tab, moved])
    }
}
#endif
