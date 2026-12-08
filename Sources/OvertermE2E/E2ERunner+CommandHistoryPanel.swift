#if E2E
import AppKit

/// The Snippets panel's History (EDIT-N7): ⌘K's Command History opens it,
/// its filters narrow what this checkout has run, Run Again runs a command
/// in the focused terminal and Insert only types it, Forget takes it out.
extension E2ERunner {
    package func commandHistoryPanelChecks() async {
        guard let checkout = app.historyCheckout else { return check("History has a folder to call this checkout", false) }
        let mark = "e2e-history-\(UUID().uuidString.prefix(6))"
        let again = scratch.appendingPathComponent("\(mark)-again.txt")
        let inserted = scratch.appendingPathComponent("\(mark)-inserted.txt")
        try? FileManager.default.removeItem(at: again)
        try? FileManager.default.removeItem(at: inserted)
        func record(_ command: String, folder: String, exit: Int) {
            app.history.record(CommandBlock(id: 0, command: command, startRow: 0, endRow: 1, exit: exit, seconds: 2.5), folder: folder)
        }
        record("echo \(mark) failed here", folder: checkout, exit: 1)
        record("echo \(mark) elsewhere", folder: "/\(mark)/elsewhere", exit: 0)
        record("echo \(mark) > \(inserted.path)", folder: checkout, exit: 0)
        record("echo \(mark) > \(again.path)", folder: checkout, exit: 0)

        // ⌘K's row opens the panel on its History.
        app.sidebarPanel.snippetsSection = .snippets
        app.showPalette(nil)
        app.palette.query = "Command History"
        let row = app.palette.results.first { $0.id == "a.commandHistory" }
        check("⌘K lists Command History", row != nil, "\(app.palette.results.prefix(5).map(\.id))")
        app.hidePalette()
        row?.perform(false, [:])
        check(
            "and it opens the Snippets panel on History",
            app.sidebarPanel.panel == .snippets && app.sidebarPanel.snippetsSection == .history && app.sidebarItem?.isCollapsed == false)

        // The filters.
        app.sidebarPanel.historyFilter = HistoryFilter(text: mark)
        let mine = app.shownHistory.map(\.command)
        check("This Checkout lists only what ran here, newest first", mine.count == 3 && mine.first?.contains(again.path) == true, "\(mine)")
        app.sidebarPanel.historyFilter.thisCheckout = false
        check("off, it lists the other folders' too", app.shownHistory.count == 4, "\(app.shownHistory.map(\.command))")
        app.sidebarPanel.historyFilter.failedOnly = true
        check("Failed lists only what failed", app.shownHistory.map(\.command) == ["echo \(mark) failed here"], "\(app.shownHistory.map(\.command))")
        app.sidebarPanel.historyFilter = HistoryFilter(text: mark)

        if let root = window.contentView {
            Self.accessibilityTree(true)
            check("the panel has its Snippets/History switch", await eventually(3) { Self.accessibilityPress("snippets.section", in: root, press: false) })
            check("History has its filter field", await eventually(3) { Self.accessibilityPress("history.filter", in: root, press: false) })
            check("and its Failed chip", await eventually(3) { Self.accessibilityPress("history.failed", in: root, press: false) })
            app.sidebarPanel.historyFilter.text = "zzz-\(mark)"
            check("a filter matching none says so", await eventually(3) { Self.accessibilityPress("history.empty", in: root, press: false) })
            app.sidebarPanel.historyFilter.text = mark
            Self.accessibilityTree(false)
        }

        // The keyboard stands only on what is shown.
        app.sidebarPanel.historyKey = "echo \(mark) elsewhere"
        check("the keyboard stands only on a listed row", app.keyHistory == nil)
        app.sidebarPanel.historyKey = nil

        // The row's menu.
        if let entry = app.shownHistory.first {
            let titles = RowMenuEntry.titles(SidebarRowMenus.history(entry, actions: app.historyActions))
            check(
                "a row's menu has Run Again, Insert, Save as Snippet… and Forget",
                ["Run Again", "Insert", "Save as Snippet…", "Forget"].allSatisfy(titles.contains), "\(titles)")
        }

        // Insert types it and runs nothing; Run Again runs it.
        let actions = app.historyActions
        if let entry = app.shownHistory.first(where: { $0.command.contains(inserted.path) }) {
            actions.use(entry, false)
            await pause(1.5)
            check("Insert types it without running it", !FileManager.default.fileExists(atPath: inserted.path))
            app.store.selected?.terminal.pressControlC()
            await pause(0.5)
        }
        if let entry = app.shownHistory.first(where: { $0.command.contains(again.path) }) {
            actions.use(entry, true)
            check("Run Again runs it in the terminal", await eventually(8) { FileManager.default.fileExists(atPath: again.path) })
            check(
                "and the run is counted",
                await eventually(8) { (self.app.history.entries.first { $0.command == entry.command }?.runs ?? 0) >= 2 },
                "\(app.history.entries.first { $0.command == entry.command }?.runs ?? 0)")
        }

        // Save as Snippet… opens the editor; Forget takes it out at once.
        if let entry = app.shownHistory.first {
            actions.saveAsSnippet(entry)
            check("Save as Snippet… opens the snippet editor", await eventually(3) { self.window.attachedSheet != nil })
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(3) { self.window.attachedSheet == nil }
            actions.forget(entry)
            check("Forget takes it out of the history", !app.history.entries.contains { $0.command == entry.command })
        }

        for entry in app.history.entries where entry.command.contains(mark) { app.history.forget(entry.command) }
        app.sidebarPanel.historyFilter = HistoryFilter()
        app.sidebarPanel.snippetsSection = .snippets
        try? FileManager.default.removeItem(at: again)
        try? FileManager.default.removeItem(at: inserted)
    }
}
#endif
