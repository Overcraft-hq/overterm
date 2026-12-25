#if E2E
import AppKit

/// Reopen Closed Tab (TERM-G4), in the `scrollback` scenario: a split tab
/// closed comes back split, in its folders, its shell pane's text printed
/// again with the line saying nothing that ran came back; a pane that
/// printed Terraform's secrets comes back without its text.
extension E2ERunner {
    func reopenClosedTabChecks() async {
        let folder = scratch.appendingPathComponent("reopen")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        app.newTab(from: nil)
        guard let tab = app.store.selected else { return check("a tab to close", false) }
        let pane = tab.terminal
        _ = await eventually(10) { pane.shellReported }
        pane.insertText("cd \(folder.path) && echo reopen-marker-$((6*7))")
        pane.pressReturn()
        check("the marker is printed", await eventually(8) { (pane.scrollbackText ?? "").contains("reopen-marker-42") })
        _ = await eventually(5) { tab.workingDirectory.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } == folder.resolvingSymlinksInPath().path }
        app.split(pane, .right)
        check("split in two", tab.terminals.count == 2)
        tab.focus(pane)

        let item = NSMenuItem(title: "Reopen Closed Tab", action: #selector(TerminalWindowController.reopenClosedTab(_:)), keyEquivalent: "")
        let before = app.closedTabs.tabs.count
        app.closeTabsWithoutAsking([tab])
        check("the closed tab is kept to reopen", app.closedTabs.tabs.count == before + 1)
        check("Reopen Closed Tab is offered", app.validateMenuItem(item))
        let kept = app.closedTabs.last
        check("with its shell pane's text, in memory", kept?.texts.first??.contains("reopen-marker-42") == true, "\(String(describing: kept?.texts))")
        check("and no file yet", kept?.state.panes?.scrollbackFiles.allSatisfy { ClosedTab.index(of: $0) != nil } == true)

        guard let reopened = app.reopenLastClosedTab() else { return check("it reopens", false) }
        check("it reopens, selected", app.store.selectedID == reopened.id && reopened.id != tab.id)
        check("split as it was", reopened.terminals.count == 2 && reopened.isSplit)
        check("the stack is spent", app.closedTabs.tabs.count == before)
        let first = reopened.terminals[0]
        let shown = await eventually(10) { first.visibleText?.contains(Scrollback.reopenedNote) == true }
        check("its text printed again, said as such", shown && first.visibleText?.contains("reopen-marker-42") == true, first.visibleText ?? "nil")
        check(
            "in its folder",
            await eventually(10) { reopened.workingDirectory.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } == folder.resolvingSymlinksInPath().path },
            reopened.workingDirectory ?? "nil")
        check("a live shell again", await eventually(10) { first.shellReported })

        // A pane that printed Terraform's secrets: its text stays behind.
        app.newTab(from: nil)
        guard let secret = app.store.selected else { return check("a second tab", false) }
        _ = await eventually(10) { secret.terminal.shellReported }
        secret.terminal.insertText("echo secret-marker-$((6*7))")
        secret.terminal.pressReturn()
        check("its marker is printed", await eventually(8) { (secret.terminal.scrollbackText ?? "").contains("secret-marker-42") })
        secret.terminal.terraformSensitive = true
        app.closeTabsWithoutAsking([secret])
        check("Terraform's secrets aren't kept", app.closedTabs.last?.texts == [nil], "\(String(describing: app.closedTabs.last?.texts))")
        guard let plain = app.reopenLastClosedTab() else { return check("it reopens too", false) }
        check("as a plain shell", await eventually(10) { plain.terminal.shellReported })
        check("without the text", plain.terminal.visibleText?.contains("secret-marker-42") != true)
        check("nothing left of those two to reopen", app.closedTabs.tabs.count == before)
        await exitClosesAReopenedPane(reopened, pane: first)
        app.closeTabsWithoutAsking([plain])
    }

    /// `exit` in a pane that came back with its text closes it at once, as
    /// in any other: it runs the launcher as Ghostty's `command`, which turns
    /// on `wait-after-command` — "Press any key to close the terminal."
    private func exitClosesAReopenedPane(_ tab: Tab, pane: TerminalView) async {
        pane.insertText("exit")
        pane.pressReturn()
        check(
            "exit closes a pane that came back with its text",
            await eventually(8) { tab.terminals.count == 1 && !tab.terminals.contains { $0 === pane } }, pane.visibleText ?? "no surface")
        let other = tab.terminals[0]
        _ = await eventually(10) { other.shellReported }
        other.insertText("exit")
        other.pressReturn()
        check("and the last one's exit its tab", await eventually(8) { !self.app.store.tabs.contains { $0 === tab } })
    }
}
#endif
