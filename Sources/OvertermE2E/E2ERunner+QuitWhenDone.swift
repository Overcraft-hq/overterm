#if E2E
import AppKit
import SwiftUI

/// Quit When Agents Finish and a newer Overterm under the running one
/// (docs/design/keepalive/design.md, 3): the quit question while a stand-in
/// agent's turn runs, the wait it arms, what holds it, what stops it and how
/// it ends — the end is recorded, never made.
extension E2ERunner {
    func quitWhenDoneScenario() async {
        guard let delegate = NSApp.delegate as? AppDelegate else { return check("the app's delegate", false) }
        let wait = QuitWait.shared
        var quits = 0
        var asked: [NSAlert] = []
        var answer: NSApplication.ModalResponse = .cancel
        let (terminate, ask, finish) = (AppDelegate.terminate, AppDelegate.ask, wait.finish)
        defer {
            AppDelegate.terminate = terminate
            AppDelegate.ask = ask
            wait.finish = finish
            wait.cancel()
        }
        // The quit's own path, its answer read rather than acted on.
        var replies: [NSApplication.TerminateReply] = []
        AppDelegate.terminate = {
            replies.append(delegate.applicationShouldTerminate(NSApp))
            if replies.last != .terminateCancel { quits += 1 }
        }
        AppDelegate.ask = { alert in
            asked.append(alert)
            return answer
        }

        await waitForPrompt()
        let plain = app.store.selected
        delegate.quitNow(.quit)
        check("with no agent at work the quit asks as ever", asked.last?.buttons.map(\.title) == ["Quit", "Cancel"], "\(asked.last?.buttons.map(\.title) ?? [])")
        check("and Cancel keeps the app", quits == 0 && replies.last == .terminateCancel)

        app.newTab(in: scratch, agent: .claude, startAgent: false)
        guard let agent = app.store.selected else { return check("an agent's tab", false) }
        agent.customTitle = "api"
        _ = await eventually(15) { agent.terminal.shellReported && !agent.terminal.needsConfirmClose }
        app.newTab(in: scratch, agent: .opencode, startAgent: false)
        guard let silent = app.store.selected else { return check("a silent agent's tab", false) }
        silent.customTitle = "docs"
        _ = await eventually(15) { silent.terminal.shellReported }
        silent.terminal.insertText("sleep 600")
        silent.terminal.pressReturn()
        _ = await eventually(5) { silent.terminal.needsConfirmClose }
        if let plain { app.store.select(plain) }
        progress(true, from: agent)
        check("its turn runs", await eventually(8) { TerminalWindowController.quitFacts().turns.map(\.id) == [agent.id] })

        delegate.quitNow(.quit)
        let sheet = asked.last
        check(
            "the quit now offers to wait first", sheet?.buttons.map(\.title) == ["Quit When Agents Finish", "Quit Now", "Cancel"],
            "\(sheet?.buttons.map(\.title) ?? [])")
        check("saying whose turn it cuts off", sheet?.informativeText.contains("Claude in “api” is in the middle of a turn") == true, sheet?.informativeText ?? "")
        check("and who can't be waited for", sheet?.informativeText.contains("opencode in “docs” doesn't say when it works") == true, sheet?.informativeText ?? "")
        if let sheet { await picture(of: sheet, "quit-sheet") }
        check("Cancel arms nothing", !wait.isArmed)

        answer = .alertFirstButtonReturn
        delegate.quitNow(.quit)
        check("Quit When Agents Finish waits", wait.isArmed && quits == 0 && wait.state == .waiting(wait.facts.turns))
        let quit = NSApp.mainMenu?.items.first?.submenu?.items.first { $0.identifier?.rawValue == "app.quit" }
        check("the menu's Quit says Now", quit?.title == "Quit Now…", quit?.title ?? "nil")
        await capture("chip-dark")
        if let theme = app.theme { await picture(of: QuitWaitList(wait: wait, theme: theme) {}, "list-dark") }
        check(
            "a queued prompt is held",
            { () -> Bool in
                app.blocks(of: agent.terminal).promptQueue.add("next")
                app.drainPromptQueues()
                return app.blocks(of: agent.terminal).promptQueueHold == .quitting
            }())
        app.blocks(of: agent.terminal).promptQueue.clear()

        // ⌘Q while it waits asks for Quit Now alone.
        answer = .alertSecondButtonReturn
        delegate.quitNow(.quit)
        check("⌘Q meanwhile asks Quit Now or go on waiting", asked.last?.buttons.map(\.title) == ["Quit Now", "Cancel"] && wait.isArmed && quits == 0)

        // A question holds it, without a time limit.
        app.markScreenAsk("Run rm -rf build?", on: agent)
        progress(false, from: agent)
        check(
            "an agent that asks holds it", await eventually(8) { if case .held = wait.state { true } else { false } }, "\(String(describing: wait.state))")
        await capture("chip-held")
        await pause(QuitWhenDone.settle + 1)
        check("for as long as it asks", quits == 0 && wait.isArmed)
        app.markScreenAsk(nil, on: agent)
        check("answered, it counts down", await eventually(3) { wait.state?.isSettling == true })
        await capture("chip-settling")
        // A turn begun in the count is waited for.
        progress(true, from: agent)
        check("a new turn is waited for", await eventually(4) { if case .waiting = wait.state { true } else { false } }, "\(String(describing: wait.state))")

        // Something new at the end asks, and Cancel there keeps the app.
        let file = scratch.appendingPathComponent("unsaved.txt")
        try? "one\n".write(to: file, atomically: true, encoding: .utf8)
        app.openInEditor(file)
        _ = await eventually(5) { self.app.editor?.active?.url?.lastPathComponent == "unsaved.txt" }
        if let buffer = app.editor?.active { app.editor?.replaceText(of: buffer, with: "two\n") }
        check("a file has edits", app.unsavedNames(everyWindow: true) == ["unsaved.txt"], "\(app.unsavedNames(everyWindow: true))")
        asked = []
        answer = .alertFirstButtonReturn  // the unsaved question's Cancel
        progress(false, from: agent)
        check(
            "a file edited since is asked about, and Cancel puts the wait away",
            await eventually(QuitWhenDone.settle + 6) { !wait.isArmed } && asked.first?.messageText.contains("unsaved.txt") == true && quits == 0,
            asked.map(\.messageText).joined(separator: " / "))
        check("the menu's Quit is itself again", quit?.title == "Quit Overterm", quit?.title ?? "nil")

        // Armed with the edit answered for: it ends without asking twice.
        progress(true, from: agent)
        _ = await eventually(8) { !TerminalWindowController.quitFacts().turns.isEmpty }
        AppDelegate.ask = { alert in
            asked.append(alert)
            return alert.messageText.contains("unsaved") ? .alertSecondButtonReturn : .alertFirstButtonReturn
        }
        delegate.quitNow(.relaunch)
        check(
            "a relaunch waits the same way", wait.isArmed && wait.purpose == .relaunch && asked.last?.buttons.first?.title == "Relaunch When Agents Finish")
        asked = []
        progress(false, from: agent)
        check("the last turn over, the app goes", await eventually(QuitWhenDone.settle + 6) { quits == 1 }, "\(String(describing: wait.state))")
        check("asking nothing it had asked", asked.isEmpty, asked.map(\.messageText).joined(separator: " / "))
        check("and starts again after", AppDelegate.relaunching)
        app.editor?.active?.document.load(file)

        await installedChecks()
    }

    /// OSC 9;4 from the tab's own shell, as an agent sends it.
    private func progress(_ working: Bool, from tab: Tab) {
        tab.terminal.insertText("printf '\\033]9;4;\(working ? 3 : 0);0\\a'")
        tab.terminal.pressReturn()
    }

    /// A newer bundle under the running app: the strip says so.
    private func installedChecks() async {
        let updates = UpdateChecker.shared
        let plist = scratch.appendingPathComponent("Info.plist")
        func write(_ version: String, _ number: String, _ commit: String) {
            let info: [String: Any] = ["CFBundleShortVersionString": version, "CFBundleVersion": number, AboutPanel.commitKey: commit]
            try? PropertyListSerialization.data(fromPropertyList: info, format: .xml, options: 0).write(to: plist)
        }
        let running = UpdateChecker.Build(version: "2.0.2", number: "10", commit: "aaa")
        write("2.0.2", "10", "aaa")
        updates.noteInstalled(plist: plist, running: running)
        await pause(0.5)
        check("the same build on disk says nothing", updates.installed == nil)
        write("2.0.3", "12", "bbb")
        updates.noteInstalled(plist: plist, running: running)
        check("a newer one is said", await eventually(3) { updates.installed == "2.0.3" }, updates.installed ?? "nil")
        await capture("installed-dark")
        if let theme = app.theme { await picture(of: InstalledUpdateCard(installed: "2.0.3", theme: theme) {}, "installed-card") }
        Settings.shared.set("appearance.theme", .string("Claude Light"))
        QuitWait.shared.arm(.quit)
        await pause(1)
        await capture("installed-light")
        if let theme = app.theme { await picture(of: QuitWaitList(wait: .shared, theme: theme) {}, "list-light") }
        QuitWait.shared.cancel()
        Settings.shared.set("appearance.theme", nil)
        write("2.0.2", "10", "aaa")
        updates.noteInstalled(plist: plist, running: running)
        check("and put away with it", await eventually(3) { updates.installed == nil })
    }

    /// OVERTERM_DUMP_PNG's picture of an alert, laid out and never run.
    func picture(of alert: NSAlert, _ name: String) async {
        guard let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty else { return }
        alert.layout()
        alert.window.orderFront(nil)
        await pause(0.6)
        app.captureWindow(to: png.replacingOccurrences(of: ".png", with: "-\(name).png"), window: alert.window)
        alert.window.orderOut(nil)
    }

    /// …and of a popover's view, in a window of its own.
    func picture(of view: some View, _ name: String) async {
        guard let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty else { return }
        let window = NSWindow(contentViewController: NSHostingController(rootView: view))
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: app.theme?.isDark == false ? .aqua : .darkAqua)
        window.orderFront(nil)
        await pause(0.6)
        app.captureWindow(to: png.replacingOccurrences(of: ".png", with: "-\(name).png"), window: window)
        window.close()
    }
}
#endif
