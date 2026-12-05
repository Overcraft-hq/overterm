#if E2E
import AppKit

/// TERM-G3: more than one window. The run starts from a session file with
/// two windows (`E2ETests.testWindows`); File ▸ New Window opens a third.
extension E2ERunner {
    func windowsScenario() async {
        let cwd = ProcessInfo.processInfo.environment["OVERTERM_E2E_CWD"] ?? ""
        // The session's two windows, in order.
        check("the session's second window is back", await eventually(5) { WindowList.controllers.count == 2 }, "\(WindowList.controllers.count)")
        guard WindowList.controllers.count == 2, let second = WindowList.controllers.last, second !== app else { return }
        check("the first window is the file's first", WindowList.controllers.first === app && app.store.tabs.first?.title == "first window")
        check(
            "the second has its own tabs, its selection kept",
            second.store.tabs.map(\.title) == ["second a", "second b"] && second.store.selectedIndex == 1,
            "\(second.store.tabs.map(\.title)) \(String(describing: second.store.selectedIndex))")
        check("each in its directory", second.store.tabs.allSatisfy { $0.workingDirectory == cwd })
        check("each window its own slot", app.slot == 1 && second.slot == 2, "\(app.slot) \(second.slot)")
        check("each window its own theme", app.theme !== second.theme && second.theme != nil)
        check("and its own window", second.window !== app.window && second.window?.isVisible == true)

        // Saved as two windows, a change in the second too.
        second.store.tabs[0].customTitle = "second renamed"
        check(
            "the second window's change is saved in its part",
            await eventually(4) { SessionState.load()?.otherWindows?.first?.tabs.first?.customTitle == "second renamed" },
            "\(String(describing: SessionState.load()?.otherWindows?.count))")
        check("the first window stays at the top level", SessionState.load()?.tabs.first?.customTitle == "first window")

        // File ▸ New Window: a third, cascaded from the one in front, a tab in it.
        let delegate = NSApp.delegate as? AppDelegate
        delegate?.newWindow(nil)
        check("New Window opens a third window", await eventually(3) { WindowList.controllers.count == 3 }, "\(WindowList.controllers.count)")
        guard WindowList.controllers.count == 3, let third = WindowList.controllers.last else { return }
        check("with one tab, in no island", third.store.tabs.count == 1 && third.store.groups.isEmpty)
        check("in the lowest free slot", third.slot == 3, "\(third.slot)")
        check("not on top of another window", third.window?.frame != app.window?.frame && third.window?.frame != second.window?.frame)
        check("and saved too", await eventually(4) { SessionState.load()?.otherWindows?.count == 2 })

        // An agent waiting in the second window: the first window's Inbox,
        // the app's counts and a notification all find it.
        let waiting = second.store.tabs[0]
        waiting.activity.handle(.notification(title: "Claude", body: "needs your permission"), visible: false)
        second.updateAttentionBadge()
        check("the app's count is every window's", TerminalWindowController.attentionCount == 1, "\(TerminalWindowController.attentionCount)")
        app.refreshInbox()
        check("the first window's Inbox lists the second window's tab", app.inbox.entries.contains { $0.id == waiting.id })
        check("which belongs to the second window", app.holder(of: waiting.id) === second && WindowList.owner(ofTab: waiting.id) === second)
        app.handleNotification(.open, tabID: waiting.id)
        check("its notification opens it in its own window", second.store.selectedID == waiting.id && app.store.tabs.allSatisfy { $0.id != waiting.id })
        waiting.activity.seen()
        second.updateAttentionBadge()

        await moveChecks(second: second)

        // A window closed while others stay: its tabs leave the session.
        third.window?.close()
        check("a closed window leaves the list", await eventually(3) { WindowList.controllers.count == 2 })
        check(
            "and the session file",
            await eventually(4) { SessionState.load()?.otherWindows?.count == 1 }, "\(String(describing: SessionState.load()?.otherWindows?.count))")
        second.window?.close()
        check("closing the last other window leaves one", await eventually(3) { WindowList.controllers.count == 1 })
        check("and a session file of one window", await eventually(4) { SessionState.load().map { $0.otherWindows == nil } == true })
    }

    /// Move Tab to Window, Move Tab to New Window, Move Group to New
    /// Window: the tab goes running, its pane in the other window.
    private func moveChecks(second: TerminalWindowController) async {
        let before = WindowList.controllers.count
        check("a window's only tab can't move to a new one", app.moveToNewWindow([app.store.tabs[0]]) == nil && WindowList.controllers.count == before)
        let menu = second.menu(for: second.store.tabs[0])
        check(
            "the tab menu offers the moves",
            menu.item(withTitle: "Move Tab to New Window")?.isEnabled == true && menu.item(withTitle: "Move Tab to Window")?.submenu?.items.count == before - 1)

        // Into a window already open.
        let moved = second.store.tabs[0]
        let pane = moved.terminal
        second.move([moved], to: app, group: nil)
        check("the tab left its window", second.store.tabs.allSatisfy { $0 !== moved } && second.store.tabs.count == 1)
        check("and is the other's, selected", app.store.tabs.last === moved && app.store.selectedID == moved.id && app.holder(of: moved.id) === app)
        check("its pane the same, running, in the other window", moved.terminal === pane && !pane.processExited && pane.window === app.window)
        check(
            "the session says where it went",
            await eventually(4) {
                let state = SessionState.load()
                return state?.tabs.count == 2 && state?.otherWindows?.first?.tabs.count == 1
            }, "\(String(describing: SessionState.load()?.tabs.count))")

        // Into a new window.
        guard let fresh = app.moveToNewWindow([moved]) else { return check("Move Tab to New Window opens one", false) }
        check("Move Tab to New Window opens one, the tab in it", WindowList.controllers.count == before + 1 && fresh.store.tabs.map(\.id) == [moved.id])
        check("its pane still running there", moved.terminal === pane && !pane.processExited && pane.window === fresh.window)
        check("and the window it left keeps the rest", app.store.tabs.count == 1 && app.store.tabs.allSatisfy { $0 !== moved })

        // An island to a new window: the island goes with its tabs.
        fresh.newTab(from: nil)
        let grouped = [fresh.store.tabs[0]]
        guard let group = fresh.store.addToNewGroup(grouped, name: "moving island") else { return check("an island made", false) }
        fresh.updateGroupBars()
        guard let islandWindow = fresh.moveToNewWindow(group: group) else { return check("Move Group to New Window opens one", false) }
        check(
            "Move Group to New Window takes the island",
            islandWindow.store.groups.map(\.name) == ["moving island"] && islandWindow.store.tabs.map(\.id) == grouped.map(\.id)
                && islandWindow.store.tabs.allSatisfy { $0.groupID == group.id })
        check("and leaves it nowhere else", fresh.store.groups.isEmpty && fresh.store.tabs.count == 1)

        // Everything moved out of a window closes it.
        let count = WindowList.controllers.count
        islandWindow.move(islandWindow.store.tabs, to: fresh, group: nil)
        check("a window left empty closes", await eventually(3) { WindowList.controllers.count == count - 1 } && islandWindow.window?.isVisible != true)
        check("its tab now loose in the other", fresh.store.tabs.count == 2 && fresh.store.groups.isEmpty)
        fresh.window?.close()
        _ = await eventually(3) { WindowList.controllers.count == count - 2 }
    }
}
#endif
