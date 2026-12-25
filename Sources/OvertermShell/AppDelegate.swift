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
        if let first = windows.first {
            controller.restore(first)
            for saved in windows.dropFirst() {
                let other = TerminalWindowController()
                other.restore(saved)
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
    /// close was just confirmed, or nothing is open.
    package func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        // Unsaved editor changes ask first, whatever Settings says about tabs
        // (closing the window asks about them itself).
        // A cluster object's YAML with edits not applied counts too: it is never saved.
        // Every window's: the first also says the app's kept YAML edits.
        let open = WindowList.controllers.filter { !$0.closeConfirmed }
        var unsaved: String?
        for (index, controller) in open.enumerated() where unsaved == nil {
            unsaved = controller.unsavedNames(everyWindow: index == 0).first
        }
        if let file = unsaved {
            let alert = NSAlert()
            alert.messageText = "“\(file)” has unsaved changes."
            alert.informativeText =
                "Quitting loses them. " + KeyHints.help("Save it", command: "file.save") + " — or apply a cluster object's YAML — first, or quit anyway."
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Quit Anyway")
            alert.alertStyle = .warning
            guard alert.runModal() == .alertSecondButtonReturn else { return .terminateCancel }
        }
        // A terraform write typed in a pane dies with it (4.8): asked
        // whatever the close setting says; Interrupt cancels the quit.
        let controllers = WindowList.controllers
        let writes = controllers.flatMap { $0.terraformWrites(tabs: $0.store.tabs, path: .quit) }
        if let question = TerraformCloseGuard.question(writes, path: .quit) {
            switch TerminalWindowController.terraformCloseAlert(question).runModal() {
            case .alertFirstButtonReturn:
                // Close Now, once they have stopped, quits again (asked as any quit is).
                controllers.first?.interruptTerraform(writes, path: .quit) { NSApp.terminate(nil) }
                return .terminateCancel
            case .alertSecondButtonReturn:
                break
            default:
                return .terminateCancel
            }
        }
        // A terraform test with real providers runs in the app's group: quitting cuts its cleanup off.
        let tests = TerraformTestResults.shared.goingReal
        if let question = TerraformCloseGuard.testQuestion(tests.map { (name: $0.card.name, since: $0.started) }) {
            let alert = NSAlert()
            alert.messageText = question.title
            alert.informativeText = question.detail
            alert.alertStyle = .critical
            for title in TerraformCloseGuard.testButtons { alert.addButton(withTitle: title) }
            switch alert.runModal() {
            case .alertFirstButtonReturn:
                tests.forEach { $0.stop() }
                return .terminateCancel
            case .alertSecondButtonReturn:
                break
            default:
                return .terminateCancel
            }
        }
        // What Activity suspended stays stopped once Overterm is gone: asked,
        // Resume and Quit the default (docs/design/activity/analysis.md, 6.10).
        // The answer is kept: nothing is continued until every later question
        // has let the quit go (`quitting`), or a Cancel there would leave the
        // app open with what was suspended running again.
        var resumeAtQuit = false
        if let alert = TerminalWindowController.activityQuitAlert() {
            switch alert.runModal() {
            case .alertFirstButtonReturn: resumeAtQuit = true
            case .alertSecondButtonReturn: break
            default: return .terminateCancel
            }
        }
        /// The quit, once nothing else holds it: Resume and Quit's resumes
        /// now — any not continued asked about again, Don't Quit the default.
        func quitting() -> NSApplication.TerminateReply {
            guard resumeAtQuit, let again = TerminalWindowController.activityResumeAtQuit() else { return .terminateNow }
            return again.runModal() == .alertSecondButtonReturn ? .terminateNow : .terminateCancel
        }
        // Overterm's own applies go on, detached (4.7): said, never waited for.
        let applies = TerraformRunRegistry.shared.goingApplies.map { (name: $0.marker.name, since: $0.started) }
        if let question = TerraformCloseGuard.quitQuestion(applies) {
            let alert = NSAlert()
            alert.messageText = question.title
            alert.informativeText = question.detail
            alert.addButton(withTitle: "Quit and Let It Finish")
            alert.addButton(withTitle: "Cancel")
            alert.alertStyle = .warning
            guard alert.runModal() == .alertFirstButtonReturn else { return .terminateCancel }
        }
        // Every window's tabs but a window whose own close just asked.
        let tabs = open.flatMap(\.store.tabs)
        // The Docker pages' live container shells end too, and ask.
        let shells = DockerTerminals.closeSentence(open.reduce(0) { $0 + $1.dockerPage.terminals.live.count })
        guard !tabs.isEmpty, TerminalWindowController.needsCloseConfirmation(tabs, quitting: true) || shells != nil else { return quitting() }
        let windows = open.filter { !$0.store.tabs.isEmpty }.count
        let alert = NSAlert()
        alert.messageText =
            tabs.count == 1
            ? "Quit Overterm?" : windows > 1 ? "Quit Overterm and close \(tabs.count) tabs in \(windows) windows?" : "Quit Overterm and close \(tabs.count) tabs?"
        // What goes on running is named: it may be why this asks (D-16);
        // a checkbox each, by tab (ACT-G1).
        let groups = TerminalWindowController.survivorsByTab(tabs)
        let said = TerminalWindowController.survivorsSaid(groups)
        alert.informativeText =
            TerminalWindowController.closeWarning(for: tabs, quitting: true) + " Tabs come back on the next launch; agents resume their conversation."
            + (shells.map { "\n\n" + $0 } ?? "") + (said.isEmpty ? "" : "\n\n" + said)
        alert.addButton(withTitle: "Quit")
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = .warning
        let boxes = TerminalWindowController.survivorBoxes(groups)
        alert.accessoryView = boxes?.0
        guard alert.runModal() == .alertFirstButtonReturn else { return .terminateCancel }
        let reply = quitting()
        guard reply == .terminateNow, let boxes else { return reply }
        TerminalWindowController.keepUnticked(boxes.1)
        guard boxes.1.contains(where: { $0.0.state == .on }), let controller = open.first(where: { !$0.store.tabs.isEmpty }) else { return reply }
        stopTickedThenQuit(boxes.1, by: controller)
        return .terminateLater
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
        windows.forEach { $0.store.tabs.forEach { $0.terminals.forEach { $0.close() } } }
        // Copies made to be read (a resolved compose config) don't outlive the app.
        NSApp.windows.compactMap { $0.windowController as? TerminalWindowController }.forEach { $0.removeDockerReadCopies() }
        // shutdown/exit to each language server, so none outlives the app.
        LanguageServers.shared.stopAll()
        // The camera buttons' screenshots were kept to be dragged out until now.
        PaneScreenshot.removeAll()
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
