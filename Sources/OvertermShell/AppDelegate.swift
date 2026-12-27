import AppKit
import Combine
import UserNotifications

@MainActor
package final class AppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    /// Starts an end-to-end scenario: set by the app's `main.swift` where the
    /// build has them (`OvertermE2E`), nil in a shipped app.
    package static var e2eStart: (@MainActor (String, TerminalWindowController) -> Void)?

    /// The window in front (TERM-G3): what an action aimed at the app —
    /// Settings, a file from Finder — opens in.
    private var windowController: TerminalWindowController? { WindowList.front }
    /// This launch, as `FirstRun` decided it before anything was written:
    /// a fresh install, an update, or the same version again.
    package private(set) static var launch: FirstRun.Launch = .same
    /// The census's context from the app's windows (`wireActivityCensus`).
    private var activityCensus: AnyCancellable?

    package func applicationDidFinishLaunching(_ notification: Notification) {
        _ = SecureKeyboardEntry.shared  // watching the app's activity and the keyboard from the start
        // A scenario whose environment carries a credential variable stops
        // before any pane could inherit it (analysis 4.5): its names, never
        // their values, as the run's one failed check.
        let refused = AppEnvironment.terraformRefusedCredentials
        if !refused.isEmpty {
            print("E2E FAIL no credential variables — refusing to run with \(refused.joined(separator: ", ")) set; unset them first")
            print("E2E DONE 1")
            fflush(stdout)
            exit(1)
        }
        AppEnvironment.carryOverFormerDefaults()
        // Checkpoints of worktrees removed while Overterm wasn't running.
        Checkpoints.shared.pruneGone()
        // Before anything writes (onboarding 7.2): the session's autosave and
        // the update check below would make a first launch look like an update.
        Self.launch = FirstRun.read(
            defaults: AppEnvironment.defaults, sessionURL: SessionState.defaultURL, settingsURL: Settings.sharedURL,
            current: FirstRun.currentVersion)
        // A fresh install's theme, before the window writes Ghostty's
        // overrides from settings: the first pane already follows macOS.
        FreshInstallSetup.chooseTheme(Self.launch)
        // A fresh install's agents reach only the branch notes' folder of the vault (NOTE-G5).
        FreshInstallSetup.chooseAgentNoteFolders(Self.launch)
        // Settings ▸ Accessibility, before any window draws or animates.
        AccessibilityOptions.start()
        NSApp.mainMenu = MainMenu.build()
        wireQuitWait()
        NSApp.servicesProvider = self
        UNUserNotificationCenter.current().delegate = self
        // Requests started and never saved, from the last run: nothing points
        // at them now (editor tabs aren't restored).
        try? FileManager.default.removeItem(at: APIWorkspace.draftsDirectory)
        // Before any pane: a pane learns the browser's MCP address as it is made.
        BrowserBridge.shared.start()
        // Before any pane too: each one made is the census's context's.
        activityCensus = TerminalWindowController.wireActivityCensus()
        // A drawing an agent made (notes_draw) opens in the front window's editor.
        DrawingConverter.open = { url in
            for window in NSApp.orderedWindows {
                guard let controller = window.windowController as? TerminalWindowController else { continue }
                controller.openNote(url)
                return
            }
        }

        let controller = TerminalWindowController()
        // An isolated run (E2E, layout dump) reads and writes its own support
        // directory — empty unless a test prepared a session there.
        let env = ProcessInfo.processInfo.environment
        // Every window the session kept (TERM-G3) — a file from before them
        // is one window —, only those with a tab to bring back.
        let windows = Settings.shared.restoreTabs ? (SessionState.load()?.windows ?? []).filter(\.restoresAnyTab) : []
        var others: [TerminalWindowController] = []
        // Which conversation each pane's agent goes on with: over all of them, before any starts.
        let beginnings = TerminalWindowController.agentBeginnings(of: windows)
        if let first = windows.first {
            controller.restore(first, beginnings: beginnings[0])
            for (saved, beginnings) in zip(windows, beginnings).dropFirst() {
                let other = TerminalWindowController()
                other.restore(saved, beginnings: beginnings)
                others.append(other)
            }
        } else if AppEnvironment.isIsolated {
            // Never the home folder of whoever runs it: the window follows the
            // first tab's folder, and its panels read what they find there —
            // a scenario's picture once showed the user's own Bruno collection.
            // An empty folder of the run's own unless one is named.
            let start = AppEnvironment.supportDirectory.appendingPathComponent("start", isDirectory: true)
            if env["OVERTERM_E2E_CWD"] == nil, env["OVERTERM_DUMP_CWD"] == nil {
                try? FileManager.default.createDirectory(at: start, withIntermediateDirectories: true)
            }
            let cwd = env["OVERTERM_E2E_CWD"] ?? env["OVERTERM_DUMP_CWD"] ?? start.path
            controller.newTab(in: URL(fileURLWithPath: cwd))
        } else {
            controller.newTab(from: nil)
        }
        GhosttyRuntime.shared.setColorScheme()
        // Saving starts once every window is back: an earlier save would
        // write a file without the windows not restored yet.
        controller.autosaveSession()
        for other in others {
            other.autosaveSession()
            other.showWindow(nil)
        }
        controller.showWindow(nil)
        if !pendingOpen.isEmpty {
            let urls = pendingOpen
            pendingOpen = []
            application(NSApp, open: urls)
        }
        // The Start card (onboarding 7.2): only now, after the window and
        // whatever the session restored; never by itself in an isolated run
        // — the `onboarding` scenario hands it a launch.
        if !AppEnvironment.isIsolated {
            controller.beginStart(Self.launch)
            // A fresh install's panels, once the login shell has said its PATH.
            controller.decideFreshPanels(Self.launch)
        }
        // Every launch, once the window shows.
        FirstRun.remember(FirstRun.currentVersion, in: AppEnvironment.defaults)
        UpdateChecker.shared.checkIfDue()
        // What a crash left of this app's agent containers (an isolated run's scenario calls it itself).
        if !AppEnvironment.isIsolated { TerminalWindowController.sweepAgentContainersAtLaunch() }
        // After an update, the strip's What's New chip (onboarding 7.9):
        // never by itself in an isolated run — a scenario hands it a launch.
        if !AppEnvironment.isIsolated { UpdateChecker.shared.noteLaunch(Self.launch) }
        // The clipboard history: nothing watched and no key taken until
        // Settings ▸ Clipboard turns it on (an isolated run's key and
        // clipboard are its own).
        TerminalWindowController.wireClipboardHistory()
        // The browser key's Passwords…: Settings ▸ Browser, at its passwords.
        BrowserLogins.shared.openSettings = {
            let front = NSApp.orderedWindows.compactMap { $0.windowController as? TerminalWindowController }.first
            front?.showWindow(nil)
            front?.openSettings(.browser, focus: "browser.passwords")
        }
        // The menu bar item, as Settings ▸ General ▸ Menu Bar has it: with
        // "Always" it is there from launch (never in an isolated run).
        MenuBarItem.shared.setNeedsUpdate()
        controller.dumpLayoutIfRequested()
        if let scenario = AppEnvironment.e2eScenario {
            if let start = Self.e2eStart {
                start(scenario, controller)
            } else {
                // A release build without the E2E trait has no scenarios: said
                // and quit at once, rather than a window the run waits on.
                FileHandle.standardError.write(Data("error: this build has no end-to-end scenarios (\(scenario)) — build with CONFIG=debug, or --traits E2E\n".utf8))
                exit(2)
            }
        }
        // What Activity kept and stopped before the last quit or crash (D-29).
        ActivityPersistence.shared.start()
        // Note copies past their week go now and hourly, not only at the
        // next change; all of them when Settings no longer keeps them (NOTE-N8).
        NoteChanges.shared.startSweeping(keeping: Settings.shared.notesKeepChanges)
        // …and, 10 s on, what an earlier Overterm left (D-14): never in an isolated run.
        if !AppEnvironment.isIsolated {
            Task { [weak controller] in
                await controller?.activityRestoreAtLaunch()
                try? await Task.sleep(for: TerminalWindowController.launchCheckDelay)
                await controller?.leftBehindAtLaunch()
            }
        }

        // An isolated run stays in the background: it must not take the
        // keyboard from whatever the user is doing.
        if AppEnvironment.isIsolated {
            controller.window?.orderFrontRegardless()
        } else {
            NSApp.activate(ignoringOtherApps: true)
        }
    }

    /// Quitting closes every tab: always confirmed — unless the window's own
    /// close was just confirmed, or nothing is open. While an agent's turn
    /// runs, the question's first button waits for it (`QuitWait`); the
    /// wait's own end asks only what is new since it was armed.
    package func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        let wait = QuitWait.shared
        // Every window's: the first also says the app's kept YAML edits.
        let open = WindowList.controllers.filter { !$0.closeConfirmed }
        // Armed, a quit is the wait's end or the person's Quit Now.
        let armed = wait.isArmed && !Self.isLogOut
        let purpose = Self.requested ?? (armed ? wait.purpose : .quit)
        Self.relaunching = purpose == .relaunch
        if armed, !wait.isEnding {
            guard Self.ask(Self.quitNowAlert(wait.facts, purpose: purpose)) == .alertFirstButtonReturn else { return .terminateCancel }
        }
        guard askFirst(open, answered: armed ? wait.answered : nil) else { return .terminateCancel }
        // Every window's tabs but a window whose own close just asked.
        let tabs = open.flatMap(\.store.tabs)
        // The Docker pages' live container shells end too, and ask.
        let shellCount = Self.liveShells(open)
        if armed, shellCount <= wait.answered.shells {
            return settleQuit(survivorBoxes, open: open)
        }
        let shells = DockerTerminals.closeSentence(shellCount)
        // Closed a moment ago and still running: they end now, and are named.
        let closing = open.flatMap(\.store.closing)
        let live = tabs + closing.map(\.tab)
        guard !tabs.isEmpty, TerminalWindowController.needsCloseConfirmation(live, quitting: true) || shells != nil else { return quitting() }
        // What goes on running is named: it may be why this asks (D-16);
        // a checkbox each, by tab (ACT-G1).
        let groups = TerminalWindowController.survivorsByTab(live)
        let boxes = TerminalWindowController.survivorBoxes(groups)
        TerminalWindowController.tick(boxes?.1 ?? [], as: closing)
        // Never at a log-out, a restart or a shut-down: waiting would cancel it.
        let facts = Self.isLogOut || armed ? QuitWhenDone.Facts() : TerminalWindowController.quitFacts()
        let alert = Self.quitAlert(
            tabs: tabs, windows: open.filter { !$0.store.tabs.isEmpty }.count, facts: facts, shells: shells, closing: closing.map(\.tab.title),
            survivors: TerminalWindowController.survivorsSaid(groups), purpose: purpose)
        alert.accessoryView = boxes?.0
        let answer = Self.ask(alert)
        if !facts.turns.isEmpty {
            if answer == .alertFirstButtonReturn {
                arm(purpose, open: open, boxes: boxes?.1 ?? [])
                return .terminateCancel
            }
            guard answer == .alertSecondButtonReturn else { return .terminateCancel }
        } else {
            guard answer == .alertFirstButtonReturn else { return .terminateCancel }
        }
        return settleQuit(boxes?.1 ?? [], open: open)
    }

    /// The quit question. While a turn runs, waiting for it is the default,
    /// and the button beside it says Now.
    package static func quitAlert(
        tabs: [Tab], windows: Int, facts: QuitWhenDone.Facts, shells: String?, closing: [String] = [], survivors: String, purpose: QuitWhenDone.Purpose = .quit
    ) -> NSAlert {
        let verb = purpose == .quit ? "Quit" : "Relaunch"
        let alert = NSAlert()
        alert.messageText =
            tabs.count == 1
            ? "\(verb) Overterm?"
            : windows > 1 ? "\(verb) Overterm and close \(tabs.count) tabs in \(windows) windows?" : "\(verb) Overterm and close \(tabs.count) tabs?"
        let question = QuitWhenDone.question(facts, queued: TerminalWindowController.queuedPrompts())
        alert.informativeText =
            [
                question, TerminalWindowController.closeWarning(for: tabs, quitting: true) + " Tabs come back on the next launch; agents resume their conversation.",
                closing.isEmpty ? nil : CloseGrace.ending(closing), shells, survivors.isEmpty ? nil : survivors,
            ].compactMap { $0 }.joined(separator: "\n\n")
        if question != nil {
            alert.addButton(withTitle: "\(verb) When Agents Finish")
            alert.addButton(withTitle: "\(verb) Now")
        } else {
            alert.addButton(withTitle: verb)
        }
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = .warning
        return alert
    }

    /// ⌘Q, or the chip's Quit Now, while a quit waits.
    package static func quitNowAlert(_ facts: QuitWhenDone.Facts, purpose: QuitWhenDone.Purpose) -> NSAlert {
        let verb = purpose == .quit ? "Quit" : "Relaunch"
        let alert = NSAlert()
        alert.messageText = "\(verb) now?"
        let busy = facts.turns + facts.asking
        alert.informativeText =
            busy.isEmpty
            ? "No agent is working any more."
            : "\(QuitWhenDone.listed(busy)) \(busy.count == 1 ? "hasn't" : "haven't") finished: this cuts \(busy.count == 1 ? "it" : "them") off. Cancel goes on waiting."
        alert.addButton(withTitle: "\(verb) Now")
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = .warning
        return alert
    }

    /// How a quit's questions are put: a modal alert; a scenario answers here.
    package static var ask: (NSAlert) -> NSApplication.ModalResponse = { $0.runModal() }

    /// The quit running is part of a log-out, a restart or a shut-down.
    private static var isLogOut: Bool {
        let event = NSAppleEventManager.shared().currentAppleEvent
        // 'why?', the quit event's reason (kAEQuitReason).
        return QuitWhenDone.isLogOut(reason: event?.attributeDescriptor(forKeyword: QuitWhenDone.code("why?"))?.enumCodeValue)
    }

    /// The quit under way starts Overterm again once it is gone.
    package private(set) static var relaunching = false
    /// What the button that asked for the quit under way wants; nil for ⌘Q.
    private static var requested: QuitWhenDone.Purpose?
    /// The survivors' checkboxes as they were when the wait was armed.
    private var survivorBoxes: [(NSButton, ActivitySurvivors.Survivor)] = []
    /// Resume and Quit, answered: nothing is continued until every question
    /// has let the quit go (`quitting`), or a Cancel there would leave the
    /// app open with what was suspended running again.
    private var resumeAtQuit = false

    private static func liveShells(_ open: [TerminalWindowController]) -> Int { open.reduce(0) { $0 + $1.dockerPage.terminals.live.count } }

    /// Everything a quit asks before its own question, each in its turn:
    /// unsaved edits, terraform writes and tests, what Activity stopped,
    /// applies. With `answered` — a wait's end — only what is new since.
    /// False: the app stays.
    private func askFirst(_ open: [TerminalWindowController], answered: QuitWhenDone.Answered?) -> Bool {
        // Unsaved editor changes ask first, whatever Settings says about tabs
        // (closing the window asks about them itself).
        // A cluster object's YAML with edits not applied counts too: it is never saved.
        var unsaved: String?
        for (index, controller) in open.enumerated() where unsaved == nil {
            if let answered {
                unsaved = answered.newlyUnsaved(controller.unsavedMarks(everyWindow: index == 0)).first
            } else {
                unsaved = controller.unsavedNames(everyWindow: index == 0).first
            }
        }
        if let file = unsaved {
            let alert = NSAlert()
            alert.messageText = "“\(file)” has unsaved changes."
            alert.informativeText =
                "Quitting loses them. " + KeyHints.help("Save it", command: "file.save") + " — or apply a cluster object's YAML — first, or quit anyway."
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Quit Anyway")
            alert.alertStyle = .warning
            guard Self.ask(alert) == .alertSecondButtonReturn else { return false }
        }
        // A terraform write typed in a pane dies with it (4.8): asked
        // whatever the close setting says; Interrupt cancels the quit.
        let controllers = WindowList.controllers
        let writes = controllers.flatMap { $0.terraformWrites(tabs: $0.store.liveTabs, path: .quit) }
            .filter { answered?.writes.contains($0.pid) != true }
        if let question = TerraformCloseGuard.question(writes, path: .quit) {
            switch Self.ask(TerminalWindowController.terraformCloseAlert(question)) {
            case .alertFirstButtonReturn:
                // Close Now, once they have stopped, quits again (asked as any quit is).
                controllers.first?.interruptTerraform(writes, path: .quit) { NSApp.terminate(nil) }
                return false
            case .alertSecondButtonReturn:
                break
            default:
                return false
            }
        }
        // A terraform test with real providers runs in the app's group: quitting cuts its cleanup off.
        let tests = TerraformTestResults.shared.goingReal.filter { answered?.tests.contains(Self.key($0.card.name, $0.started)) != true }
        if let question = TerraformCloseGuard.testQuestion(tests.map { (name: $0.card.name, since: $0.started) }) {
            let alert = NSAlert()
            alert.messageText = question.title
            alert.informativeText = question.detail
            alert.alertStyle = .critical
            for title in TerraformCloseGuard.testButtons { alert.addButton(withTitle: title) }
            switch Self.ask(alert) {
            case .alertFirstButtonReturn:
                tests.forEach { $0.stop() }
                return false
            case .alertSecondButtonReturn:
                break
            default:
                return false
            }
        }
        // What Activity suspended stays stopped once Overterm is gone: asked,
        // Resume and Quit the default (docs/design/activity/analysis.md, 6.10).
        if answered.map({ !Self.suspendedNow().isSubset(of: $0.suspended) }) ?? true {
            resumeAtQuit = false
            if let alert = TerminalWindowController.activityQuitAlert() {
                switch Self.ask(alert) {
                case .alertFirstButtonReturn: resumeAtQuit = true
                case .alertSecondButtonReturn: break
                default: return false
                }
            }
        }
        // Overterm's own applies go on, detached (4.7): said, never waited for.
        let applies = TerraformRunRegistry.shared.goingApplies.filter { answered?.applies.contains(Self.key($0.marker.name, $0.started)) != true }
            .map { (name: $0.marker.name, since: $0.started) }
        if let question = TerraformCloseGuard.quitQuestion(applies) {
            let alert = NSAlert()
            alert.messageText = question.title
            alert.informativeText = question.detail
            alert.addButton(withTitle: "Quit and Let It Finish")
            alert.addButton(withTitle: "Cancel")
            alert.alertStyle = .warning
            guard Self.ask(alert) == .alertFirstButtonReturn else { return false }
        }
        return true
    }

    private static func key(_ name: String, _ since: Date) -> String { "\(name)@\(since.timeIntervalSince1970)" }

    private static func suspendedNow() -> Set<String> {
        Set(ActivityHeld.shared.stillStopped().map { "\($0.identity.pid)@\($0.identity.start)" })
    }

    /// The quit, once nothing else holds it: Resume and Quit's resumes
    /// now — any not continued asked about again, Don't Quit the default.
    private func quitting() -> NSApplication.TerminateReply {
        guard resumeAtQuit, let again = TerminalWindowController.activityResumeAtQuit() else { return .terminateNow }
        return Self.ask(again) == .alertSecondButtonReturn ? .terminateNow : .terminateCancel
    }

    /// The unticked kept, the ticked stopped, and the quit goes.
    private func settleQuit(_ boxes: [(NSButton, ActivitySurvivors.Survivor)], open: [TerminalWindowController]) -> NSApplication.TerminateReply {
        let reply = quitting()
        guard reply == .terminateNow else { return reply }
        TerminalWindowController.keepUnticked(boxes)
        guard boxes.contains(where: { $0.0.state == .on }), let controller = open.first(where: { !$0.store.tabs.isEmpty }) else { return reply }
        stopTickedThenQuit(boxes, by: controller)
        return .terminateLater
    }

    // MARK: Quit When Agents Finish (QuitWait)

    /// The wait armed, with what was answered up to now.
    private func arm(_ purpose: QuitWhenDone.Purpose, open: [TerminalWindowController], boxes: [(NSButton, ActivitySurvivors.Survivor)]) {
        survivorBoxes = boxes
        var unsaved: [String: Int] = [:]
        for (index, controller) in open.enumerated() { unsaved.merge(controller.unsavedMarks(everyWindow: index == 0)) { _, new in new } }
        let writes = WindowList.controllers.flatMap { $0.terraformWrites(tabs: $0.store.liveTabs, path: .quit) }
        QuitWait.shared.arm(
            purpose,
            answered: QuitWhenDone.Answered(
                unsaved: unsaved, writes: Set(writes.map(\.pid)), tests: Set(TerraformTestResults.shared.goingReal.map { Self.key($0.card.name, $0.started) }),
                suspended: Self.suspendedNow(), applies: Set(TerraformRunRegistry.shared.goingApplies.map { Self.key($0.marker.name, $0.started) }),
                shells: Self.liveShells(open)))
    }

    /// Quit When Agents Finish without the quit's own question: the menu's,
    /// the update chip's, a last window's close. What asks before any quit
    /// still asks. Nothing working: the ordinary quit, asked as ever.
    package func quitWhenAgentsFinish(_ purpose: QuitWhenDone.Purpose, survivors: [(NSButton, ActivitySurvivors.Survivor)] = []) {
        guard !TerminalWindowController.quitFacts().turns.isEmpty else { return quitNow(purpose) }
        let open = WindowList.controllers
        guard askFirst(open, answered: nil) else { return }
        arm(purpose, open: open, boxes: survivors)
    }

    /// Quits, or relaunches, through every question a quit asks.
    package func quitNow(_ purpose: QuitWhenDone.Purpose) {
        Self.requested = purpose
        Self.terminate()
        // Still here: the person kept the app.
        Self.requested = nil
    }

    /// The app's own quit; a scenario records it.
    package static var terminate: () -> Void = { NSApp.terminate(nil) }

    /// Overterm ▸ Quit When Agents Finish: ticked while it waits, and then
    /// puts the wait away.
    @objc package func quitWhenAgentsFinish(_ sender: Any?) {
        if QuitWait.shared.isArmed { return QuitWait.shared.cancel() }
        quitWhenAgentsFinish(.quit)
    }

    package func wireQuitWait() {
        let wait = QuitWait.shared
        wait.read = { TerminalWindowController.quitFacts() }
        wait.finish = { _ in Self.terminate() }
        wait.select = { id in WindowList.owner(ofTab: id)?.reveal(tabID: id) }
        wait.quitNow = { [weak self] in self?.quitNow($0) }
        wait.quitWhenDone = { [weak self] in self?.quitWhenAgentsFinish($0) }
        wait.onChange = { Self.quitWaitChanged() }
    }

    /// The Quit item says Now while a quit waits; the queued prompts held
    /// for it go on once it is put away.
    private static func quitWaitChanged() {
        let armed = QuitWait.shared.isArmed
        let items = NSApp.mainMenu?.items.first?.submenu?.items ?? []
        items.first { $0.identifier?.rawValue == "app.quit" }?.title = armed ? "Quit Now…" : "Quit Overterm"
        WindowList.controllers.forEach { $0.drainPromptQueues() }
    }

    /// How long the quit waits for what was ticked to be read again.
    package static let quitStopLimit: Duration = .seconds(3)

    /// The ticked stopped before the app goes (ACT-G1): read again and
    /// asked of the policy by `controller`, sent, then the quit goes on.
    /// No census within `quitStopLimit`: nothing is sent, and it quits.
    private func stopTickedThenQuit(_ boxes: [(NSButton, ActivitySurvivors.Survivor)], by controller: TerminalWindowController) {
        let deadline = ContinuousClock.now + Self.quitStopLimit
        let replied = QuitReply()
        Task { @MainActor in
            _ = await controller.stopTicked(boxes, before: deadline)
            replied.once()
        }
        Task { @MainActor in
            try? await Task.sleep(for: Self.quitStopLimit + .milliseconds(200))
            replied.once()
        }
    }

    package func applicationWillTerminate(_ notification: Notification) {
        SecureKeyboardEntry.shared.release()
        AgentTurnAwake.shared.releaseAll()
        endRun()
        if Self.relaunching { Relauncher.launchAfterQuit() }
    }

    /// What quitting ends, so nothing Overterm started outlives it: at
    /// quit, and at the end of an end-to-end scenario, which exits without
    /// quitting (`E2ERunner.start`).
    package func endRun() {
        // Save first: the autosave is debounced and would miss a quick quit.
        // With each pane's text — unless closing the window already did.
        // Every window's part first, then the panes: one window's save must
        // find the others' still there.
        let windows = WindowList.controllers
        windows.forEach { $0.saveFinalSession() }
        windows.forEach { $0.store.liveTabs.forEach { $0.terminals.forEach { $0.close() } } }
        // Copies made to be read (a resolved compose config) don't outlive the app.
        NSApp.windows.compactMap { $0.windowController as? TerminalWindowController }.forEach { $0.removeDockerReadCopies() }
        // shutdown/exit to each language server, so none outlives the app.
        LanguageServers.shared.stopAll()
        // The camera buttons' screenshots were kept to be dragged out until now.
        PaneScreenshot.removeAll()
        // The consoles of the database connections that weren't saved.
        DatabaseModel.removeRunConsoles()
        // Each database tunnel's ssh, or it outlives the app.
        SSHTunnel.closeAll()
        MCPClient.terminateAll()
        // The API client's mock servers, whichever window started them.
        APIMockServer.stopAll()
        // The containers' names' proxy (Settings ▸ Docker ▸ Domains).
        DockerDomains.shared.stop()
        // A volume's helpers, while a remote engine's forward is still open.
        DockerHelpers.removeAll(waiting: 2)
        // Every Kubernetes port-forward, before its kubectl is closed below:
        // none is started again.
        KubeForwards.shared.stopAll()
        // Every long-lived child Overterm started (a remote engine's ssh
        // forward, each context's kubectl proxy and port-forwards), by its own pid.
        ManagedProcess.closeAll()
        // A kubectl auth can-i still asking, with its exec plugin: its group.
        KubeProcessRun.stopAll()
        // A scenario's detached applies (never the user's: those go on, 4.7).
        if AppEnvironment.guardsTerraform { TerraformRunRegistry.shared.goingApplies.forEach { $0.stop() } }
        // A validate or fmt still running, with the providers it started: its group.
        TerraformRun.stopAll()
        // The proxies' sockets' folder, once kubectl is gone.
        KubeSocketFolder.app.remove()
        // The Kubernetes objects' copies the editor had open (`y`).
        KubeManifestEdits.removeAll()
        // A scan's Scout, or it outlives the app.
        DockerScoutScans.shared.cancelAll()
        BrowserBridge.shared.stop()
    }

    /// File ▸ New Window (⌘N, TERM-G3): another window beside the one in
    /// front, a tab in it. Reached from any window: the menu's target is
    /// the responder chain, which ends here.
    @objc package func newWindow(_ sender: Any?) {
        TerminalWindowController.openWindow(beside: windowController)
    }

    /// Overterm ▸ Settings… (⌘,): the Settings tab.
    @objc package func showSettings(_ sender: Any?) {
        windowController?.openSettings()
    }

    @objc package func showChangelog(_ sender: Any?) {
        ChangelogWindowController.shared.show()
    }

    /// Help ▸ Keyboard Shortcuts: Settings, on its shortcuts.
    @objc package func showKeyboardShortcuts(_ sender: Any?) {
        windowController?.openSettings(.shortcuts)
    }

    /// Help ▸ What's New in …: Settings ▸ About at its changelog — every
    /// version's entry since the last run — and the chip put away.
    @objc package func showWhatsNew(_ sender: Any?) {
        windowController?.showWhatsNew()
    }

    /// Help ▸ Overterm on GitHub: the repository, in the default browser
    /// (never from an isolated run).
    @objc package func openGitHub(_ sender: Any?) {
        guard !AppEnvironment.isIsolated else { return }
        NSWorkspace.shared.open(Self.gitHubURL)
    }

    package static let gitHubURL = URL(string: "https://github.com/\(UpdateChecker.repository)")!

    /// Settings ▸ About, checking.
    @objc package func checkForUpdates(_ sender: Any?) {
        windowController?.openSettings(.about)
        Task { await UpdateChecker.shared.check() }
    }

    /// The Dock icon's menu: the tabs that need you, the most urgent first.
    package func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
        DockMenu.menu(tabs: WindowList.tabs(first: windowController)) { id in WindowList.owner(ofTab: id)?.reveal(tabID: id) }
    }

    /// Finder's Open With, a drop on the Dock icon, an overterm: link — or,
    /// as a browser, a web link from another app: full size, locked, in the
    /// window in front (`openOutsideLink`). An isolated run takes no link.
    package func application(_ application: NSApplication, open urls: [URL]) {
        // Opened by a file or a link: they come before the window does.
        guard let windowController else { return pendingOpen += urls }
        let (web, other) = BrowserDefault.split(urls)
        let files = other.filter(\.isFileURL)
        if !files.isEmpty { windowController.open(files) }
        // One link at a time, and never in an isolated run: the user's own
        // links aren't a test's.
        if !AppEnvironment.isIsolated, let link = other.first(where: OvertermLink.isOne) { windowController.open(link: link.absoluteString) }
        guard BrowserDefault.takesLinks(isolated: AppEnvironment.isIsolated) else { return }
        for url in web { (WindowList.front ?? windowController).openOutsideLink(url) }
    }

    /// What Overterm was opened with, before there was a window to open it in.
    private var pendingOpen: [URL] = []

    /// Finder's "New Overterm Tab Here" (Info.plist NSServices): the
    /// selected files and folders, as for Open With.
    @objc package func newTabHere(_ pasteboard: NSPasteboard, userData: String?, error: AutoreleasingUnsafeMutablePointer<NSString>) {
        let urls = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        guard !urls.isEmpty else {
            error.pointee = "No files or folders to open." as NSString
            return
        }
        windowController?.open(urls)
    }

    /// Overterm ▸ About Overterm. The menu item has no target: the action
    /// reaches the app's delegate after the windows' responders.
    @objc package func showAbout(_ sender: Any?) {
        AboutPanel.show()
    }

    /// Returning to the app is "seeing" the selected tab.
    package func applicationDidBecomeActive(_ notification: Notification) {
        windowController?.windowDidBecomeKey(notification)
        // Overterm may have been replaced on disk meanwhile.
        UpdateChecker.shared.noteInstalled()
    }

    /// Clicking a tab's notification brings that tab up. nonisolated: the
    /// system may call it off the main thread, and this conformance's
    /// isolation check would trap there (as AttentionNotifier's completion
    /// did); the tab is revealed on the main thread.
    package nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let id = (response.notification.request.content.userInfo[AttentionNotifier.tabIDKey] as? String).flatMap(UUID.init(uuidString:))
        // Its buttons answer the agent (AGT-U9, D-12 (b)): read here, as
        // plain values, and handed to the main thread.
        let answer = NotificationAnswers.response(
            action: response.actionIdentifier, text: (response as? UNTextInputNotificationResponse)?.userText,
            defaultIdentifier: UNNotificationDefaultActionIdentifier, dismissIdentifier: UNNotificationDismissActionIdentifier)
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                // The window holding the tab, whichever is in front (TERM-G3).
                if let id { (WindowList.owner(ofTab: id) ?? self.windowController)?.handleNotification(answer, tabID: id) }
            }
        }
        completionHandler()
    }

    package func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

extension AppDelegate: NSMenuItemValidation {
    package func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        if menuItem.action == #selector(quitWhenAgentsFinish(_:)) { menuItem.state = QuitWait.shared.isArmed ? .on : .off }
        return true
    }
}

/// The answer to a quit held with `.terminateLater`, given once.
@MainActor
private final class QuitReply {
    private var given = false

    func once() {
        guard !given else { return }
        given = true
        NSApp.reply(toApplicationShouldTerminate: true)
    }
}
