#if E2E
import AppKit
import Darwin
import SwiftUI

/// A closed tab's programs kept for a short grace (docs/design/keepalive/
/// design.md, 4): the same process back with ⇧⌘T, ended when the time is
/// out or on End Now, never left behind before — and handed on, or ended
/// and named, when the window's last tab, the window or the app goes.
extension E2ERunner {
    func closeGraceScenario() async {
        await waitForPrompt()
        guard let first = app.store.selected else { return check("a first tab", false) }
        first.customTitle = "first"
        defer { Settings.shared.set("general.closeGrace", nil) }

        // 1. Closed and brought back: the same process, counting all along.
        guard let api = await busyTab("api") else { return }
        let pane = api.tab.terminal
        let group = app.store.addToNewGroup([api.tab], name: "island")
        app.closeTab(api.tab)
        check("closing it asks", await eventually(10) { self.window.attachedSheet != nil })
        let sheet = graceSheet()
        check("with End Now beside Close Tab", sheet.buttons.prefix(3) == ["Close Tab", "End Now", "Cancel"], "\(sheet.buttons)")
        check(
            "saying it runs on, and what brings it back",
            sheet.text.contains("“api”. It keeps running for 30 seconds: ⇧⌘T brings it back. Then it is ended."), sheet.text)
        await capture("grace-sheet")
        answerGrace(.alertFirstButtonReturn)
        check("it leaves the strip at once", await eventually(3) { !self.app.store.tabs.contains { $0 === api.tab } })
        check("and is kept, running", app.store.closing.map(\.id) == [api.tab.id] && alive(api.pid))
        check("nothing of it is closed yet", app.closedTabs.isEmpty && !LeftBehindLedger.shared.retired.contains { $0.pane.tag == pane.processTag })
        check("the census still has its pane", TerminalWindowController.activityContext().panes.contains { $0.tag == pane.processTag })
        check("its agents' calls still find it", MCPAsker.tab(ofPane: pane.processTag) === api.tab)
        let refused = await MCPApprovals.shared.request(WriteConfirmation(title: "Write?", detail: "", button: "Write"), pane: pane.processTag)
        check("but what they ask is refused, not shown", refused == .closed && MCPApprovals.shared.pending.isEmpty)
        check("a session saved now doesn't have it", !app.sessionState(scrollback: [:]).tabs.contains { $0.customTitle == "api" })
        await capture("grace-chip-dark")
        if let theme = app.theme { await picture(of: ClosingTabsList(store: app.store, theme: theme, reopen: { _ in }, end: { _ in }, close: {}), "grace-list-dark") }
        let at = count(api.log)
        check("its counter goes on", await eventually(5) { self.count(api.log) > at + 2 })
        let item = NSMenuItem(title: "Reopen Closed Tab", action: #selector(TerminalWindowController.reopenClosedTab(_:)), keyEquivalent: "")
        check("Reopen Closed Tab is offered", app.validateMenuItem(item))
        app.reopenClosedTab(nil)
        check("it brings back the same tab", app.store.selected === api.tab && app.store.closing.isEmpty)
        check("in its island", group != nil && api.tab.groupID == group?.id && app.store.groups.contains { $0.id == group?.id })
        check("the same process, still counting", alive(api.pid) && self.pid(api.file) == api.pid)
        let now = count(api.log)
        check("…and typed into again", await eventually(5) { self.count(api.log) > now } && window.firstResponder === pane)
        check(
            "with its text on screen, no restored line", await eventually(3) { pane.visibleText?.contains("counting") == true && pane.visibleText?.contains(Scrollback.reopenedNote) == false },
            pane.visibleText ?? "nil")
        check("drawn", !pane.isHiddenOrHasHiddenAncestor && pane.window === window)
        await capture("grace-back")

        // 2. The time out: it is ended, and what is left is an ordinary closed tab.
        app.store.select(first)
        app.withdraw(api.tab, for: 2)
        check("nobody's pane is selected but the first's", app.store.selected === first)
        check("its time out, the process is gone", await eventually(12) { !self.alive(api.pid) })
        check("the chip with it", app.store.closing.isEmpty)
        check("its pane is retired, its text kept to reopen", app.closedTabs.last?.title == "api" && LeftBehindLedger.shared.retired.contains { $0.pane.tag == pane.processTag })

        // 3. End Now, from the sheet and from the chip's list.
        guard let stop = await busyTab("stop") else { return }
        app.closeTab(stop.tab)
        _ = await eventually(10) { self.window.attachedSheet != nil }
        answerGrace(.alertSecondButtonReturn)
        check("End Now ends it at once", await eventually(5) { !self.alive(stop.pid) } && app.store.closing.isEmpty)
        guard let listed = await busyTab("listed") else { return }
        app.withdraw(listed.tab, for: 60)
        app.endClosingNow(listed.tab.id)
        check("and so does the list's", await eventually(5) { !self.alive(listed.pid) } && app.store.closing.isEmpty)

        // 4. The program ending on its own: over, no chip left. A sixth ends the oldest.
        guard let ended = await busyTab("ended") else { return }
        app.withdraw(ended.tab, for: 60)
        kill(ended.pid, SIGTERM)
        // At its prompt again: keys typed while the shell takes the terminal
        // back are thrown away.
        check("its program ended, the shell is at its prompt", await eventually(8) { !ended.tab.terminal.needsConfirmClose })
        await pause(0.4)
        ended.tab.terminal.insertText("exit")
        ended.tab.terminal.pressReturn()
        check(
            "its shell exiting ends it", await eventually(8) { self.app.store.closing.isEmpty } && app.closedTabs.last?.title == "ended",
            "\(app.store.closing.map(\.tab.title)), last closed \(app.closedTabs.last?.title ?? "none"), screen \(String((ended.tab.terminal.visibleText ?? "").suffix(200)).debugDescription)")
        var many: [(tab: Tab, pid: pid_t, file: URL, log: URL)] = []
        for i in 1...6 { if let tab = await busyTab("many \(i)") { many.append(tab) } }
        guard many.count == 6 else { return check("six busy tabs", false) }
        for entry in many { app.withdraw(entry.tab, for: 60) }
        check("five are kept, the oldest ended", app.store.closing.map(\.tab.title) == (2...6).map { "many \($0)" }, "\(app.store.closing.map(\.tab.title))")
        check("…its process too", await eventually(5) { !self.alive(many[0].pid) })
        Settings.shared.set("appearance.theme", .string("Claude Light"))
        await pause(1)
        await capture("grace-chip-light")
        if let theme = app.theme { await picture(of: ClosingTabsList(store: app.store, theme: theme, reopen: { _ in }, end: { _ in }, close: {}), "grace-list-light") }
        Settings.shared.set("appearance.theme", nil)
        app.reopenClosedTab(nil)
        check("the newest comes back first", app.store.selected === many[5].tab)

        // 5. Setting 0: today's close. The window's last tab: no grace, and the others named.
        Settings.shared.set("general.closeGrace", .int(0))
        app.closeTab(many[5].tab)
        _ = await eventually(10) { self.window.attachedSheet != nil }
        check("0 seconds: closing kills it, as before", graceSheet().text.contains("Closing kills it.") && !graceSheet().buttons.contains("End Now"), graceSheet().text)
        answerGrace(.alertFirstButtonReturn)
        check("at once", await eventually(5) { !self.alive(many[5].pid) } && app.store.closing.count == 4)
        Settings.shared.set("general.closeGrace", nil)
        check("one tab is left", app.store.tabs.count == 1)
        app.closeTab(first)
        _ = await eventually(10) { self.window.attachedSheet != nil }
        check("the last tab's close names what ends with the window", graceSheet().text.contains("closed a moment ago, still run and end too"), graceSheet().text)
        answerGrace(.alertThirdButtonReturn)
        _ = await eventually(3) { self.window.attachedSheet == nil }
        for entry in app.store.closing { app.endClosing(entry) }

        await survivorOfAClosingTab()
        await closingTabsOfAnotherWindow()
    }

    /// What a ticked box says is done when the tab ends, not at the press.
    private func survivorOfAClosingTab() async {
        let gate = ActivitySignalGate.shared
        guard let busy = await busyTab("server") else { return }
        // A second pane starts what outlives the tab: the first one is busy.
        app.split(busy.tab.terminal, .right)
        let pane = busy.tab.terminal
        _ = await eventually(10) { pane.shellReported }
        let file = scratch.appendingPathComponent("grace-server")
        // Python, not /bin/sleep: the kernel hides a system binary's
        // environment, and with it the pane's tag.
        pane.insertText(
            "python3 -c 'import os,time\nif os.fork(): os._exit(0)\nos.setsid()\nopen(\"\(file.path)\",\"w\").write(str(os.getpid()))\ntime.sleep(180)'")
        pane.pressReturn()
        _ = await eventually(8) { self.pid(file) != nil }
        guard let server = pid(file), let record = LiveActivityKernel().process(server) else { return check("a server that outlives its tab", false) }
        let identity = record.identity
        gate.register(identity)
        defer {
            gate.unregister(identity)
            if LiveActivityKernel().process(server)?.identity == identity { kill(server, SIGKILL) }
        }
        check(
            "the census places it with the tab",
            await eventually(15) { ActivityMonitor.shared.snapshot?.pane(pane.processTag)?.tagged.contains(identity) == true })
        app.closeTab(busy.tab)
        _ = await eventually(10) { self.window.attachedSheet != nil }
        let box = Self.find(NSButton.self, in: window.attachedSheet?.contentView) { $0.title.contains("(pid \(server))") }
        check("the sheet lists what outlives it", box != nil)
        box?.state = .on
        answerGrace(.alertFirstButtonReturn)
        check("closed, it is still there to come back to", await eventually(3) { self.app.store.closing.count == 1 })
        await pause(1.5)
        check("a ticked one isn't stopped at the press", alive(server))
        app.endClosingNow(busy.tab.id)
        check("but when the tab ends", await eventually(10) { !self.alive(server) })
    }

    /// The window emptied by a move hands them on; its close ends them.
    private func closingTabsOfAnotherWindow() async {
        let before = WindowList.controllers.count
        (NSApp.delegate as? AppDelegate)?.newWindow(nil)
        guard await eventually(5, { WindowList.controllers.count == before + 1 }), let other = WindowList.controllers.last, other !== app,
            let stays = other.store.tabs.first
        else { return check("a second window", false) }
        _ = await eventually(15) { stays.terminal.shellReported }
        guard let moved = await busyTab("moved", in: other) else { return }
        other.withdraw(moved.tab, for: 60)
        other.move([stays], to: app, group: nil)
        check("moving a window's last tab away closes it", await eventually(5) { WindowList.controllers.count == before })
        check("the tab closed in it goes on in the other window", app.store.closing.map(\.id) == [moved.tab.id] && alive(moved.pid))
        check("which brings it back", app.bringBack(moved.tab.id) === moved.tab && moved.tab.terminal.window === window && alive(moved.pid))
        app.closeTabsWithoutAsking([stays, moved.tab])

        (NSApp.delegate as? AppDelegate)?.newWindow(nil)
        guard await eventually(5, { WindowList.controllers.count == before + 1 }), let third = WindowList.controllers.last, third !== app, let its = third.window
        else { return check("a third window", false) }
        _ = await eventually(15) { third.store.tabs.first?.terminal.shellReported == true }
        guard let goes = await busyTab("goes", in: third) else { return }
        third.withdraw(goes.tab, for: 60)
        check("the window's close asks", !third.windowShouldClose(its) && its.attachedSheet != nil)
        var texts: [String] = []
        func walk(_ view: NSView) {
            if let field = view as? NSTextField { texts.append(field.stringValue) }
            view.subviews.forEach(walk)
        }
        if let root = its.attachedSheet?.contentView { walk(root) }
        check("naming the tab still running", texts.contains { $0.contains("“goes”, closed a moment ago, still runs and ends too.") }, texts.joined(separator: " / "))
        if let sheet = its.attachedSheet { its.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check("the window closed, it is ended", await eventually(8) { !self.alive(goes.pid) } && WindowList.controllers.count == before)

        // Quitting names them too; nothing quits here.
        guard let last = await busyTab("last") else { return }
        app.withdraw(last.tab, for: 60)
        let quit = AppDelegate.quitAlert(tabs: app.store.tabs, windows: 1, facts: .init(), shells: nil, closing: app.store.closing.map(\.tab.title), survivors: "")
        check("the quit question names it", quit.informativeText.contains("“last”, closed a moment ago, still runs and ends too."), quit.informativeText)
        // Left closing on purpose: the app's end ends it, and the harness
        // looks for what a scenario's app left running.
    }

    /// A tab whose shell runs a loop that counts into a file.
    private func busyTab(_ name: String, in controller: TerminalWindowController? = nil) async -> (tab: Tab, pid: pid_t, file: URL, log: URL)? {
        let controller = controller ?? app
        controller.newTab(from: nil)
        guard let tab = controller.store.selected else {
            check("a tab for “\(name)”", false)
            return nil
        }
        tab.customTitle = name
        _ = await eventually(15) { tab.terminal.shellReported }
        let key = name.replacingOccurrences(of: " ", with: "-")
        let file = scratch.appendingPathComponent("grace-\(key).pid")
        let log = scratch.appendingPathComponent("grace-\(key).log")
        tab.terminal.insertText("/bin/sh -c 'echo counting; echo $$ > \(file.path); while :; do echo x >> \(log.path); sleep 0.2; done'")
        tab.terminal.pressReturn()
        guard await eventually(8, { self.pid(file) != nil && tab.terminal.needsConfirmClose }), let pid = pid(file) else {
            check("“\(name)” runs", false)
            return nil
        }
        return (tab, pid, file, log)
    }

    private func pid(_ file: URL) -> pid_t? {
        (try? String(contentsOf: file, encoding: .utf8)).flatMap { pid_t($0.trimmingCharacters(in: .whitespacesAndNewlines)) }
    }

    private func count(_ log: URL) -> Int { (try? Data(contentsOf: log).count) ?? 0 }

    private func alive(_ pid: pid_t) -> Bool { kill(pid, 0) == 0 }

    private func graceSheet() -> (buttons: [String], text: String) {
        var buttons: [String] = []
        var texts: [String] = []
        func walk(_ view: NSView) {
            if let button = view as? NSButton, !button.title.isEmpty { buttons.append(button.title) }
            if let field = view as? NSTextField { texts.append(field.stringValue) }
            view.subviews.forEach(walk)
        }
        if let root = window.attachedSheet?.contentView { walk(root) }
        let order = ["Close Tab", "End Now", "Cancel"]
        return (order.filter(buttons.contains) + buttons.filter { !order.contains($0) }, texts.joined(separator: " "))
    }

    private func answerGrace(_ response: NSApplication.ModalResponse) {
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: response) }
    }
}
#endif
