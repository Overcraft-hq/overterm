#if E2E
import AppKit
import Carbon.HIToolbox
import SwiftUI
import CryptoKit
import GhosttyKit
import UniformTypeIdentifiers

/// End-to-end scenarios, run inside the real app: `OVERTERM_E2E=<scenario>`.
///
/// Each drives the product the way a person would — key events into the
/// terminal, menu actions, clicks on sheet buttons — but only ever into its
/// own window (events go through `window.sendEvent`, never the system
/// queue), in an isolated run (see AppEnvironment). It prints one line per
/// check (`E2E PASS …` / `E2E FAIL …`), then `E2E DONE <failures>`, and exits
/// with the failure count. Tests/OvertermE2ETests launches one process per
/// scenario and asserts on that.
@MainActor
package final class E2ERunner {
    package static let scenarios: [String: (E2ERunner) async -> Void] = [
        "terminal": { await $0.terminal() },
        "tabs": { await $0.tabs() },
        "rename": { await $0.rename() },
        "pin": { await $0.pin() },
        "close": { await $0.close() },
        "editor": { await $0.editorScenario() },
        "api": { await $0.apiScenario() },
        "apiImport": { await $0.apiImportScenario() },
        "apiGraphQL": { await $0.apiGraphQLScenario() },
        "apiMCP": { await $0.apiMCPScenario() },
        "apiGRPC": { await $0.apiGRPCScenario() },
        "apiWebSocket": { await $0.apiWebSocketScenario() },
        "notes": { await $0.notesScenario() },
        "drawing": { await $0.drawingScenario() },
        "review": { await $0.reviewScenario() },
        "reviewPerf": { await $0.reviewPerfScenario() },
        "dockerPerf": { await $0.dockerPerfScenario() },
        "database": { await $0.databaseScenario() },
        "databaseOps": { await $0.databaseOpsScenario() },
        "databaseOpsClickHouse": { await $0.databaseOpsClickHouseScenario() },
        "databaseOpsKinds": { await $0.databaseOpsKindsScenario() },
        "storage": { await $0.storageScenario() },
        "redis": { await $0.redisScenario() },
        "observability": { await $0.observabilityScenario() },
        "mongodb": { await $0.mongoScenario() },
        "mongoOps": { await $0.mongoOpsScenario() },
        "suspend": { await $0.suspendScenario() },
        "copyMode": { await $0.copyModeScenario() },
        "activity": { await $0.activityScenario() },
        "activityPerf": { await $0.activityPerfScenario() },
        "databaseAgent": { await $0.databaseAgentScenario() },
        "databaseTunnel": { await $0.databaseTunnelScenario() },
        "sessionGroups": { await $0.sessionGroupsScenario() },
        "fullScreen": { await $0.fullScreenScenario() },
        "imagePaste": { await $0.imagePasteScenario() },
        "sidebarPanels": { await $0.sidebarPanelsScenario() },
        "closeKeys": { await $0.closeKeysScenario() },
        "editorZed": { await $0.editorZedScenario() },
        "fileActions": { await $0.fileActionsScenario() },
        "browser": { await $0.browserScenario() },
        "browserHosts": { await $0.browserHostsScenario() },
        "browserPage": { await $0.browserPageScenario() },
        "diff": { await $0.diffScenario() },
        "branchDiff": { await $0.branchDiffScenario() },
        "why": { await $0.whyScenario() },
        "diffStyle": { await $0.diffStyleScenario() },
        "layout": { await $0.layout() },
        "session": { await $0.session() },
        "windows": { await $0.windowsScenario() },
        "task": { await $0.task() },
        "onboarding": { await $0.onboardingScenario() },
        "snippets": { await $0.snippetsScenario() },
        "runOnFile": { await $0.runOnFileScenario() },
        "attention": { await $0.attention() },
        "tabSigns": { await $0.tabSignsScenario() },
        "marks": { await $0.marks() },
        "showcase": { await $0.showcase() },
        "palette": { await $0.paletteScenario() },
        "reorder": { await $0.reorder() },
        "info": { await $0.info() },
        "claude": { await $0.claudeInfo() },
        "disk": { await $0.diskInfo() },
        "diskPage": { await $0.diskPageScenario() },
        "diskReclaim": { await $0.diskReclaimScenario() },
        "diskAgents": { await $0.diskAgentsScenario() },
        "diskLow": { await $0.diskLowScenario() },
        "diskGrew": { await $0.diskGrewScenario() },
        "diskPerf": { await $0.diskPerfScenario() },
        "follow": { await $0.follow() },
        "spotlight": { await $0.spotlightScenario() },
        "searchResults": { await $0.searchResultsScenario() },
        "link": { await $0.linkScenario() },
        "cleanup": { await $0.cleanupScenario() },
        "splits": { await $0.splitsScenario() },
        "pullRequest": { await $0.pullRequestScenario() },
        "pullRequestInbox": { await $0.pullRequestInboxScenario() },
        "keyboard": { await $0.keyboardScenario() },
        "accessibilityAudit": { await $0.accessibilityAuditScenario() },
        "editorBeside": { await $0.editorBesideScenario() },
        "filePreview": { await $0.filePreviewScenario() },
        "model3D": { await $0.model3DScenario() },
        "mcpApprovals": { await $0.mcpApprovalsScenario() },
        "agentTask": { await $0.agentTaskScenario() },
        "overview": { await $0.overviewScenario() },
        "peek": { await $0.peekScenario() },
        "peekFilter": { await $0.peekFilterScenario() },
        "quitWhenDone": { await $0.quitWhenDoneScenario() },
        "closeGrace": { await $0.closeGraceScenario() },
        "scrollback": { await $0.scrollbackScenario() },
        "openFromFinder": { await $0.openFromFinderScenario() },
        "sessions": { await $0.sessionsScenario() },
        "settings": { await $0.settingsScenario() },
        "themes": { await $0.themesScenario() },
        "usage": { await $0.usageScenario() },
        "updates": { await $0.updatesScenario() },
        "performance": { await $0.performanceScenario() },
        "bigFiles": { await $0.bigFilesScenario() },
        "clipboard": { await $0.clipboardScenario() },
        "clipboardHistory": { await $0.clipboardHistoryScenario() },
        "openWith": { await $0.openWithScenario() },
        "dropFiles": { await $0.dropFilesScenario() },
        "groups": { await $0.groupsScenario() },
        "groupSwitcher": { await $0.groupSwitcherScenario() },
        "blocks": { await $0.blocksScenario() },
        "inbox": { await $0.inboxScenario() },
        "askAgent": { await $0.askAgentScenario() },
        "dropSplit": { await $0.dropSplitScenario() },
        "overgit": { await $0.overgitScenario() },
        "overgitGit": { await $0.overgitGitScenario() },
        "appearance": { await $0.appearanceScenario() },
        "chrome": { await $0.chromeScenario() },
        "overgitWork": { await $0.overgitWorkScenario() },
        "gitFailures": { await $0.gitFailuresScenario() },
        "gitCommands": { await $0.gitCommandsScenario() },
        "gitConflicts": { await $0.gitConflictsScenario() },
        "stack": { await $0.stackScenario() },
        "simulator": { await $0.simulatorScenario() },
        "simulatorAgent": { await $0.simulatorAgentScenario() },
        "docker": { await $0.dockerScenario() },
        "kubernetes": { await $0.kubernetesScenario() },
        "kubernetesCharts": { await $0.kubernetesChartsScenario() },
        "kubernetesPerf": { await $0.kubernetesPerfScenario() },
        "kubernetesOverview": { await $0.kubernetesOverviewScenario() },
        "kubernetesScale": { await $0.kubernetesScaleScenario() },
        "kubernetesGitOpsMarks": { await $0.kubernetesGitOpsMarksScenario() },
        "terraform": { await $0.terraformScenario() },
        "terraformRoots": { await $0.terraformRootsScenario() },
        "terraformAgents": { await $0.terraformAgentsScenario() },
        "agents": { await $0.agentsScenario() },
        "overtermCLI": { await $0.overtermCLIScenario() },
        "terraformPlan": { await $0.terraformPlanScenario() },
        "terraformPerf": { await $0.terraformPerfScenario() },
        "terraformApply": { await $0.terraformApplyScenario() },
        "throughput": { await $0.throughputScenario() },
    ]

    package let app: TerminalWindowController
    private var failures = 0
    /// What the last read of the window that found nothing saw — the
    /// window's size and how many lines it read, never the text (a
    /// scenario reveals a Secret's value) unless OVERTERM_E2E_READ=1 —
    /// said beside the next check that fails without saying why.
    package var unread: String?
    /// Whether a failure after that read may save a picture of the window
    /// (`pictureOfFailure`): not when the read was made while a Secret's
    /// value may show.
    package var unreadPicture = false
    /// Whether that read was made at Vision's fast level because this Mac
    /// can't build the accurate model (CI's virtual Mac): a check that
    /// fails after it is unverified, not failed — the fast level misreads
    /// too much to say text isn't drawn ("2/3 ready" as "213 ready").
    package var unreadFast = false
    /// Checks a fast read couldn't verify (`unreadFast`).
    private var unverified = 0
    /// While a part may draw a Secret's value: a read that found nothing
    /// says none of what it read, and no picture of the window is saved.
    package var withholdPictures = false
    /// How many pictures of the window this run has saved.
    package var picturesSaved = 0
    /// Scratch space for this run; removed at the end.
    package let scratch = FileManager.default.temporaryDirectory
        .appendingPathComponent("overterm-e2e-\(UUID().uuidString)", isDirectory: true)

    package init(app: TerminalWindowController) {
        self.app = app
    }

    package static func start(_ name: String, app: TerminalWindowController) {
        let runner = E2ERunner(app: app)
        E2ERealKeys.keepOut()
        Task { @MainActor in
            try? FileManager.default.createDirectory(at: runner.scratch, withIntermediateDirectories: true)
            runner.announceRun()
            // Photographing (README's pictures): every scenario in one
            // fixed frame, so the pictures match whichever scenario took them.
            if ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"]?.isEmpty == false { await runner.photoFrame() }
            // OVERTERM_E2E_BACKGROUND=1: the app behind another, as when a
            // person uses the Mac during a run — what a scenario must not depend on.
            if ProcessInfo.processInfo.environment["OVERTERM_E2E_BACKGROUND"] == "1" {
                await runner.pause(1)
                await runner.stepBack()
                // And kept there: activated later (a launch's own), stepped back again.
                NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
                    MainActor.assumeIsolated { NSApp.deactivate() }
                }
            }
            // The agent tools that ask (AgentToolGate) answered as a person would, unless a check pauses it.
            E2EToolQuestions.start()
            if let scenario = scenarios[name] {
                await scenario(runner)
            } else {
                runner.check("scenario exists", false, "unknown scenario \(name)")
            }
            await runner.endRun()
            try? FileManager.default.removeItem(at: runner.scratch)
            if runner.unverified > 0 {
                runner.note("\(runner.unverified) checks unverified: Vision's accurate model can't be built on this Mac, and its fast level misreads")
            }
            print("E2E DONE \(runner.failures)")
            fflush(stdout)
            exit(Int32(min(runner.failures, 100)))
        }
    }

    /// What quitting ends, ended — a scenario exits rather than quits, and
    /// `applicationWillTerminate` would never run: each context's kubectl
    /// proxy, a port-forward, an ssh forward outlived every scenario,
    /// reparented to launchd. Then checked gone, by the pids it started;
    /// and the run's support folder removed, unless the test handed one in.
    package func endRun() async {
        let started = ManagedProcess.liveProcesses
        let asking = KubeProcessRun.livePIDs
        (NSApp.delegate as? AppDelegate)?.endRun()
        if !started.isEmpty || !asking.isEmpty {
            let gone = await eventually(10) {
                started.allSatisfy { !$0.isRunning } && ManagedProcess.livePIDs.isEmpty && KubeProcessRun.livePIDs.isEmpty
                    && asking.allSatisfy { kill($0, 0) != 0 }
            }
            check(
                "at the end, every child it started is gone", gone,
                "running: \(started.filter(\.isRunning).map(\.pid) + ManagedProcess.livePIDs + KubeProcessRun.livePIDs)")
        }
        // And nothing else of the run's: its marker, a stand-in's record, a sign (10.5).
        await checkNothingLeftRunning()
        if AppEnvironment.ownsSupportDirectory {
            try? FileManager.default.removeItem(at: AppEnvironment.supportDirectory)
        }
    }

    // MARK: Primitives

    /// A measurement, printed whether or not a check passes.
    package func note(_ text: String) {
        print("E2E INFO \(text)")
        fflush(stdout)
    }

    package func check(_ name: String, _ ok: Bool, _ detail: @autoclosure () -> String = "") {
        if !ok, let unread, unreadFast {
            unverified += 1
            self.unread = nil
            unreadPicture = false
            unreadFast = false
            print("E2E UNVERIFIED \(name) — \(unread), at Vision's fast level")
            fflush(stdout)
            return
        }
        if !ok { failures += 1 }
        var said = ok ? "" : detail()
        if !ok, var unread {
            if unreadPicture, let path = pictureOfFailure() { unread += " — \(path)" }
            said += said.isEmpty ? unread : " (\(unread))"
        }
        unread = nil
        unreadPicture = false
        unreadFast = false
        let suffix = ok ? "" : " — \(said)"
        print("E2E \(ok ? "PASS" : "FAIL") \(name)\(suffix)")
        fflush(stdout)
    }

    /// A check this Mac can't make, said as unverified rather than passed
    /// or failed: what it needs (`why`) isn't here — CI's virtual Mac
    /// can't build Vision's accurate model, which the app's own OCR masking
    /// needs.
    package func unverifiedHere(_ name: String, _ why: String) {
        unverified += 1
        print("E2E UNVERIFIED \(name) — \(why)")
        fflush(stdout)
    }

    /// The app to the background, as a run started from a terminal is
    /// meant to be.
    package func stepBack() async {
        guard NSApp.isActive else { return }
        NSApp.deactivate()
        _ = await eventually(3) { !NSApp.isActive }
    }

    /// Polls until `condition` holds or `timeout` passes. Returns whether it held.
    @discardableResult
    package func eventually(_ timeout: TimeInterval = 10, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline { return false }
            try? await Task.sleep(nanoseconds: 50_000_000)
        }
        return true
    }

    /// `eventually`, for a condition that asks an actor.
    package func eventuallyAsync(_ timeout: TimeInterval, _ condition: () async -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while await !condition() {
            if Date() > deadline { return false }
            await pause(0.05)
        }
        return true
    }

    package func pause(_ seconds: Double) async {
        try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
    }

    package var window: NSWindow { app.window! }
    private var terminal: TerminalView? { app.store.selected?.terminal }

    /// The prompt drawn after what a command printed or a line typed:
    /// the screen's last line with anything on it no longer has `text`.
    @discardableResult package func promptDrawn(in pane: TerminalView, after text: String) async -> Bool {
        await eventually(5) {
            let last = (pane.visibleText ?? "").components(separatedBy: "\n").last { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            return last.map { !$0.contains(text) } ?? false
        }
    }

    /// Waits for the selected tab's shell to be at a prompt (shell
    /// integration reported it), so typed input isn't swallowed by startup.
    @discardableResult
    package func waitForPrompt() async -> Bool {
        await eventually(15) {
            self.terminal?.surface != nil && self.terminal?.shellReported == true && self.terminal?.needsConfirmClose == false
        }
    }

    /// At a prompt, and past the moment a shell may still be reading the
    /// terminal while drawing it (see runAndExpect).
    package func settledPrompt() async {
        await waitForPrompt()
        // A new shell's first prompt keeps working (git status for the
        // theme, deferred integration init) after it first reports; keys
        // typed in that second were seen lost, twice in a row under load.
        let sinceFirst = terminal?.shellReportedAt.map { Date().timeIntervalSince($0) } ?? 0
        await pause(max(0.4, 1.2 - sinceFirst))
    }

    /// Types `text` as key-down events into the key view, like a keyboard
    /// would (US layout), through the window — i.e. TerminalView.keyDown,
    /// interpretKeyEvents, libghostty's key encoder, the pty.
    private func type(_ text: String) {
        for char in text {
            guard let (code, shift) = Self.keyCode(for: char) else {
                check("typeable character", false, "no key for \(char)")
                continue
            }
            let s = String(char)
            let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: shift ? .shift : [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil,
                characters: s, charactersIgnoringModifiers: s.lowercased(), isARepeat: false, keyCode: code)!
            window.sendEvent(event)
        }
    }

    private func pressReturn() {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false,
            keyCode: UInt16(kVK_Return))!
        window.sendEvent(event)
    }

    /// Runs a command by typing it, then waits for `file` to have `content`.
    ///
    /// Types only at a settled prompt: while drawing a new prompt, a shell
    /// (its theme, plugins, integration) may query the terminal and read the
    /// reply — swallowing keys typed in that window, which is wider under
    /// load. If the output still doesn't come, the command is typed once
    /// more; these commands only write a file, so a second run is harmless.
    /// Types `command`, waits for `file` to say `content` — or, with no
    /// content asked for, for the file to be there at all (what a command
    /// that writes its own measurement into it leaves).
    package func runAndExpect(_ command: String, file: URL, content: String?, _ name: String) async {
        let ok = await run(command) {
            guard let written = (try? String(contentsOf: file, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
            else { return false }
            return content.map { written == $0 } ?? !written.isEmpty
        }
        check(name, ok, "\(file.lastPathComponent) = \((try? String(contentsOf: file, encoding: .utf8)) ?? "missing")")
    }

    /// Types `command` at a settled prompt and presses Return, once more if
    /// `condition` doesn't come to hold. A prompt redraw can flush keys
    /// mid-typing (seen: 40 characters gone from the middle), leaving half a
    /// command or a continuation prompt (for>, braceparam>) — Ctrl-C clears
    /// either before the retry. Only for commands that are fine to run twice.
    @discardableResult
    private func run(_ command: String, timeout: TimeInterval = 8, until condition: () -> Bool) async -> Bool {
        for attempt in 0..<2 {
            if attempt > 0 {
                key(kVK_ANSI_C, "\u{3}", modifiers: .control, ignoringModifiers: "c")
                await pause(0.3)
            }
            await settledPrompt()
            type(command)
            pressReturn()
            if await eventually(timeout, condition) { return true }
        }
        return false
    }

    /// Clicks the button titled `title` in the window's attached sheet.
    @discardableResult
    package func clickSheetButton(_ title: String) -> Bool {
        guard let sheet = window.attachedSheet, let button = Self.find(NSButton.self, in: sheet.contentView, where: { $0.title == title })
        else { return false }
        button.performClick(nil)
        return true
    }

    package func sheetTexts() -> [String] {
        guard let root = window.attachedSheet?.contentView else { return [] }
        var texts: [String] = []
        func walk(_ v: NSView) {
            if let field = v as? NSTextField { texts.append(field.stringValue) }
            // A long detail is a scrolling text view below the message (WriteConfirmation).
            if let text = v as? NSTextView { texts.append(text.string) }
            v.subviews.forEach(walk)
        }
        walk(root)
        return texts
    }

    package static func find<T: NSView>(_ type: T.Type, in view: NSView?, where match: (T) -> Bool) -> T? {
        guard let view else { return nil }
        if let hit = view as? T, match(hit) { return hit }
        for sub in view.subviews {
            if let hit = find(type, in: sub, where: match) { return hit }
        }
        return nil
    }

    package func git(_ args: [String], in dir: URL) async throws {
        _ = try await Git.run(["-c", "user.email=e2e@overterm", "-c", "user.name=e2e"] + args, in: dir)
    }

    /// An item of the menu bar's `menu`, as the menu bar has it — in a
    /// submenu of it too (View ▸ Kubernetes ▸ …).
    package func menuItem(_ menu: String, _ title: String) -> NSMenuItem? {
        func find(_ menu: NSMenu?) -> NSMenuItem? {
            for item in menu?.items ?? [] {
                if item.title == title, item.submenu == nil { return item }
                if let found = find(item.submenu) { return found }
            }
            return nil
        }
        return find(NSApp.mainMenu?.items.first { $0.submenu?.title == menu }?.submenu)
    }

    /// Chooses a menu item: its action goes up the responder chain from the
    /// window's first responder, as it does from the menu bar (the run's
    /// window is never key, so NSApp.sendAction wouldn't find it). Then the
    /// item is validated, as before the menu opens again.
    @discardableResult
    package func perform(_ item: NSMenuItem) -> Bool {
        guard let action = item.action, (window.firstResponder ?? window).tryToPerform(action, with: item) else { return false }
        _ = app.validateMenuItem(item)
        return true
    }

    /// A shell-safe path for typing (the scratch path has no spaces).
    package func out(_ name: String) -> URL { scratch.appendingPathComponent(name) }

    /// What a scenario's scratch file holds, trimmed — the usual way a
    /// scenario checks that something reached a shell.
    private func contents(_ file: URL) -> String? {
        (try? Data(contentsOf: file)).map {
            String(decoding: $0, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        }
    }

    // MARK: Scenarios

    /// Keyboard → TerminalView → libghostty → pty → shell, from the bundle.
    private func terminal() async {
        // macOS charges a program's microphone use to the app it runs in, and
        // refuses it without asking when that app's Info.plist gives no reason
        // (Claude Code's /voice got silence).
        let usage = ["NSMicrophoneUsageDescription", "NSSpeechRecognitionUsageDescription", "NSAudioCaptureUsageDescription"]
        check(
            "programs in it may ask for the microphone and speech recognition",
            usage.allSatisfy { (Bundle.main.object(forInfoDictionaryKey: $0) as? String)?.isEmpty == false },
            "missing: \(usage.filter { Bundle.main.object(forInfoDictionaryKey: $0) == nil })")
        check("a surface exists", terminal?.surface != nil)
        check("shell reaches its prompt", await waitForPrompt())
        await runAndExpect("echo $TERM > \(out("term").path)", file: out("term"), content: "xterm-ghostty", "typed command runs; TERM is xterm-ghostty")
        await runAndExpect(
            "echo ${GHOSTTY_SHELL_FEATURES:+integrated} > \(out("si").path)", file: out("si"), content: "integrated", "shell integration is on")
        await runAndExpect("echo 'Mixed Case_!' > \(out("chars").path)", file: out("chars"), content: "Mixed Case_!", "shifted characters survive")
        await versionChecks()
        await sshIntegrationChecks()
    }

    /// The version, from the bundle (Scripts/make-app.sh): VERSION of the
    /// checkout it was built in — the run's app is that checkout's
    /// Overterm.app — the commit count as the build, the commit. About
    /// Overterm shows them.
    private func versionChecks() async {
        let info = Bundle.main.infoDictionary ?? [:]
        let file = Bundle.main.bundleURL.deletingLastPathComponent().appendingPathComponent("VERSION")
        let version = (try? String(contentsOf: file, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
        let shown = info["CFBundleShortVersionString"] as? String ?? ""
        check("the app's version is the checkout's VERSION", shown == version, "bundle \(shown), VERSION \(version ?? "missing")")
        let build = info["CFBundleVersion"] as? String ?? ""
        check("its build number is a positive integer", (Int(build) ?? 0) > 0, "CFBundleVersion \(build)")
        let commit = info[AboutPanel.commitKey] as? String ?? ""
        check("it names the commit it was built from", !commit.isEmpty, "no \(AboutPanel.commitKey)")

        // The menu item, as the menu bar sends it: the standard panel, with
        // the commit as its credits.
        guard let about = NSApp.mainMenu?.items.first?.submenu?.items.first(where: { $0.title == "About Overterm" }), let action = about.action
        else { return check("the app menu has About Overterm", false) }
        // Launched by the app in front (a terminal), macOS may bring this
        // one forward at start: step back first, so "not forward" means
        // About did not bring it.
        await stepBack()
        let wasActive = NSApp.isActive
        let before = Set(NSApp.windows.map(ObjectIdentifier.init))
        NSApp.sendAction(action, to: about.target, from: about)
        let panel = NSApp.windows.first { !before.contains(ObjectIdentifier($0)) && $0.isVisible }
        var texts: [String] = []
        func walk(_ view: NSView) {
            if let field = view as? NSTextField { texts.append(field.stringValue) }
            if let text = view as? NSTextView { texts.append(text.string) }
            view.subviews.forEach(walk)
        }
        panel?.contentView.map(walk)
        check("About Overterm shows the version and build", texts.contains { $0.contains("\(shown) (\(build))") }, "\(texts)")
        check("…and the commit it was built from", texts.contains { $0.hasPrefix("commit \(commit) · ") }, "\(texts)")
        // Only measurable from the background: in front already (the app
        // in front launched it, and it wouldn't step back), there is no
        // "forward" for About to bring it.
        if wasActive {
            note("terminal: in front already — whether About brings the app forward isn't checked")
        } else {
            check("…without bringing the app forward", !NSApp.isActive)
        }
        panel?.close()
    }

    /// New tab inherits the cwd; tab keys; cwd follows cd.
    private func tabs() async {
        await waitForPrompt()
        let dir = scratch.appendingPathComponent("here")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let resolved = dir.resolvingSymlinksInPath().path
        let followed = await run("cd \(dir.path)") {
            app.store.selected?.workingDirectory.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } == resolved
        }
        check("cd reaches the tab's working directory (OSC 7)", followed, app.store.selected?.workingDirectory ?? "nil")
        check("the file tree follows the cd", await eventually { self.app.tree.root?.resolvingSymlinksInPath().path == resolved })

        app.newTab(nil)
        check("⌘T opens a second tab", app.store.tabs.count == 2)
        check("the new tab is selected", app.store.selectedIndex == 1)
        let inherited = app.store.selected?.workingDirectory.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path }
        check("the new tab starts in the same directory", inherited == resolved, inherited ?? "nil")
        await settledPrompt()
        await runAndExpect("pwd > \(out("pwd").path)", file: out("pwd"), content: dir.path, "and its shell really is there")

        check("goto_tab 1", app.gotoTab(1) && app.store.selectedIndex == 0)
        app.selectNextTab(nil)
        check("next tab", app.store.selectedIndex == 1)
        app.selectNextTab(nil)
        check("next tab wraps", app.store.selectedIndex == 0)
        await eventually(2) { self.window.firstResponder === self.app.store.selected?.terminal }
        check("the selected tab's terminal has the keyboard", window.firstResponder === app.store.selected?.terminal)
    }

    /// Rename in place: starts with focus, keeps it, commits on Return.
    private func rename() async {
        guard let tab = app.store.selected else { return check("a tab", false) }
        app.menu(for: tab).items.first { $0.title == "Rename Tab…" }.map { item in
            _ = (item.target as? NSObject)?.perform(item.action, with: item)
        }
        let editing = await eventually(2) { self.window.firstResponder is NSTextView && self.app.store.renamingID == tab.id }
        check("Rename Tab… puts the keyboard in the name field", editing, String(describing: window.firstResponder))
        await pause(0.5)
        check("and it stays there", app.store.renamingID == tab.id && window.firstResponder is NSTextView)
        if let editor = window.firstResponder as? NSTextView {
            editor.selectAll(nil)
            editor.insertText("feat/e2e", replacementRange: editor.selectedRange())
            editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        }
        check("Return commits the name", await eventually(2) { tab.customTitle == "feat/e2e" }, tab.title)
        check("editing ends", app.store.renamingID == nil)
        check("the keyboard goes back to the terminal", await eventually(2) { self.window.firstResponder === tab.terminal })
    }

    /// Pinning reorders, protects from ⌘W, and unpins.
    private func pin() async {
        app.newTab(nil)
        guard let second = app.store.selected, let first = app.store.tabs.first else { return check("two tabs", false) }
        app.menu(for: second).items.first { $0.title == "Pin Tab" }.map { item in
            _ = (item.target as? NSObject)?.perform(item.action, with: item)
        }
        check("Pin Tab moves it first", app.store.tabs.first === second && second.isPinned)
        app.closeSelectedTab(nil)
        await pause(0.3)
        check("⌘W on a pinned tab does nothing", window.attachedSheet == nil && app.store.tabs.count == 2)
        // TERM-U12: it says why, under the tab, instead of a beep.
        check(
            "⌘W on a pinned tab says why under it",
            await eventually(2) {
                self.app.pinnedTabPopover?.isShown == true
                    && self.app.pinnedTabPopover?.contentViewController is NSHostingController<PinnedCloseNote>
            },
            "frame \(String(describing: app.store.tabFrames[second.id])), popover \(app.pinnedTabPopover != nil), shown \(app.pinnedTabPopover?.isShown == true), "
                + Self.accessibilityElementTexts(app.pinnedTabPopover?.contentViewController?.view ?? NSView()).joined(separator: " | "))
        app.pinnedTabPopover?.close()
        // A pinned tab is renamed in a popover: there is no room in place.
        let pinnedMenu = app.menu(for: second)
        let rename = pinnedMenu.items.firstIndex { $0.title == "Rename Tab…" }
        check("a pinned tab's menu offers Rename Tab…", rename != nil)
        if let rename { pinnedMenu.performActionForItem(at: rename) }
        check(
            "it opens a popover under the tab, not the in-place field",
            await eventually(2) { self.app.pinnedRename != nil && self.app.pinnedTabPopover?.isShown == true } && app.store.renamingID == nil,
            "rename \(rename != nil) model \(app.pinnedRename != nil) shown \(app.pinnedTabPopover?.isShown == true) renaming \(app.store.renamingID != nil)")
        app.pinnedRename?.draft = "pinned name"
        app.pinnedRename?.commit()
        check("its name is taken", second.customTitle == "pinned name" && app.pinnedRename == nil, second.title)
        second.customTitle = nil
        let items = app.menu(for: second).items.map(\.title)
        // The menu auto-enables: an item shows disabled when it has no action.
        let close = app.menu(for: second).items.first { $0.title == "Close Tab" }
        check("its menu offers Unpin, and Close is disabled", items.contains("Unpin Tab") && close != nil && close?.action == nil)
        check("Color submenu has the swatches", app.menu(for: first).items.first { $0.title == "Color" }?.submenu?.items.count ?? 0 >= 9)
        app.store.setPinned(second, false)
        check("Unpin restores it", !second.isPinned)
    }

    /// Closing asks; Cancel keeps; Close closes; a shell's exit doesn't ask.
    private func close() async {
        await waitForPrompt()
        app.newTab(nil)
        await waitForPrompt()
        app.closeSelectedTab(nil)
        check("Close Tab asks", await eventually(2) { self.window.attachedSheet != nil })
        check("and says the shell is idle", sheetTexts().contains("Its shell is idle."), sheetTexts().joined(separator: " | "))
        clickSheetButton("Cancel")
        await pause(0.3)
        check("Cancel keeps the tab", app.store.tabs.count == 2)

        app.closeSelectedTab(nil)
        await eventually(2) { self.window.attachedSheet != nil }
        clickSheetButton("Close Tab")
        check("Close Tab closes it", await eventually(3) { self.app.store.tabs.count == 1 })

        app.newTab(nil)
        var running = false
        for _ in 0..<2 where !running {
            await settledPrompt()
            type("sleep 30")
            pressReturn()
            running = await eventually(5) { self.app.store.selected?.terminal.needsConfirmClose == true }
        }
        check("a running command is seen", running)
        app.closeSelectedTab(nil)
        await eventually(2) { self.window.attachedSheet != nil }
        check("the warning names the running tab", sheetTexts().contains { $0.hasPrefix("Still running:") }, sheetTexts().joined(separator: " | "))
        clickSheetButton("Close Tab")
        await eventually(3) { self.app.store.tabs.count == 1 }

        app.newTab(nil)
        var closed = false
        for _ in 0..<2 where !closed {
            await settledPrompt()
            type("exit")
            pressReturn()
            closed = await eventually(6) { self.app.store.tabs.count == 1 }
        }
        check("exit closes the tab without asking", closed && window.attachedSheet == nil, "tabs \(app.store.tabs.count), sheet \(window.attachedSheet != nil)")

        check("closing the window asks", app.windowShouldClose(window) == false && window.attachedSheet != nil)
        clickSheetButton("Cancel")
    }

    /// Open from the tree's action, edit, save; reload on outside change.
    private func editorScenario() async {
        let file = out("hello.swift")
        try? "let greeting = \"hi\"\n// comment\n".write(to: file, atomically: true, encoding: .utf8)
        app.openInEditor(file)
        guard let editor = app.editor else { return check("editor exists", false) }
        check("the editor pane opens", await eventually(2) { self.app.editorItem?.isCollapsed == false })
        check("it shows the file", editor.document.url == file && editor.document.text.hasPrefix("let greeting"))
        let textView = Self.find(NSTextView.self, in: editor.view) { _ in true }
        check("the text is in the text view", textView?.string.hasPrefix("let greeting") == true)
        // The pane is uncollapsed before it is laid out at its width: wait for the layout.
        check(
            "the text is laid out (not a 0-wide container)", await eventually(3) { (textView?.frame.width ?? 0) > 100 },
            "\(textView?.frame.width ?? 0)")
        check("the header names the file", await eventually(2) { Self.find(NSTextField.self, in: editor.view) { $0.stringValue == "hello.swift" } != nil })
        // Colours come from tree-sitter, off the main thread: a moment later.
        let colored = await eventually(3) {
            textView?.textStorage.map { storage -> Bool in
                let kw = storage.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? NSColor
                let plain = storage.attribute(.foregroundColor, at: 3, effectiveRange: nil) as? NSColor
                return kw != nil && kw != plain
            } == true
        }
        check("syntax colours apply", colored)

        textView?.setSelectedRange(NSRange(location: (textView?.string as NSString?)?.length ?? 0, length: 0))
        textView?.insertText("let added = 1\n", replacementRange: textView?.selectedRange() ?? NSRange())
        check("an edit marks it unsaved", editor.document.isDirty)
        editor.saveDocument(nil)
        check("⌘S writes the file", (try? String(contentsOf: file, encoding: .utf8))?.contains("let added = 1") == true)
        check("and clears the unsaved mark", !editor.document.isDirty)

        // Unsaved changes keep the window when its last tab closes.
        textView?.insertText("// unsaved\n", replacementRange: textView?.selectedRange() ?? NSRange())
        check("…unsaved again", app.unsavedEditorFile == "hello.swift")
        let lastTabs = app.store.tabs
        app.closeTabsWithoutAsking(lastTabs)
        check(
            "closing the last tab keeps the window while the editor has unsaved changes",
            await eventually(3) { self.window.isVisible && self.app.store.tabs.count == 1 && !lastTabs.contains { $0.id == self.app.store.tabs[0].id } })
        editor.saveDocument(nil)
        await settledPrompt()

        try? "rewritten by an agent\n".write(to: file, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: file.path)
        editor.reloadIfChangedOnDisk()
        check("an outside change reloads it", textView?.string == "rewritten by an agent\n")

        // Two editors on one buffer (the Kubernetes detail's YAML tab and
        // this pane share a cluster object's): an edit in one is the
        // other's, and a tab switched in one leaves the other on its text.
        app.openInEditor(file)
        check("the file is the pane's again", await eventually(2) { editor.document.url == file })
        if let shared = editor.active, let theme = app.theme {
            let second = EditorViewController(
                theme: theme, background: GhosttyRuntime.shared.backgroundColor, foreground: GhosttyRuntime.shared.foregroundColor, opener: app.opener,
                embedded: true)
            second.showOnly(shared)
            editor.replaceText(of: shared, with: "rewritten by an agent\n// both\n")
            check("an edit in one editor is the other's", second.textView.string == "rewritten by an agent\n// both\n", second.textView.string)
            let other = out("other.swift")
            try? "let other = 2\n".write(to: other, atomically: true, encoding: .utf8)
            app.openInEditor(other)
            check("the pane shows the other file", await eventually(2) { editor.document.url == other })
            check("the second editor stays on its text", second.textView.string == "rewritten by an agent\n// both\n", second.textView.string)
            second.showOnly(nil)
            if let index = editor.buffers.firstIndex(where: { $0.url == other }) { editor.removeBuffer(at: index) }
            if let index = editor.buffers.firstIndex(where: { $0 === shared }) { editor.activate(index) }
            editor.saveDocument(nil)
        }

        let bin = out("blob.bin")
        try? Data([0, 1, 2, 3]).write(to: bin)
        app.openInEditor(bin)
        check("a binary file is refused, with a reason", await eventually(2) { editor.document.unavailable == "Binary file." })
    }

    /// The API client: a Bruno collection found in the checkout, a request
    /// opened as one in the editor, sent to a server on this machine, its
    /// tests run — and every edit landing in the .bru file's text.
    private func apiScenario() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let checkout = out("shop")
        let root = checkout.appendingPathComponent("bruno", isDirectory: true)
        // The scratch folder is under /var, which is /private/var: the
        // editor and the tree may hold either spelling, so paths are
        // compared by their real place (realpath, which keeps /private —
        // resolvingSymlinksInPath drops it).
        func real(_ url: URL) -> String {
            guard let resolved = realpath(url.path, nil) else { return url.standardizedFileURL.path }
            defer { free(resolved) }
            return String(cString: resolved)
        }
        // In any collection read: the one picked may be another (an import's,
        // My Requests) by the time it is asked.
        func treeItem(_ url: URL) -> APIItem? {
            let wanted = real(url)
            func find(_ item: APIItem) -> APIItem? {
                if real(item.url) == wanted { return item }
                for child in item.children ?? [] {
                    if let found = find(child) { return found }
                }
                return nil
            }
            for collection in app.apiWorkspace.collections {
                if let found = find(collection.tree) { return found }
            }
            return nil
        }
        func write(_ path: String, _ text: String) {
            let url = root.appendingPathComponent(path)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? text.write(to: url, atomically: true, encoding: .utf8)
        }
        write("bruno.json", #"{"version":"1","name":"Shop API","type":"collection"}"#)
        write("collection.bru", "headers {\n  X-App: overterm\n}\n")
        write("environments/Local.bru", "vars {\n  baseUrl: \(server.baseURL)\n}\nvars:secret [\n  token\n]\n")
        write("environments/A very long staging environment name.bru", "vars {\n  baseUrl: \(server.baseURL)\n}\n")
        write(
            "Echo.bru",
            """
            meta {
              name: Echo
              type: http
              seq: 1
            }

            post {
              url: {{baseUrl}}/echo
              body: json
              auth: none
            }

            body:json {
              {"hello": "world"}
            }

            assert {
              res.status: eq 200
            }

            tests {
              test("echoes the body", function() {
                expect(JSON.parse(res.body.body).hello).to.equal("world");
                expect(res.body.headers["x-app"]).to.equal("overterm");
              });
            }

            docs {
              # Echo

              Sends the body back. Needs **X-App**, from the collection.
            }

            """)
        write("Users/folder.bru", "meta {\n  name: Users\n  seq: 1\n}\n\ndocs {\n  # Users\n  \n  Who can sign in, and **how**.\n}\n")
        write(
            "Users/Missing.bru",
            BruFile.newRequest(name: "Missing", url: "{{baseUrl}}/status/404", seq: 1).text + "\nassert {\n  res.status: eq 200\n}\n")

        let api = app.apiWorkspace
        api.setRoot(checkout)
        app.showAPIClient(nil)
        check("the API panel is on screen and reads the checkout", await eventually(3) { api.visible && api.collection != nil })
        check("it finds the collection", api.collection?.name == "Shop API", "\(api.collections.map(\.name))")
        check(
            "its tree is in Bruno's order", api.collection?.tree.children?.map(\.name) == ["Users", "Echo"],
            "\(api.collection?.tree.children?.map(\.name) ?? [])")
        check("its environments are listed", api.collection?.environments.map(\.name) == ["A very long staging environment name", "Local"])
        // A long name is cut, not let to widen the panel past the sidebar.
        api.environmentName = "A very long staging environment name"
        await pause(0.4)
        if let sidebar = app.sidebarItem?.viewController.view, let window = sidebar.window,
            let panel = Self.find(NSView.self, in: sidebar, where: { $0.className.contains("Hosting") })
        {
            let frame = panel.convert(panel.bounds, to: nil)
            let column = sidebar.convert(sidebar.bounds, to: nil)
            check(
                "the panel stays inside its column with a long environment name", frame.minX >= column.minX - 1 && frame.maxX <= column.maxX + 1,
                "panel \(frame) column \(column) window \(window.frame.width)")
        }
        api.environmentName = "Local"

        // ⌘K: the collection's requests, and a switch to each other environment.
        app.showPalette(nil)
        app.palette.query = "Missing"
        let listed = app.palette.results.first { $0.group == .api && $0.title == "GET Missing" }
        check("⌘K lists a request with its method", listed != nil, "\(app.palette.results.map(\.title))")
        check("…and its folders", listed?.subtitle == "Shop API / Users", listed?.subtitle ?? "")
        if let listed { app.choosePaletteItem(listed, run: true) } else { app.hidePalette() }
        check(
            "…and opens it", await eventually(3) { self.app.editor?.active?.url?.lastPathComponent == "Missing.bru" },
            app.editor?.active?.url?.path ?? "none")
        check("…picked in the tree too", api.selectedTreeRow?.item.name == "Missing", api.selectedTreeRow?.item.name ?? "none")
        app.showPalette(nil)
        app.palette.query = "Switch Environment"
        let titles = app.palette.results.map(\.title)
        check(
            "⌘K offers the other environment, not the one picked",
            titles.contains("Switch Environment to A very long staging environment name") && !titles.contains("Switch Environment to Local"), "\(titles)")
        if let row = app.palette.results.first(where: { $0.title == "Switch Environment to A very long staging environment name" }) {
            app.choosePaletteItem(row, run: true)
        } else {
            app.hidePalette()
        }
        check("…and switches to it", api.environmentName == "A very long staging environment name", api.environmentName ?? "none")
        api.environmentName = "Local"

        // The tree by keyboard (API-U1), the keys as the sidebar's key view hands them on.
        func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = []) -> Bool {
            guard
                let event = NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
                    characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
            else { return false }
            return app.sidebarKey(event)
        }
        app.focusColumn(.sidebar)
        check("the tree takes the keyboard", app.focusedColumn == .sidebar)
        api.treeSelection = nil
        _ = key(125, "\u{F701}")
        check("↓ picks the first row", api.selectedTreeRow?.item.name == "Users", api.selectedTreeRow?.item.name ?? "none")
        _ = key(123, "\u{F702}")
        check("← folds the folder", api.selectedTreeRow?.isExpanded == false && !api.treeRows.contains { $0.item.name == "Missing" })
        _ = key(124, "\u{F703}")
        _ = key(124, "\u{F703}")
        check("→ unfolds it, then steps in", api.selectedTreeRow?.item.name == "Missing", api.selectedTreeRow?.item.name ?? "none")
        check(
            "a row says its method and name", api.selectedTreeRow?.accessibilityLabel(result: nil, sending: false) == "GET Missing",
            api.selectedTreeRow?.accessibilityLabel(result: nil, sending: false) ?? "")
        let missingURL = root.appendingPathComponent("Users/Missing.bru")
        check("⌘↩ is the tree's", key(36, "\r", .command))
        check("…and sends the request", await eventually(5) { api.result(for: missingURL)?.response?.status == 404 })
        check("⌫ is the tree's", key(51, "\u{7F}"))
        check("…and asks before the Trash", await eventually(3) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet {
            window.endSheet(sheet, returnCode: .alertSecondButtonReturn)
            _ = await eventually(2) { self.window.attachedSheet == nil }
        }
        check("Cancel leaves it", FileManager.default.fileExists(atPath: missingURL.path))
        _ = key(53, "\u{1B}")
        check("Esc gives the keyboard back", app.focusedColumn == .terminal)

        // Bruno's docs: marked in the panel, read rendered.
        let items = api.collection?.tree.children ?? []
        check(
            "a request and a folder with docs are marked so",
            items.first { $0.name == "Echo" }?.hasDocs == true && items.first { $0.name == "Users" }?.hasDocs == true
                && items.first { $0.name == "Users" }?.children?.first?.hasDocs == false,
            items.map { "\($0.name) docs=\($0.hasDocs) children=\($0.children?.map { "\($0.name):\($0.hasDocs)" } ?? [])" }.joined(separator: "; "))
        app.openAPIDocs(root.appendingPathComponent("Echo.bru"))
        if let editor = app.editor {
            check(
                "Show Docs opens the request on its Docs",
                await eventually(3) { editor.active?.url?.lastPathComponent == "Echo.bru" && editor.active?.request?.requestTab == .docs })
            let rendered = await eventually(3) {
                guard let host = editor.requestHost, let preview = Self.find(MarkdownPreviewView.self, in: host, where: { _ in true }) else { return false }
                let text = preview.renderedText.string
                return text.contains("Sends the body back") && !text.contains("**")
            }
            check("read rendered, not as Markdown", rendered)
            if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
                await pause(0.4)
                app.captureWindow(to: (png as NSString).deletingPathExtension + "-docs.png")
            }
            // A folder's docs are read in the panel's sheet, from its folder.bru.
            check(
                "a folder's docs come from its folder.bru",
                BrunoCollection.folderFile(root.appendingPathComponent("Users"))?.docs?.contains("Who can sign in") == true)
        }

        let echo = root.appendingPathComponent("Echo.bru")
        app.openInEditor(echo)
        guard let editor = app.editor else { return check("editor exists", false) }
        check("the request opens in the editor", await eventually(3) { editor.active?.url == echo && editor.active?.request != nil })
        check("as a request, not its text", editor.requestHost?.isHidden == false && editor.scrollView.isHidden)
        guard let model = editor.active?.request else { return }
        check("it reads the file", model.file.method == "POST" && model.file.url == "{{baseUrl}}/echo")

        model.send()
        check("Send gets an answer", await eventually(5) { model.result?.response != nil }, model.result?.error ?? "")
        check("it went to the environment's server", model.result?.response?.status == 200, "\(model.result?.response?.status ?? 0)")
        check(
            "its test and assertion pass", model.result?.tests.count == 2 && model.result?.failed == 0,
            "\(model.result?.tests.map { "\($0.name): \($0.error ?? "ok")" } ?? [])")
        await apiRequestViewChecks(model)
        await apiResponseBodyChecks(model, editor: editor)
        await apiProductionChecks(model, editor: editor, root: root, server: server)
        // README's picture of the API client: a request, answered, its tests
        // passed — beside its collection, which the window may have left
        // for the tab's own folder meanwhile.
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            api.setRoot(checkout)
            _ = await eventually(3) { api.collection?.name == "Shop API" }
            await pause(1.0)
            app.captureWindow(to: png)
        }

        // ✦: the request and its response to an agent, in Ask Agent's sheet.
        model.askAgent()
        check("Ask an Agent opens its sheet", await eventually(2) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(2) { self.window.attachedSheet == nil }
        // The environment's secrets, in a sheet of their own.
        if let collection = api.collection {
            app.editAPISecrets("Local", in: collection)
            check("the secrets sheet lists the environment's", await eventually(2) { self.window.attachedSheet != nil })
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(2) { self.window.attachedSheet == nil }
        }

        // An edit in the request view is an edit to the file's text.
        model.setURL("{{baseUrl}}/echo?page=2")
        check("a query typed in the URL becomes a param", model.file.queryParams == [BruPair(key: "page", value: "2")])
        check("and the buffer's text has it", editor.active?.storage.string.contains("url: {{baseUrl}}/echo?page=2") == true)
        check("which marks the file unsaved", editor.document.isDirty)
        model.setQueryParams([BruPair(key: "page", value: "3"), BruPair(key: "size", value: "10", enabled: false)])
        check("editing the params rewrites the URL", model.file.url == "{{baseUrl}}/echo?page=3")
        editor.saveDocument(nil)
        let saved = (try? String(contentsOf: echo, encoding: .utf8)) ?? ""
        check("⌘S writes Bruno's file", saved.contains("url: {{baseUrl}}/echo?page=3") && saved.contains("  ~size: 10"), saved)
        check("and leaves the blocks it didn't touch as they were", saved.contains("tests {\n  test(\"echoes the body\", function() {"))

        // Renamed from the panel with an edit unsaved: the edit is kept, and
        // the tab follows the file — no old file put back beside it.
        model.setURL("{{baseUrl}}/echo?renamed=1")
        if let item = api.collection?.item(at: echo) {
            let renamed = try? app.renameAPIItem(item, to: "Echo Two")
            let target = root.appendingPathComponent("Echo Two.bru")
            check(
                "a rename from the panel moves the file",
                renamed?.resolvingSymlinksInPath() == target.resolvingSymlinksInPath() && FileManager.default.fileExists(atPath: target.path))
            check("…keeping the edit that wasn't saved", ((try? String(contentsOf: target, encoding: .utf8)) ?? "").contains("echo?renamed=1"))
            check("…its meta name the new one", ((try? String(contentsOf: target, encoding: .utf8)) ?? "").contains("name: Echo Two"))
            check(
                "…and the tab follows it",
                editor.active?.url?.resolvingSymlinksInPath() == target.resolvingSymlinksInPath() && !editor.document.isDirty,
                editor.active?.url?.path ?? "")
            editor.saveDocument(nil)
            check("…so ⌘S doesn't bring the old file back", !FileManager.default.fileExists(atPath: echo.path))
            check(
                "…its request is the renamed file's", editor.active?.request?.url.resolvingSymlinksInPath() == target.resolvingSymlinksInPath(),
                editor.active?.request?.url.path ?? "none")
            check("…and its last result went with it", api.result(for: target) != nil)
            if let back = api.collection?.item(at: target) ?? (try? BrunoCollection.load(root)?.item(at: target)) {
                _ = try? app.renameAPIItem(back, to: "Echo")
            }
            check("renamed back", await eventually(2) { editor.active?.url?.lastPathComponent == "Echo.bru" })
        }

        // The eye: the .bru text, then the request again.
        editor.toggleMarkdownPreview()
        check("the source shows its text", editor.requestHost?.isHidden == true && !editor.scrollView.isHidden)
        check("the text view holds the file", editor.textView.string.contains("post {"))
        editor.toggleMarkdownPreview()
        check("and back to the request", editor.requestHost?.isHidden == false)

        // A failing assertion is a failure, said.
        let missing = root.appendingPathComponent("Users/Missing.bru")
        app.openInEditor(missing)
        check(
            "the second request opens", await eventually(3) { editor.active?.url.map(real) == real(missing) && editor.active?.request != nil },
            "\(editor.active?.url?.path ?? "none") request \(editor.active?.request != nil)")
        if let second = editor.active?.request {
            // The tree's ⌘↩ above sent it already: wait for this send's result, not that one.
            let earlier = second.result
            second.send()
            check("it is answered 404", await eventually(5) { second.result != earlier && second.result?.response?.status == 404 })
            check("and its assertion fails", second.result?.failed == 1 && second.result?.succeeded == false)
            // Sent twice (the tree's ⌘↩, then here): both kept, the earlier comparable (API-G3).
            let kept = second.history
            check(
                "each response is kept for the session, newest first, the earlier comparable",
                kept.count >= 2 && kept.first?.status == 404 && second.difference(from: kept[1]) != nil, "\(kept.map(\.title))")
        }
        check("the panel marks both as sent", api.result(for: echo) != nil && api.result(for: missing) != nil)

        // An agent in a tab on this checkout, over the bridge's real HTTP.
        if let tab = app.store.selected, Settings.shared.apiAgentControl {
            tab.attachedCheckout = checkout
            check("the MCP bridge listens", await eventually(5) { BrowserBridge.shared.port != nil })
            if let port = BrowserBridge.shared.port, let endpoint = URL(string: "http://127.0.0.1:\(port)/mcp/\(tab.terminal.processTag)") {
                func call(_ name: String, _ arguments: [String: Any]) async -> String {
                    var request = URLRequest(url: endpoint)
                    request.httpMethod = "POST"
                    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
                    request.setValue("Bearer \(BrowserBridge.shared.token(forPane: tab.terminal.processTag))", forHTTPHeaderField: "Authorization")
                    request.httpBody = try? JSONSerialization.data(
                        withJSONObject: ["jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": ["name": name, "arguments": arguments]])
                    guard let (data, _) = try? await URLSession.shared.data(for: request),
                        let answer = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
                    else { return "" }
                    return (((answer["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "\(answer)"
                }
                let listed = await call("api_collections", [:])
                check("an agent lists its checkout's collection", listed.contains("Shop API") && listed.contains("POST Echo — Echo.bru"), listed)
                // A POST is asked (API-G1): the tab and the agent named, then allowed.
                let sending = Task { await call("api_send", ["request": "Echo"]) }
                let asked = await eventually(5) { MCPApprovals.shared.pending.contains { $0.confirmation.title.contains("POST “Echo”") } }
                let request = MCPApprovals.shared.pending.first { $0.confirmation.title.contains("POST “Echo”") }
                check("an agent's POST is asked first", asked, "\(MCPApprovals.shared.pending.map(\.summary))")
                check("…naming its tab", request?.confirmation.asker?.contains("Asked through MCP") == true, request?.confirmation.asker ?? "no asker")
                if let request { MCPApprovals.shared.answer(request.id, typed: "") }
                let sent = await sending.value
                check("…sends a request and reads its tests", sent.contains("200 OK") && sent.contains("Tests: 2/2 passed"), sent)
            }
            tab.attachedCheckout = nil
        }

        // The runner: the whole collection, into the right-hand pane.
        if let collection = api.collection {
            app.runAPI([collection.tree], title: collection.name)
            check("a run shows in the right-hand pane", app.rightPane.mode == .runner && app.diffItem?.isCollapsed == false)
            check("it runs every request", await eventually(8) { !api.runner.isRunning && api.runner.done == 2 })
            check(
                "one passes, one fails", api.runner.passedCount == 1 && api.runner.failedCount == 1,
                "\(api.runner.entries.map { "\($0.name): \($0.result?.response?.status ?? 0)" })")
            // Its report, masked as agents are told it (API-G8).
            let report = APIRunReport.markdown(api.runner.report, secrets: api.allSecretValues())
            check("the run copies as a report", report.hasPrefix("# Run: \(collection.name)") && report.contains("1 passed, 1 failed"), report)
        }
        // An event stream: its events shown as they come, Stop keeping them (API-G11).
        let ticks = root.appendingPathComponent("Ticks.bru")
        let ticksFile = BruFile.newRequest(name: "Ticks", url: "{{baseUrl}}/events?n=2&gap=150&open=1", seq: 9)
        write("Ticks.bru", ticksFile.text)
        api.ensureLoaded(for: ticks)
        api.send(ticksFile, at: ticks)
        check("a stream's events show before it ends", await eventually(5) { (api.liveEvents(for: ticks)?.count ?? 0) >= 2 })
        api.cancel(ticks)
        check(
            "Stop ends it, keeping what came",
            await eventually(5) { api.result(for: ticks)?.response?.streamEnd == "Stopped" && api.result(for: ticks)?.response?.events?.count == 2 },
            "\(api.result(for: ticks)?.response?.streamEnd ?? api.result(for: ticks)?.error ?? "-")")
        try? FileManager.default.removeItem(at: ticks)

        // A 404 its assertion expects: passed, in the run and in the panel.
        let gone = root.appendingPathComponent("Users/Gone.bru")
        write("Users/Gone.bru", BruFile.newRequest(name: "Gone", url: "{{baseUrl}}/status/404", seq: 2).text + "\nassert {\n  res.status: eq 404\n}\n")
        api.ensureLoaded(for: gone)
        if let item = BrunoCollection.load(root)?.item(at: gone) {
            app.runAPI([item], title: "Gone")
            check("a 404 its assertion expects runs", await eventually(5) { !api.runner.isRunning && api.runner.done == 1 })
            check(
                "…and passes", api.runner.passedCount == 1 && api.runner.failedCount == 0 && api.result(for: gone)?.succeeded == true,
                "\(api.runner.entries.map { "\($0.name): \($0.result?.response?.status ?? 0) \($0.result?.tests.map(\.passed) ?? [])" })")
        } else {
            check("the 404 request is listed", false)
        }
        try? FileManager.default.removeItem(at: gone)

        // Move Down and Move to Folder (API-U11): an unsaved edit saved first,
        // only the seq rewritten, the move rename's own.
        let shownRoot = api.root
        api.setRoot(checkout)
        write("Order/One.bru", BruFile.newRequest(name: "One", url: "{{baseUrl}}/one", seq: 1).text)
        write("Order/Two.bru", BruFile.newRequest(name: "Two", url: "{{baseUrl}}/two", seq: 2).text)
        api.loadNow()
        // The shop's collection picked, as the panel shows it: an import's may
        // be picked by now, and Move Down reorders within the picked one.
        if let shop = api.collections.first(where: { real($0.root) == real(root) }) { api.selectedRoot = shop.root }
        let one = root.appendingPathComponent("Order/One.bru")
        let two = root.appendingPathComponent("Order/Two.bru")
        app.openInEditor(one)
        if let item = treeItem(one), let editor = app.editor,
            await eventually(3, { editor.active?.url?.lastPathComponent == "One.bru" && editor.active?.request != nil }),
            let model = editor.active?.request
        {
            model.setURL("{{baseUrl}}/one?kept=1")
            check("Move Down is done", (try? app.reorderAPIItem(item, to: 1)) != nil)
            api.loadNow()
            check(
                "…and the order is the new one", treeItem(root.appendingPathComponent("Order"))?.children?.map(\.name) == ["Two", "One"],
                "\(treeItem(root.appendingPathComponent("Order"))?.children?.map(\.name) ?? [])")
            let saved = (try? String(contentsOf: one, encoding: .utf8)) ?? ""
            check("…the unsaved edit saved first, its seq the new one", saved.contains("one?kept=1") && saved.contains("seq: 2"), saved)
        } else {
            check(
                "the request to move opens", false,
                "\(treeItem(one) != nil) \(app.editor?.active?.url?.path ?? "none"), collections \(api.collections.map(\.root.path)), picked \(api.selectedRoot?.path ?? "none")")
        }
        if let item = treeItem(two) {
            let moved = try? app.moveAPIItem(item, into: root.appendingPathComponent("Users"))
            check(
                "Move to Folder moves the file", moved.map { FileManager.default.fileExists(atPath: $0.path) } == true && !FileManager.default.fileExists(atPath: two.path),
                moved?.path ?? "nil")
            if let moved { try? FileManager.default.removeItem(at: moved) }
        } else {
            check("the request to move is in the tree", false)
        }
        try? FileManager.default.removeItem(at: root.appendingPathComponent("Order"))
        api.setRoot(shownRoot)

        // New Request, Postman's way: open, send, and only then save it —
        // with its collection's environment even when the panel has moved
        // to another checkout (here it is on the home folder by now).
        let before = Set((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? [])
        guard let draft = try? api.newDraft(in: root, url: "{{baseUrl}}/echo") else { return check("a draft", false) }
        app.openInEditor(draft)
        check("New Request opens at once, as a request", await eventually(3) { editor.active?.url == draft && editor.active?.request != nil })
        if let unsaved = editor.active?.request {
            print()
            print()
            unsaved.send()
            check("it sends before it is saved", await eventually(5) { unsaved.result?.response != nil }, unsaved.result?.error ?? "")
        }
        check(
            "and nothing is written in the collection yet",
            Set((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []) == before)
        if let buffer = editor.active { editor.save(buffer, overwriting: false) }
        check("⌘S asks its name", await eventually(2) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet, let field = Self.find(NSTextField.self, in: sheet.contentView, where: { $0.isEditable }) {
            field.stringValue = "Echo again"
            clickSheetButton("Save")
        }
        let named = root.appendingPathComponent("Echo again.bru")
        check("then it is in the collection, under that name", await eventually(3) { FileManager.default.fileExists(atPath: named.path) })
        check(
            "its tab follows it there", editor.active?.url?.standardizedFileURL == named.standardizedFileURL,
            editor.active?.url?.path ?? "nil")
        check("and the draft is gone", !FileManager.default.fileExists(atPath: draft.path) && !api.isDraft(named))
        await apiResponsePreviewChecks(server, root: root, editor: editor)
        await apiSettingsFormChecks(root: root, editor: editor)
        await apiMockChecks(checkout: checkout, root: root, editor: editor)
    }

    /// A checkout without a collection: the panel finds the API a tab's
    /// port serves, imports it as one, and its first request is answered.
    private func apiImportScenario() async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the echo server starts", false, "\(error)") }
        defer { server.stop() }
        let checkout = out("service")
        try? FileManager.default.createDirectory(at: checkout, withIntermediateDirectories: true)
        let api = app.apiWorkspace
        // The port the tab would list; this server isn't the tab's child.
        api.ports = { [Int(server.port)] }
        api.setRoot(checkout)
        app.showAPIClient(nil)
        check(
            "a checkout without a collection opens on My Requests",
            await eventually(3) { api.visible && !api.isLoading && api.collection?.isPersonal == true } && api.checkoutCollections.isEmpty,
            api.collection?.name ?? "none")
        // Postman's way: a request of your own, nothing in the checkout.
        if let personal = api.collection, personal.isPersonal,
            let mine = try? api.newRequest(named: "Quick", in: personal.root, url: "\(server.baseURL)/quick")
        {
            check("it lives in Overterm's folder, not the checkout's", !mine.path.hasPrefix(checkout.path) && mine.path.contains("My Requests"))
            app.openInEditor(mine)
            if let editor = app.editor, await eventually(3, { editor.active?.request != nil }), let model = editor.active?.request {
                model.send()
                check("…and is sent as typed", await eventually(5) { model.result?.response?.status == 200 }, model.result?.error ?? "")
            }
        }
        check(
            "the API the tab serves is offered", await eventually(6) { api.discovered.contains { if case .server = $0 { true } else { false } } },
            "\(api.discovered.map(\.title))")
        guard let source = api.discovered.first(where: { if case .server = $0 { true } else { false } }) else { return }
        do {
            let imported = try await api.importSource(source)
            check("it is imported as the checkout's collection", imported.folder.lastPathComponent == "bruno")
            check("the panel shows it", await eventually(3) { api.collection?.name == "Echo" })
            api.environmentName = "Local"
            if let first = imported.firstRequest { app.openInEditor(first) }
            guard let editor = app.editor else { return }
            check("its first request opens", await eventually(3) { editor.active?.request != nil })
            if let model = editor.active?.request {
                model.send()
                check("and the server answers it", await eventually(5) { model.result?.response?.status == 200 }, model.result?.error ?? "")
            }
            // The same document with no server named: notes, in the panel's
            // strip — no alert over the work.
            if let document = APIImport.parseDocument(Data(E2EEchoServer.openAPI.utf8)) {
                _ = try api.write(try OpenAPIImporter.make(document))
                check("an import's notes wait in the panel's strip", api.importNotice?.summary.isEmpty == false, "\(String(describing: api.importNotice))")
                check("…not in an alert", window.attachedSheet == nil)
                api.importNotice = nil
            }
        } catch {
            check("the import succeeds", false, "\(error)")
        }
        // The response opens at its top-left, the column's opening animation
        // notwithstanding (it scrolled the first column out of sight).
        await pause(0.6)
        let body = window.contentView.flatMap { Self.find(NSTextView.self, in: $0) { $0.accessibilityIdentifier() == "apiResponseBody" } }
        check("the response starts at its first column", body?.enclosingScrollView?.contentView.bounds.origin.x == 0, "\(body?.enclosingScrollView?.contentView.bounds ?? .zero)")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] { app.captureWindow(to: png) }
    }

    /// The browser column, a page's console, and the MCP door an agent in
    /// the tab uses — over real HTTP, as Claude Code would.
    private func browserScenario() async {
        let page = scratch.appendingPathComponent("page.html")
        try? """
        <html><head><title>Demo</title></head><body>
        <h1>Hello</h1>
        <button id="b" onclick="this.textContent='Clicked'; console.log('clicked')">Click me</button>
        <input id="q" placeholder="Search">
        <a id="pop" href="second.html" target="_blank">Open the second page</a>
        <script>console.error('boom on load')</script>
        </body></html>
        """.write(to: page, atomically: true, encoding: .utf8)
        try? "<html><head><title>Second</title></head><body><h1>Second page</h1></body></html>"
            .write(to: scratch.appendingPathComponent("second.html"), atomically: true, encoding: .utf8)
        check("the bridge listens", await eventually(5) { BrowserBridge.shared.port != nil })
        // A tab made now has the bridge's address in its environment.
        app.newTab(nil)
        guard let tab = app.store.selected, let port = BrowserBridge.shared.port else { return check("a tab", false) }
        let tag = tab.terminal.processTag
        let config = AppEnvironment.supportDirectory.appendingPathComponent("mcp/\(tag).json")
        let configText = (try? String(contentsOf: config, encoding: .utf8)) ?? ""
        check("the pane gets its MCP config", configText.contains("127.0.0.1:\(port)/mcp/\(tag)") && configText.contains("Bearer"), configText)
        check("Claude is started with it", Settings.shared.arguments(for: .claude).contains("--mcp-config \"$OVERTERM_MCP_CONFIG\""))
        // The token is in the pane's environment (checked at the end),
        // never in its file (analysis D-15).
        let token = BrowserBridge.shared.token(forPane: tag)
        check(
            "the config names the token, and holds none",
            configText.contains("Bearer ${\(BrowserBridge.tokenVariable)}") && !configText.contains(token), configText)

        app.toggleBrowser(nil)
        check("⇧⌘B shows the browser", await eventually(2) { self.app.browserItem?.isCollapsed == false })
        check("…and lights the title bar's Browser button", app.browserButton.isEnabled && app.browserButton.isOpen)
        app.openInBrowser(page, for: tab)
        guard let workspace = app.browserWorkspaces[tab.id], let session = workspace.active else { return check("the tab has a browser", false) }
        check("it loads the page", await eventually(5) { session.url?.lastPathComponent == "page.html" && !session.isLoading && session.title == "Demo" })
        check("…and hears its console", await eventually(3) { session.errorCount >= 1 && session.console.contains { $0.message.contains("boom on load") } })

        // The hammer: WebKit's own Web Inspector. It opens through a
        // private hook that does nothing at all unless developer extras
        // are switched on in the configuration — the button looked dead
        // for exactly that reason, and nothing here would have said so.
        // Browser Stage 1: docked in the column and wide, parked, the
        // window kept (E2ERunner+BrowserInspector).
        await browserInspectorChecks(tab: tab, session: session)
        check("the address bar shows it", app.browser?.address.stringValue.hasSuffix("page.html") == true)
        await browserFindAndZoomChecks(session: session)
        await browserConsoleChecks(session: session)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            app.browser?.toggleConsole()
            await pause(0.4)
            app.captureWindow(to: png + "-browser.png")
            app.browser?.toggleConsole()
        }

        // MCP, over HTTP with the token, as an agent in that pane would.
        let endpoint = URL(string: "http://127.0.0.1:\(port)/mcp/\(tag)")!
        func post(_ body: [String: Any], token: String = BrowserBridge.shared.token(forPane: tag), at endpoint: URL = endpoint) async -> (Int, [String: Any]?) {
            var request = URLRequest(url: endpoint)
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.setValue("application/json, text/event-stream", forHTTPHeaderField: "Accept")
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
            request.httpBody = try? JSONSerialization.data(withJSONObject: body)
            guard let (data, response) = try? await URLSession.shared.data(for: request) else { return (0, nil) }
            return ((response as? HTTPURLResponse)?.statusCode ?? 0, try? JSONSerialization.jsonObject(with: data) as? [String: Any])
        }
        func tool(_ name: String, _ arguments: [String: Any] = [:]) async -> [String: Any]? {
            let (_, answer) = await post(["jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": ["name": name, "arguments": arguments]])
            return (answer?["result"] as? [String: Any])
        }
        func text(_ result: [String: Any]?) -> String { ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "" }

        let (status, initialized) = await post(["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": "2025-06-18"]])
        check("MCP initialize answers", status == 200 && ((initialized?["result"] as? [String: Any])?["serverInfo"] as? [String: Any])?["name"] as? String == "overterm-browser", "\(status)")
        // MCP-U8: the name stays (agents know its tools by it); the title and the instructions say what it is now.
        let serverInfo = (initialized?["result"] as? [String: Any])?["serverInfo"] as? [String: Any]
        let serverSays = (initialized?["result"] as? [String: Any])?["instructions"] as? String ?? ""
        check(
            "the server is titled Overterm and says what it carries",
            serverInfo?["title"] as? String == "Overterm" && serverSays.hasPrefix("This server is Overterm") && serverSays.contains("Browser"),
            serverSays)
        let (rejected, _) = await post(["jsonrpc": "2.0", "id": 2, "method": "tools/list"], token: "wrong")
        check("a wrong token is turned away", rejected == 401, "\(rejected)")
        // What an agent in another worktree finds listing the folder: no
        // header in any file opens any pane's tools.
        let folder = AppEnvironment.supportDirectory.appendingPathComponent("mcp", isDirectory: true)
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        let headers = files.compactMap { file -> String? in
            guard let data = try? Data(contentsOf: file), let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                let servers = json["mcpServers"] as? [String: Any], let server = servers["overterm-browser"] as? [String: Any]
            else { return nil }
            return (server["headers"] as? [String: String])?["Authorization"]
        }
        let panes = app.store.tabs.flatMap(\.terminals).map(\.processTag)
        let opening = headers.filter { header in
            panes.contains {
                BridgeServer.route(HTTPRequest(method: "POST", path: "/mcp/\($0)", headers: ["authorization": header], body: Data()), tokens: BrowserBridge.shared.tokens) != .refused(status: 401)
            }
        }
        check("no config file in the folder opens any pane's tools", !headers.isEmpty && opening.isEmpty, "\(headers.count) headers, \(opening.count) open")
        // Another pane's token opens only that pane's tools (analysis D-15):
        // every config file is readable by the same user.
        if let other = app.store.tabs.first(where: { $0 !== tab })?.terminal.processTag,
            let otherEndpoint = URL(string: "http://127.0.0.1:\(port)/mcp/\(other)")
        {
            let list: [String: Any] = ["jsonrpc": "2.0", "id": 3, "method": "tools/list"]
            let (crossed, _) = await post(list, token: BrowserBridge.shared.token(forPane: other))
            check("pane B's token on A's path is a 401", crossed == 401, "\(crossed)")
            let (crossedBack, _) = await post(list, at: otherEndpoint)
            check("pane A's token on B's path is a 401", crossedBack == 401, "\(crossedBack)")
            let (own, _) = await post(list, token: BrowserBridge.shared.token(forPane: other), at: otherEndpoint)
            check("B's own token on B's path answers", own == 200, "\(own)")
            // B's file, as A would read it, sent to B's path: what it says is a name, not a key.
            let otherFile = (try? String(contentsOf: folder.appendingPathComponent("\(other).json"), encoding: .utf8)) ?? ""
            let (fromFile, _) = await post(list, token: "${\(BrowserBridge.tokenVariable)}", at: otherEndpoint)
            check("B's file read by A opens nothing", !otherFile.contains(BrowserBridge.shared.token(forPane: other)) && fromFile == 401, "\(fromFile)")
        } else {
            check("a second tab to cross tokens with", false)
        }
        // MCP-U4: an agent tool setting changed after this pane's agent read
        // its tools says so beside itself — the agent keeps its old list.
        let (listedNow, listedBody) = await post(["jsonrpc": "2.0", "id": 4, "method": "tools/list"])
        // MCP-U9: every tool says whether it reads, may destroy, or reaches outside.
        let listedTools = (listedBody?["result"] as? [String: Any])?["tools"] as? [[String: Any]] ?? []
        let unannotated = listedTools.filter { tool in
            let annotations = tool["annotations"] as? [String: Any]
            return annotations?["readOnlyHint"] as? Bool == nil || annotations?["destructiveHint"] as? Bool == nil || annotations?["openWorldHint"] as? Bool == nil
        }
        let navigateHints = listedTools.first { $0["name"] as? String == "browser_navigate" }?["annotations"] as? [String: Any]
        let snapshotHints = listedTools.first { $0["name"] as? String == "browser_snapshot" }?["annotations"] as? [String: Any]
        check(
            "every listed tool carries its read, destroy and open-world hints",
            !listedTools.isEmpty && unannotated.isEmpty && navigateHints?["openWorldHint"] as? Bool == true && snapshotHints?["readOnlyHint"] as? Bool == true,
            "\(unannotated.compactMap { $0["name"] as? String })")
        let apiKey = "api.agentControl"
        let apiWasSet = Settings.shared.isSet(apiKey)
        let apiWas = Settings.shared.value(apiKey)
        Settings.shared.set(apiKey, .bool(!Settings.shared.bool(apiKey)))
        check(
            "a tool setting changed after an agent read its tools is said to be behind",
            listedNow == 200 && MCPToolListings.shared.isBehind(apiKey) && !MCPToolListings.shared.isBehind("appearance.theme"),
            "\(listedNow) \(MCPToolListings.shared.behind)")
        Settings.shared.set(apiKey, apiWasSet ? apiWas : nil)
        // MCP-N10: the GET stream tells the agent instead (E2ERunner+MCPListChanged).
        await mcpListChangedChecks(tab: tab, port: port)
        // The acting tools ask first: Deny, Allow for This Session, Always Allow (AgentToolGate).
        await agentToolQuestionChecks(tab: tab, workspace: workspace, session: session)
        let snapshot = text(await tool("browser_snapshot"))
        check("browser_snapshot reads the page and its controls", snapshot.contains("Hello") && snapshot.contains("“Click me”"), snapshot)
        let ref =
            snapshot.components(separatedBy: "\n").first { $0.contains("“Click me”") }?.components(separatedBy: "[").dropFirst().first?
            .components(separatedBy: "]").first ?? ""
        let afterClick = text(await tool("browser_click", ["ref": ref]))
        check("browser_click clicks it", afterClick.contains("Clicked"), "ref \(ref): \(afterClick.prefix(300))")
        let field =
            afterClick.components(separatedBy: "\n").first { $0.contains("input[text]") || $0.contains("Search") }?
            .components(separatedBy: "[").dropFirst().first?.components(separatedBy: "]").first ?? ""
        _ = await tool("browser_type", ["ref": field, "text": "hello"])
        let value = text(await tool("browser_evaluate", ["script": "document.getElementById('q').value"]))
        check("browser_type types into a field", value == "hello", "ref \(field): \(value)")
        let console = text(await tool("browser_console"))
        check("browser_console has the page's log", console.contains("[log] clicked") && console.contains("boom on load"), console)
        let shot = ((await tool("browser_screenshot"))?["content"] as? [[String: Any]])?.first
        check("browser_screenshot is a PNG", shot?["mimeType"] as? String == "image/png" && ((shot?["data"] as? String)?.count ?? 0) > 1000)
        await browserCameraChecks()
        await browserMaskChecks(tab: tab) { await tool($0) }
        await browserPageBasicsChecks(tab: tab) { await tool($0, $1) }
        await browserLoginChecks(tab: tab) { await tool($0, $1) }
        await browserNetworkChecks(workspace: workspace) { text(await tool($0, $1)) }
        await browserNetworkScriptChecks(workspace: workspace) { text(await tool($0, $1)) }
        await browserLinksChecks(tab: tab, workspace: workspace)
        await browserAgentToolsChecks(workspace: workspace) { text(await tool($0, $1)) }
        await browserStorageChecks(workspace: workspace)
        await browserAgentActionsChecks(tab: tab, workspace: workspace)

        // The browser's own tabs: a target=_blank link opens one, the
        // agent can list, pick and close them, ⌘T makes one.
        let page1 = text(await tool("browser_snapshot"))
        let link =
            page1.components(separatedBy: "\n").first { $0.contains("Open the second page") }?
            .components(separatedBy: "[").dropFirst().first?.components(separatedBy: "]").first ?? ""
        _ = await tool("browser_click", ["ref": link])
        check(
            "a target=_blank link opens a tab",
            await eventually(5) {
                workspace.pages.count == 2 && workspace.activeIndex == 1 && workspace.active?.title == "Second"
            }, "\(workspace.pages.map(\.title))")
        check("…shown in the strip", app.browser?.strip.titles == ["Demo", "Second"], "\(app.browser?.strip.titles ?? [])")
        let tabs = text(await tool("browser_tabs"))
        check("browser_tabs lists them", tabs.contains("[0] Demo") && tabs.contains("* [1] Second"), tabs)
        let back = text(await tool("browser_tab_select", ["index": 0]))
        check("browser_tab_select goes to one", workspace.activeIndex == 0 && back.contains("Page: Demo"), String(back.prefix(80)))
        _ = await tool("browser_tab_close", ["index": 1])
        check("browser_tab_close closes one", workspace.pages.count == 1)
        app.browser?.newPage()
        check("⌘T makes a tab", workspace.pages.count == 2 && workspace.activeIndex == 1)
        app.browser?.closePage(1)
        check("⌘W closes it", workspace.pages.count == 1 && workspace.active === session)
        await browserTabMenuChecks(workspace: workspace, session: session)

        // Zoomed, alone with the sidebar; and the editor's zoom gives way.
        app.setZoomed(.browser)
        check("the browser can fill the window", app.zoomedColumn == .browser && app.terminalColumn?.isCollapsed == true)
        app.setZoomed(nil)
        check("…and give it back", app.zoomedColumn == nil && app.terminalColumn?.isCollapsed == false)

        // The right of the window is one slot (RightSlot): the browser and
        // the pane the changes, the pull request and the usage share take
        // turns in it. Open together, the browser sat in the middle of the
        // window and every column was too narrow to work in.
        app.toggleDiff(nil)
        check(
            "the changes pane takes the browser's place",
            await eventually(2) { self.app.diffItem?.isCollapsed == false && self.app.browserItem?.isCollapsed == true },
            "diff \(app.diffItem?.isCollapsed as Any), browser \(app.browserItem?.isCollapsed as Any)")
        check("…and the title bar's globe goes out with it", !app.browserButton.isOpen)
        app.showUsage(nil)
        check(
            "usage opens in that same slot", app.rightPane.mode == .usage && app.browserItem?.isCollapsed == true,
            "\(app.rightPane.mode)")
        // The gauge pressed again closes it, as the ± badge does the changes.
        app.showUsage(nil)
        check("pressed again, usage closes", await eventually(2) { self.app.diffItem?.isCollapsed == true }, "\(app.diffItem?.isCollapsed as Any)")
        app.showUsage(nil)
        check("and opens again", await eventually(2) { self.app.diffItem?.isCollapsed == false } && app.rightPane.mode == .usage)
        app.toggleBrowser(nil)
        check(
            "the globe takes the slot back",
            await eventually(2) { self.app.browserItem?.isCollapsed == false && self.app.diffItem?.isCollapsed == true }
                && app.browserButton.isOpen)
        app.toggleDiff(nil)
        check(
            "…and the pane takes it again",
            await eventually(2) { self.app.diffItem?.isCollapsed == false && self.app.browserItem?.isCollapsed == true })
        app.toggleDiff(nil)
        check(
            "closing the pane gives the browser back what it took",
            await eventually(2) { self.app.browserItem?.isCollapsed == false && self.app.diffItem?.isCollapsed == true })
        await browserFocusAddressChecks(tab: tab, second: scratch.appendingPathComponent("second.html"))
        await browserCompactRowChecks(tab: tab, page: scratch.appendingPathComponent("second.html"))
        await browserPortsChecks()
        await browserLinkPlacementChecks()
        await browserExtensionChecks(agentTools: listedTools.compactMap { $0["name"] as? String })
        await browserDevelopChecks(tab: tab)
        await browserDeviceModeChecks(tab: tab)
        await browserSizeCaptureChecks(tab: tab)
        await browserElementPickerChecks(tab: tab)
        await browserErrorAttentionChecks(tab: tab)
        await browserPanelChecks(tab: tab)
        await browserProfileChecks(tab: tab)
        await browserHistoryChecks(tab: tab)
        await browserVerticalTabsChecks(tab: tab)
        await browserSitePermissionsChecks(tab: tab)
        await browserImportChecks()
        await browserKeepChecks(tab: tab)

        // Off in Settings: no column, no pages, links go to your browser.
        Settings.shared.set("browser.enabled", .bool(false))
        check("Settings can turn it off", await eventually(2) { self.app.browserItem?.isCollapsed == true && self.app.browserWorkspaces.isEmpty })
        check("…and the title bar's button goes", !app.browserButton.isEnabled && !app.browserButton.isOpen)
        check("…and the rail's Browser panel gives way to Files", await eventually(2) { self.app.sidebarPanel.panel == .files && !self.app.browserPanel.panelVisible })
        check("…and then links aren't taken", !BrowserLinks.opensInside(URL(string: "http://localhost:3000")!, policy: Settings.shared.browserLinks))
        // The MCP server stays for the API client's tools, if those are on;
        // the browser's go from it.
        check("…nor is Claude given the browser", !BrowserMCP.offered.contains { ($0["name"] as? String)?.hasPrefix("browser_") == true })
        check(
            "…its MCP config only for the API client's tools",
            Settings.shared.arguments(for: .claude).contains("--mcp-config") == Settings.shared.apiAgentControl)
        Settings.shared.set("browser.enabled", nil)

        // The token is in the pane's own environment (analysis D-15): the
        // shell hashes it, so it isn't written here either. A tab of its
        // own, at the end — typed earlier, the browser's address bar came
        // up empty.
        check("the bridge is back", await eventually(5) { BrowserBridge.shared.isServing })
        app.newTab(nil)
        guard let typing = app.store.selected else { return check("a tab to type in", false) }
        let own = BrowserBridge.shared.token(forPane: typing.terminal.processTag)
        let hashed = scratch.appendingPathComponent("mcp-token.sha256")
        await runAndExpect(
            "printf %s \"$\(BrowserBridge.tokenVariable)\" | shasum -a 256 | cut -c1-64 > \(DockerCommands.quote(hashed.path))", file: hashed,
            content: SHA256.hash(data: Data(own.utf8)).map { String(format: "%02x", $0) }.joined(), "the pane's environment has its own token")
        app.closeTabsWithoutAsking([typing])
    }

    /// The file tree's New File…, Rename… and Move to Trash…, each through
    /// its sheet, with the editor following; then a drop's move and copy
    /// and Duplicate (EDIT-G7).
    private func fileActionsScenario() async {
        let dir = scratch.appendingPathComponent("files")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        func answer(_ name: String, _ button: String) async -> Bool {
            guard await eventually(2, { self.window.attachedSheet != nil }),
                let field = Self.find(NSTextField.self, in: window.attachedSheet?.contentView, where: { $0.identifier?.rawValue == "fileNameField" })
            else { return false }
            field.stringValue = name
            return clickSheetButton(button)
        }
        app.createItem(in: dir, folder: false)
        check("New File… asks for a name", await answer("notes.md", "Create"))
        let notes = dir.appendingPathComponent("notes.md")
        check(
            "…creates it and opens it in the editor",
            await eventually(2) {
                FileManager.default.fileExists(atPath: notes.path) && self.app.editor?.document.url?.lastPathComponent == "notes.md"
            })
        app.createItem(in: dir, folder: false)
        check("a name that is taken is refused", await answer("notes.md", "Create"))
        check("…and asked again, saying why", await eventually(2) { self.sheetTexts().contains { $0.contains("already there") } }, "\(sheetTexts())")
        _ = clickSheetButton("Cancel")
        _ = await eventually(2) { self.window.attachedSheet == nil }
        app.createItem(in: dir, folder: true)
        check("New Folder… makes a folder", await answer("docs", "Create"))
        var isDirectory: ObjCBool = false
        check(
            "…there",
            await eventually(2) {
                FileManager.default.fileExists(atPath: dir.appendingPathComponent("docs").path, isDirectory: &isDirectory) && isDirectory.boolValue
            })

        app.renameItem(notes)
        check("Rename… asks for the new name", await answer("README.md", "Rename"))
        let readme = dir.appendingPathComponent("README.md")
        check(
            "…renames it, and its tab follows",
            await eventually(2) {
                FileManager.default.fileExists(atPath: readme.path) && !FileManager.default.fileExists(atPath: notes.path)
                    && self.app.editor?.document.url?.lastPathComponent == "README.md"
            }, app.editor?.document.url?.path ?? "nothing open")

        app.trashItem(readme)
        check("Move to Trash… asks first", await eventually(2) { self.window.attachedSheet != nil })
        trashSheetKeys()
        check("…a click moves it", clickSheetButton("Move to Trash"))
        check(
            "…then it is gone, and so is its tab",
            await eventually(3) {
                !FileManager.default.fileExists(atPath: readme.path) && self.app.editor?.buffers.contains { $0.url?.lastPathComponent == "README.md" } != true
            })
        await destructiveSheetChecks()
        await fileTreeTransferChecks()
    }

    /// The editor as Zed's: zoomed, tabs, tree-sitter (markdown too), Zed's
    /// editing commands, pickers, a language server's problems and
    /// completions (the fake one LanguageServerTests uses), the git gutter, vim.
    private func editorZedScenario() async {
        let repo = scratch.appendingPathComponent("zed")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        let main = repo.appendingPathComponent("main.go")
        try? "package main\n\nfunc main() {\n\tprintln(\"hi\")\n}\n".write(to: main, atomically: true, encoding: .utf8)
        _ = try? await Git.run(["init", "-q"], in: repo)
        _ = try? await Git.run(["-c", "user.email=e2e@x", "-c", "user.name=e2e", "add", "."], in: repo)
        _ = try? await Git.run(["-c", "user.email=e2e@x", "-c", "user.name=e2e", "commit", "-qm", "init"], in: repo)
        let readme = repo.appendingPathComponent("README.md")
        try?
            "# Title\n\nSome **bold** text.\n\n## Setup\n\n- install with `mise install`\n- see [the guide](docs/guide.md)\n\n```bash\nmise run dev   # everything\n```\n\n> Note: a quote.\n\n| URL | What |\n|---|---|\n| :3000 | Platform |\n| :3001 | Games |\n"
            .write(to: readme, atomically: true, encoding: .utf8)

        // The fake server, for Go only: the problems, completions, symbols.
        let script = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../Tests/OvertermTests/Fixtures/fake-lsp.py").standardizedFileURL
        let serverLog = scratch.appendingPathComponent("fake-lsp.log")
        LanguageServers.shared.discoveryOverride = { spec in
            spec.id == "go"
                ? LanguageServer.Command(executable: URL(fileURLWithPath: "/usr/bin/python3"), arguments: [script.path, serverLog.path, "watch"])
                : nil
        }
        defer { LanguageServers.shared.discoveryOverride = nil }

        app.openInEditor(main)
        guard let editor = app.editor, let textView = editor.textView else { return check("editor exists", false) }
        check("a file opens beside the terminal, not zoomed", !app.isEditorZoomed && app.editorItem?.isCollapsed == false)
        editor.perform("editor.toggleZoom")
        check("⇧⎋ zooms it", await eventually(3) { self.app.isEditorZoomed && editor.isZoomed })
        editor.perform("editor.toggleZoom")
        check("…and gives the terminal back", await eventually(3) { !self.app.isEditorZoomed })

        // Problems from the language server: a squiggle, the gutter, the status bar.
        check(
            "the language server's problems show", await eventually(8) { editor.active?.diagnostics.first?.message == "unused" },
            (try? String(contentsOf: serverLog, encoding: .utf8)) ?? "no server log")
        check("…drawn under the text", textView.diagnostics.count == 1)
        // The files it registered are watched for it: a file an agent writes
        // beside it is told to it, a README isn't.
        let server = LanguageServers.shared.existingServer(for: main)
        check("the server's watched files are watched", await eventually(5) { server?.watchedFileFolders.isEmpty == false })
        await pause(0.3)
        try? "package main\n".write(to: repo.appendingPathComponent("helper.go"), atomically: false, encoding: .utf8)
        try? "notes\n".write(to: repo.appendingPathComponent("NOTES.md"), atomically: false, encoding: .utf8)
        check(
            "…and a new .go file is told to it (workspace/didChangeWatchedFiles)",
            await eventually(5) { ((try? String(contentsOf: serverLog, encoding: .utf8)) ?? "").contains("helper.go 1") },
            (try? String(contentsOf: serverLog, encoding: .utf8)) ?? "no server log")
        check("…but not a file it didn't ask for", ((try? String(contentsOf: serverLog, encoding: .utf8)) ?? "").contains("NOTES.md") == false)
        check(
            "…counted in the status bar",
            Self.find(NSButton.self, in: editor.view) { $0.identifier?.rawValue == "editorProblems" }?.accessibilityLabel() == "0 errors, 1 warnings")

        // Zed's editing commands.
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        editor.perform("editor.toggleComment")
        check("⌘/ comments the line", textView.string.hasPrefix("// package main"), textView.string)
        editor.perform("editor.toggleComment")
        check("…and back", textView.string.hasPrefix("package main"))
        editor.perform("editor.duplicateLineDown")
        check("⇧⌥↓ duplicates it", textView.string.hasPrefix("package main\npackage main\n"))
        editor.perform("editor.deleteLine")
        check("⇧⌘K deletes it", textView.string.hasPrefix("package main\n\nfunc"))
        // At a line's end (before a word it wouldn't, as in Zed).
        let lineEnd = NSMaxRange((textView.string as NSString).range(of: "println(\"hi\")"))
        textView.setSelectedRange(NSRange(location: lineEnd, length: 0))
        // As typing sends it: no replacement range.
        textView.insertText("(", replacementRange: NSRange(location: NSNotFound, length: 0))
        check("( closes itself", textView.string.contains("println(\"hi\")()\n"), textView.string)
        check("…with the caret between", textView.selectedRange().location == lineEnd + 1)
        // EDIT-G4: the ( asks for the call's signature; the parameter being
        // typed is emphasized (the fake's answer: the caret's column's).
        check(
            "( shows the server's parameter hints over the caret",
            await eventually(5) { editor.signaturePopup.isVisible && editor.signaturePopup.shown?.signature.hasPrefix("func Printf(") == true },
            (try? String(contentsOf: serverLog, encoding: .utf8)) ?? "no server log")
        check(
            "…the parameter being typed emphasized, the signature's documentation under it",
            editor.signaturePopup.shown?.emphasis == NSRange(location: 27, length: 8)
                && editor.signaturePopup.shown?.notes == ["Printf formats."],
            "\(String(describing: editor.signaturePopup.shown))")
        if let escape = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
            isARepeat: false, keyCode: 53)
        {
            check(
                "…and Esc puts them away",
                editor.codeTextView(textView, handleKey: escape, equivalent: false) && !editor.signaturePopup.isVisible && !editor.signatureHelpActive)
        }
        check("the gutter marks the line changed since the commit", await eventually(3) { editor.gutter.gitMarks.contains { $0.kind == .modified } })
        editor.active?.undo.undo()
        check("undo takes it back", !textView.string.contains("()\n"), textView.string)

        // Edits whose changes once overlapped, or left the selection past the
        // text's end: joined, broken and moved lines.
        let asItWas = textView.string
        func edited(_ text: String, _ selections: [NSRange], _ edit: () -> Void) -> String {
            textView.insertText(text, replacementRange: NSRange(location: 0, length: (textView.string as NSString).length))
            textView.setSelectedRanges(selections.map { NSValue(range: $0) }, affinity: .downstream, stillSelecting: false)
            edit()
            return "\(textView.string.debugDescription) \(textView.selectedRanges.map(\.rangeValue))"
        }
        let joined = edited("a\n   \n\nb", [NSRange(location: 0, length: 8)]) { editor.perform("editor.joinLines") }
        check("lines join over a line of blanks and an empty one", joined == "\"a b\" [{0, 3}]", joined)
        // Selections: AppKit keeps no two carets at once.
        let broken = edited("a     b", [NSRange(location: 1, length: 1), NSRange(location: 3, length: 1)]) { textView.insertNewline(nil) }
        check("Return over two selections among the same blanks breaks twice", broken.hasPrefix("\"a\\n\\nb\" "), broken)
        let moved = edited("a\nb", [NSRange(location: 0, length: 2)]) { editor.perform("editor.moveLineDown") }
        check("a line selected with its ending moves under the last one", moved == "\"b\\na\" [{2, 1}]", moved)
        for _ in 0..<12 where textView.string != asItWas { editor.active?.undo.undo() }
        check("…and undo takes all of them back", textView.string == asItWas, textView.string)

        // Pickers.
        editor.perform("editor.goToLine")
        check("⌃G opens Go to Line", editor.picker?.identifier?.rawValue == "goToLine")
        editor.picker?.dismiss()
        editor.perform("editor.goToSymbol")
        check(
            "⇧⌘O lists the server's symbols",
            await eventually(5) { (Self.find(NSTableView.self, in: editor.picker) { _ in true }?.numberOfRows ?? 0) >= 2 })
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] { app.captureWindow(to: png) }
        // A click on the text, outside it, closes it (it stayed open).
        let outside = textView.convert(NSPoint(x: textView.visibleRect.minX + 20, y: textView.visibleRect.maxY - 20), to: nil)
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            NSApp.sendEvent(
                NSEvent.mouseEvent(
                    with: type, location: outside, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!)
        }
        check("a click outside the picker closes it", await eventually(2) { editor.picker == nil })
        editor.picker?.dismiss()

        // Completions: the server's and the file's words.
        textView.setSelectedRange(NSRange(location: (textView.string as NSString).range(of: "println").location, length: 0))
        editor.triggerCompletion(manual: true)
        check("⌃Space asks the server", await eventually(5) { editor.completion?.candidates.contains { $0.label == "Println" } == true })
        editor.dismissCompletion()

        // A second file is a second tab; markdown is coloured inline too.
        app.openInEditor(readme)
        check("another file is another tab", await eventually(3) { editor.buffers.count == 2 && editor.document.url == readme })
        let bold = await eventually(3) {
            guard let storage = textView.textStorage, storage.length > 15 else { return false }
            let font = storage.attribute(.font, at: (storage.string as NSString).range(of: "**bold**").location + 2, effectiveRange: nil) as? NSFont
            return font.map { NSFontManager.shared.traits(of: $0).contains(.boldFontMask) } == true
        }
        check("markdown's **bold** is bold (the inline grammar is injected)", bold)
        check("markdown wraps long lines", textView.textContainer?.widthTracksTextView == true)
        // Markdown can be read rendered: the eye in the header, or ⇧⌘V.
        check(
            "a markdown file offers a preview",
            Self.find(NSButton.self, in: editor.view) { $0.identifier?.rawValue == "markdownPreviewButton" }?.isHidden == false)
        editor.perform("editor.markdownPreview")
        check(
            "⇧⌘V shows it rendered — headings without their #, the table without its pipes",
            editor.preview.isHidden == false && editor.scrollView.isHidden
                && editor.preview.renderedText.string.hasPrefix("Title") && !editor.preview.renderedText.string.contains("|"),
            editor.preview.renderedText.string)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.3)
            app.captureWindow(to: png + "-md.png")
        }
        editor.perform("editor.markdownPreview")
        check("…and ⇧⌘V again is the text", editor.preview.isHidden && !editor.scrollView.isHidden)
        editor.perform("editor.previousFile")
        check("⌥⌘← goes to the other tab", editor.document.url == main)
        editor.saveDocument(nil)
        editor.perform("editor.closeFile")
        check("⌘W closes a tab, not the terminal", await eventually(2) { editor.buffers.count == 1 && editor.document.url == readme })

        // Vim, when asked for.
        Settings.shared.set("editor.vimMode", .bool(true))
        check("vim mode starts", await eventually(2) { editor.vim != nil && textView.blockCursor })
        if let vim = editor.vim {
            editor.textView.setSelectedRange(NSRange(location: 0, length: 0))
            vim.reset()
            for key in ["d", "d"] { _ = vim.handle(VimKey(key)) }
            check("dd deletes a line", !textView.string.hasPrefix("# Title"), textView.string)
            _ = vim.handle(VimKey("u"))
            check("u undoes it", textView.string.hasPrefix("# Title"), textView.string)
            // Mid-insert, to another file and back: the insert's undo group
            // ends in its own file (ended in the next one, undo here raised).
            _ = vim.handle(VimKey("i"))
            textView.insertText("x", replacementRange: NSRange(location: NSNotFound, length: 0))
            app.openInEditor(main)
            _ = await eventually(2) { editor.document.url == main }
            // Vim holds no undo group across keys (the undo manager's own
            // per-event group, which typing outside an event leaves to the
            // run loop, is not vim's); undo back in the file must not raise.
            check("switching files mid-insert leaves vim no undo group open", vim.openGroups == 0, "\(vim.openGroups)")
            app.openInEditor(readme)
            _ = await eventually(2) { editor.document.url == readme }
            editor.active?.undo.undo()
            check("…and undo back in it takes the insert away", textView.string.hasPrefix("# Title"), textView.string)
        }
        // Vim's normal mode doesn't take the editor's shortcuts: ⇧⎋ still
        // toggles the zoom. Handed to the editor's key handler, not posted.
        if let shiftEscape = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [.shift], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
            isARepeat: false, keyCode: 53)
        {
            let zoomed = app.isEditorZoomed
            check("in vim's normal mode, ⇧⎋ is still the zoom", editor.codeTextView(textView, handleKey: shiftEscape, equivalent: false) && app.isEditorZoomed != zoomed)
            app.setEditorZoomed(true)
            app.toggleFileTree(nil)
            check("hiding the sidebar keeps the zoom", app.isEditorZoomed && window.firstResponder === textView)
            app.toggleFileTree(nil)
            app.setEditorZoomed(false)
        }
        Settings.shared.set("editor.vimMode", nil)
        check("vim mode stops", await eventually(2) { editor.vim == nil && !textView.blockCursor })
        editor.saveDocument(nil)
        await inlineDiffChecks(repo: repo, editor: editor)
        editor.requestClose()
        check("closing the editor closes its tabs", await eventually(2) { editor.buffers.isEmpty && self.app.editorItem?.isCollapsed == true })
    }

    /// Badge counts, pane with cards, stage, commit — in a repo with no commit yet.
    private func diffScenario() async {
        let repo = scratch.appendingPathComponent("repo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "ddd\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["add", "a.txt"], in: repo)
        try? "ddd\neee\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? "x\n".write(to: repo.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)

        app.newTab(in: repo)
        check("the model follows the tab into the repo", await eventually { self.app.diff.root?.resolvingSymlinksInPath() == repo.resolvingSymlinksInPath() })
        check("badge counts, before the first commit", await eventually { self.app.diff.totals.added == 3 }, "\(app.diff.totals)")
        check("no diff text while the pane is closed", app.diff.diffs.isEmpty)
        guard let changes = menuItem("View", "Changes") else { return check("View ▸ Changes exists", false) }
        check("View ▸ Changes is ⌥⌘D", changes.keyEquivalent == "d" && changes.keyEquivalentModifierMask == [.command, .option])
        check("View ▸ Changes opens the pane", perform(changes) && app.diffItem?.isCollapsed == false)
        check("and is ticked while it shows", changes.state == .on)
        check("every file gets its diff", await eventually { self.app.diff.diffs.count == 2 })
        check("the diff has the new lines", app.diff.diffs["a.txt"]?.lines.filter { $0.kind == .added }.map(\.text) == ["ddd", "eee"])

        guard let b = app.diff.files.first(where: { $0.path == "b.txt" }) else { return check("b.txt listed", false) }
        await app.diff.toggleStaged(b)
        check("staging", await eventually { self.app.diff.files.first { $0.path == "b.txt" }?.stageState == .full })
        let committed = await app.diff.commitAll(message: "e2e commit")
        let emptied = await eventually { self.app.diff.files.isEmpty }
        check("Commit All commits everything", committed && emptied)
        let log = (try? await Git.run(["log", "--format=%s"], in: repo))?.trimmingCharacters(in: .whitespacesAndNewlines)
        check("the commit is in git", log == "e2e commit", log ?? "nil")
        check("the badge clears", app.diff.totals.added == 0)
        check("to a plain ±, still there to open the pane", app.diff.badge == .plain, "\(String(describing: app.diff.badge))")
        await hunkStagingChecks(repo)
        await checkpointChecks(repo)
        check("View ▸ Changes again closes it", perform(changes) && app.diffItem?.isCollapsed == true)
        check("and it is no longer ticked", changes.state == .off)
    }

    /// What an agent did on its branch, committed or not. Uncommitted shows
    /// the edit under way; Branch shows everything since the branch left
    /// main — the committed change too — and the commit. Once all is
    /// committed the badge shows the branch's totals; on main itself there
    /// is nothing to compare with, and the pane says so.
    private func branchDiffScenario() async {
        let repo = scratch.appendingPathComponent("brepo")
        let worktree = scratch.appendingPathComponent("brepo-feat")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for name in ["a.txt", "b.txt"] { try? "one\n".write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        try? await git(["worktree", "add", "-q", "-b", "feat", worktree.path], in: repo)
        try? "two\n".write(to: worktree.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["commit", "-q", "-am", "Change a", "-m", "The agent's reason."], in: worktree)
        try? "one\nmore\n".write(to: worktree.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)
        let diff = app.diff

        app.newTab(in: worktree)
        let feature = app.store.selected
        check(
            "the model follows the tab into the worktree",
            await eventually { diff.root?.resolvingSymlinksInPath() == worktree.resolvingSymlinksInPath() })
        check("Uncommitted: the edit under way", await eventually { diff.files.map(\.path) == ["b.txt"] }, "\(diff.files.map(\.path))")
        check("Branch: the committed file too", await eventually { diff.branchFiles.map(\.path) == ["a.txt", "b.txt"] }, "\(diff.branchFiles.map(\.path))")
        check("the badge shows what is uncommitted", diff.badge == .uncommitted(added: 1, removed: 0), "\(String(describing: diff.badge))")

        app.toggleDiff(nil)
        check("the pane opens on Uncommitted", await eventually { self.app.diffItem?.isCollapsed == false && diff.diffs.count == 1 })
        check("Uncommitted says nothing about the branch", diff.shownScope == .uncommitted && diff.scopeNote == nil)
        // The switch's Branch button.
        diff.choose(.branch)
        check("Branch lists both files", await eventually { diff.shownFiles.map(\.path) == ["a.txt", "b.txt"] }, "\(diff.shownFiles.map(\.path))")
        check(
            "and the commit, with its reason",
            diff.commits.map(\.subject) == ["Change a"] && diff.commits.first?.body == "The agent's reason." && diff.commits.first?.files == ["a.txt"],
            "\(diff.commits)")
        check("the header says what it compares with", diff.scopeNote == "Since main · 1 commit", diff.scopeNote ?? "nil")
        check(
            "each file's diff is from where the branch left main",
            await eventually { diff.diffs["a.txt"]?.lines.filter { $0.kind == .added }.map(\.text) == ["two"] && diff.diffs.count == 2 })
        check("the pick is remembered", AppEnvironment.defaults.string(forKey: DiffModel.scopeKey) == "branch")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }

        // The agent commits the rest.
        await pause(0.5)
        try? await git(["commit", "-q", "-am", "More b"], in: worktree)
        check("nothing is uncommitted then", await eventually { diff.files.isEmpty }, "\(diff.files.map(\.path))")
        check(
            "the branch keeps both files and both commits",
            await eventually { diff.branchFiles.count == 2 && diff.commits.map(\.subject) == ["More b", "Change a"] }, "\(diff.commits.map(\.subject))")
        check("the badge shows the branch's totals", diff.badge == .branch(added: 2, removed: 1), "\(String(describing: diff.badge))")
        check("the header counts both commits", diff.scopeNote == "Since main · 2 commits", diff.scopeNote ?? "nil")

        app.newTab(in: repo)
        check("on main there is nothing to compare with", await eventually { diff.comparison == .onBase("main") }, "\(String(describing: diff.comparison))")
        check(
            "the pane says so and shows Uncommitted", diff.scopeNote == "On main — nothing to compare with" && diff.shownScope == .uncommitted,
            diff.scopeNote ?? "nil")
        app.toggleDiff(nil)

        // The ± badge opens the pane on what it counts; View ▸ Changes (⌥⌘D)
        // opens it on the scope picked last.
        guard let feature, let changes = menuItem("View", "Changes") else { return check("the branch's tab, View ▸ Changes", false) }
        app.store.select(feature)
        check(
            "back on the branch, the badge shows its totals",
            await eventually {
                diff.root?.resolvingSymlinksInPath() == worktree.resolvingSymlinksInPath() && diff.badge == .branch(added: 2, removed: 1)
            }, "\(String(describing: diff.badge))")
        // Uncommitted picked in the pane's switch, and the pane closed.
        perform(changes)
        diff.choose(.uncommitted)
        perform(changes)
        check(
            "View ▸ Changes opens on the scope picked last, whatever the badge counts",
            perform(changes) && app.diffItem?.isCollapsed == false && diff.shownScope == .uncommitted, "\(diff.shownScope)")
        perform(changes)
        // Last on the Pull Request view: the badge is about changes.
        app.rightPane.mode = .pullRequest
        app.toggleDiffFromBadge()
        check(
            "the badge showing the branch's totals opens Branch", app.diffItem?.isCollapsed == false && diff.shownScope == .branch,
            "open: \(app.diffItem?.isCollapsed == false), \(diff.shownScope)")
        check("on the changes, not the pull request", app.rightPane.mode == .changes)
        check("listing the branch's files", await eventually { diff.shownFiles.map(\.path) == ["a.txt", "b.txt"] }, "\(diff.shownFiles.map(\.path))")
        app.toggleDiffFromBadge()
        check("the badge again closes it", await eventually(2) { self.app.diffItem?.isCollapsed == true })

        // Branch picked in the switch; then an edit is under way.
        perform(changes)
        diff.choose(.branch)
        perform(changes)
        try? "one\nmore\nstill more\n".write(to: worktree.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)
        check("an edit under way: the badge counts it", await eventually { diff.badge == .uncommitted(added: 1, removed: 0) }, "\(String(describing: diff.badge))")
        app.toggleDiffFromBadge()
        check(
            "the badge showing uncommitted totals opens Uncommitted",
            app.diffItem?.isCollapsed == false && diff.shownScope == .uncommitted && diff.shownFiles.map(\.path) == ["b.txt"],
            "\(diff.shownScope) \(diff.shownFiles.map(\.path))")
        app.toggleDiffFromBadge()
    }

    /// Why each file changed, on its card: what Claude said making the edit,
    /// from a transcript in Claude Code's shape (a scratch projects
    /// directory, never ~/.claude) — never the words of an edit that failed
    /// — read only once the pane is open; a click shows the edits before; in
    /// Branch the commits that touched the file too. A file no session
    /// edited says nothing.
    private func whyScenario() async {
        let projects = scratch.appendingPathComponent("claude-projects")
        ClaudeUsageReader.projectsDirectory = projects
        let repo = scratch.appendingPathComponent("whyrepo")
        let worktree = scratch.appendingPathComponent("whyrepo-feat")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for name in ["a.txt", "b.txt"] { try? "one\n".write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        try? await git(["worktree", "add", "-q", "-b", "feat", worktree.path], in: repo)
        try? "one\ntwo\n".write(to: worktree.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["commit", "-q", "-am", "Teach a.txt to count"], in: worktree)
        try? "one\ntwo\nthree\n".write(to: worktree.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? "one\nmore\n".write(to: worktree.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)

        let earlier = "a.txt should count; adding the second line."
        let failed = "Trying the edit on a line that is not there."
        let reason = "a.txt stops at two; the count goes on to three."
        writeTranscript(
            earlier: earlier, failed: failed, reason: reason, file: worktree.appendingPathComponent("a.txt").path,
            // Claude Code names the folder after its cwd, symlinks resolved.
            in: projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: ClaudeEdits.canonical(worktree.path))))

        let diff = app.diff
        app.newTab(in: worktree)
        check(
            "the model follows the tab into the worktree",
            await eventually { diff.root?.resolvingSymlinksInPath() == worktree.resolvingSymlinksInPath() })
        check("both files are changed", await eventually { diff.files.map(\.path) == ["a.txt", "b.txt"] }, "\(diff.files.map(\.path))")
        await pause(0.5)
        check("no transcript is read while the pane is closed", diff.reasons.isEmpty)

        guard let changes = menuItem("View", "Changes") else { return check("View ▸ Changes exists", false) }
        check("View ▸ Changes opens the pane", perform(changes) && app.diffItem?.isCollapsed == false)
        // What the cards show (DiffPanelView renders `why(for:)` as it is).
        func said(_ path: String) -> [String?] { diff.why(for: path).shownReasons.map(\.reason?.text) }
        check("a.txt's card says why: Claude's words at its last edit", await eventually { said("a.txt") == [reason] }, "\(said("a.txt"))")
        let newest = diff.why(for: "a.txt").shownReasons.first
        check("in Claude's words, with when", newest?.reason?.source == .said && newest?.time.map { ClaudeEdits.ago($0) } == "just now")
        check("and that there is more", diff.why(for: "a.txt").hiddenReasons == 1)
        check("b.txt, which no session edited, has nothing to say", diff.why(for: "b.txt").isEmpty)
        check("Uncommitted lists no commits", diff.why(for: "a.txt").commits.isEmpty)
        // A click on the strip.
        diff.toggleWhy("a.txt")
        check("opened, it shows what Claude said at the edit before", said("a.txt") == [reason, earlier], "\(said("a.txt"))")
        check("an edit that failed changed nothing: its words never show", !diff.reasons.values.joined().contains { $0.reason?.text == failed })

        // The switch's Branch button.
        diff.choose(.branch)
        check(
            "Branch lists the commit that touched a.txt on its card",
            await eventually { diff.shownScope == .branch && diff.why(for: "a.txt").commits.map(\.subject) == ["Teach a.txt to count"] },
            "\(diff.why(for: "a.txt").commits.map(\.subject))")
        check("with Claude's words still", said("a.txt") == [reason, earlier])
        check("b.txt no commit touched", diff.why(for: "b.txt").isEmpty)
        diff.toggleWhy("a.txt")
        check("a second click shows the newest again", said("a.txt") == [reason])
        await reasonGroupChecks(worktree, reason: reason)
        await codexWhyChecks()
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }
    }

    /// A session transcript in Claude Code's shape (2.1.28x): a prompt; words,
    /// an edit and its result for each change — the first one's result an
    /// error — each part on a line of its own.
    private func writeTranscript(earlier: String, failed: String, reason: String, file: String, in folder: URL) {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let start = Date()
        func line(_ type: String, _ body: String, at second: Int, extra: String = "") -> String {
            let stamp = formatter.string(from: start.addingTimeInterval(TimeInterval(second)))
            return
                #"{"parentUuid":null,"isSidechain":false,\#(body),"type":"\#(type)","uuid":"u\#(second)","timestamp":"\#(stamp)","cwd":"\#((file as NSString).deletingLastPathComponent)","sessionId":"00000000-0000-0000-0000-0000000000f1","version":"2.1.281"\#(extra)}"#
        }
        func said(_ text: String, at second: Int) -> String {
            line("assistant", #""message":{"id":"msg_\#(second)","role":"assistant","model":"claude-opus-5","content":[{"type":"text","text":"\#(text)"}]}"#, at: second)
        }
        func edit(_ id: String, at second: Int) -> String {
            line(
                "assistant",
                #""message":{"id":"msg_\#(second)","role":"assistant","model":"claude-opus-5","content":[{"type":"tool_use","id":"\#(id)","name":"Edit","input":{"file_path":"\#(file)","old_string":"two","new_string":"two\nthree","replace_all":false}}]}"#,
                at: second)
        }
        func result(_ id: String, error: Bool, at second: Int) -> String {
            error
                ? line(
                    "user",
                    #""message":{"role":"user","content":[{"type":"tool_result","content":"<tool_use_error>String to replace not found in file.</tool_use_error>","is_error":true,"tool_use_id":"\#(id)"}]}"#,
                    at: second, extra: #","toolUseResult":"Error: String to replace not found in file.""#)
                : line(
                    "user", #""message":{"role":"user","content":[{"tool_use_id":"\#(id)","type":"tool_result","content":"The file has been updated successfully."}]}"#,
                    at: second,
                    extra:
                        #","toolUseResult":{"filePath":"\#(file)","structuredPatch":[{"oldStart":2,"oldLines":1,"newStart":2,"newLines":2,"lines":[" two","+three"]}],"userModified":false}"#
                )
        }
        let lines = [
            line("user", #""message":{"role":"user","content":"make a.txt count"}"#, at: 0),
            said(earlier, at: 1), edit("toolu_e2e_1", at: 2), result("toolu_e2e_1", error: false, at: 3),
            line("user", #""message":{"role":"user","content":"and on to three"}"#, at: 4),
            said(failed, at: 5), edit("toolu_e2e_2", at: 6), result("toolu_e2e_2", error: true, at: 7),
            said(reason, at: 8), edit("toolu_e2e_3", at: 9), result("toolu_e2e_3", error: false, at: 10),
        ]
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? (lines.joined(separator: "\n") + "\n").write(
            to: folder.appendingPathComponent("00000000-0000-0000-0000-0000000000f1.jsonl"), atomically: true, encoding: .utf8)
    }

    /// The changes pane reads like code: a Swift change in the editor's
    /// colours — a block comment over context lines a comment on each line,
    /// keywords, strings, numbers — and, in a line that was edited rather
    /// than replaced, the part that changed, on it and on the line it
    /// replaced. A file the highlighter doesn't know stays plain. With many
    /// files the cards start folded, a list of them, and what the user folds
    /// or opens stays so. SwiftUI builds no accessibility tree in-process:
    /// the checks are on what each line and card is given
    /// (`FileDiff.style(of:)`, `DiffModel.isFolded`), which the view draws as it is.
    private func diffStyleScenario() async {
        let repo = scratch.appendingPathComponent("stylerepo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        func write(_ name: String, _ lines: [String]) {
            try? (lines.joined(separator: "\n") + "\n").write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8)
        }
        write("Greeter.swift", ["/* Greets", "   the user. */", "func greet() -> String {", "    let times = 1", "    return \"hello\"", "}"])
        write("notes.txt", ["status: draft"])
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        write(
            "Greeter.swift",
            ["/* Greets", "   the user. */", "func greet() -> String {", "    let times = 2", "    return \"hello, world\"", "    // unreachable, on purpose", "}"])
        write("notes.txt", ["status: final"])
        let diff = app.diff

        app.newTab(in: repo)
        check("the model follows the tab into the repo", await eventually { diff.root?.resolvingSymlinksInPath() == repo.resolvingSymlinksInPath() })
        guard let changes = menuItem("View", "Changes") else { return check("View ▸ Changes exists", false) }
        check("View ▸ Changes opens the pane", perform(changes) && app.diffItem?.isCollapsed == false)
        guard await eventually(10, { diff.diffs.count == 2 }), let greeter = diff.diffs["Greeter.swift"], let notes = diff.diffs["notes.txt"] else {
            return check("both files' diffs load", false, "\(diff.diffs.keys.sorted())")
        }
        /// What a line is given: its colours, "kind: text", then its changed part.
        func drawn(_ file: DiffModel.FileDiff, _ kind: DiffLine.Kind, _ text: String) -> [String] {
            guard let line = file.lines.first(where: { $0.kind == kind && $0.text == text }) else { return ["no \(kind) line \(text)"] }
            let style = file.style(of: line)
            let ns = line.text as NSString
            return style.tokens.map { "\($0.kind): \(ns.substring(with: $0.range))" } + (style.changed.map { ["changed: \(ns.substring(with: $0))"] } ?? [])
        }
        let comment = [drawn(greeter, .context, "/* Greets"), drawn(greeter, .context, "   the user. */")]
        check("a block comment over two context lines is a comment on each", comment == [["comment: /* Greets"], ["comment:    the user. */"]], "\(comment)")
        let signature = drawn(greeter, .context, "func greet() -> String {")
        check("a keyword on a context line", signature == ["keyword: func"], "\(signature)")
        let replaced = drawn(greeter, .removed, "    let times = 1")
        check("an edited line: its keyword and number, and the part replaced", replaced == ["keyword: let", "number: 1", "changed: 1"], "\(replaced)")
        let replacing = drawn(greeter, .added, "    let times = 2")
        check("the line that replaced it: the part that replaced it", replacing == ["keyword: let", "number: 2", "changed: 2"], "\(replacing)")
        let removed = drawn(greeter, .removed, "    return \"hello\"")
        check("a string on a removed line, nothing of it replaced", removed == ["keyword: return", "string: \"hello\""], "\(removed)")
        let added = drawn(greeter, .added, "    return \"hello, world\"")
        check("its added line marks what was added", added == ["keyword: return", "string: \"hello, world\"", "changed: , world"], "\(added)")
        let note = drawn(greeter, .added, "    // unreachable, on purpose")
        check("an added comment, with no line to pair with", note == ["comment: // unreachable, on purpose"], "\(note)")
        check("a closing brace is plain", drawn(greeter, .context, "}") == [])
        let plain = [drawn(notes, .removed, "status: draft"), drawn(notes, .added, "status: final")]
        check("a file the highlighter doesn't know: no colours, what changed marked", plain == [["changed: draft"], ["changed: final"]], "\(plain)")

        // Many files: the pane reads as a list of them.
        check("two files: their cards start open", !diff.isFolded("Greeter.swift") && !diff.isFolded("notes.txt"))
        // Nine more, moved in at once: a refresh sees all of them or none.
        let batch = scratch.appendingPathComponent("more")
        try? FileManager.default.createDirectory(at: batch, withIntermediateDirectories: true)
        for i in 1...9 { try? "one more\n".write(to: batch.appendingPathComponent("more\(i).txt"), atomically: true, encoding: .utf8) }
        try? FileManager.default.moveItem(at: batch, to: repo.appendingPathComponent("more"))
        let more = (1...9).map { "more/more\($0).txt" }
        check("eleven files: the cards that come start folded", await eventually { diff.shownFiles.count == 11 } && more.allSatisfy(diff.isFolded))
        check("the open ones stay open: one may be being read", !diff.isFolded("Greeter.swift") && !diff.isFolded("notes.txt"))
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }
        // The pane header's Expand All, then Collapse All.
        diff.expandAll()
        check("Expand All opens every card", diff.shownFiles.allSatisfy { !diff.isFolded($0.path) })
        diff.collapseAll()
        check("Collapse All folds every card", diff.everyCardFolded)
        // A click on a card's header, then the agent writes another file.
        diff.toggleFold("Greeter.swift")
        write("more10.txt", ["and another"])
        check(
            "a card opened with a click stays open through a refresh",
            await eventually { diff.shownFiles.count == 12 } && !diff.isFolded("Greeter.swift") && diff.isFolded("more10.txt"))

        let busy = scratch.appendingPathComponent("busyrepo")
        try? FileManager.default.createDirectory(at: busy, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: busy)
        for i in 1...12 { try? "new\n".write(to: busy.appendingPathComponent("file\(i).txt"), atomically: true, encoding: .utf8) }
        app.newTab(in: busy)
        check(
            "a checkout with 12 changed files opens as a list, every card folded",
            await eventually { diff.root?.resolvingSymlinksInPath() == busy.resolvingSymlinksInPath() && diff.shownFiles.count == 12 } && diff.everyCardFolded)
    }

    /// Dividers can be grabbed next to the 1 pt line and dragged.
    private func layout() async {
        realKeysAreKeptOut()
        if app.sidebarItem?.isCollapsed == true { app.toggleFileTree(nil) }
        await pause(0.5)
        let splitView = app.split.splitView
        guard let sidebar = app.sidebarItem?.viewController.view else { return check("sidebar", false) }
        let before = sidebar.frame.width
        let x = sidebar.superview!.frame.maxX + splitView.dividerThickness / 2 + 3
        let start = splitView.convert(NSPoint(x: x, y: splitView.bounds.midY), to: nil)
        let end = NSPoint(x: start.x + 80, y: start.y)
        // In steps, as a hand drags: since macOS 27 a divider's tracking
        // loop takes the first drag of a press for nothing.
        await queuedDrag(from: start, to: end)
        check(
            "the sidebar divider drags from 3 pt off the line", abs(sidebar.frame.width - before - 80) < 2,
            "\(before) → \(sidebar.frame.width), the press answered by \(Self.answering(window, at: start))")
        let terminalWidth = app.store.selected?.terminal.frame.width ?? 0
        check("the terminal keeps its minimum", terminalWidth >= 240, "\(terminalWidth)")

        // The sidebar's rail is chrome of a fixed width down its edge, so
        // the column's minimum has to hold the rail *and* a panel wide
        // enough to read: taken out of the panel's own minimum, every file
        // name was truncated at the narrowest width.
        check(
            "the sidebar's minimum holds the rail and a readable panel",
            app.sidebarItem?.minimumThickness == SidebarRail.minimumSidebarWidth
                && SidebarRail.minimumSidebarWidth - SidebarRail.width >= 176,
            "\(app.sidebarItem?.minimumThickness ?? 0)")
        let panel = app.sidebarPanel.panel
        for item in SidebarPanel.allCases { app.sidebarPanel.panel = item }
        check("every panel in the rail can be the one showing", app.sidebarPanel.panel == SidebarPanel.allCases.last)
        app.sidebarPanel.panel = panel

        // The chrome: every column is a card, and the gaps are measured
        // where they are seen — between the cards themselves, with the
        // shut columns (editor, changes, inbox) costing nothing. A divider
        // wide enough to be the gap was measured for those too, and took
        // 30 pt off the right of the window.
        let columns = app.split.splitViewItems.map(\.viewController.view)
        check("every column is a card", columns.allSatisfy { $0 is CardColumn }, columns.map { "\(Swift.type(of: $0))" }.joined(separator: ", "))
        let body = splitView.superview!
        let content = window.contentView!
        func cards() -> [CGRect] {
            app.split.splitViewItems.filter { !$0.isCollapsed }
                .map { $0.viewController.view.superview!.frame.insetBy(dx: CardColumn.margin, dy: 0) }
        }
        func gaps(_ shown: [CGRect]) -> [CGFloat] { zip(shown, shown.dropFirst()).map { $1.minX - $0.maxX } }
        let shown = cards()
        check(
            "and they are \(Int(CardColumn.gap)) pt apart", gaps(shown).allSatisfy { abs($0 - CardColumn.gap) < 0.5 },
            gaps(shown).map { "\($0)" }.joined(separator: ", "))
        check(
            "the cards are inset from the window on every side",
            body.frame.minX + (shown.first?.minX ?? 0) == CardColumn.gap
                && content.frame.maxX - (body.frame.minX + (shown.last?.maxX ?? 0)) == CardColumn.gap
                && body.frame.minY == CardColumn.gap
                // Under the strip as well, since the strip became a panel:
                // the terminal ran straight into it.
                && abs(content.frame.maxY - body.frame.maxY - (app.tabBarView?.frame.height ?? 0) - CardColumn.gap) < 0.5,
            "\(shown.map { $0.integral }) in body \(body.frame.integral) of \(content.frame.integral)")

        // The changes pane opens with the editor still shut between it and
        // the terminal — the case a measured divider made worst: two of
        // them, 20 pt, in the middle of the window.
        app.toggleDiff(nil)
        // Uncollapsing is published before the pane is laid out; its frame
        // is .null until then, and .null insets to infinity — and on a slow
        // machine it is next given a width before its place: 0 pt tall, at
        // the window's left. Laid out is tall, and right of every card shown
        // before it.
        let laidOut = await eventually(3) {
            guard let item = self.app.diffItem, let frame = item.viewController.view.superview?.frame, !frame.isNull else { return false }
            let others = self.app.split.splitViewItems.filter { $0 !== item && !$0.isCollapsed }
            let left = others.compactMap { $0.viewController.view.superview?.frame.maxX }.max() ?? 0
            return frame.width > 1 && frame.height > 0 && frame.minX >= left
        }
        check("the changes pane's column is laid out", laidOut, "\(String(describing: app.diffItem?.viewController.view.superview?.frame))")
        let opened = cards()
        check("a column opening beyond a shut one keeps the gap", gaps(opened).allSatisfy { abs($0 - CardColumn.gap) < 0.5 }, gaps(opened).map { "\($0)" }.joined(separator: ", "))
        check(
            "and the window's inset is unchanged",
            content.frame.maxX - (body.frame.minX + (opened.last?.maxX ?? 0)) == CardColumn.gap,
            "\(opened.map { $0.integral })")
        await rightSlotDrags("the changes")
        app.rightPane.containerOpened = true
        app.rightPane.mode = .container
        await rightSlotDrags("Docker's container")
        app.rightPane.mode = .changes
        app.rightPane.containerOpened = false
        app.toggleDiff(nil)
        // The strip is the row the traffic lights sit in, or the tabs float
        // above or below them.
        let close = window.standardWindowButton(.closeButton)!
        let lights = close.convert(close.bounds, to: nil)
        let strip = app.tabBarView?.frame.height ?? 0
        check(
            "the strip is as tall as the traffic lights' row",
            abs(strip - ((window.frame.height - lights.maxY) * 2 + lights.height)) < 2,
            "strip \(strip), lights \(lights.integral) in \(window.frame.height)")
        let heights = Set(app.store.tabFrames.values.map { Int($0.height) })
        check("a loose tab is a card's height", heights == [Int(TabCard.height)], "\(heights)")
        // And a group is exactly the same height as the tab beside it:
        // the island's inset twice over plus the tab it holds. They were
        // 36 and 30, and the strip looked it.
        check(
            "a group's island is the same height as a tab",
            TabCard.nested + TabCard.inset * 2 == TabCard.height,
            "island \(TabCard.nested + TabCard.inset * 2), tab \(TabCard.height)")

        // The strip fills the title bar and has to behave like one: its
        // empty space drags the window and a double-click there zooms it.
        // Both have been lost three times — to a colour painted in front
        // of the drag area, to the scroll view the tabs now live in, and
        // to that scroll view again. The second half is the one that hides:
        // the clip view moves the window on a drag, so "something
        // draggable answers" passed while double-clicking did nothing —
        // AppKit zooms no window for a background drag. So: the view that
        // answers for the empty strip must be the drag area itself, in
        // several places along it, and that view must zoom the window.
        // (The click can't be sent at the window here — the run is never
        // activated, and AppKit holds a mouse-down for an inactive app.)
        // And it sits on the window's own chrome: no glass the toolbar lays
        // behind its item (macOS 26's platter hung 8 pt under the bar, a
        // grey band across the window under the tabs).
        //
        // With the What's New chip showing (onboarding 7.9): it takes the
        // update chip's place in the strip, never the drag area's.
        let updates = UpdateChecker.shared
        AppEnvironment.defaults.removeObject(forKey: UpdateChecker.whatsNewSeenKey)
        updates.noteLaunch(.upgraded(from: "1.6.1"), changelog: whatsNewChangelog(updates.currentVersion), enabled: true)
        defer {
            // No update remembered: the next launch's note shows no chip
            // (a `.same` alone reads the update kept above and shows it again).
            AppEnvironment.defaults.removeObject(forKey: UpdateChecker.whatsNewFromKey)
            updates.noteLaunch(.same)
        }
        check("the What's New chip is in the strip for these", await eventually(3) { WhatsNewChip.drawn != nil }, String(describing: WhatsNewChip.drawn))
        // Where the chip itself is, a point is the chip's, not empty strip:
        // its frame is the strip's own, put in the window's x.
        let stripX = app.tabBarView?.convert(NSPoint.zero, to: nil).x ?? 0
        let chip = WhatsNewChip.drawn?.frame.offsetBy(dx: stripX, dy: 0)
        let backdrops = Self.stripBackdrops(app.tabBarView)
        check("nothing is drawn behind the strip", backdrops.isEmpty, backdrops.joined(separator: ", "))
        // The empty space is the strip's own, read from its frames: past the
        // tabs' row and before the chips at its right end (where the tabs'
        // scroll view stops). A fraction of the window's width landed on the
        // chips in a narrow window — CI's is 1024 pt wide.
        func extent(_ role: StripExtentNSView.Role) -> CGRect? {
            func find(_ view: NSView) -> StripExtentNSView? {
                if let extent = view as? StripExtentNSView, extent.role == role { return extent }
                for child in view.subviews { if let found = find(child) { return found } }
                return nil
            }
            return app.tabBarView.flatMap(find).map { $0.convert($0.bounds, to: nil) }
        }
        let row = extent(.row)
        let scroller = extent(.scroller)
        let empty = (row?.maxX ?? 0)...max(row?.maxX ?? 0, scroller?.maxX ?? 0)
        check(
            "the strip has empty space between its tabs and its chips", empty.upperBound - empty.lowerBound > 60,
            "row \(String(describing: row)), scroller \(String(describing: scroller)) in \(window.frame.width)")
        var dragArea: WindowDragView?
        for fraction in [0.35, 0.55, 0.75] {
            let point = NSPoint(x: empty.lowerBound + (empty.upperBound - empty.lowerBound) * fraction, y: lights.midY)
            if let chip, (chip.minX - 8...chip.maxX + 8).contains(point.x) { continue }
            let onTop = window.contentView?.superview?.hitTest(point)
            dragArea = dragArea ?? onTop as? WindowDragView
            check(
                "the strip's empty space \(Int(fraction * 100))% along moves the window and zooms it", onTop is WindowDragView,
                "\(String(describing: onTop)) — canMove=\(onTop?.mouseDownCanMoveWindow ?? false)")
        }
        if let dragged = dragArea,
            let doubleClick = NSEvent.mouseEvent(
                with: .leftMouseDown, location: NSPoint(x: window.frame.width * 0.55, y: lights.midY), modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, eventNumber: 0,
                clickCount: 2, pressure: 1)
        {
            // On a laptop's own screen the run's window can already fill
            // it, and zooming a zoomed window whose standard frame is the
            // same changes nothing; on CI's virtual Mac it is taller than the
            // visible area once the Dock has come (708 pt of 677), and zoom
            // left it so. Start from a frame inside the screen, smaller, so
            // the double-click has something to zoom to.
            let restore = window.frame
            if let visible = window.screen?.visibleFrame {
                window.setFrame(visible.insetBy(dx: visible.width * 0.1, dy: visible.height * 0.1), display: true)
            }
            defer { window.setFrame(restore, display: true) }
            window.layoutIfNeeded()
            // Where its layout's least height is more than the screen shows
            // (CI's 1024×768 with its Dock: 708 pt of 676) the zoomed frame
            // is never the standard one, and `isZoomed` stays false: there
            // the zoom is told by the frame it moved to.
            let visible = window.screen?.visibleFrame ?? .zero
            let zoomed = window.isZoomed
            let before = window.frame
            dragged.mouseDown(with: doubleClick)
            check(
                "and a double-click on it zooms the window", await eventually(3) { self.window.isZoomed != zoomed || self.window.frame != before },
                "still \(zoomed), \(window.frame) from \(before) in \(visible)")
            if window.isZoomed != zoomed { window.performZoom(nil) }
        } else {
            check("the strip's empty space is the drag area at all", false)
        }
    }

    /// What lies behind the strip between it and the toolbar's own view:
    /// glass, a platter or a material — what AppKit draws behind a bordered
    /// item. Empty when the strip sits on the chrome.
    package static func stripBackdrops(_ strip: NSView?) -> [String] {
        var found: [String] = []
        var view = strip?.superview
        while let current = view {
            let name = String(describing: Swift.type(of: current))
            if name.hasPrefix("NSToolbarView") || name.hasPrefix("NSTitlebarView") { break }
            if current is NSVisualEffectView || (name.contains("Glass") && name != "NSGlassContainerView") || name.contains("Platter") {
                found.append(name)
            }
            view = current.superview
        }
        return found
    }

    /// Dropping a tab onto a pane: the only way to make a split out of
    /// something that is already running.
    /// The simulator in the browser's column: the title bar's phone puts
    /// it there, the globe gives the column back, and closing it stops the
    /// reading — whatever this Mac has booted (or hasn't).
    private func simulatorScenario() async {
        app.toggleBrowser(nil)
        await pause(0.4)
        guard let column = app.browserColumn else { return check("the window has a browser column", false) }
        check("the globe opens the column on the browser", column.mode == .web && !column.browser.view.isHidden)
        check("…and the phone beside it is unlit", app.browserButton.isOpen && !app.browserButton.isSimulator)
        check("…with nothing read", !column.simulator.isActive)

        app.toggleSimulator(nil)
        await pause(0.4)
        let simulator = column.simulator
        check(
            "the phone shows the simulator in the same column",
            column.mode == .simulator && column.browser.view.isHidden && !simulator.view.isHidden)
        check("…and lights in the title bar", app.browserButton.isOpen && app.browserButton.isSimulator)
        check("…and it looks for the devices", simulator.isActive)
        if let tab = app.store.selected { await simulatorMaskChecks(simulator, tab: tab) }
        // Xcode is on the machines this runs on, but a booted simulator is
        // nobody's promise: both answers are right, each with its own face.
        let listed = await eventually(20) { !simulator.devices.isEmpty }
        if listed, let booted = simulator.devices.first(where: \.isBooted) {
            check("the picker is on the booted device", simulator.selected?.udid == booted.udid, simulator.selected?.label ?? "none")
            // Xcode's own frameworks make it live and touchable; without
            // them the pane falls back to screenshots. Both are a picture.
            let arrived = await eventually(25) { simulator.mirrorStatus == .live || simulator.mirrorStatus == .polling }
            check("…and its screen arrives", arrived, "\(simulator.mirrorStatus)")
            check("…live, over Xcode's own frameworks", simulator.mirrorStatus == .live, "\(simulator.mirrorStatus) — screenshots instead")
            await simulatorCameraChecks(simulator)
            await simulatorPickChecks(simulator)
            await simulatorDeviceMenuChecks(simulator)
            // The device's own Home button, pressed the way a person does
            // — live when the device takes input, and grey when it doesn't
            // (an Xcode that drops the taps, or a guest that refuses the
            // HID client), which is not the same thing as a live picture.
            note("takes input: \(simulator.takesInput), CoreSimulator \(SimulatorHost.coreSimulatorVersion ?? "?")")
            let home = Self.find(NSButton.self, in: app.window?.contentView) { $0.identifier?.rawValue == "simulatorHome" }
            if let home {
                check(
                    "the pane's Home button is live exactly when the device takes input",
                    await eventually(3) { home.isEnabled == simulator.takesInput },
                    "enabled: \(home.isEnabled), takes input: \(simulator.takesInput)")
                if simulator.takesInput { home.performClick(nil) }
            } else {
                check("the pane has a Home button", false)
            }
            if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
                await pause(1.0)
                app.captureWindow(to: png + "-simulator.png")
            }
        } else {
            check("nothing booted: the camera is grey", !simulator.cameraButton.isEnabled)
            check("nothing booted: nothing is read", simulator.mirrorStatus == .stopped, "\(simulator.mirrorStatus)")
        }

        if listed { await simulatorBootChecks(simulator) }
        await simulatorAppVerbChecks(simulator)
        await simulatorSettingChecks(simulator)
        check(
            "↗'s tip says where taps go", simulator.openButton.toolTip == SimulatorViewController.openTip(takesInput: simulator.takesInput),
            simulator.openButton.toolTip ?? "none")

        app.toggleBrowser(nil)
        await pause(0.4)
        check(
            "the globe gives the column back to the browser",
            column.mode == .web && !simulator.isActive && simulator.mirrorStatus == .stopped && !app.browserButton.isSimulator)

        app.toggleSimulator(nil)
        await pause(0.3)
        app.toggleSimulator(nil)
        await pause(0.5)
        check(
            "the phone again shuts the column, and the reading with it",
            app.browserItem?.isCollapsed == true && !simulator.isActive && simulator.mirrorStatus == .stopped)
        await simulatorPresentationChecks(column)

        // Each has its own switch in Settings ▸ Browser, and its button goes with it.
        app.toggleSimulator(nil)
        await pause(0.3)
        Settings.shared.set("browser.simulator", .bool(false))
        check("the simulator off, its phone goes from the title bar", await eventually(3) { !self.app.browserButton.isSimulatorEnabled })
        check("the globe stays", app.browserButton.isEnabled)
        check("and the column it was showing shuts", await eventually(3) { self.app.browserItem?.isCollapsed == true })
        app.toggleSimulator(nil)
        await pause(0.3)
        check("the phone does nothing while it's off", app.browserItem?.isCollapsed == true)
        Settings.shared.set("browser.enabled", .bool(false))
        Settings.shared.set("browser.simulator", nil)
        check(
            "the browser off and the simulator on: the phone without the globe",
            await eventually(3) { self.app.browserButton.isSimulatorEnabled && !self.app.browserButton.isEnabled })
        app.toggleSimulator(nil)
        check("and the simulator still opens", await eventually(3) { self.app.browserItem?.isCollapsed == false && column.mode == .simulator })
        app.toggleSimulator(nil)
        Settings.shared.set("browser.enabled", nil)
    }

    private func dropSplitScenario() async {
        let home = FileManager.default.homeDirectoryForCurrentUser
        await waitForPrompt()
        let first = app.store.selected!
        first.customTitle = "keeper"
        app.newTab(in: home)
        let dragged = app.store.selected!
        dragged.customTitle = "moving"
        await waitForPrompt()
        let moved = dragged.terminal
        // Something running in it, so there is a reason not to recreate it.
        await runAndExpect("echo mine > \(out("mine").path)", file: out("mine"), content: "mine", "it has run something")
        let ledger = app.blocks(of: moved)
        app.store.select(first)
        check("two tabs, one pane each", app.store.tabs.count == 2 && first.terminals.count == 1)

        app.movePane(moved, from: dragged, into: first, .right)
        check("the dragged tab is gone", app.store.tabs.count == 1, "\(app.store.tabs.map(\.title))")
        check("its pane joined the other tab", first.terminals.count == 2, "\(first.terminals.count)")
        check("the very same pane, not a new one", first.terminals.contains { $0 === moved })
        check("beside the one that was there", await eventually(3) { moved.frame.minX > first.terminals[0].frame.minX })
        check("and it has the keyboard", await eventually(2) { self.window.firstResponder === moved })
        // The pty survived: what it had run is still its own.
        check("what it had run came with it", app.blocks(of: moved) === ledger)
        check(
            "and it is still alive", await eventually(8) { (moved.visibleText ?? "").contains("echo mine") },
            String((moved.visibleText ?? "").suffix(40)).debugDescription)

        // Where a drop lands, for each zone.
        let rect = CGRect(x: 0, y: 0, width: 400, height: 200)
        check("the middle adds it to the tab", DropZone.at(CGPoint(x: 200, y: 100), in: rect) == .into)
        check("the top splits up", DropZone.at(CGPoint(x: 200, y: 10), in: rect) == .up)
        check("the left splits left", DropZone.at(CGPoint(x: 10, y: 100), in: rect) == .left)
    }

    /// Selecting terminal text and handing it to an agent.
    private func askAgentScenario() async {
        let home = FileManager.default.homeDirectoryForCurrentUser
        await waitForPrompt()
        guard let pane = app.store.selected?.terminal else { return check("a pane", false) }
        app.newTab(in: home, agent: .claude, startAgent: false)
        let agent = app.store.selected!
        agent.customTitle = "api · claude"
        app.store.select(app.store.tabs[0])
        await waitForPrompt()

        // Something worth selecting, from a command that failed. Short and
        // with no path in it: synthetic typing drops characters under a
        // full parallel run, and a temp path is sixty of them.
        type("(echo AssertionError 401; exit 1)")
        pressReturn()
        check(
            "a command failed, with something worth selecting",
            await eventually(12) { (pane.visibleText ?? "").contains("AssertionError 401") },
            String((pane.visibleText ?? "").suffix(60)).debugDescription)
        // Its exit comes with COMMAND_FINISHED, which can land after the
        // prompt's title has closed the block — wait for it, as a person
        // selecting text always has.
        check(
            "the command's exit is known", await eventually(5) { self.app.blocks(of: pane).ledger.lastFinished?.exit != nil },
            "\(self.app.blocks(of: pane).ledger.blocks.map { "\($0.command)=\($0.exit ?? -1)" })")
        pane.perform(binding: "select_all")
        let selected = await eventually(5) { pane.selectionText?.contains("AssertionError 401") == true }
        check("the selection can be read", selected, String((pane.selectionText ?? "none").prefix(40)).debugDescription)
        check("and libghostty says where it is", pane.selection?.origin != .zero, "\(pane.selection?.origin ?? .zero)")

        app.askAboutSelection(nil)
        check("⌘L opens the sheet", await eventually(3) { self.window.attachedSheet != nil })
        check("with the agent tab offered", app.askAgent.targets.contains { $0.title == "api · claude" }, "\(app.askAgent.targets.map(\.title))")
        check("and a new tab as the fallback", app.askAgent.targets.last?.id == nil)
        check("an existing agent chosen first", app.askAgent.chosen == agent.id)
        check(
            "the failed command came with it", app.askAgent.command?.exit == 1,
            "exit \(app.askAgent.command?.exit ?? -99) of \(app.askAgent.command?.command ?? "nothing")")
        app.askAgent.message = "Fix this failing test"
        let prompt = app.askAgent.prompt(diff: nil)
        check("the prompt leads with what you typed", prompt.hasPrefix("Fix this failing test"), String(prompt.prefix(40)).debugDescription)
        check("then the command and its exit", prompt.contains("exit 1"), String(prompt.prefix(120)).debugDescription)
        check("then the selection", prompt.contains("AssertionError"), "")
        check("the git diff chip is not offered outside a checkout", !app.askAgent.canDiff)
        clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }

        // In a checkout the chip is offered, and switching it on actually
        // puts the diff in what Send would type — it did not, for a while:
        // the sheet's chip reached the model and nobody ever handed the
        // prompt a diff to put in.
        let repo = scratch.appendingPathComponent("askrepo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "Add a"], in: repo)
        try? "one\ntwo is the change\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        app.newTab(in: repo)
        check(
            "a tab in a checkout", await eventually(10) { self.app.diff.root?.lastPathComponent == "askrepo" && self.app.diff.isRepository })

        app.presentAskAgent(text: "AssertionError 401", command: nil, folder: repo.path, targets: [])
        check("the sheet opens there too", await eventually(3) { self.window.attachedSheet != nil })
        check("and the git diff chip is offered", app.askAgent.canDiff)
        check("but it is off until it is asked for", !app.askAgent.extras.diff)
        let without = await app.askAgentPrompt()
        check("so the prompt has no diff in it yet", !without.contains("git diff:"), String(without.prefix(80)).debugDescription)
        app.askAgent.extras.diff = true
        let with = await app.askAgentPrompt()
        check("switching it on puts the diff in the prompt", with.contains("git diff:"), String(with.prefix(120)).debugDescription)
        check("the real diff, read from the checkout", with.contains("+two is the change"), String(with.suffix(200)).debugDescription)
        check("the selection is still there", with.contains("AssertionError 401"))
        clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }

        // AGT-G4: a plain tab's selection with a token and a password in it —
        // masked in what is shown and typed, said, and sent as it was only
        // when the person ticks Send unmasked.
        let token = "ghp_" + "Q7uokkaR9tVw2XyZ4bC6dE8fG0hJ"
        app.presentAskAgent(text: "export GITHUB_TOKEN=\(token)\npassword=hunter2-Quokka", command: nil, folder: nil, targets: [])
        check("the sheet opens over a selection with secrets in it", await eventually(3) { self.window.attachedSheet != nil })
        let masked = await app.askAgentPrompt()
        check("its token and password are masked in what is typed", !masked.contains(token.dropFirst(4)) && !masked.contains("hunter2-Quokka"), masked)
        check("the sheet counts them", app.askAgent.maskedCount(diff: nil) == 2, "\(app.askAgent.maskedCount(diff: nil))")
        func sheet() -> AskAgentView? { (window.attachedSheet?.contentViewController as? NSHostingController<AskAgentView>)?.rootView }
        check("and says so on the sheet", sheet()?.maskedNote == "2 values masked as ••••••", sheet()?.maskedNote ?? "no sheet")
        app.askAgent.sendsUnmasked = true
        check("then that they go unmasked", sheet()?.maskedNote == "2 values go unmasked", sheet()?.maskedNote ?? "no sheet")
        let unmasked = await app.askAgentPrompt()
        check("Send unmasked types it as it was", unmasked.contains(token) && unmasked.contains("hunter2-Quokka"), unmasked)
        clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        app.presentAskAgent(text: "password=hunter2-Quokka", command: nil, folder: nil, targets: [])
        check("the next sheet masks again", !app.askAgent.sendsUnmasked && !app.askAgent.prompt(diff: nil).contains("hunter2-Quokka"))
        clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }

        // Stage 3 of masking: a key printed in a pane, by its shape alone
        // (no name beside it, nothing else finds an all-lowercase one) —
        // still on the pane, masked in the sheet and counted there, and in
        // what leaves the pane otherwise (the saved scrollback, Save Output).
        let key = "sk-ant-api03-" + "quokkaquokkaquokkaquokka"
        try? "your key: \(key)\n".write(to: out("key.txt"), atomically: true, encoding: .utf8)
        app.store.select(app.store.tabs[0])
        window.makeFirstResponder(pane)
        await settledPrompt()
        type("cat \(out("key.txt").path)")
        pressReturn()
        check("a key is printed in the pane", await eventually(10) { (pane.visibleText ?? "").contains(key) }, String((pane.visibleText ?? "").suffix(80)).debugDescription)
        pane.perform(binding: "select_all")
        _ = await eventually(5) { pane.selectionText?.contains(key) == true }
        app.askAboutSelection(nil)
        check("⌘L opens the sheet over it", await eventually(3) { self.window.attachedSheet != nil })
        let shaped = await app.askAgentPrompt()
        check("the key is masked in what the sheet shows", !shaped.contains("quokkaquokka") && shaped.contains("your key: ••••••"), shaped)
        check(
            "and the sheet counts it", app.askAgent.maskedCount(diff: nil) >= 1 && sheet()?.maskedNote?.hasSuffix("masked as ••••••") == true,
            sheet()?.maskedNote ?? "no sheet")
        clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        check("the pane still shows it as printed", (pane.visibleText ?? "").contains(key))
        let saved = TerminalWindowController.savedText(of: pane) ?? ""
        check("the saved scrollback has it masked", saved.contains("your key:") && !saved.contains("quokkaquokka"), String(saved.suffix(120)).debugDescription)
        if case .text(let output) = app.paneOutput(of: pane) {
            check("so has Save Output", output.contains("your key: ••••••") && !output.contains("quokkaquokka"), String(output.suffix(120)).debugDescription)
        } else {
            check("so has Save Output", false, "refused")
        }
    }

    /// The inbox: what is waiting, the question each one is asking, and
    /// answering it without leaving the column.
    private func inboxScenario() async {
        let home = FileManager.default.homeDirectoryForCurrentUser
        await waitForPrompt()
        let shell = app.store.selected!
        shell.customTitle = "zsh"
        app.newTab(in: home, agent: .claude, startAgent: false)
        let agent = app.store.selected!
        agent.customTitle = "api · claude"
        await waitForPrompt()

        app.toggleInbox(nil)
        check("⌘I opens the inbox", app.inboxItem?.isCollapsed == false)
        check("empty until something wants you", app.inbox.isEmpty && app.inbox.summary == "Nothing waiting", app.inbox.summary)

        // A question on the agent's screen, exactly as Claude Code asks it.
        // Written to a file and `cat`ed rather than typed: ten lines of
        // synthetic typing garble under load, and what is being tested is
        // the reading, not the typing.
        let question = """
            Edit file  apps/api/src/webhooks/bank.ts
             41 -   const event = JSON.parse(body)
             41 +   const event = verifySignature(body, headers)

            Do you want to make this edit?
            ❯ 1. Yes
              2. Yes, and don't ask again this session
              3. No, and tell Claude what to do differently
            """
        try? question.write(to: out("prompt.txt"), atomically: true, encoding: .utf8)
        type("cat \(out("prompt.txt").path)")
        pressReturn()
        let asked = await eventually(10) { (agent.terminal.visibleText ?? "").contains("3. No, and tell") }
        check("the agent is asking something", asked, "")

        // It only lands in the inbox once the tab says it needs you — the
        // inbox is the attention list, not a screen scraper.
        app.store.select(shell)
        agent.activity.handle(.notification(title: "Claude", body: "needs your permission"), visible: false)
        app.refreshInbox()
        check("a waiting tab is in the inbox", app.inbox.entries.count == 1, "\(app.inbox.entries.count)")
        check("blocked first", app.inbox.entries.first?.mark == .waiting)
        check("and the summary counts it", app.inbox.summary == "1 waiting", app.inbox.summary)

        guard let entry = app.inbox.entries.first, let prompt = entry.prompt else {
            return check("its question was read off the screen", false, app.inbox.entries.first?.title ?? "no entry")
        }
        check("its question was read off the screen", prompt.question == "Do you want to make this edit?", prompt.question)
        check("with every choice", prompt.choices.map(\.key) == ["1", "2", "3"], "\(prompt.choices.map(\.key))")
        check("the diff above it", prompt.preview.contains { $0.contains("verifySignature") }, prompt.preview.joined(separator: " / "))
        check("deny found by its words", prompt.deny?.key == "3", prompt.deny?.key ?? "none")
        check("and the card names it", entry.headline.contains("wants to make this edit"), entry.headline)

        // Answering types the number and Return into that pane.
        app.answer(prompt.choices[0], in: entry.id)
        check(
            "answering types the choice into the agent",
            // The shell under the fake agent answers `1`: not found in a
            // plain zsh, a `cd -1` in oh-my-zsh (its alias). Either says it arrived.
            await eventually(8) {
                let text = agent.terminal.visibleText ?? ""
                return text.contains("command not found: 1") || text.contains("no such entry in dir stack")
            },
            String((agent.terminal.visibleText ?? "").suffix(60)).debugDescription)

        // An answer that ends in a numbered list, then a notification: no
        // question, so no button that would type "1" into its prompt (AGT-G1).
        let answer = """
            Three ways to fix it:
            1. Verify the signature first.
            2. Reject an event older than five minutes.
            3. Log the raw body.
            """
        try? answer.write(to: out("answer.txt"), atomically: true, encoding: .utf8)
        agent.terminal.insertText("clear; cat \(out("answer.txt").path)")
        agent.terminal.pressReturn()
        let shown = await eventually(10) { (agent.terminal.visibleText ?? "").contains("3. Log the raw body.") }
        check("the answer is on its screen", shown, String((agent.terminal.visibleText ?? "").suffix(300)).debugDescription)
        _ = agent.activity.agentAnswered()
        agent.activity.handle(.notification(title: "Claude", body: "is waiting for your input"), visible: false)
        app.refreshInbox()
        check(
            "an answer's numbered list is no question: the card has no answers",
            app.inbox.entries.first { $0.id == agent.id }.map { $0.prompt == nil } == true,
            (app.inbox.entries.first?.prompt?.question ?? "no entry") + " / " + String((agent.terminal.visibleText ?? "").suffix(400)).debugDescription)

        // AGT-U11: the card's glyph says its state in words, not only its colour.
        if let column = app.inboxItem?.viewController.view {
            Self.accessibilityTree(true)
            let stated = await eventually(3) { Self.accessibilityElement("inbox.state", in: column)?.text == "Waiting for you" }
            check("the card's glyph says its state in words", stated, Self.accessibilityElement("inbox.state", in: column)?.text ?? "not shown")
            Self.accessibilityTree(false)
        }

        await inboxTruthChecks(agent: agent, shell: shell)
        await inboxKeysChecks(agent: agent, shell: shell)
        await inboxReplyChecks(agent: agent, shell: shell)
        await notificationAnswerChecks(agent: agent, shell: shell, promptFile: out("prompt.txt"))
        await askingPane(agent, shell: shell)

        app.toggleInbox(nil)
        check("⌘I closes it again", app.inboxItem?.isCollapsed == true)
    }

    /// The pane that asks is the one read and answered (AGT-G2): a split's
    /// second pane asks while the first has the keyboard; its question is
    /// the card's, the answer goes there, and a card whose question has
    /// left the screen types nothing.
    /// TERM-U8: going to a tab whose mark a pane raised goes to that pane.
    private func askingPaneReveal(_ agent: Tab, shell: Tab, first: TerminalView, second: TerminalView) async {
        app.store.select(agent)
        app.window?.makeFirstResponder(first)
        agent.focus(first)
        agent.activity.seen()
        app.store.select(shell)
        second.insertText("printf '\\033]777;notify;Claude;needs you again\\a'")
        second.pressReturn()
        check("the second pane marks the tab again", await eventually(10) { agent.markedTerminal === second }, "\(agent.activity.mark)")
        app.reveal(tabID: agent.id)
        check(
            "going to the tab goes to that pane", await eventually(5) { agent.terminal === second && self.app.window?.firstResponder === second },
            "focused: \(agent.terminal === second ? "second" : "first")")
    }

    private func askingPane(_ agent: Tab, shell: Tab) async {
        app.store.select(agent)
        let first = agent.terminal
        app.split(first, .right)
        guard agent.terminals.count == 2, let second = agent.terminals.first(where: { $0 !== first }) else {
            return check("the agent tab splits", false, "\(agent.terminals.count)")
        }
        app.window?.makeFirstResponder(first)
        agent.focus(first)
        await eventually(8) { (second.visibleText ?? "").contains("%") || (second.visibleText ?? "").contains("$") }
        app.store.select(shell)
        agent.activity.seen()
        let question = """
            Do you want to run this command?
            $ make deploy
            ❯ 1. Yes
              2. No, and tell Claude what to do differently
            """
        try? question.write(to: out("pane-prompt.txt"), atomically: true, encoding: .utf8)
        // The question, then the agent's notification (OSC 777), from the second pane.
        second.insertText("clear; cat \(out("pane-prompt.txt").path); printf '\\033]777;notify;Claude;needs your permission\\a'")
        second.pressReturn()
        check(
            "the second pane's notification marks the tab",
            await eventually(10) { agent.activity.mark == .waiting && (second.visibleText ?? "").contains("2. No, and tell") },
            "\(agent.activity.mark)")
        check("it is the pane that asks", agent.askingPane === second && agent.terminal === first)
        // TERM-U8: the mark is the second pane's — its header says it; going to the tab goes to it (`askingPaneReveal`).
        check("the mark is the pane's that raised it", agent.markedTerminal === second && agent.statusTerminal === second)
        app.refreshInbox()
        guard let entry = app.inbox.entries.first(where: { $0.id == agent.id }), let prompt = entry.prompt else {
            return check("the card reads the asking pane's question", false, app.inbox.entries.map(\.headline).joined(separator: " | "))
        }
        check("the card reads the asking pane's question", prompt.question == "Do you want to run this command?", prompt.question)

        func arrived(_ pane: TerminalView) -> Int {
            let text = pane.visibleText ?? ""
            return text.components(separatedBy: "command not found: 1").count - 1 + text.components(separatedBy: "no such entry in dir stack").count - 1
        }
        let before = arrived(first)
        app.answer(prompt.choices[0], in: entry.id)
        check(
            "the answer goes to the pane that asked",
            await eventually(8) { arrived(second) == 1 }, String((second.visibleText ?? "").suffix(80)).debugDescription)
        check("not the one with the keyboard", arrived(first) == before, String((first.visibleText ?? "").suffix(80)).debugDescription)

        // The card is stale once its question has left the screen.
        second.insertText("clear")
        second.pressReturn()
        let gone = await eventually(8) { !(second.visibleText ?? "").contains("make deploy") }
        check("the question has left the screen", gone, String((second.visibleText ?? "").suffix(80)).debugDescription)
        app.answer(prompt.choices[0], in: entry.id)
        await pause(1)
        check(
            "a card whose question has gone types nothing", arrived(second) == 0 && arrived(first) == before,
            String((second.visibleText ?? "").suffix(80)).debugDescription)
        await askingPaneReveal(agent, shell: shell, first: first, second: second)
    }

    /// The command ledger, against a real shell: libghostty gives no
    /// command boundaries, so everything here is inferred and everything
    /// here can therefore be wrong.
    private func blocksScenario() async {
        await waitForPrompt()
        guard let pane = app.store.selected?.terminal else { return check("a pane", false) }
        let blocks = app.blocks(of: pane)
        // Nothing run yet: ⇧⌘C and ⌘R say so in the header rather than nothing (TERM-U6).
        app.copyOutput(of: pane)
        check("⇧⌘C with nothing run says so", blocks.notice == PaneBlocks.Notice(text: "No command recorded here yet", done: false), blocks.notice?.text ?? "nothing said")
        // SwiftUI builds its accessibility tree only when asked: on, as an assistive app would.
        Self.accessibilityTree(true)
        check("drawn in the header", await eventually(5) { Self.accessibilityPress("pane.notice", in: self.app.window!.contentView!, press: false) })
        Self.accessibilityTree(false)
        check(
            "the scrollbar is reported at all",
            await eventually(8) {
                pane.drawNow()
                return blocks.ledger.total > 0
            }, "total=\(blocks.ledger.total) rows=\(blocks.ledger.rows)")
        check("the cell has a size", pane.cellSize.height > 0, "\(pane.cellSize)")

        // A command that succeeds, with output of a known length.
        type("for i in 1 2 3 4 5; do echo line $i; done")
        pressReturn()
        let ran = await eventually(10) { blocks.ledger.blocks.contains { !$0.isRunning && $0.command.contains("echo line") } }
        check("a command becomes a block", ran, blocks.ledger.blocks.map(\.command).joined(separator: " | "))
        // Not asked of `isPrompt` itself: the pane's folder is deep in
        // $TMPDIR, so Ghostty titles its prompt `…/` and the last three —
        // which `isPrompt` once missed, and asking it agreed with itself.
        check(
            "and the directory the prompt shows does not",
            blocks.ledger.blocks.allSatisfy { $0.command.contains("echo line") },
            blocks.ledger.blocks.map(\.command).joined(separator: " | "))
        guard let ok = blocks.ledger.blocks.last(where: { $0.command.contains("echo line") }) else { return }
        check("that did not fail", !ok.failed, "exit \(ok.exit ?? -1)")
        // Five lines on a fresh screen never reach the scrollback, so the
        // block has no rows of its own — the ledger must say so rather
        // than name rows that are not there.
        check("short output has no rows to point at", !ok.isLocated, "\(ok.rows) rows (\(ok.startRow)…\(ok.endRow))")

        // Read back off the screen, because it is not located — once the
        // prompt after it is drawn, as a person sees it before pressing ⇧⌘C:
        // until then the output's last line is taken for that prompt.
        _ = await promptDrawn(in: pane, after: "line 5")
        app.copyOutput(of: pane)
        let copied = NSPasteboard.general.string(forType: .string) ?? ""
        check("⇧⌘C copies that block's output", copied.contains("line 1") && copied.contains("line 5"), copied.debugDescription)
        check(
            "and the header says so", blocks.notice?.done == true && blocks.notice?.text.hasPrefix("Copied 5 lines of") == true,
            blocks.notice?.text ?? "nothing said")
        check("and nothing from before it", !copied.contains("Last login"), copied.debugDescription)

        // Enough output to push into the scrollback: now a block has rows
        // of its own, and everything row-based works on it.
        type("for i in $(seq 1 120); do echo filler $i; done")
        pressReturn()
        // The scrollbar is only recomputed when a frame is drawn, and this
        // window is never activated — so the renderer has to be asked, the
        // same way tab peek asks it.
        let scrolled = await eventually(15) {
            pane.drawNow()
            return blocks.ledger.blocks.last { $0.command.contains("seq 1 120") }?.isLocated == true
        }
        guard let big = blocks.ledger.blocks.last(where: { $0.command.contains("seq 1 120") }) else {
            return check("output that scrolls gets rows", false)
        }
        check("output that scrolls gets rows", scrolled, "\(big.rows) rows (\(big.startRow)…\(big.endRow))")
        check(
            "and the prompt after it takes none of them",
            blocks.ledger.blocks.allSatisfy { $0.command.contains("echo line") || $0.command.contains("seq 1 120") },
            blocks.ledger.blocks.map(\.command).joined(separator: " | "))
        check("the map can place it", blocks.ledger.position(of: big) != nil)
        _ = await promptDrawn(in: pane, after: "filler 120")
        app.copyOutput(of: pane)
        let fromRows = NSPasteboard.general.string(forType: .string) ?? ""
        check(
            "and its output reads back out of them", fromRows.contains("filler 1") && fromRows.contains("filler 120"),
            "rows \(big.startRow)…\(big.endRow) got \(fromRows.components(separatedBy: "\n").count) lines: "
                + String(fromRows.prefix(20)).debugDescription + "…" + String(fromRows.suffix(20)).debugDescription)

        // A failure, which is what the ring and ⌥⌘↓ are for. In a subshell:
        // a bare `exit 3` would take the pane with it.
        type("sh -c 'for i in $(seq 1 60); do echo broke $i; done; exit 3'")
        pressReturn()
        let failed = await eventually(15) {
            pane.drawNow()
            return blocks.ledger.locatedFailures.contains { $0.command.contains("exit 3") }
        }
        check("a non-zero exit is a failure", failed, blocks.ledger.blocks.map { "\($0.command)=\($0.exit ?? -1)" }.joined(separator: " | "))
        guard let bad = blocks.ledger.locatedFailures.last else { return }
        check("with its exit code in its detail", bad.detail.hasPrefix("exit 3"), bad.detail)
        check("and ⌥⌘↓ finds it", blocks.ledger.nextFailure(after: 0)?.id == bad.id)
        // FLOW-U4: the failed header's Ask Why — the command and its exit
        // code to an agent, the question shown first.
        if blocks.ledger.lastFinished?.id == bad.id {
            app.askWhyFailed(in: pane)
            check("the failed header's Ask Why opens the Ask Agent sheet", await eventually(3) { self.app.askAgent.isOpen })
            check("…asking why it failed, with its exit code", app.askAgent.message == PaneCommandList.question(bad), app.askAgent.message)
            app.askAgent.stop()
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(2) { self.window.attachedSheet == nil }
        }
        // A11Y-G6: the map says what it draws to VoiceOver.
        let said = blocks.ledger.accessibilitySummary
        check(
            "the map says its commands and the failure", said.hasPrefix("\(blocks.ledger.blocks.count) commands, \(blocks.ledger.failures.count) failed"),
            said)
        await scrollMapChecks(pane, blocks: blocks, bad: bad)

        // ⌘R types it again without running it: a destructive command is
        // still yours to press Return on.
        app.rerun(in: pane)
        check(
            "⌘R types the last command back", await eventually(5) { (pane.visibleText ?? "").contains("exit 3") },
            "")
        pane.pressControlC()
        // The line typed back is given up and a prompt drawn below it.
        _ = await promptDrawn(in: pane, after: "exit 3")
        await paneCommandsChecks(pane, ok: ok, big: big, bad: bad)
        await paneAccessibilityChecks(pane)
        await secureInputChecks(pane)
        await paneOutputChecks(pane)
        await nothingRecordedChecks()
        await paneSignalChecks()
        await agentRetitleChecks()
    }

    /// Islands in the strip: making one, what it does to the order, the
    /// things a chip can do, and what happens to the rest of the window.
    private func groupsScenario() async {
        let home = FileManager.default.homeDirectoryForCurrentUser
        await waitForPrompt()
        let first = app.store.selected!
        first.customTitle = "api"
        app.newTab(in: home, agent: .claude, startAgent: false)
        let second = app.store.selected!
        second.customTitle = "web"
        app.newTab(in: home, agent: nil, startAgent: false)
        let loose = app.store.selected!
        loose.customTitle = "loose"
        check("three tabs", app.store.tabs.count == 3)

        // ⌘-click marks a tab, and Group Selected Tabs takes the marked set.
        app.store.select(first)
        app.store.toggleMultiSelection(second)
        check("⌘-click marks a tab", app.store.isMarked(second) && app.store.selectedTabs.count == 2)
        app.groupSelectedTabs(nil)
        guard let group = app.store.groups.first else { return check("an island", false) }
        check("the island takes both", app.store.tabs(in: group).map(\.title) == ["api", "web"], "\(app.store.tabs(in: group).map(\.title))")
        check("and the marks are spent", app.store.multiSelection.isEmpty)
        check("its name is editable at once", app.store.renamingGroupID == group.id)
        check("with its settings under it", await eventually(3) { self.app.groupPopover?.isShown == true })
        app.groupPopover?.performClose(nil)
        app.store.renamingGroupID = nil
        _ = await eventually(2) { self.app.groupPopover?.isShown != true }

        // Rename Group… (the menu's, and a double-click's): the field takes
        // the keyboard — it showed, and the keys went to the terminal.
        app.focusSelectedTerminal()
        app.store.renamingGroupID = group.id
        let editing = await eventually(3) { (self.window.firstResponder as? NSTextView)?.isFieldEditor == true }
        check("Rename Group gives its field the keyboard", editing, String(describing: window.firstResponder))
        if let field = window.firstResponder as? NSTextView {
            field.selectAll(nil)
            field.insertText("Renamed", replacementRange: field.selectedRange())
            field.insertNewline(nil)
        }
        check(
            "typing and ↩ rename the island",
            await eventually(2) { group.name == "Renamed" && self.app.store.renamingGroupID == nil }, group.name)
        check("and the terminal has the keyboard again", await eventually(2) { self.window.firstResponder is TerminalView })

        // The invariant everything else depends on: one contiguous run.
        check(
            "a group's tabs are one run", app.store.strip.map(\.tabs.count) == [2, 1],
            "\(app.store.strip.map { $0.tabs.map(\.title) })")
        await tabListChecks(group: group, island: [first, second], loose: loose)

        // Dragging: the island takes the tab dropped inside it, and lets it
        // go when it is dropped past the end.
        await eventually(3) { self.app.store.tabFrames.count == 3 && self.app.store.groupChipFrames.count == 1 }
        await stripAccessibilityChecks(group: group, inside: [second, first], loose: loose)
        guard let span = app.store.islandSpans.first?.span else { return check("the island is drawn", false) }
        app.store.drop(loose, atPointerX: span.upperBound - 2)
        check("a tab dropped inside an island joins it", loose.groupID == group.id, "\(loose.groupID == nil ? "none" : "joined")")
        check("still one run", app.store.strip.map(\.tabs.count) == [3], "\(app.store.strip.map { $0.tabs.map(\.title) })")
        // Every tab drawn again first: one with no frame counts as after the pointer.
        await eventually(3) { self.app.store.tabs.allSatisfy { self.app.store.tabFrames[$0.id] != nil } }
        app.store.drop(loose, atPointerX: 5000)
        check("and dropped outside it leaves", loose.groupID == nil)
        check("past the island's end", app.store.strip.map(\.tabs.count) == [2, 1], "\(app.store.strip.map { $0.tabs.map(\.title) })")

        // ⌃⌘1 goes to the first island, expanding it if it is shut.
        app.store.select(loose)
        app.store.setCollapsed(group, true)

        // Hovering a collapsed chip peeks inside it: the island's terminals
        // as a row of live cards. Only those are scaled, so every other host
        // has to be occluded while they are up — the selected tab's fills
        // the container and drew its text straight across the cards.
        // The selected tab is on screen when you reach for the chip; this
        // window never comes forward, so say so by hand.
        app.host(of: loose)?.setVisible(true)
        app.peekGroup(group)
        check(
            "peeking a collapsed island shows its tabs",
            app.store.tabs(in: group).allSatisfy { app.host(of: $0)?.isHidden == false },
            "\(app.store.tabs(in: group).map { app.host(of: $0)?.isHidden ?? true })")
        check("and nothing else is left drawing", app.host(of: loose)?.isHidden == true)
        app.peekGroup(nil)
        check(
            "leaving the chip brings the tab back",
            await eventually(2) { self.app.host(of: loose)?.isHidden == false })
        let item = NSMenuItem()
        item.tag = 1
        app.showGroup(item)
        check("⌃⌘1 goes to the first island", app.store.selected?.groupID == group.id, app.store.selected?.title ?? "none")
        check("expanding it on the way", !group.isCollapsed)

        // Focus: only this island is in the strip, and the others' notices
        // are held — unless an agent is blocked, which always breaks through.
        app.toggleFocus(on: group)
        check("focus narrows the strip to one island", app.store.focusedStrip.map(\.tabs.count) == [2], "\(app.store.focusedStrip.count)")
        check(
            "a blocked agent still breaks through",
            GroupFocus.breaksThrough(tabGroup: nil, focused: group.id, mark: .waiting)
                && !GroupFocus.breaksThrough(tabGroup: nil, focused: group.id, mark: .done))
        app.toggleFocus(on: group)
        check("and leaving focus brings them back", app.store.focusedStrip.count == 2, "\(app.store.focusedStrip.count)")

        // A notification's tab outside the focused island leaves focus —
        // the window's too: what waited is let go, the bar goes.
        app.toggleFocus(on: group)
        app.notifyUnlessHeld(loose, note: "done")
        check("another island's notice waits while focused", app.focus.held.count == 1, "\(app.focus.held.count)")
        app.reveal(tabID: loose.id)
        check(
            "revealing a tab outside the focus leaves it",
            app.store.focusedGroupID == nil && !app.focus.isFocusing && app.focus.held.isEmpty,
            "store \(app.store.focusedGroupID != nil), window \(app.focus.isFocusing), held \(app.focus.held.count)")
        check("and its bar goes", app.groupBars?.isHidden == true)
        app.toggleFocus(on: group)
        check("focusing again starts clean", app.focus.isFocusing && app.focus.held.isEmpty)
        app.toggleFocus(on: group)
        app.store.select(loose)
        await inAppNoticeChecks(out: second, on: loose)

        // Broadcast types one line into every tab of the island.
        app.beginBroadcast(to: group)
        check("broadcast names its targets", app.broadcast.summary == "Broadcasting to 2 tabs in \(group.name)", app.broadcast.summary)
        app.broadcast.text = "echo grouped > \(out("broadcast").path)"
        check("it sends", app.broadcast.send() != nil)
        check(
            "into every tab", await eventually(8) { contents(self.out("broadcast")) == "grouped" },
            contents(out("broadcast")) ?? "missing")
        // A tab whose agent asks is left out, by name (TERM-G1): a Return
        // there would take its marked answer.
        _ = second.activity.agentAsked("Do you want to run this command?", visible: false)
        app.broadcast.refresh()
        check(
            "a tab whose agent asks is left out, said by name",
            app.broadcast.targets.map(\.title) == [first.title] && app.broadcast.summary.hasSuffix("— not to “\(second.title)” (its agent asks)"),
            app.broadcast.summary)
        _ = second.activity.agentAnswered()
        app.broadcast.refresh()
        check("answered, it is a target again", app.broadcast.targets.count == 2, app.broadcast.summary)
        app.stopBroadcast()
        await keyMirrorChecks(group: group, first: first, second: second)

        // Stashing takes the island out of the strip and leaves it running.
        let running = app.store.tabs(in: group).count
        app.stashGroup(group)
        check(
            "a stashed island leaves the strip", app.store.strip.map { $0.tabs.map(\.title) } == [["loose"]],
            "\(app.store.strip.map { $0.tabs.map(\.title) })")
        check("its tabs are still there", app.store.tabs(in: group).count == running)
        check("and it says how long ago", TabGroup.stashedAgo(Date()) == "just now")
        await stripHiddenTabsChecks(group, loose: loose)
        app.restoreGroup(group)
        check(
            "restoring brings it back", app.store.strip.map(\.tabs.count) == [2, 1],
            "\(app.store.strip.map { $0.tabs.map(\.title) })")

        // Ungrouping leaves the tabs exactly where they were.
        let order = app.store.tabs.map(\.title)
        app.store.ungroup(group)
        check("ungrouping keeps the order", app.store.tabs.map(\.title) == order, "\(app.store.tabs.map(\.title))")
        check("and the island is gone", app.store.groups.isEmpty)

        // A new tab is not swallowed by the island the selected tab is in —
        // a group over a checkout soon holds every tab, and inheriting it
        // meant ⌘T, the +, the palette and the sidebar all disappeared into
        // it (NewTabGroup). `newTab(from:)` is what the strip's + and ⌘T
        // call, so these go through it and not the directory path.
        guard let island = app.store.addToNewGroup([first, second], name: "work") else {
            return check("an island again", false)
        }
        check("a new island binds no folder by itself", island.folder == nil)
        app.groupPopover?.performClose(nil)
        app.store.renamingGroupID = nil
        app.store.select(first)
        app.newTab(from: first.terminal)
        check("⌘T stays out of the selected tab's island", app.store.selected?.groupID == nil)
        check(
            "and lands after the island's run", app.store.tabs(in: island).map(\.title) == ["api", "web"],
            "\(app.store.tabs.map(\.title))")
        check(
            "the island's own + is the way in",
            {
                app.newTab(in: island)
                return app.store.selected?.groupID == island.id
            }())

        // Bound to the folder its tabs are in — the box in the group popover.
        // ⌘T inside it inherits that very folder, which is what put every new
        // tab back in the group: the binding is about opening a folder, not
        // about opening another tab where you already are.
        island.folder = home.path
        app.store.select(first)
        app.newTab(from: first.terminal)
        check("a folder-bound island still doesn't catch ⌘T", app.store.selected?.groupID == nil, island.folder ?? "unbound")
        app.newTab(in: home)
        check("but it does catch a tab opened for that folder", app.store.selected?.groupID == island.id)
        island.folder = nil

        // With every tab inside it, which way the strip's + goes is
        // genuinely ambiguous: the tab opens outside and the window asks.
        app.store.add(app.store.tabs.filter { $0.groupID != island.id }, to: island)
        await eventually(3) { self.app.store.groupChipFrames[island.id] != nil }
        app.store.select(first)
        app.newTab(from: first.terminal)
        check("with the island holding the whole strip, the tab still opens outside it", app.store.selected?.groupID == nil)
        check("and the window asks where it belongs", await eventually(3) { self.app.newTabPopover?.isShown == true })
        app.newTabPopover?.performClose(nil)
        // The window keeps the popover it opened; drop it so the next check
        // can only see one that was opened again.
        app.newTabPopover = nil

        // Answered once — here by hand, as the popover's button does — it
        // stops asking.
        island.takesNewTabs = true
        app.store.select(first)
        app.newTab(from: first.terminal)
        check("an island told to take new tabs takes them", app.store.selected?.groupID == island.id)
        check("without asking twice", app.newTabPopover?.isShown != true)
    }

    /// A prepared session comes back; changes are autosaved.
    private func session() async {
        let tabs = app.store.tabs
        check("every saved tab restored", tabs.count == 6, "\(tabs.count)")
        guard tabs.count == 6 else { return }
        resumedAgents(Array(tabs[2...]))
        check("pinned first, with its colour and name", tabs[0].isPinned && tabs[0].color == .green && tabs[0].title == "pinned one")
        check("the selection is restored", app.store.selectedIndex == 1)
        let cwd = ProcessInfo.processInfo.environment["OVERTERM_E2E_CWD"]
        check("each in its directory", tabs[1].workingDirectory == cwd)
        let panes = tabs[1].terminals
        check("the split tab's two panes come back", panes.count == 2, "\(panes.count)")
        if panes.count == 2 {
            check("each pane in its own directory", panes[1].workingDirectory == cwd && panes[0].workingDirectory != cwd)
            check("the saved pane has the keyboard", tabs[1].terminal === panes[1] && window.firstResponder === panes[1])
            await eventually(2) { panes[0].frame.width > 0 }
            let share = panes[0].frame.width / (panes[0].frame.width + panes[1].frame.width)
            check("at the saved size", abs(share - 0.3) < 0.02, "\(share)")
        }
        tabs[1].customTitle = "renamed"
        let saved = await eventually(4) { SessionState.load()?.tabs[1].customTitle == "renamed" }
        check("a change is autosaved", saved)
        check("with the panes", SessionState.load()?.tabs[1].panes != nil && SessionState.load()?.tabs[1].focusedPane == 1)

        // A working agent changes its tab many times a second; a change
        // elsewhere must still be saved meanwhile, not after a quiet second.
        let churn = Task { @MainActor in
            while !Task.isCancelled {
                tabs[0].objectWillChange.send()
                try? await Task.sleep(nanoseconds: 100_000_000)
            }
        }
        tabs[1].customTitle = "renamed while busy"
        check(
            "a change is saved while another tab keeps changing",
            await eventually(4) { SessionState.load()?.tabs[1].customTitle == "renamed while busy" })
        churn.cancel()
        await editorSessionChecks()
    }

    /// Each pane comes back with its own agent, Claude with its own
    /// conversation (TERM-G2): two Claudes in one folder are two, a
    /// split's second pane resumes too, and an older file's tab its
    /// agent's last conversation. Recorded, never typed — no real agent
    /// starts from a scenario.
    private func resumedAgents(_ tabs: [Tab]) {
        func command(_ pane: TerminalView) -> String {
            (app.restoredAgentCommands[ObjectIdentifier(pane)] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        func resumes(_ pane: TerminalView, _ words: String) -> Bool { command(pane).contains(words) }
        let a = "--resume 00000000-0000-4000-8000-0000000000a1"
        let b = "--resume 00000000-0000-4000-8000-0000000000b2"
        check("a Claude tab resumes its own conversation", resumes(tabs[0].terminal, a), command(tabs[0].terminal))
        check(
            "and the other Claude in the same folder its own, not the newest",
            resumes(tabs[1].terminal, b) && !resumes(tabs[1].terminal, a), command(tabs[1].terminal))
        let split = tabs[2].terminals
        check("the split's panes come back", split.count == 2, "\(split.count)")
        if split.count == 2 {
            check("its first pane resumes Claude's conversation", resumes(split[0], "--resume 00000000-0000-4000-8000-0000000000c3"), command(split[0]))
            check("its second pane resumes its own agent", resumes(split[1], "codex resume --last"), command(split[1]))
            check(
                "each pane keeps what it resumes for the next save",
                tabs[2].resume(of: split[1]) == AgentResume(agent: .codex))
        }
        check("an older file's agent tab resumes its last conversation", resumes(tabs[3].terminal, "codex resume --last"), command(tabs[3].terminal))
        check("nothing was typed into a shell", tabs.allSatisfy { !($0.terminal.visibleText ?? "").contains("resume") })
    }

    /// New Task: a worktree on a new branch next to the repo, a tab in it.
    private func task() async {
        // Onboarding's stage 0: outside a repository first, then the agent's check.
        await onboardingTaskChecks()
        let repo = scratch.appendingPathComponent("proj")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["commit", "-q", "--allow-empty", "-m", "init"], in: repo)
        app.newTab(in: repo)
        check("the worktree list follows the tab", await eventually { self.app.worktrees.main?.branch == "main" })
        // Its setup (P05, D-7 (a)): an untracked .env copied, one that isn't
        // there said, a command typed in the tab.
        try? "API_KEY=e2e\n".write(to: repo.appendingPathComponent(".env"), atomically: true, encoding: .utf8)
        var skipped: TaskSetupCopy.Report?
        // GIT-U14: From and Branch checked as typed, a typo said before anything is made.
        check("From: an existing branch resolves", await TaskFields.resolves("main", in: repo))
        check("a typo doesn't", !(await TaskFields.resolves("mian", in: repo)))
        check(
            "and the sheet says so under From",
            TaskFields.baseNote("mian", resolves: false, branchExists: false)?.text.contains("No branch, tag or commit is called “mian”") == true)
        check("From's menu lists the branches", (await TaskFields.refs(in: repo)).local == ["main"])
        check("an existing Branch is said to be checked out as it is", TaskFields.branchNote("main", local: ["main"])?.isProblem == false)
        check("a name git refuses is said as typed", TaskFields.branchNote("my change", local: [])?.isProblem == true)
        do {
            try await app.createTask(repo: repo, branch: "feat/typo", base: "mian", agent: nil)
            check("Create refuses a From that names nothing", false)
        } catch {
            let left = FileManager.default.fileExists(atPath: scratch.appendingPathComponent("proj-wt-feat-typo").path)
            check("Create refuses a From that names nothing, making nothing", error.localizedDescription.contains("mian") && !left, error.localizedDescription)
        }
        app.taskSetupRecorder = { skipped = $0 }
        let setup = TaskSetup(copy: [".env", ".env.local"], command: "echo set-up > \(out("setup").path)")
        do {
            try await app.createTask(repo: repo, branch: "feat/e2e-task", base: "main", agent: nil, setup: setup)
        } catch {
            return check("createTask", false, error.localizedDescription)
        }
        app.taskSetupRecorder = nil
        let path = scratch.appendingPathComponent("proj-wt-feat-e2e-task")
        check(
            "its untracked .env is copied in",
            (try? String(contentsOf: path.appendingPathComponent(".env"), encoding: .utf8)) == "API_KEY=e2e\n")
        check("one that isn't in the repository is said", skipped?.skipped.map(\.path) == [".env.local"], "\(String(describing: skipped))")
        check(
            "its setup command runs in the tab", await eventually(10) { contents(self.out("setup")) == "set-up" },
            contents(out("setup")) ?? "nothing")
        let status = (try? await Git.run(["status", "--porcelain", "--untracked-files=all"], in: repo)) ?? "unread"
        check("nothing of Overterm's is written into the repository", status.trimmingCharacters(in: .whitespacesAndNewlines) == "?? .env", status)
        check("the worktree exists next to the repo", FileManager.default.fileExists(atPath: path.appendingPathComponent(".git").path))
        check("a tab opened in it, named after the branch", app.store.selected?.title == "feat/e2e-task" && app.store.selected?.workingDirectory == path.path)
        check("the worktree list shows it", await eventually { self.app.worktrees.worktrees.contains { $0.branch == "feat/e2e-task" } })
        await waitForPrompt()
        await runAndExpect("git branch --show-current > \(out("br").path)", file: out("br"), content: "feat/e2e-task", "its shell is on the new branch")
        await taskTextChecks()
        await taskPresetChecks(repo: repo)
        await taskScriptChecks(repo: repo)
        await taskRecordChecks(repo: repo)
        await taskArchiveChecks(repo: repo)
        await agentComparisonChecks(repo: repo)
        await taskCloneChecks(repo: repo)
    }

    /// Snippets: a first run is empty; Run types and executes; placeholders ask.
    private func snippetsScenario() async {
        check("a first run has no snippets", app.snippets.snippets.isEmpty, "\(app.snippets.snippets.map(\.name))")
        check("and nothing is written for them", !FileManager.default.fileExists(atPath: app.snippets.url.path))
        await settledPrompt()
        app.useSnippet(Snippet(name: "e2e", command: "echo snippet-ran > \(out("snip").path)"), run: true)
        let ran = await eventually { (try? String(contentsOf: self.out("snip"), encoding: .utf8)) == "snippet-ran\n" }
        check("Run types it and presses Return (bracketed paste)", ran)
        app.useSnippet(Snippet(name: "p", command: "echo {{thing}}"), run: true)
        check("a placeholder asks first", await eventually(2) { self.window.attachedSheet != nil })
        clickSheetButton("Cancel")
        // The fill sheet is SwiftUI's: put away whether or not the button was found.
        if !(await eventually(3) { self.window.attachedSheet == nil }), let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(3) { self.window.attachedSheet == nil }
        await repoSnippetsChecks()
    }

    /// Sends a terminal escape sequence from a tab's own shell, as an agent
    /// running there would.
    func emit(_ sequence: String, from tab: Tab) {
        tab.terminal.insertText("printf '\\033]\(sequence)\\a'")
        tab.terminal.pressReturn()
    }

    /// What Claude Code sends — progress while working (OSC 9;4), a
    /// notification when it wants you (OSC 777) — marks a background tab.
    private func attention() async {
        await settledPrompt()
        guard let first = app.store.selected else { return check("a tab", false) }
        app.newTab(nil)
        await settledPrompt()
        let second = app.store.selected!
        Announcer.shared.reset()

        emit("9;4;3;0", from: first)
        check("working: progress starts", await eventually { first.activity.isWorking })
        check("starting work is not a mark", first.activity.mark == .none)
        emit("9;4;0;0", from: first)
        check("done: work finished out of sight", await eventually { first.activity.mark == .done && !first.activity.isWorking })
        emit("777;notify;Claude Code;needs your permission", from: first)
        check("waiting: the agent's notification raises the mark", await eventually { first.activity.mark == .waiting })
        check("with the agent's text", first.activity.note == "Claude Code — needs your permission", first.activity.note ?? "nil")
        // A11Y-G4: VoiceOver is told, recorded here in place of posting.
        let announced = { Announcer.shared.recorded.map(\.text) }
        check(
            "VoiceOver is told the tab needs you",
            await eventually(5) { announced().contains { $0.hasSuffix("needs you") } && Announcer.shared.recorded.last?.priority == .high },
            announced().joined(separator: " / "))
        await stripSaysMark(of: first, "needs you")
        check("finishing is not said", !announced().contains { $0.contains("finished") || $0.contains("Finished") }, announced().joined(separator: " / "))
        check(
            "never the agent's own words", !announced().contains { $0.contains("needs your permission") }, announced().joined(separator: " / "))
        emit("9;4;0;0", from: first)
        await pause(0.5)
        check("a lesser signal doesn't hide that it wants you", first.activity.mark == .waiting)

        // From a tab in the background: the app can end up active during a
        // run, and the selected tab of an active app is "seen".
        app.newTab(nil)
        await waitForPrompt()
        emit("9;4;2;0", from: second)
        check("failed: error progress", await eventually { second.activity.mark == .failed })
        check(
            "and that it failed", await eventually(5) { announced().contains { $0.hasSuffix(" failed") } }, announced().joined(separator: " / "))
        await stripSaysMark(of: second, "failed")
        check("the Dock badge counts marked tabs", app.store.tabs.filter(\.activity.needsAttention).count == 2)
        // An inactive app would notify; an isolated run suppresses (counts) it.
        // (Under load the run's app can end up active — then there is nothing to notify.)
        check("no real notification from an isolated run", NSApp.isActive || AttentionNotifier.suppressed >= 1)
        await bellAndLongCommandSettings()
        await keepAwakeChecks()
    }

    /// ERA-N7: the Mac kept awake while an agent's turn runs — Overterm's
    /// own assertion, as Activity's Preventing Sleep column reads it —
    /// given back when the turn waits on you, the switch goes off, or the
    /// tab closes; a plain shell's progress keeps nothing awake.
    private func keepAwakeChecks() async {
        defer { Settings.shared.set("agents.keepAwake", nil) }
        let awake = AgentTurnAwake.shared
        let pid = ProcessInfo.processInfo.processIdentifier
        let systemHeld = { ActivitySleepHold.read()?[pid]?.contains(.system) == true }
        let before = systemHeld()
        check("a plain shell's progress keeps nothing awake", await eventually(2) { !awake.isHolding })
        app.newTab(in: FileManager.default.homeDirectoryForCurrentUser, agent: .claude, startAgent: false)
        let agent = app.store.selected!
        _ = await eventually(15) { agent.terminal.needsConfirmClose == false }
        // In the background: a tab you look at is never marked waiting.
        app.newTab(nil)
        await waitForPrompt()
        emit("9;4;3;0", from: agent)
        check("an agent's turn keeps the Mac awake", await eventually { agent.activity.isWorking && awake.isHolding })
        check("Activity's Preventing Sleep reads it on Overterm's row", systemHeld())
        // The progress comes before its command ends: typed at the next prompt.
        _ = await eventually(15) { agent.terminal.needsConfirmClose == false }
        // Words of its own: Ghostty drops a notification with the last one's
        // words within 5 s of it, whichever tab sent it, and attention()'s
        // is that recent where the shells start fast.
        emit("777;notify;Claude Code;needs your permission to edit", from: agent)
        check(
            "waiting on you gives it back", await eventually { agent.activity.mark == .waiting && !awake.isHolding },
            "mark \(agent.activity.mark), working \(agent.activity.isWorking), holding \(awake.isHolding), turns \(awake.turns), "
                + "selected \(app.store.selected === agent), active \(NSApp.isActive), "
                + "screen \(String((agent.terminal.visibleText ?? "").suffix(200)).debugDescription)")
        emit("9;4;3;0", from: agent)
        check("the next turn takes it again", await eventually { awake.isHolding })
        Settings.shared.set("agents.keepAwake", .bool(false))
        check("the setting off gives it back", await eventually { !awake.isHolding })
        Settings.shared.set("agents.keepAwake", nil)
        check("and on takes it again", await eventually { awake.isHolding })
        app.closeTabsWithoutAsking([agent])
        check("closing the tab gives it back", await eventually { !awake.isHolding })
        if !before { check("and the system has it no more", await eventually { !systemHeld() }) }
    }

    /// TERM-G10: what a bell does is `terminal.bell`'s, and how long a
    /// command must run for its end to be news is
    /// `notifications.longCommandSeconds`'s — both read as the event comes.
    private func bellAndLongCommandSettings() async {
        defer {
            Settings.shared.set("terminal.bell", nil)
            Settings.shared.set("notifications.longCommandSeconds", nil)
        }
        app.newTab(nil)
        await waitForPrompt()
        guard let background = app.store.selected else { return check("a tab for the bell", false) }
        app.newTab(nil)
        await waitForPrompt()
        Settings.shared.set("terminal.bell", .string("sound"))
        background.terminal.insertText("printf '\\a'")
        background.terminal.pressReturn()
        await pause(1)
        check("terminal.bell sound: a bell out of sight doesn't mark the tab", background.activity.mark == .none, "\(background.activity.mark)")
        Settings.shared.set("terminal.bell", nil)
        background.terminal.insertText("printf '\\a'")
        background.terminal.pressReturn()
        check("by default a bell out of sight marks it waiting", await eventually { background.activity.mark == .waiting })
        background.activity.seen()

        Settings.shared.set("notifications.longCommandSeconds", .int(1))
        background.terminal.insertText("sleep 2")
        background.terminal.pressReturn()
        check(
            "a 2 s command is news once the threshold is 1 s", await eventually(10) { background.activity.mark == .done },
            "\(background.activity.mark)")
    }

    /// Overgit: the git panel in the sidebar — a real repository with a
    /// merge, a branch, a stash, a tag, a remote and a linked worktree in
    /// it, read the way a person opening the panel reads it.
    private func overgitScenario() async {
        let repo = scratch.appendingPathComponent("overgitrepo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "Add a"], in: repo)
        try? await git(["tag", "-a", "v1.0", "-m", "The first"], in: repo)
        try? await git(["remote", "add", "origin", "https://example.com/overgit.git"], in: repo)
        try? await git(["checkout", "-q", "-b", "feature/x"], in: repo)
        try? "two\n".write(to: repo.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "Add b"], in: repo)
        try? await git(["checkout", "-q", "main"], in: repo)
        try? await git(["merge", "-q", "--no-ff", "feature/x", "-m", "Merge feature/x"], in: repo)
        try? "stashed\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? await git(["stash", "push", "-q", "-m", "work in progress"], in: repo)
        let worktree = repo.appendingPathComponent(".worktrees/side")
        try? await git(["worktree", "add", "-q", "-b", "side", worktree.path], in: repo)

        app.newTab(in: repo)
        await eventually { self.app.diff.branch == "main" }

        // Shut, it reads nothing: the sidebar starts on Files.
        check("a panel that is not on screen reads no git", app.overgit.commits.isEmpty, "\(app.overgit.commits.count) commits")

        guard let item = menuItem("View", "Overgit") else { return check("View ▸ Overgit exists", false) }
        perform(item)
        check("View ▸ Overgit opens the sidebar on the git panel", app.sidebarPanel.panel == .git && app.sidebarItem?.isCollapsed == false)
        check("and the menu item is ticked while it is", item.state == .on)
        check("it reads the repository", await eventually(10) { self.app.overgit.isRepository && !self.app.overgit.commits.isEmpty })
        check(
            "the history is the whole branch, newest first",
            app.overgit.commits.map(\.subject) == ["Merge feature/x", "Add b", "Add a"],
            app.overgit.commits.map(\.subject).joined(separator: ","))
        check("the merge keeps both parents", app.overgit.commits.first?.parents.count == 2)
        check("HEAD rides the newest commit", app.overgit.commits.first?.refs.contains { $0.isHead && $0.name == "main" } == true)
        check("the tag rides the oldest", app.overgit.commits.last?.refs.contains { $0.kind == .tag && $0.name == "v1.0" } == true)
        check(
            "the graph gives the branch a lane of its own", app.overgit.gutterLanes == 2,
            "\(app.overgit.gutterLanes) lanes")
        check(
            "the branches are listed", Set(app.overgit.branches.filter { !$0.isRemote }.map(\.name)) == ["main", "feature/x", "side"],
            app.overgit.branches.map(\.name).joined(separator: ","))
        // The Branches section's filter: the names holding its words.
        app.overgit.branchQuery = "feat"
        check(
            "the branch filter keeps the names holding its words",
            BranchTree.matching(app.overgit.branches, query: app.overgit.branchQuery).map(\.name) == ["feature/x"],
            BranchTree.matching(app.overgit.branches, query: app.overgit.branchQuery).map(\.name).joined(separator: ","))
        app.overgit.branchQuery = ""
        check("the worktrees are the panel's now", await eventually { self.app.worktrees.worktrees.count == 2 })

        // Tags, stashes and remotes are shut by default, and a shut
        // section asks git nothing.
        check(
            "a shut section is empty",
            app.overgit.tags.isEmpty && app.overgit.stashes.isEmpty && app.overgit.remotes.isEmpty)
        app.overgit.toggle(.stashes)
        app.overgit.toggle(.tags)
        app.overgit.toggle(.remotes)
        check("opening one reads it", await eventually(10) { self.app.overgit.stashes.count == 1 && self.app.overgit.tags.count == 1 })
        check("the stash says what it is", app.overgit.stashes.first?.subject.contains("work in progress") == true)
        check("the tag is there", app.overgit.tags.first?.name == "v1.0")
        check("so is the remote", app.overgit.remotes.first?.host == "example.com", "\(app.overgit.remotes.map(\.name))")
        check("and the choice is remembered", AppEnvironment.defaults.stringArray(forKey: "overgitSections")?.contains("tags") == true)

        // A commit opens in the right-hand pane, which the browser shares.
        app.toggleBrowser(nil)
        check("the browser is open to begin with", app.browserItem?.isCollapsed == false)
        if let commit = app.overgit.commits.first {
            app.showCommit(commit)
            check("picking a commit marks it", app.overgit.selected == commit.sha)
            check("and puts the right-hand pane on it", app.rightPane.mode == .commit && app.diffItem?.isCollapsed == false)
            check("the browser steps aside rather than being squeezed", app.browserItem?.isCollapsed == true)
            check(
                "the commit's own message arrives",
                await eventually(10) { self.app.commitDetail.detail?.commit.subject == "Merge feature/x" },
                "\(String(describing: app.commitDetail.phase))")
            check(
                "with what the merge brought in",
                app.commitDetail.detail?.files.map(\.path) == ["b.txt"],
                "\(app.commitDetail.detail?.files.map(\.path) ?? [])")
            check(
                "and that file's diff, read from the commit",
                await eventually(10) {
                    self.app.commitDetail.diffs["b.txt"]?.lines.filter { $0.kind == .added }.map(\.text) == ["two"]
                })
        }
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }
        if let older = app.overgit.commits.last {
            app.showCommit(older)
            check(
                "picking another reads that one", await eventually(10) { self.app.commitDetail.detail?.commit.subject == "Add a" },
                "\(String(describing: app.commitDetail.detail?.commit.subject))")
        }

        await gitRowsAccessibilityChecks(repo)
        await olderCommitsChecks(repo)

        // A folder that is no repository says so rather than showing seven
        // empty sections.
        let plain = scratch.appendingPathComponent("notarepo")
        try? FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        app.newTab(in: plain)
        check("outside a repository the panel says so", await eventually(10) { !self.app.overgit.isRepository })
        check(
            "and the commit goes with the checkout it was in",
            await eventually(10) { self.app.commitDetail.sha == nil && self.app.commitDetail.detail == nil })
    }

    /// One tab in each state, for looking at: OVERTERM_DUMP_PNG=<png>
    /// captures the window once they are set.
    private func marks() async {
        let home = FileManager.default.homeDirectoryForCurrentUser
        await waitForPrompt()
        let shell = app.store.selected!
        shell.customTitle = "shell — done"
        app.newTab(in: home, agent: .claude, startAgent: false)
        let working = app.store.selected!
        working.customTitle = "feat/auth"
        app.newTab(in: home, agent: .codex, startAgent: false)
        let waiting = app.store.selected!
        waiting.customTitle = "fix/billing"
        app.newTab(in: home, agent: .claude, startAgent: false)
        let failed = app.store.selected!
        failed.customTitle = "chore/deps"
        app.newTab(in: home, agent: .claude, startAgent: false)
        let pinned = app.store.selected!
        app.store.setPinned(pinned, true)
        app.newTab(in: home)
        app.store.selected!.customTitle = "current"
        for tab in app.store.tabs { _ = await eventually(15) { tab.terminal.needsConfirmClose == false } }

        emit("9;4;3;0", from: working)
        emit("9;4;3;0", from: pinned)
        emit("9;4;3;0", from: shell)
        emit("777;notify;Codex;approve the migration?", from: waiting)
        emit("9;4;2;0", from: failed)
        check("working", await eventually { working.activity.isWorking && pinned.activity.isWorking })
        check("waiting", await eventually { waiting.activity.mark == .waiting })
        check("failed", await eventually { failed.activity.mark == .failed })
        _ = await eventually { shell.activity.isWorking }
        emit("9;4;0;0", from: shell)
        check("done", await eventually { shell.activity.mark == .done })
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.6)
            app.captureWindow(to: png)
        }
    }

    /// The README's four screenshots, taken by the app itself.
    ///
    /// They were made by hand once and went stale the first time the
    /// chrome moved — the sidebar's icons were still a row across the
    /// top of a panel months after they had become a rail down its
    /// edge. This stages the same scene every time and photographs it:
    ///
    ///     OVERTERM_E2E=showcase OVERTERM_DUMP_PNG=docs/assets/screenshot \
    ///       OVERTERM_KUBECONFIG=<a scratch file> \
    ///       ./Overterm.app/Contents/MacOS/Overterm
    ///
    /// writes `-window`, `-tabs`, `-changes`, `-peek`, `-editor`, `-kubernetes`
    /// (with OVERTERM_KUBECONFIG, the fake's file), `-terraform`, `-disk`,
    /// `-disk-treemap`, `-pull-requests`, `-stacks`, `-bases`, `-mock` and
    /// `-docker-domains` beside that path. Nothing is typed into the UI to arrange it: the scenario
    /// opens the tabs and panes through the same calls the menus use.
    /// The frame README's pictures are taken in: the same size every time,
    /// and the whole strip in it — five tabs and the chips do not fit in
    /// the window a test happens to open with.
    package func photoFrame() async {
        guard let screen = window.screen ?? NSScreen.main else { return }
        let size = CGSize(width: 1_400, height: 880)
        window.setFrame(
            NSRect(
                x: screen.visibleFrame.midX - size.width / 2,
                y: screen.visibleFrame.midY - size.height / 2, width: size.width,
                height: size.height), display: true)
        await pause(0.4)
    }

    private func showcase() async {
        let repo = scratch.appendingPathComponent("acme")
        for dir in ["api", "docs", "web"] {
            try? FileManager.default.createDirectory(
                at: repo.appendingPathComponent(dir), withIntermediateDirectories: true)
        }
        func write(_ path: String, _ text: String) {
            try? text.write(to: repo.appendingPathComponent(path), atomically: true, encoding: .utf8)
        }
        write("package.json", "{\n  \"name\": \"acme\",\n  \"private\": true\n}\n")
        write("README.md", "# acme\n\nThe demo checkout the screenshots are taken in.\n")
        write("api/server.ts", (1...24).map { "// line \($0)\n" }.joined())
        write("api/routes.ts", (1...12).map { "// route \($0)\n" }.joined())
        write("docs/architecture.md", "# architecture\n\nOne page.\n")
        write("web/index.html", "<!doctype html>\n<title>acme</title>\n")
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "-A"], in: repo)
        try? await git(["commit", "-q", "-m", "acme"], in: repo)
        // Enough of a change for the ± badge to have something to say.
        write("api/server.ts", (1...22).map { "// line \($0)\n" }.joined() + (1...7).map { "// added \($0)\n" }.joined())

        await waitForPrompt()
        // The run's own shell is the one that carries "done", so that
        // nothing is ever written into the tab the pictures are taken
        // in: a README shot of a terminal full of `printf \033]9;4` is
        // a shot of the scaffolding.
        let shell = app.store.selected!
        shell.customTitle = "shell — done"
        app.newTab(in: repo)
        await eventually { self.app.store.selected?.workingDirectory != nil }
        await eventually(5) { self.app.diff.files.isEmpty == false }
        let acme = app.store.selected!
        acme.customTitle = "acme"
        // Long enough for the shell to draw its prompt: the shot is of a
        // terminal somebody could type in, not of a login line.
        await pause(1.6)
        check("the showcase checkout is open", acme.customTitle == "acme")
        dump("window")

        // One tab in each state, as `marks` arranges them.
        app.newTab(in: repo, agent: .claude, startAgent: false)
        let working = app.store.selected!
        working.customTitle = "feat/auth"
        app.newTab(in: repo, agent: .codex, startAgent: false)
        let waiting = app.store.selected!
        waiting.customTitle = "fix/billing"
        app.newTab(in: repo, agent: .claude, startAgent: false)
        let failed = app.store.selected!
        failed.customTitle = "chore/deps"
        for tab in app.store.tabs { _ = await eventually(15) { tab.terminal.needsConfirmClose == false } }
        // A mark stays only on a tab nobody is looking at: in the
        // background, as the showcase shows them (launched by the app in
        // front, this one may have come forward).
        await stepBack()
        emit("9;4;3;0", from: working)
        emit("777;notify;Codex;approve the migration?", from: waiting)
        emit("9;4;2;0", from: failed)
        emit("9;4;3;0", from: shell)
        _ = await eventually { shell.activity.isWorking }
        emit("9;4;0;0", from: shell)
        check(
            "a tab in each state",
            await eventually { shell.activity.mark == .done && failed.activity.mark == .failed },
            "shell \(String(describing: shell.activity.mark)), failed \(String(describing: failed.activity.mark)), active \(NSApp.isActive), screen \(String((failed.terminal.visibleText ?? "").suffix(200)).debugDescription)"
        )
        app.store.select(acme)
        await pause(1.0)
        dump("tabs")

        // The changes pane, on the checkout that has something to show.
        app.toggleDiff(nil)
        _ = await eventually(5) { (self.app.diffItem?.viewController.view.superview?.frame.width ?? 0) > 1 }
        await pause(1.0)
        dump("changes")
        app.toggleDiff(nil)

        app.splitRight(nil)
        app.toggleTabPeek(nil)
        check("the peek is open for the picture", app.peekView?.isHidden == false)
        await pause(0.9)
        dump("peek")
        app.toggleTabPeek(nil)

        // The editor: a file of the checkout's, coloured by tree-sitter.
        let handler = repo.appendingPathComponent("api/orders.ts")
        try? #"""
        import { Router } from "express";
        import { db } from "./db";

        /** An order, as the API returns it. */
        export interface Order {
          id: number;
          total: number;
          note?: string;
        }

        export const orders = Router();

        // The newest first, a page at a time.
        orders.get("/", async (req, res) => {
          const limit = Math.min(Number(req.query.limit ?? 50), 200);
          const rows = await db.query<Order>(
            "SELECT id, total, note FROM orders ORDER BY id DESC LIMIT $1",
            [limit],
          );
          res.json(rows);
        });

        orders.post("/", async (req, res) => {
          const { total, note } = req.body as Partial<Order>;
          if (typeof total !== "number" || total <= 0) {
            return res.status(400).json({ error: "total must be a positive number" });
          }
          const [order] = await db.query<Order>(
            "INSERT INTO orders (total, note) VALUES ($1, $2) RETURNING *",
            [total, note ?? null],
          );
          res.status(201).json(order);
        });
        """#.write(to: handler, atomically: true, encoding: .utf8)
        app.openInEditor(handler)
        _ = await eventually(3) { self.app.editor?.document.url == handler }
        await pause(1.0)
        dump("editor")

        // Kubernetes and Terraform, on fakes only (E2ERunner+Showcase).
        app.editorItem?.isCollapsed = true
        await showcaseKubernetes()
        await showcaseTerraform()
        // 2.0.0's new features (E2ERunner+ShowcaseFeatures).
        await showcaseFeatures()
    }

    /// One of the showcase's pictures, named after what it shows.
    package func dump(_ name: String) {
        guard let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] else { return }
        app.captureWindow(to: "\(png)-\(name).png")
    }

    /// A point in window coordinates at a tab's centre (tab frames are
    /// reported by the strip, top-left origin).
    private func point(inTab tab: Tab, dx: CGFloat = 0) -> NSPoint? {
        guard let frame = app.store.tabFrames[tab.id], let strip = app.tabBarView else { return nil }
        var p = NSPoint(x: frame.midX + dx, y: frame.midY)
        if !strip.isFlipped { p.y = strip.bounds.height - p.y }
        return strip.convert(p, to: nil)
    }

    /// A mouse drag as the system would dispatch it (NSApp.sendEvent, so the
    /// app's event monitors see it), from one point to another.
    /// `gap`: seconds between drag events. 0 sends them back to back, like
    /// a real hand faster than the strip can redraw.
    private func drag(from start: NSPoint, to end: NSPoint, steps: Int = 8, gap: Double = 0.02) async {
        func mouse(_ type: NSEvent.EventType, _ p: NSPoint) -> NSEvent {
            NSEvent.mouseEvent(
                with: type, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        }
        NSApp.sendEvent(mouse(.leftMouseDown, start))
        for step in 1...steps {
            let t = CGFloat(step) / CGFloat(steps)
            NSApp.sendEvent(mouse(.leftMouseDragged, NSPoint(x: start.x + (end.x - start.x) * t, y: start.y)))
            if gap > 0 { await pause(gap) }
        }
        NSApp.sendEvent(mouse(.leftMouseUp, end))
        await pause(0.2)
    }

    /// What answers a press at `point` (window coordinates), as AppKit asks
    /// the frame view — the view and its chain up, for a failing check.
    package static func answering(_ window: NSWindow, at point: NSPoint) -> String {
        guard let frame = window.contentView?.superview, var view = frame.hitTest(frame.convert(point, from: nil)) else { return "nothing" }
        var chain = [String(describing: Swift.type(of: view))]
        while let parent = view.superview, chain.count < 6 {
            chain.append(String(describing: Swift.type(of: parent)))
            view = parent
        }
        return chain.joined(separator: " < ")
    }

    /// A drag as a hand makes it: the drag and the release are already
    /// queued when the press is handled, so a tracking loop the press starts
    /// (the title bar's) takes them from the queue, as it does a real hand's
    /// — `drag(from:to:)` hands each to the app in turn, past any such loop.
    func queuedDrag(from start: NSPoint, to end: NSPoint, steps: Int = 12) async {
        func mouse(_ type: NSEvent.EventType, _ p: NSPoint) -> NSEvent {
            NSEvent.mouseEvent(
                with: type, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        }
        for step in 1...steps {
            let t = CGFloat(step) / CGFloat(steps)
            NSApp.postEvent(mouse(.leftMouseDragged, NSPoint(x: start.x + (end.x - start.x) * t, y: start.y)), atStart: false)
        }
        NSApp.postEvent(mouse(.leftMouseUp, end), atStart: false)
        NSApp.sendEvent(mouse(.leftMouseDown, start))
        await pause(0.6)
    }

    /// Dragging a tab reorders the strip (and doesn't move the window).
    private func reorder() async {
        // OVERTERM_E2E_FULLSCREEN=1: the same, the window full screen — where
        // the drags were tried by hand.
        if ProcessInfo.processInfo.environment["OVERTERM_E2E_FULLSCREEN"] == "1" {
            window.toggleFullScreen(nil)
            check("full screen first", await eventually(8) { self.window.styleMask.contains(.fullScreen) })
            await pause(1.5)
        }
        guard let a = app.store.selected else { return check("a tab", false) }
        a.customTitle = "A"
        app.newTab(nil)
        app.store.selected?.customTitle = "B"
        app.newTab(nil)
        let c = app.store.selected!
        c.customTitle = "C"
        check("tab frames are reported", await eventually(3) { self.app.store.tabs.allSatisfy { self.app.store.tabFrames[$0.id] != nil } })
        // A real press that lands on the strip's window-drag view starts a
        // window move (an in-process event can't), and the tab never moves.
        // So check what a press at each tab, and between them, would hit.
        for tab in app.store.tabs {
            for dx in [-60.0, -20.0, 0.0, 20.0, 60.0] {
                guard let p = point(inTab: tab, dx: dx), let content = window.contentView,
                    let frame = app.store.tabFrames[tab.id], abs(dx) < frame.width / 2 - 2
                else { continue }
                let hit = content.hitTest(content.convert(p, from: nil))
                let name = hit.map { String(describing: Swift.type(of: $0)) } ?? "nil"
                check("a press on tab \(tab.title) (dx \(Int(dx))) doesn't hit the window-drag area", !name.contains("WindowDrag") && !(hit is WindowDragView), name)
            }
        }

        // The dragged tab follows the pointer: 20 pt along, its copy is 20 pt
        // along — with nothing moving until the pointer passed a neighbour's
        // middle, a drag looked like it did nothing, and was let go.
        if let start = point(inTab: a), let frameA = app.store.tabFrames[a.id] {
            func mouse(_ type: NSEvent.EventType, _ p: NSPoint) -> NSEvent {
                NSEvent.mouseEvent(
                    with: type, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
            }
            NSApp.sendEvent(mouse(.leftMouseDown, start))
            for dx in stride(from: 4.0, through: 20.0, by: 4.0) { NSApp.sendEvent(mouse(.leftMouseDragged, NSPoint(x: start.x + dx, y: start.y))) }
            await pause(0.1)
            let followed = app.store.dragX.map { abs($0 - (frameA.minX + 20)) < 2 } ?? false
            check("the dragged tab follows the pointer", followed, "dragX \(String(describing: app.store.dragX)) vs \(frameA.minX + 20)")
            NSApp.sendEvent(mouse(.leftMouseUp, NSPoint(x: start.x + 20, y: start.y)))
            await pause(0.1)
            check("and is let go with the press", app.store.dragX == nil && app.store.draggingID == nil)
        }
        if let frame = window.contentView?.superview, let c = app.store.tabs.last, let cFrame = app.store.tabFrames[c.id],
            let bar = app.tabBarView
        {
            var x = NSPoint(x: cFrame.maxX - 6 - 8, y: cFrame.midY)
            if !bar.isFlipped { x.y = bar.bounds.height - x.y }
            let hit = frame.hitTest(frame.convert(bar.convert(x, to: nil), from: nil))
            check("a tab's × is its own button, over the press view", hit is NSButton, hit.map { "\(Swift.type(of: $0))" } ?? "nil")
        }

        // As a hand drags: what is queued behind the press.
        guard let qa = point(inTab: a), let qc = point(inTab: c, dx: 30) else { return check("points", false) }
        let queuedOrigin = window.frame.origin
        await queuedDrag(from: qa, to: qc)
        check("a hand's drag reorders too", app.store.tabs.map(\.title) == ["B", "C", "A"], app.store.tabs.map(\.title).joined(separator: ","))
        check("and doesn't move the window", window.frame.origin == queuedOrigin, "\(queuedOrigin) → \(window.frame.origin)")
        if let back = point(inTab: a), let front = point(inTab: app.store.tabs[0], dx: -30) { await drag(from: back, to: front) }
        _ = await eventually(2) { self.app.store.tabs.map(\.title) == ["A", "B", "C"] }

        let windowOrigin = window.frame.origin
        // Past C's middle: that is what "after C" means (as in Chrome).
        guard let from = point(inTab: a), let to = point(inTab: c, dx: 30) else { return check("points", false) }
        await drag(from: from, to: to)
        check("dragging A past C's middle moves it after C", app.store.tabs.map(\.title) == ["B", "C", "A"], app.store.tabs.map(\.title).joined(separator: ","))
        check("the window didn't move", window.frame.origin == windowOrigin)
        check("the dragged tab is selected", app.store.selected?.title == "A")

        // Leftwards, to the very front — moving slowly, as a hand does, so the
        // strip redraws between events. A swap-on-hover rule flip-flopped
        // here: the strip's frames lag a move, the pointer still "hits" the
        // tab just swapped with, and they swap back.
        var orders: [[String]] = []
        let watch = app.store.$tabs.sink { tabs in orders.append(tabs.map(\.title)) }
        guard let fromA = point(inTab: a), let toB = point(inTab: app.store.tabs[0], dx: -30) else { return check("points", false) }
        await drag(from: fromA, to: toB, steps: 40, gap: 0)
        watch.cancel()
        check("dragging to the front puts it first", app.store.tabs.map(\.title) == ["A", "B", "C"], app.store.tabs.map(\.title).joined(separator: ","))
        let changes = zip(orders, orders.dropFirst()).filter { $0 != $1 }.count
        check("without flip-flopping on the way", changes <= 2, "\(changes) reorders: \(orders.map { $0.joined() })")

        app.store.setPinned(c, true)
        await pause(0.3)
        guard let from2 = point(inTab: a), let to2 = point(inTab: c) else { return check("points", false) }
        await drag(from: from2, to: to2)
        check("an unpinned tab can't be dragged into the pinned group", app.store.tabs.first?.title == "C")

        guard let tiny = point(inTab: a), let tiny2 = point(inTab: a, dx: 2) else { return }
        let before = app.store.tabs.map(\.title)
        await drag(from: tiny, to: tiny2)
        check("a click with a wobble is not a drag", app.store.tabs.map(\.title) == before)

        // A plain click still selects (the press goes through to the strip).
        guard let b = app.store.tabs.first(where: { $0.title == "B" }), let pb = point(inTab: b) else { return }
        await drag(from: pb, to: pb)
        check("a click selects the tab", await eventually(2) { self.app.store.selected?.title == "B" }, app.store.selected?.title ?? "nil")

        // An island dragged by its chip, rightwards past another island and
        // back: only leftwards ever worked.
        app.store.setPinned(c, false)
        for name in ["D", "E"] {
            app.newTab(nil)
            app.store.selected?.customTitle = name
        }
        func titled(_ name: String) -> Tab? { app.store.tabs.first { $0.title == name } }
        // A real press on a view that says it moves the window moves it, and
        // no drag ever reaches the strip — which in-process events can't show.
        // So: what a press at each place hits, and what that view says. (The
        // window made unmovable for the press did not stop macOS.)
        // Asked of the frame view, as a real press is: the title bar's
        // toolbar lies over the strip, and asked at the content view (as
        // this was) it never showed.
        func pressMakesUnmovable(at p: NSPoint) async -> Bool {
            guard let frame = window.contentView?.superview, let hit = frame.hitTest(frame.convert(p, from: nil)) else { return false }
            // The strip's own press view, which takes the drag — nothing of
            // SwiftUI's or the title bar's, which move the window.
            let ok = hit is StripPressNSView && !hit.mouseDownCanMoveWindow
            if !ok {
                let viewer = app.tabBarView?.superview.map { "\($0.frame)" } ?? "-"
                print("E2E INFO press at \(p) hits \(Swift.type(of: hit)) \(hit.convert(hit.bounds, to: nil)); strip's item viewer \(viewer)")
            }
            return ok
        }
        if let a = titled("A"), let p = point(inTab: a) { check("a press on a loose tab doesn't move the window", await pressMakesUnmovable(at: p)) }
        guard let ta = titled("A"), let tb = titled("B"), let tc = titled("C"), let td = titled("D"),
            let work = app.store.addToNewGroup([ta, tb], name: "work"), app.store.addToNewGroup([tc, td], name: "play") != nil
        else { return check("two islands", false) }
        func strip() -> [String] {
            app.store.strip.map {
                switch $0 {
                case .group(let g, let tabs): "[\(g.name): \(tabs.map(\.title).joined(separator: ","))]"
                case .loose(let t): t.title
                }
            }
        }
        check("two islands and a loose tab", await eventually(3) { self.app.store.groupChipFrames[work.id] != nil }, "\(strip())")
        func chip(_ group: TabGroup) -> NSPoint? {
            guard let frame = app.store.groupChipFrames[group.id], let bar = app.tabBarView else { return nil }
            var p = NSPoint(x: frame.midX, y: frame.midY)
            if !bar.isFlipped { p.y = bar.bounds.height - p.y }
            return bar.convert(p, to: nil)
        }
        guard let grab = chip(work), let e = titled("E"), let pastPlay = point(inTab: e, dx: -40) else { return check("points", false) }
        await drag(from: grab, to: pastPlay, steps: 30, gap: 0.01)
        check("an island dragged right goes past the next one", strip() == ["[play: C,D]", "[work: A,B]", "E"], "\(strip())")
        await pause(0.3)
        guard let grab2 = chip(work), let first = app.store.groupChipFrames.values.map(\.minX).min(), let bar = app.tabBarView else {
            return check("points", false)
        }
        let front = bar.convert(NSPoint(x: first - 10, y: bar.isFlipped ? 20 : bar.bounds.height - 20), to: nil)
        await drag(from: grab2, to: front, steps: 30, gap: 0.01)
        check("and left, back to the front", strip() == ["[work: A,B]", "[play: C,D]", "E"], "\(strip())")

        // Inside an island: its tabs change places, and stay in it.
        await pause(0.3)
        guard let tabA = titled("A"), let tabB = titled("B"), let fromB = point(inTab: tabB), let beforeA = point(inTab: tabA, dx: -30) else {
            return check("points", false)
        }
        let frames = "A \(app.store.tabFrames[tabA.id] ?? .zero) B \(app.store.tabFrames[tabB.id] ?? .zero) chip \(app.store.groupChipFrames[work.id] ?? .zero)"
        await drag(from: fromB, to: beforeA, steps: 30, gap: 0.01)
        check("a tab dragged inside its island changes places there", strip() == ["[work: B,A]", "[play: C,D]", "E"], "\(strip()) — \(frames)")

        if let tabB = titled("B"), let p = point(inTab: tabB) {
            check("a press on a tab in an island doesn't move the window", await pressMakesUnmovable(at: p))
        }
        // Out of an island, through the next and past the end: the drag is
        // the window's for the whole press. A tab crossing into another
        // island is a new view there, and when the drag went to the view that
        // took the press, it froze at the crossing.
        if let tabA = titled("A"), let start = point(inTab: tabA), let e = titled("E"), let far = point(inTab: e, dx: 80) {
            func mouse(_ type: NSEvent.EventType, _ p: NSPoint) -> NSEvent {
                NSEvent.mouseEvent(
                    with: type, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
            }
            let startedAt = app.store.tabFrames[tabA.id]?.minX ?? 0
            NSApp.sendEvent(mouse(.leftMouseDown, start))
            var lastCopy: CGFloat = -1
            var crossed = false
            for step in 1...12 {
                let x = start.x + (far.x - start.x) * CGFloat(step) / 12
                NSApp.sendEvent(mouse(.leftMouseDragged, NSPoint(x: x, y: start.y)))
                await pause(0.12)
                if tabA.groupID != nil, tabA.groupID != work.id { crossed = true }
                lastCopy = app.store.dragX ?? lastCopy
            }
            check("a tab dragged out of its island passes through the next", crossed)
            // It froze at the crossing when the drag died there. As far as
            // the pointer went, not to a place in the strip: the tabs are as
            // wide as their names, and these are one letter each.
            let expected = startedAt + (far.x - start.x)
            let copyFollowed = abs(lastCopy - expected) < 30
            check("its copy follows the pointer the whole way", copyFollowed, "copy at \(lastCopy), the pointer's \(expected)")
            NSApp.sendEvent(mouse(.leftMouseUp, far))
            await pause(0.4)
            check("and it lands at the end, in no island", strip().last == "A" && tabA.groupID == nil, "\(strip())")
        }

        // Last: a click on the chip folds the island.
        if let p = chip(work) { check("nor a press on its chip", await pressMakesUnmovable(at: p)) }
    }

    /// Tab Info shows the tab's own processes, measured — and not another tab's.
    private func info() async {
        await waitForPrompt()
        let first = app.store.selected!
        type("sleep 61 &")
        pressReturn()
        app.newTab(nil)
        await waitForPrompt()
        type("sleep 62 &")
        pressReturn()
        await pause(0.5)

        // Back to the first tab: typing goes to the selected one.
        app.store.select(first)
        await eventually(2) { self.window.firstResponder === first.terminal }
        await runAndExpect(
            "echo ${OVERTERM_TAB_ID:-unset} > \(out("tag").path)", file: out("tag"), content: first.terminal.processTag,
            "the shell carries its own tab's tag")
        // A server on a port the OS picks; it writes the port where we can read it.
        let portFile = out("port")
        // The server's code goes in a file, so what is typed stays short and
        // plain — a long line of quotes and parentheses typed key by key is
        // at the mercy of the user's zsh plugins.
        let server = out("server.py")
        try? """
        import socket, time
        s = socket.socket()
        s.bind(("127.0.0.1", 0))
        s.listen()
        open("\(portFile.path)", "w").write(str(s.getsockname()[1]))
        time.sleep(60)
        """.write(to: server, atomically: true, encoding: .utf8)
        func readPort() -> Int? { (try? String(contentsOf: portFile, encoding: .utf8)).flatMap { Int($0) } }
        // Its command line carries a password, invented and made here, never
        // one contiguous string in the source: Tab Info's tooltip must not
        // show it (2.4 item 8).
        let planted = ["acme", "info", "sentinel", String(97_531)].joined(separator: "-")
        await run("python3 \(server.path) --token=\(planted) &", timeout: 10) { readPort() != nil }
        let port = readPort()
        check("a dev server starts in the tab", port != nil)
        // A command line with a fake password in it, never typed: a script
        // of the scenario's own writes its pid, then execs a sleeping perl
        // (60 s at most) with the password as later words, a flag's, a
        // URL's and a token's starting with `/`, and with a space in it as
        // one word, a flag's value.
        let parts = ["Zq8", "vX2", "mN7", "pL4"]
        let password = parts.joined()
        let spaced = parts[0] + parts[1] + " " + parts[2] + parts[3]
        let secret = out("secret.sh")
        try?
            "echo $$ > \"$0.pid\"\nexec /usr/bin/perl -e 'sleep 60' -- acme-cli --password \(password) postgres://acme:\(password)@db.globex.invalid/app --api-token /\(password) '--db-password=\(spaced)'\n"
            .write(to: secret, atomically: true, encoding: .utf8)
        let secretPID = URL(fileURLWithPath: secret.path + ".pid")
        await runAndExpect("sh \(secret.path) &", file: secretPID, content: nil, "a command with a password in it runs in the tab")
        let perl = contents(secretPID).flatMap { pid_t($0) }.flatMap { pid in ProcessInspector.kinfo(pid).map { (pid: pid, start: $0.start) } }

        app.showInfo(for: first)
        check("the popover opens", await eventually(2) { self.app.infoPopover?.isShown == true })
        guard let model = app.infoModel else { return check("a model", false) }
        let listed = await eventually { model.processes.flatMap(\.flattened).contains { $0.maskedCommand.hasPrefix("sleep 61") } }
        let all = model.processes.flatMap(\.flattened)
        // Counts only: the tab runs what the user's shell config starts too.
        check("its background job is listed", listed, "\(all.count) processes, \(all.filter { $0.name == "sleep" }.count) sleeps")
        check("under its shell", model.processes.contains { ["zsh", "bash", "fish", "sh"].contains($0.name) && $0.flattened.contains { $0.maskedCommand.hasPrefix("sleep 61") } })
        check("the other tab's job is not", !all.contains { $0.maskedCommand.hasPrefix("sleep 62") })
        // Memory is the footprint, what Activity Monitor shows; real memory
        // is in the tooltip.
        check(
            "memory is shown, as Activity Monitor counts it",
            model.totalFootprint > 0 && all.contains { $0.maskedCommand.hasPrefix("sleep 61") && $0.footprint > 0 },
            "footprint \(model.totalFootprint)")
        let servers = await eventually(8) { model.processes.flatMap(\.flattened).contains { $0.maskedCommand.contains("server.py") } }
        let serverNodes = model.processes.flatMap(\.flattened).filter { $0.maskedCommand.contains("server.py") }
        check(
            "the server's tooltip masks the password on its command line",
            servers && serverNodes.allSatisfy { TabInfoView.help(for: $0).contains("--token=\(Secrets.credentialMask)") }
                && !serverNodes.contains { TabInfoView.help(for: $0).contains(planted) || $0.maskedCommand.contains(planted) },
            "\(serverNodes.count) server processes")
        check("the location is the tab's directory", await eventually { model.location?.directory == first.workingDirectory })
        if let port {
            let shown = await eventually(8) { model.ports.contains { $0.port == port } }
            check("its listening port is shown", shown, "ports \(model.ports.map(\.port)) want \(port)")
            // And the pane header's pills, which come from the same census
            // (the light tick, every tab of a window on screen).
            let onTheTab = await eventually(12) { first.ports.contains { $0.port == port } }
            check("and so is the tab's, for the pane header", onTheTab, "\(first.ports.map(\.port))")
            check(
                "which makes it a server", onTheTab && first.kind == .server,
                "\(first.kind.rawValue)")
        }
        // The perl's row: its command masked when it was read, and so its
        // tooltip, as the popover's accessibility tree has it.
        if let perl {
            func node() -> ProcessNode? { model.processes.flatMap(\.flattened).first { $0.pid == perl.pid && $0.name == "perl" } }
            let listed = await eventually { node() != nil }
            let command = node()?.maskedCommand ?? ""
            check(
                "a command with a password in it is listed masked", listed && command.contains(Secrets.credentialMask) && !command.contains(password),
                command.replacingOccurrences(of: password, with: "<password>"))
            Self.accessibilityTree(true)
            var tooltips: [String] = []
            // The perl's row by a word of its own argv: only its tooltip is
            // ever printed — the others are what the user's shell config runs.
            func perlTooltips() -> [String] { tooltips.filter { $0.contains("acme-cli") } }
            let drawn = await eventually(5) {
                tooltips = self.app.infoPopover?.contentViewController.map { Self.accessibilityHelps("tabInfo.process", in: $0.view) } ?? []
                return !perlTooltips().isEmpty
            }
            Self.accessibilityTree(false)
            check(
                "its row's tooltip shows it masked", drawn && perlTooltips().contains { $0.contains(Secrets.credentialMask) },
                "\(tooltips.count) tooltips; the perl's: " + perlTooltips().map { $0.replacingOccurrences(of: password, with: "<password>") }.joined(separator: " | "))
            check("and no tooltip holds the password", drawn && !tooltips.contains { $0.contains(password) })
            check("nor a part of the one with a space in it", drawn && !perlTooltips().contains { tooltip in parts.contains { tooltip.contains($0) } })
        } else {
            check("the perl's pid", false)
        }
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], let popoverWindow = app.infoPopover?.contentViewController?.view.window {
            await pause(1.2)
            app.captureWindow(to: png, window: popoverWindow)
        }
        app.showSelectedTabInfo(nil)
        await eventually(2) { self.app.infoPopover == nil }
        check("closing it stops the refresh", app.infoModel == nil)
        await backgroundTabCPU(first: first)
        // Its 1 s gone: the window's light tick at the interval — or at the
        // 5 s a busy Mac stretches it to (7.3), which says nothing of Tab Info.
        let monitor = ActivityMonitor.shared
        check(
            "and its reads, the census back to the window's light tick",
            await eventually(5) { monitor.cadence >= monitor.interval && monitor.demand.focus.isEmpty && !monitor.demand.full && monitor.isTicking },
            "every \(monitor.cadence), \(monitor.demand.focus.count) in focus")

        // A tab that isn't selected: a server started in it shows on its
        // pill without visiting it (2.4 item 7) — the light tick reads every
        // tab of a window on screen, where the poll read the selected one.
        if let second = app.store.tabs.first(where: { $0 !== first }) {
            func server(_ name: String) -> (script: URL, port: () -> Int?) {
                let file = out("\(name).port")
                let script = out("\(name).py")
                try? """
                import socket, time
                s = socket.socket()
                s.bind(("127.0.0.1", 0))
                s.listen()
                open("\(file.path)", "w").write(str(s.getsockname()[1]))
                time.sleep(60)
                """.write(to: script, atomically: true, encoding: .utf8)
                return (script, { (try? String(contentsOf: file, encoding: .utf8)).flatMap { Int($0) } })
            }
            let background = server("background")
            second.terminal.insertText("python3 \(background.script.path) &")
            second.terminal.pressReturn()
            let started = await eventually(10) { background.port() != nil }
            let backgroundPort = background.port() ?? -1
            let shown = await eventually(10) { second.ports(of: second.terminal).contains { $0.port == backgroundPort } }
            check(
                "a server started in a tab that isn't selected shows on its pill", started && shown,
                "\(second.ports.map(\.port)) want \(backgroundPort)")
            check(
                "which makes that tab a server, never selected", second.kind == .server && app.store.selected === first, "\(second.kind.rawValue)")
            check(
                "opened where it listens", second.ports.first { $0.port == backgroundPort }?.url?.absoluteString == "http://127.0.0.1:\(backgroundPort)",
                second.ports.first { $0.port == backgroundPort }?.url?.absoluteString ?? "no URL")
            if let pill = second.ports.first(where: { $0.port == backgroundPort }) {
                await pillOpenChecks(pill, in: second)
                await pillFreeChecks(pill, in: second)
            }

            // A window off screen gives the light tick back; its tabs are
            // read again as it shows (7.9) — minimized here, so the window's
            // own notifications give the want back and take it again (an
            // isolated run's window ignores its occlusion). Nothing ticks
            // meanwhile, so nothing of it can change: no moment is sampled.
            window.miniaturize(nil)
            check(
                "a minimized window wants no light tick",
                await eventually(5) { self.window.isMiniaturized && !self.app.lightTickWanted && !monitor.isTicking && !monitor.isSampling },
                "minimized \(window.isMiniaturized), wanted \(app.lightTickWanted), ticking \(monitor.isTicking)")
            let ticks = monitor.snapshot?.tick
            let hidden = server("hidden")
            second.terminal.insertText("python3 \(hidden.script.path) &")
            second.terminal.pressReturn()
            let hiddenUp = await eventually(10) { hidden.port() != nil }
            let hiddenPort = hidden.port() ?? -1
            check(
                "its tabs aren't read while it is minimized",
                hiddenUp && !monitor.isTicking && monitor.snapshot?.tick == ticks && !second.ports.contains { $0.port == hiddenPort },
                "\(second.ports.map(\.port))")
            window.deminiaturize(nil)
            check(
                "and are read again as it comes back",
                await eventually(5) { !self.window.isMiniaturized && self.app.lightTickWanted && second.ports.contains { $0.port == hiddenPort } },
                "\(second.ports.map(\.port)) want \(hiddenPort)")
            // Its servers, by their identities as the census named them.
            for port in second.ports where [backgroundPort, hiddenPort].contains(port.port) {
                if let identity = port.identity, ProcessInspector.kinfo(identity.pid)?.start == identity.start { kill(identity.pid, SIGTERM) }
            }
        } else {
            check("a second tab", false)
        }

        // A split tab: a group a pane, each pane's busy child reading its
        // CPU — read pane by pane, each pane evicted the other's baselines,
        // and both read 0% (2.4 item 1).
        let busy = out("busy.sh")
        // It ends itself after 15 s of CPU, whatever happens to the run.
        try? "ulimit -c 0; ulimit -t 15; while :; do :; done\n".write(to: busy, atomically: true, encoding: .utf8)
        func busyIn(_ pane: TerminalView) -> Bool {
            ProcessInspector().tree(root: SurfaceProcesses.shared.loginPID(of: pane), tag: nil).flatMap(\.flattened).contains {
                $0.maskedCommand.contains("busy.sh")
            }
        }
        let leftPane = first.terminal
        check("a busy loop in the first pane", await run("sh \(busy.path) &", timeout: 10) { busyIn(leftPane) })
        app.splitRight(nil)
        let rightPane = first.terminals.count == 2 ? first.terminals[1] : nil
        if let rightPane {
            await eventually(2) { self.window.firstResponder === rightPane }
            check("and one in its neighbour", await run("sh \(busy.path) &", timeout: 10) { busyIn(rightPane) })
        } else {
            check("Split Right makes a second pane", false)
        }
        app.showInfo(for: first)
        guard let split = app.infoModel else { return check("Tab Info on the split tab", false) }
        func busyNodes(_ group: TabInfoModel.PaneGroup) -> [ProcessNode] {
            group.processes.flatMap(\.flattened).filter { $0.maskedCommand.contains("busy.sh") }
        }
        let grouped = await eventually(10) { split.panes.count == 2 && split.panes.allSatisfy { !busyNodes($0).isEmpty } }
        check(
            "a group a pane, each with its own busy loop", grouped && split.rows.filter { if case .pane = $0.kind { true } else { false } }.count == 2,
            "\(split.panes.count) groups")
        let measured = await eventually(15) { split.panes.count == 2 && split.panes.allSatisfy { busyNodes($0).contains { ($0.cpuPercent ?? 0) > 0 } } }
        check(
            "both panes' busy loops read their CPU", measured,
            split.panes.map { group in busyNodes(group).map { TabInfoView.cpu($0.cpuPercent) }.joined(separator: ",") }.joined(separator: " | "))
        let busyIdentities = split.panes.flatMap(busyNodes).map(\.identity)
        app.showSelectedTabInfo(nil)
        await eventually(2) { self.app.infoPopover == nil }

        // Leave nothing behind: what this scenario started, each found in its
        // own panes and its identity read again before the signal.
        let started = all.filter { $0.maskedCommand.hasPrefix("sleep 61") || $0.maskedCommand.contains("server.py") }.map(\.identity) + busyIdentities
        for identity in started where ProcessInspector.kinfo(identity.pid)?.start == identity.start { kill(identity.pid, SIGTERM) }
        if let perl, ProcessInspector.kinfo(perl.pid)?.start == perl.start { kill(perl.pid, SIGTERM) }
        for tab in app.store.tabs {
            tab.terminal.insertText("kill %1 2>/dev/null")
            tab.terminal.pressReturn()
        }
    }

    /// Tab Info on a tab that isn't selected, while the window's agent poll
    /// reads the selected one, `first`, with the same inspector: a busy
    /// loop of the scenario's own in the other tab (stopped by a file, 60 s
    /// at most) reads above 10% at every refresh for 4.5 s, over two of the
    /// poll's 2 s ticks. The poll's reads once dropped the other tab's
    /// baselines, and every reading after one was 0%.
    private func backgroundTabCPU(first: Tab) async {
        guard let second = app.store.tabs.first(where: { $0 !== first }) else { return check("the other tab", false) }
        app.store.select(second)
        await eventually(2) { self.window.firstResponder === second.terminal }
        let busy = out("busy.sh")
        try? "echo $$ > \"$0.pid\"\nwhile [ ! -e \"$0.stop\" ] && [ \"$SECONDS\" -lt 60 ]; do :; done\n".write(to: busy, atomically: true, encoding: .utf8)
        let busyPID = URL(fileURLWithPath: busy.path + ".pid")
        await runAndExpect("/bin/bash \(busy.path) &", file: busyPID, content: nil, "a busy loop runs in the other tab")
        let loop = contents(busyPID).flatMap { pid_t($0) }.flatMap { pid in ProcessInspector.kinfo(pid).map { (pid: pid, start: $0.start) } }
        app.store.select(first)
        await eventually(2) { self.window.firstResponder === first.terminal }
        app.showInfo(for: second)
        if let model = app.infoModel, model.tab === second, let loop {
            func reading() -> Double? { model.processes.flatMap(\.flattened).first { $0.pid == loop.pid }?.cpuPercent }
            // From its first reading above 10%, every one after it.
            var since: Date?
            var drops = 0
            let held = await eventually(15) {
                guard let cpu = reading(), cpu > 10 else {
                    if since != nil { drops += 1 }
                    since = nil
                    return false
                }
                let start = since ?? Date()
                since = start
                return Date().timeIntervalSince(start) >= 4.5
            }
            check(
                "a tab that isn't selected has its CPU measured at every refresh", held,
                drops > 0 ? "\(drops) readings at 10% or less after one above" : "never read above 10%")
            // ACT-G3: the Total row's strip, from Activity's ring.
            check(
                "Tab Info's Total has the tab's CPU strip, its newest cell busy",
                await eventually(5) { (model.cpuStrip?.last ?? nil).map { $0 > 10 } ?? false },
                model.cpuStrip.map { "\($0.count { $0 != nil }) cells sampled" } ?? "no strip")
            let memory = await eventually(5) { (model.memoryStrip?.last ?? nil).map { $0 > 0 } ?? false }
            Self.accessibilityTree(true)
            let memoryDrawn = await eventually(5) {
                self.app.infoPopover?.contentViewController.flatMap { Self.accessibilityElement("info.memoryStrip", in: $0.view) } != nil
            }
            Self.accessibilityTree(false)
            check(
                "and its memory strip beside it, the tab's footprint from the same ring", memory && memoryDrawn,
                (model.memoryStrip.map { "\($0.count { $0 != nil }) cells sampled" } ?? "no strip") + (memoryDrawn ? "" : ", not drawn"))
        } else {
            check("Tab Info opens on the other tab, with its busy loop", false)
        }
        app.infoPopover?.performClose(nil)
        await eventually(2) { self.app.infoPopover?.isShown != true }
        try? Data().write(to: URL(fileURLWithPath: busy.path + ".stop"))
        check("the busy loop stops when told", await eventually(5) { loop.map { ProcessInspector.kinfo($0.pid)?.start != $0.start } ?? false })
    }

    /// The help — the tooltip `.help` gives — of every element `identifier`
    /// names under `root`, in the accessibility tree `accessibilityTree` builds.
    package static func accessibilityHelps(_ identifier: String, in root: NSView) -> [String] {
        func get(_ object: NSObject, _ key: String) -> Any? { object.responds(to: Selector(key)) ? object.value(forKey: key) : nil }
        var helps: [String] = []
        var walked: Set<ObjectIdentifier> = []
        func walk(_ object: NSObject, depth: Int) {
            guard depth < 80, walked.insert(ObjectIdentifier(object)).inserted else { return }
            if get(object, "accessibilityIdentifier") as? String == identifier, let help = get(object, "accessibilityHelp") as? String {
                helps.append(help)
            }
            var children = (get(object, "accessibilityChildren") as? [Any] ?? []).compactMap { $0 as? NSObject }
            if let view = object as? NSView { children += view.subviews }
            for child in children { walk(child, depth: depth + 1) }
        }
        walk(root, depth: 0)
        return helps
    }

    /// Tab Info reads a Claude tab's session transcript (a prepared one, in
    /// a scratch projects directory) and shows its token use, each reply
    /// counted once.
    private func claudeInfo() async {
        let projects = scratch.appendingPathComponent("claude-projects")
        ClaudeUsageReader.projectsDirectory = projects
        let dir = scratch.appendingPathComponent("proj")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        func reply(_ id: String, _ input: Int, _ output: Int, _ read: Int, _ time: String) -> String {
            #"{"type":"assistant","timestamp":"\#(time)","message":{"id":"\#(id)","model":"claude-opus-4-8","usage":{"input_tokens":\#(input),"output_tokens":\#(output),"cache_read_input_tokens":\#(read),"cache_creation_input_tokens":0}}}"#
                + "\n"
        }
        let transcript =
            reply("msg_a", 1200, 300, 40_000, "2026-09-23T10:00:00.000Z") + reply("msg_a", 1200, 300, 40_000, "2026-09-23T10:00:01.000Z")
            + reply("msg_b", 800, 700, 60_000, "2026-09-23T11:14:00.000Z")
        // The tab may report its cwd resolved (/private/var/…) or not.
        for path in Set([dir.path, dir.resolvingSymlinksInPath().path]) {
            let folder = projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: path))
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? transcript.write(to: folder.appendingPathComponent("session.jsonl"), atomically: true, encoding: .utf8)
        }

        app.newTab(in: dir, agent: .claude, startAgent: false)
        guard let tab = app.store.selected else { return check("a tab", false) }
        await eventually(3) { self.app.store.tabFrames[tab.id] != nil }
        app.showInfo(for: tab)
        guard let model = app.infoModel else { return check("popover", false) }
        check("the session is read", await eventually(6) { model.claude != nil }, model.claudeDirectory ?? "no directory")
        let usage = model.claude
        check("replies counted once", usage?.replies == 2, "\(usage?.replies ?? -1)")
        check("tokens add up", usage.map { [$0.input, $0.output, $0.cacheRead] } == [2000, 1000, 100_000], "\(String(describing: usage))")
        check("model and duration", usage?.model == "claude-opus-4-8" && usage?.lastActivity.map { $0.timeIntervalSince(usage!.started!) } == 74 * 60)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], let popoverWindow = app.infoPopover?.contentViewController?.view.window {
            await pause(0.8)
            app.captureWindow(to: png, window: popoverWindow)
        }
        app.infoPopover?.close()
        await agentSessionInfo()
        await budgetInfo()
    }

    /// Tab Info's session section follows the tab's agent (ACT-G4): a
    /// Codex tab's session read off the end of its rollout in the isolated
    /// run's sessions folder — its totals, an estimate, the quota with its
    /// age —, a Gemini tab's said not read.
    private func agentSessionInfo() async {
        let dir = scratch.appendingPathComponent("codex-proj")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let sessions = AppEnvironment.codexSessionsDirectory.appendingPathComponent("2026/12/05")
        try? FileManager.default.createDirectory(at: sessions, withIntermediateDirectories: true)
        let stamp = Date().addingTimeInterval(-120).formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
        let resets = Int(Date().addingTimeInterval(3600).timeIntervalSince1970)
        let id = "019a0000-0000-4000-8000-0000000000d4"
        for (index, path) in Set([dir.path, dir.resolvingSymlinksInPath().path]).enumerated() {
            let rollout =
                [
                    #"{"timestamp":"\#(stamp)","type":"session_meta","payload":{"id":"\#(id)","cwd":"\#(path)","model":"gpt-5.5"}}"#,
                    #"{"timestamp":"\#(stamp)","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":9000,"cached_input_tokens":6000,"output_tokens":800,"reasoning_output_tokens":300,"total_tokens":9800},"last_token_usage":{"input_tokens":10,"cached_input_tokens":0,"output_tokens":1,"total_tokens":11}},"rate_limits":{"primary":{"used_percent":37.0,"window_minutes":300,"resets_at":\#(resets)},"plan_type":"plus"}}}"#,
                ].joined(separator: "\n") + "\n"
            try? rollout.write(
                to: sessions.appendingPathComponent("rollout-2026-12-05T09-00-0\(index)-\(id).jsonl"), atomically: true, encoding: .utf8)
        }
        app.newTab(in: dir, agent: .codex, startAgent: false)
        guard let codexTab = app.store.selected else { return check("a Codex tab", false) }
        await eventually(3) { self.app.store.tabFrames[codexTab.id] != nil }
        app.showInfo(for: codexTab)
        guard let model = app.infoModel else { return check("Codex popover", false) }
        check("the Codex session is read", await eventually(6) { model.codex != nil }, "\(String(describing: model.sessionAgent))")
        check(
            "its totals, the cached part out of the input",
            model.sessionAgent == .codex && model.codex?.tokens.input == 3000 && model.codex?.tokens.cacheRead == 6000
                && model.codex?.tokens.output == 800, "\(String(describing: model.codex))")
        // What the section says, from the model it draws (the transient
        // popover closes as soon as the run's window isn't key).
        let said = model.codex.map { TabInfoView.codexLines($0) } ?? []
        check(
            "the section says the estimate and the quota's age",
            said.contains { $0.contains("an estimate") } && said.contains { $0.contains("37% used") && $0.contains("ago") },
            said.joined(separator: " | "))
        app.infoPopover?.close()

        app.newTab(in: dir, agent: .gemini, startAgent: false)
        guard let geminiTab = app.store.selected else { return check("a Gemini tab", false) }
        let gemini = TabInfoModel(tab: geminiTab, claudeReader: ClaudeUsageReader())
        gemini.start()
        defer { gemini.stop() }
        check("a Gemini tab's section is about Gemini", await eventually(8) { gemini.sessionAgent == .gemini }, "\(String(describing: gemini.sessionAgent))")
        check(
            "a Gemini tab says its usage isn't read",
            gemini.sessionAgent.map(TabInfoView.unreadSentence)?.contains("Gemini CLI's usage isn't read") == true)
    }

    /// Spend budgets (ERA-N5): a Codex session past the task budget, read
    /// from its rollout in the isolated run's sessions folder, marks its
    /// tab and says so in a notification, once; with no agent running in
    /// the tab nothing is offered to stop, and nothing is ever sent.
    private func budgetInfo() async {
        let dir = scratch.appendingPathComponent("budget-proj")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let sessions = AppEnvironment.codexSessionsDirectory.appendingPathComponent("2026/12/05")
        try? FileManager.default.createDirectory(at: sessions, withIntermediateDirectories: true)
        let stamp = Date().addingTimeInterval(-60).formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
        let id = "019a0000-0000-4000-8000-0000000000e5"
        let rollout =
            [
                #"{"timestamp":"\#(stamp)","type":"session_meta","payload":{"id":"\#(id)","cwd":"\#(dir.path)","model":"gpt-5.5"}}"#,
                #"{"timestamp":"\#(stamp)","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":2000000,"cached_input_tokens":0,"output_tokens":0,"total_tokens":2000000},"last_token_usage":{"input_tokens":2000000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":0,"total_tokens":2000000}}}}"#,
            ].joined(separator: "\n") + "\n"
        try? rollout.write(to: sessions.appendingPathComponent("rollout-2026-12-05T10-00-00-\(id).jsonl"), atomically: true, encoding: .utf8)
        app.newTab(in: dir, agent: .codex, startAgent: false)
        guard let tab = app.store.selected else { return check("a budget tab", false) }
        var asked = 0
        UsageBudgetWatch.askStop = { _, _, _, _ in asked += 1 }
        Settings.shared.set("general.usageTaskBudget", .int(1))
        Settings.shared.set("general.usageBudgetStop", .bool(true))
        defer {
            Settings.shared.set("general.usageTaskBudget", nil)
            Settings.shared.set("general.usageBudgetStop", nil)
            UsageBudgetWatch.askStop = nil
        }
        let posted = AttentionNotifier.usagePosted.count
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in UsageBudgetWatch.shared.check { done.resume() } }
        let breach = UsageBudgetWatch.shared.said.last { if case .task(_, let session, _) = $0.kind { return session == id } else { return false } }
        check(
            "the session past its task budget is said, as an estimate",
            breach.map { $0.title.contains("past your $1.00 a task") && $0.body.contains("estimate") } == true,
            UsageBudgetWatch.shared.said.map(\.title).joined(separator: " | "))
        check(
            "its tab is marked with what it says",
            tab.activity.mark == .failed && tab.activity.note?.contains("past your $1.00 a task") == true, tab.activity.note ?? "no note")
        check("a notification says so", AttentionNotifier.usagePosted.count > posted, "\(AttentionNotifier.usagePosted.suffix(2))")
        // Read again: said once.
        let before = UsageBudgetWatch.shared.said.count
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in UsageBudgetWatch.shared.check { done.resume() } }
        check("said once", UsageBudgetWatch.shared.said.count == before)
        await pause(1)
        check("no agent running: nothing is offered to stop", asked == 0)
    }

    /// Tab Info measures a checkout's disk use, biggest entries first — and
    /// doesn't walk a directory that isn't a checkout.
    private func diskInfo() async {
        await waitForPrompt()
        guard let home = app.store.selected else { return check("a tab", false) }
        await eventually(3) { self.app.store.tabFrames[home.id] != nil }
        app.showInfo(for: home)
        // Only once it knows where the tab is does "not measured" mean anything.
        await eventually(8) { self.app.infoModel?.location != nil }
        await pause(0.5)
        check("a tab outside a checkout isn't measured", app.infoModel?.disk == nil && app.infoModel?.measuringDisk == false)
        app.infoPopover?.close()

        let repo = scratch.appendingPathComponent("sized")
        for sub in ["node_modules/pkg", "node_modules/linked", "src", "store"] {
            try? FileManager.default.createDirectory(at: repo.appendingPathComponent(sub), withIntermediateDirectories: true)
        }
        try? Data(count: 900_000).write(to: repo.appendingPathComponent("node_modules/pkg/index.js"))
        try? Data(count: 30_000).write(to: repo.appendingPathComponent("src/app.ts"))
        try? Data("{}".utf8).write(to: repo.appendingPathComponent("package.json"))
        try? Data("node_modules\n".utf8).write(to: repo.appendingPathComponent(".gitignore"))
        // A file of 1.5 MB with two names, one in the store and one in
        // node_modules (pnpm's way): counted once.
        var blob = Data(count: 1_500_000)
        blob.withUnsafeMutableBytes { arc4random_buf($0.baseAddress!, 1_500_000) }
        try? blob.write(to: repo.appendingPathComponent("store/blob.bin"))
        link(repo.appendingPathComponent("store/blob.bin").path, repo.appendingPathComponent("node_modules/linked/blob.bin").path)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        // The store left untracked: committed, git's own copy of the blob
        // would be a third 1.5 MB in .git.
        try? await git(["add", "package.json", ".gitignore", "src"], in: repo)
        try? await git(["-c", "user.email=e2e@example.com", "-c", "user.name=e2e", "commit", "-q", "-m", "init"], in: repo)
        DiskSpaceGuard.shared.override = DiskSpace(free: 40_000_000_000, total: 994_000_000_000)
        app.newTab(in: repo)
        guard let tab = app.store.selected else { return }
        await eventually(3) { self.app.store.tabFrames[tab.id] != nil }
        app.showInfo(for: tab)
        guard let model = app.infoModel else { return check("popover", false) }
        check(
            "the checkout is measured", await eventually(8) { model.disk != nil },
            "checkout \(model.location?.checkout?.path ?? "none"), walks \(DiskCensus.shared.walks), read \(DiskCensus.shared.readings.keys.sorted()), walking \(DiskCensus.shared.progress.keys.sorted())"
        )
        check("biggest first", model.disk?.largest.first?.name == "node_modules", model.disk?.largest.map(\.name).joined(separator: ",") ?? "nil")
        check("the total covers it", (model.disk?.total ?? 0) >= 930_000)
        check(
            "a hard-linked file is counted once", (model.disk?.total ?? 0) < 900_000 + 30_000 + 2 * 1_500_000,
            "\(model.disk?.total ?? 0) bytes")
        check("by class", await eventually(5) { model.diskClasses != nil }, "no classes")
        let rows = model.diskClasses?.rows ?? []
        check(
            "node_modules is Dependencies",
            rows.contains { $0.diskClass == .dependencies && $0.folders.first == "node_modules" }, rows.map { "\($0.title) \($0.folders)" }.joined(separator: "; "))
        check("the checkout's own is Source and git", rows.contains { $0.title == "Source and git" })
        check(
            "the volume's line", await eventually(3) { model.diskVolume != nil } && DiskText.volume(model.diskVolume, name: nil) == "40 GB available of 994 GB",
            DiskText.volume(model.diskVolume, name: nil) ?? "none")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], let popoverWindow = app.infoPopover?.contentViewController?.view.window {
            await pause(0.8)
            app.captureWindow(to: png, window: popoverWindow)
        }
        // Show in Disk: the Disk page's Folders at the checkout, the tree
        // Tab Info's census read shown — not walked again.
        app.infoPopover?.close()
        let walks = DiskCensus.shared.walks
        app.showInDisk(.folder(model.disk?.root.path ?? repo.path))
        let disk = app.diskPage
        check("Show in Disk opens Folders", disk.section == .folders && app.store.showingOverlay == .disk)
        check(
            "at the tab's checkout", await eventually(5) { disk.scanned?.root.path == DiskCensus.standard(model.disk?.root.path ?? "") },
            disk.root ?? "no root")
        check("from the same census reading", DiskCensus.shared.walks == walks, "\(DiskCensus.shared.walks - walks) more walks")
        let classed = disk.rows(filter: "").compactMap { row -> DiskItemRow? in
            if case .item(let item) = row { return item }
            return nil
        }
        check(
            "its rows carry their class", classed.contains { $0.name == "node_modules" && $0.classText == "Dependencies" },
            classed.map { "\($0.name)=\($0.classText ?? "-")" }.joined(separator: " "))
        app.togglePage(.disk)
        DiskSpaceGuard.shared.override = nil
    }

    /// The sidebar and diff follow the tab's agent into a worktree (as
    /// Claude Code's EnterWorktree does: it chdirs its process), can be
    /// attached to another checkout by hand, and detach back.
    private func follow() async {
        let repo = scratch.appendingPathComponent("mono")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["commit", "-q", "--allow-empty", "-m", "init"], in: repo)
        let worktree = repo.appendingPathComponent(".worktrees/feat")
        try? await git(["worktree", "add", "-q", "-b", "feat", worktree.path], in: repo)
        try? "work in progress\n".write(to: worktree.appendingPathComponent("agent-change.txt"), atomically: true, encoding: .utf8)

        // A stand-in "claude": sleep run with argv[0] = claude (as the real
        // CLI appears), from a script that cds into the worktree first — the
        // shell itself stays in main. (A copy of /bin/sleep won't do: macOS
        // launch constraints kill relocated system binaries.)
        let script = scratch.appendingPathComponent("agent.sh")
        try? "cd '\(worktree.path)' && exec -a claude sleep 60\n".write(to: script, atomically: true, encoding: .utf8)

        app.newTab(in: repo)
        guard let tab = app.store.selected else { return check("a tab", false) }
        let main = repo.resolvingSymlinksInPath()
        let feat = worktree.resolvingSymlinksInPath()
        check("starts on the shell's checkout", await eventually { self.app.diff.root?.resolvingSymlinksInPath() == main })
        let followed = await run("bash \(script.path) &", timeout: 10) { self.app.diff.root?.resolvingSymlinksInPath() == feat }
        let seen = ProcessInspector().tree(root: SurfaceProcesses.shared.loginPID(of: tab.terminal), tag: tab.terminal.processTag)
            .flatMap(\.flattened).map { "\($0.name)@\($0.workingDirectory ?? "?")" }.joined(separator: " ")
        check("follows the agent into its worktree", followed, "diff \(app.diff.root?.path ?? "nil"); agentDirectory \(tab.agentDirectory ?? "nil"); tab \(seen)")
        check("and says so", app.diff.showing == .agent(.claude))
        check("the tree follows too", app.tree.root?.resolvingSymlinksInPath() == feat)
        check("the agent's change is in the diff", await eventually { self.app.diff.files.contains { $0.path == "agent-change.txt" } })
        check("the worktree list marks it", app.worktrees.showing?.reason == .agent(.claude))
        // The agent commits: git writes only under main's .git (the worktree's
        // index, HEAD, its branch), nothing in the worktree itself.
        await pause(1)
        try? await git(["add", "agent-change.txt"], in: worktree)
        try? await git(["commit", "-q", "-m", "agent commit"], in: worktree)
        check("a commit in the agent's worktree clears the pane", await eventually(5) { self.app.diff.files.isEmpty }, "\(app.diff.files.map(\.path))")

        guard let mainWorktree = app.worktrees.worktrees.first(where: \.isMain) else { return check("main worktree listed", false) }
        app.attach(mainWorktree)
        check("attaching pins it", await eventually(2) { self.app.diff.root?.resolvingSymlinksInPath() == main && self.app.diff.showing == .attached })
        await pause(2.5)
        check("and holds while the agent keeps working elsewhere", app.diff.showing == .attached)
        app.detach()
        check("detaching follows the agent again", await eventually(2) { self.app.diff.root?.resolvingSymlinksInPath() == feat })

        // The agent leaves (EnterWorktree's exit chdirs back; here it just ends).
        tab.terminal.insertText("kill %1")
        tab.terminal.pressReturn()
        check("when the agent is gone, back to the shell's checkout", await eventually(10) { self.app.diff.root?.resolvingSymlinksInPath() == main })

        // Off screen no light tick reads the tab (docs/design/activity/
        // analysis.md, 7.9), and agents ask exactly then (7.1): an agent's
        // MCP call reads its agent's folder again first and waits for it, so
        // the worktree it moved into is its tools' scope at its first ask.
        app.lightTickVisibility = false
        app.updateLightTick()
        let login = SurfaceProcesses.shared.loginPID(of: tab.terminal) ?? 0
        func agentRuns() -> Bool { TerraformProcesses.descendants(of: login).contains { TerraformProcesses.name(of: $0) == "sleep" } }
        let started = await run("bash \(script.path) &", timeout: 10) { agentRuns() }
        let tag = tab.terminal.processTag
        let asked = await TerraformMCP.paneCheckout?(tag)
        check(
            "off screen, an agent's tf_ call is scoped to the worktree it moved to, at its first ask",
            started && asked?.resolvingSymlinksInPath() == feat, asked?.lastPathComponent ?? "none")
        await KubeMCP.paneFollow?(tag)
        check("and its k8s_ calls", KubeMCP.paneCheckout?(tag)?.resolvingSymlinksInPath() == feat)
        check("its tab follows it there", await eventually(2) { self.app.diff.root?.resolvingSymlinksInPath() == feat })
        tab.terminal.insertText("kill %1")
        tab.terminal.pressReturn()
        app.lightTickVisibility = nil
        app.updateLightTick()
        check("on screen again, back to the shell's checkout", await eventually(10) { self.app.diff.root?.resolvingSymlinksInPath() == main })
        check(
            "session keeps an attachment",
            {
                self.app.attach(mainWorktree)
                return self.app.sessionState.tabs.last?.attachedCheckout == mainWorktree.path.path
            }())
    }

    package func key(_ code: Int, _ characters: String, modifiers: NSEvent.ModifierFlags = [], ignoringModifiers: String? = nil) {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: modifiers, timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: characters,
            charactersIgnoringModifiers: ignoringModifiers ?? characters, isARepeat: false, keyCode: UInt16(code))!
        window.sendEvent(event)
    }

    /// The keyboard is in the overlay's own field — not just any text view
    /// (the editor is one too).
    private var spotlightHasKeyboard: Bool {
        guard let editor = window.firstResponder as? NSTextView, let field = editor.delegate as? NSTextField,
            let overlay = app.spotlightView
        else { return false }
        return field.isDescendant(of: overlay)
    }

    /// ⌘F: one search over the terminal, file names and file contents.
    private func spotlightScenario() async {
        let repo = scratch.appendingPathComponent("searchrepo")
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("src"), withIntermediateDirectories: true)
        try? "let a = 1\n\nlet needleword = 3\n".write(to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try? "meeting notes\n".write(to: repo.appendingPathComponent("notes.md"), atomically: true, encoding: .utf8)
        // More lines than All (3 a file) or Files (10) keep: EDIT-U5's.
        try? (1...12).map { "cutword \($0)\n" }.joined().write(to: repo.appendingPathComponent("src/many.txt"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        app.newTab(in: repo)
        guard let tab = app.store.selected else { return check("a tab", false) }
        await runAndExpect("echo needleword-in-the-shell > \(out("shell").path); echo needleword-in-the-shell", file: out("shell"), content: "needleword-in-the-shell", "output in the terminal")
        await eventually { self.app.diff.root != nil }

        // ⌘F with the terminal focused arrives as Ghostty's start_search.
        tab.terminal.perform(binding: "start_search")
        check("⌘F opens the overlay", await eventually(2) { self.app.spotlightView?.isHidden == false })
        check("with the keyboard in its field", await eventually(2) { self.spotlightHasKeyboard })
        type("needleword")
        let found = await eventually(5) {
            self.app.spotlight.rows.contains {
                if case .content(let m) = $0 { return m.path == "src/main.swift" }; return false
            }
                && (tab.terminal.search.total ?? 0) >= 1
        }
        check("finds it in the terminal and in a file", found, app.spotlight.rows.map(\.id).joined(separator: " | ") + " total \(tab.terminal.search.total ?? -1)")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.5)
            app.captureWindow(to: png)
        }
        // The tabs: ⇥ in the field steps from All to Files, which shows files only.
        check("it opens on All", app.spotlight.scope == .all)
        NSApp.sendEvent(
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: "\t", charactersIgnoringModifiers: "\t", isARepeat: false,
                keyCode: 48)!)
        check(
            "⇥: Files, and only files",
            await eventually(2) {
                self.app.spotlight.scope == .files && !self.app.spotlight.rows.isEmpty
                    && self.app.spotlight.rows.allSatisfy { if case .file = $0 { true } else if case .content = $0 { true } else { false } }
            }, "\(app.spotlight.scope) \(app.spotlight.rows.map(\.id))")
        app.spotlight.scope = .all
        if let i = app.spotlight.rows.firstIndex(where: {
            if case .content = $0 { return true }; return false
        }) {
            app.spotlight.selectedIndex = i
        }
        pressReturn()
        check(
            "Return on a line opens it in the editor, at that line",
            await eventually(3) {
                self.app.editor?.document.url?.lastPathComponent == "main.swift" && self.app.editor?.selectedLine == 3
            }, "\(app.editor?.document.url?.lastPathComponent ?? "nil") line \(app.editor?.selectedLine ?? -1)")
        check("and the overlay closes", app.spotlightView?.isHidden == true)
        check("ending the terminal search", tab.terminal.search.isActive == false)

        app.showSpotlight(for: tab.terminal, needle: nil)
        check("reopened after the editor had focus, the field takes the keyboard", await eventually(2) { self.spotlightHasKeyboard })
        type("notes")
        check("file names match", await eventually(5) { self.app.spotlight.rows.contains(.file("notes.md")) })
        if let i = app.spotlight.rows.firstIndex(of: .file("notes.md")) { app.spotlight.selectedIndex = i }
        pressReturn()
        check("Return on a file opens it", await eventually(3) { self.app.editor?.document.url?.lastPathComponent == "notes.md" })
        await spotlightFileKeysChecks(from: tab)
        await searchFromTheEditorChecks()
        await cutShortChecks(from: tab)
        await whyNothingShowsChecks(from: tab, repo: repo)
        await searchSwitchesChecks(from: tab, repo: repo)

        app.showSpotlight(for: tab.terminal, needle: "needleword")
        check("a needle can come in", app.spotlight.query == "needleword")
        await eventually(3) { (tab.terminal.search.total ?? 0) >= 1 }
        app.spotlight.selectedIndex = 0
        pressReturn()
        check(
            "the terminal row keeps the search, with the compact bar",
            await eventually(2) {
                self.app.spotlightView?.isHidden == true && tab.terminal.search.barVisible && self.app.searchBar?.isHidden == false
            })
        // Esc in the bar, with text in it, gives the terminal the keyboard and
        // keeps the highlights (as in Ghostty); Esc there then closes the bar.
        // Seen by hand: the keyboard bounced back into the bar, so Esc never
        // closed it. Through the app's event path, as a key press arrives.
        func escape() {
            NSApp.sendEvent(
                NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
                    isARepeat: false, keyCode: 53)!)
        }
        check(
            "a search starting gives the bar's field the keyboard",
            await eventually(2) {
                guard let bar = self.app.searchBar, let field = (self.window.firstResponder as? NSTextView)?.delegate as? NSView else { return false }
                return field.isDescendant(of: bar)
            })
        escape()
        await pause(0.5)
        check(
            "Esc in the bar gives the terminal the keyboard, and it stays there", window.firstResponder === tab.terminal && tab.terminal.search.barVisible,
            "keyboard: \(window.firstResponder.map { String(describing: Swift.type(of: $0)) } ?? "nil")")
        escape()
        check("Esc again, in the terminal, closes the bar", await eventually(2) { self.app.searchBar?.isHidden == true && !tab.terminal.search.isActive })

        app.showSpotlight(for: tab.terminal, needle: nil)
        await eventually(2) { self.spotlightHasKeyboard }
        key(53, "\u{1b}")
        check("Escape closes the overlay", await eventually(2) { self.app.spotlightView?.isHidden == true })
        await searchAllTabsChecks(from: tab)
    }

    /// EDIT-G12: on a line's row ⌥↩ types its path and line into the
    /// terminal, Return left to you; on a file's row ⌘↩ opens it in the app
    /// picked — an isolated run's stand-in, which only records.
    private func spotlightFileKeysChecks(from tab: Tab) async {
        app.showSpotlight(for: tab.terminal, needle: "needleword")
        let isLine: (SpotlightModel.Row) -> Bool = {
            if case .content(let m) = $0 { return m.path == "src/main.swift" }; return false
        }
        guard await eventually(5, { self.app.spotlight.rows.contains(where: isLine) }), let line = app.spotlight.rows.firstIndex(where: isLine) else {
            return check("⌘F finds the line", false, app.spotlight.rows.map(\.id).joined(separator: " | "))
        }
        app.spotlight.selectedIndex = line
        await eventually(2) { self.spotlightHasKeyboard }
        key(36, "\r", modifiers: .option)
        check("⌥↩ closes the overlay", await eventually(2) { self.app.spotlightView?.isHidden == true })
        check(
            "and types the line's path and line into the terminal",
            await eventually(5) { (tab.terminal.visibleText ?? "").contains("src/main.swift:3") }, String((tab.terminal.visibleText ?? "").suffix(80)).debugDescription)
        tab.terminal.pressControlC()

        guard let apps = app.opener.apps as? IsolatedApps else { return check("an isolated run has stand-in apps", false) }
        let installed = apps.installed
        let remembered = AppEnvironment.defaults.string(forKey: OpenWith.rememberedKey)
        let viewer = ExternalApp(bundleID: "e2e.overterm.spotlight", name: "Viewer", url: scratch.appendingPathComponent("SpotlightViewer.app"))
        apps.installed = installed + [viewer]
        AppEnvironment.defaults.set(viewer.bundleID, forKey: OpenWith.rememberedKey)
        defer {
            apps.installed = installed
            AppEnvironment.defaults.set(remembered, forKey: OpenWith.rememberedKey)
        }
        app.showSpotlight(for: tab.terminal, needle: "notes")
        guard await eventually(5, { self.app.spotlight.rows.contains(.file("notes.md")) }), let file = app.spotlight.rows.firstIndex(of: .file("notes.md")) else {
            return check("⌘F finds the file", false, app.spotlight.rows.map(\.id).joined(separator: " | "))
        }
        app.spotlight.selectedIndex = file
        let typing = await eventually(2) { self.spotlightHasKeyboard }
        let before = apps.opened.count
        // ⌘↩ is a key equivalent: offered to the window's views as AppKit
        // offers one. Not through NSApp.sendEvent: that goes to the key
        // window, and an E2E run's window is never made key — another app in
        // front got the press, and nothing opened.
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false,
            keyCode: 36)!
        let handled = window.performKeyEquivalent(with: event)
        check(
            "⌘↩ opens the file in the app picked",
            await eventually(3) { apps.opened.count == before + 1 }
                && apps.opened.last?.bundleID == viewer.bundleID && apps.opened.last?.file.lastPathComponent == "notes.md",
            "\(apps.opened) handled \(handled), the field typing \(typing), first responder \(String(describing: window.firstResponder))")
        check("and closes the overlay", app.spotlightView?.isHidden == true)
    }

    /// EDIT-U4: Search Terminal & Files has a key of its own in the menu,
    /// so it opens from the editor (whose ⌘F is its find bar), with the
    /// editor's selection as the query. The item is chosen as the menu
    /// does, from the editor's keyboard.
    private func searchFromTheEditorChecks() async {
        guard let editor = app.editor, let textView = editor.textView else { return check("an editor", false) }
        guard let item = menuItem("search.files") else { return check("Edit ▸ Search Terminal & Files…", false) }
        check(
            "Search Terminal & Files… carries ⌥⌘F", item.keyEquivalent == "f" && item.keyEquivalentModifierMask == [.option, .command],
            "\(item.keyEquivalent) \(item.keyEquivalentModifierMask.rawValue)")
        window.makeFirstResponder(textView)
        let word = (textView.string as NSString).range(of: "meeting")
        guard word.location != NSNotFound else { return check("the note says meeting", false, textView.string) }
        textView.setSelectedRange(word)
        check("the editor has the keyboard", await eventually(2) { editor.hasKeyboard })
        perform(item)
        check("from the editor it opens the overlay", await eventually(2) { self.app.spotlightView?.isHidden == false })
        check("with the editor's selection as the query", app.spotlight.query == "meeting", app.spotlight.query)
        check("and the keyboard in its field", await eventually(2) { self.spotlightHasKeyboard })
        app.hideSpotlight(keepTerminalSearch: false)
    }

    /// EDIT-U5: a search cut at a limit says so — the chip "N+", All's
    /// more row, and the Files tab, which reads wider, ends with the refine
    /// row. src/many.txt has 12 lines of it.
    private func cutShortChecks(from tab: Tab) async {
        app.showSpotlight(for: tab.terminal, needle: "cutword")
        check(
            "All keeps 3 lines a file, and its Files chip says there are more",
            await eventually(5) { self.app.spotlight.countLabel(of: .files) == "3+" },
            "\(app.spotlight.countLabel(of: .files) ?? "nil") \(app.spotlight.rows.map(\.id))")
        check("All's more row says so too", app.spotlight.rows.contains(.more(.files, count: 3, cut: true)), "\(app.spotlight.rows.map(\.id))")
        app.spotlight.scope = .files
        check(
            "the Files tab reads wider, and ends with the refine row",
            await eventually(5) { self.app.spotlight.countLabel(of: .files) == "10+" && self.app.spotlight.rows.last == .refine(.files) },
            "\(app.spotlight.countLabel(of: .files) ?? "nil") \(app.spotlight.rows.map(\.id))")
        app.spotlight.scope = .all
        app.hideSpotlight(keepTerminalSearch: false)
    }

    /// EDIT-U6: Files with nothing to show says why, in one line under the
    /// chips — looking, nothing matched, or a folder git can't list.
    /// Asked of the model, as the Notes scenario does.
    private func whyNothingShowsChecks(from tab: Tab, repo: URL) async {
        let plain = scratch.appendingPathComponent("plainfolder")
        try? FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        try? "plainword\n".write(to: plain.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        app.spotlight.scope = .files
        app.spotlight.open(root: repo, terminal: tab.terminal, needle: "zqxjvk-nowhere")
        check("Files says it is searching while it looks", app.spotlight.status == "Searching…", app.spotlight.status ?? "nil")
        check(
            "then that nothing matches", await eventually(5) { self.app.spotlight.status == "No files or lines match" },
            "\(app.spotlight.status ?? "nil") \(app.spotlight.rows.map(\.id))")
        app.spotlight.open(root: plain, terminal: tab.terminal, needle: "plainword")
        check(
            "a folder git can't list says so", await eventually(5) { self.app.spotlight.status == "Not a git checkout" },
            "\(app.spotlight.status ?? "nil") \(app.spotlight.rows.map(\.id))")
        app.spotlight.scope = .all
        check("All has no such line: the terminal row is always there", app.spotlight.status == nil, app.spotlight.status ?? "nil")
        app.spotlight.close(keepTerminalSearch: false)
    }

    /// EDIT-G5: the content search's switches — Match Case, Whole Word,
    /// Regular Expression — and a regular expression git can't read said
    /// under the chips. Asked of the model, as the line above is.
    private func searchSwitchesChecks(from tab: Tab, repo: URL) async {
        func lines() -> [ContentMatch] {
            app.spotlight.rows.compactMap {
                if case .content(let m) = $0 { return m }; return nil
            }
        }
        app.spotlight.scope = .files
        app.spotlight.options = .init()
        app.spotlight.open(root: repo, terminal: tab.terminal, needle: "NEEDLEWORD")
        check("without Match Case the line is found", await eventually(5) { lines().contains { $0.path == "src/main.swift" } }, "\(app.spotlight.rows.map(\.id))")
        app.spotlight.options.matchCase = true
        check(
            "with Match Case it isn't", await eventually(5) { self.app.spotlight.status == "No files or lines match" },
            "\(app.spotlight.status ?? "nil") \(app.spotlight.rows.map(\.id))")
        app.spotlight.options = .init(regex: true)
        app.spotlight.query = "let needle.ord ="
        check("a regular expression finds the line", await eventually(5) { lines().contains { $0.path == "src/main.swift" && $0.line == 3 } }, "\(app.spotlight.rows.map(\.id))")
        app.spotlight.query = "needle(word"
        check(
            "one git can't read says so", await eventually(5) { self.app.spotlight.status?.hasPrefix("Not a regular expression git can read") == true },
            app.spotlight.status ?? "nil")
        app.spotlight.options = .init(wholeWord: true)
        app.spotlight.query = "needle"
        check(
            "Whole Word leaves out a word that only starts so", await eventually(5) { self.app.spotlight.status == "No files or lines match" },
            "\(app.spotlight.status ?? "nil") \(app.spotlight.rows.map(\.id))")
        app.spotlight.options = .init()
        app.spotlight.scope = .all
        app.spotlight.close(keepTerminalSearch: false)
    }

    /// ⌘F's Tabs (TERM-N4): another tab's split pane printed it — its row
    /// says which, ↩ selects that tab, focuses that pane and starts the
    /// search there with its bar.
    private func searchAllTabsChecks(from tab: Tab) async {
        app.newTab(from: nil)
        guard let other = app.store.selected, other !== tab else { return check("another tab", false) }
        _ = await eventually(10) { other.terminal.shellReported }
        app.splitRight(nil)
        guard other.terminals.count == 2 else { return check("split in two", false) }
        let printer = other.terminals[1]
        _ = await eventually(10) { printer.shellReported }
        printer.insertText("echo tabs-needle-$((6*7)) failed here")
        printer.pressReturn()
        check("the other tab's second pane prints it", await eventually(8) { (printer.scrollbackText ?? "").contains("tabs-needle-42 failed") })
        other.focus(other.terminals[0])
        app.store.select(tab)

        app.showSpotlight(for: tab.terminal, needle: "tabs-needle-42")
        let found = await eventually(5) {
            self.app.spotlight.rows.contains {
                if case .pane(let m) = $0 { return m.tabID == other.id && m.paneIndex == 1 }; return false
            }
        }
        check("All lists the pane that printed it", found, app.spotlight.rows.map(\.id).joined(separator: " | "))
        let row = app.spotlight.rows.first {
            if case .pane = $0 { return true }; return false
        }
        if case .pane(let match) = row {
            check("named by its tab and pane, with the line", match.title.hasSuffix("pane 2 of 2") && match.context?.contains("tabs-needle-42 failed here") == true, "\(match)")
        }
        check(
            "the searched tab's own pane isn't one of them",
            !app.spotlight.rows.contains {
                if case .pane(let m) = $0 { return m.tabID == tab.id }; return false
            })
        app.spotlight.scope = .tabs
        check("Tabs shows them alone", app.spotlight.rows.allSatisfy { if case .pane = $0 { true } else { false } } && app.spotlight.count(of: .tabs) == 1)
        app.spotlight.selectedIndex = 0
        pressReturn()
        check("↩ selects that tab", await eventually(3) { self.app.store.selectedID == other.id && self.app.spotlightView?.isHidden == true })
        check("focuses that pane", await eventually(2) { other.terminal === printer })
        check("and searches there, with the bar", await eventually(3) { printer.search.barVisible && (printer.search.total ?? 0) >= 1 }, "total \(printer.search.total ?? -1)")
        check("the first tab's search ended", !tab.terminal.search.isActive)
        printer.search.end()
        app.spotlight.scope = .all
        app.closeTabsWithoutAsking([other])
        app.store.select(tab)
    }

    /// ⌘-click on a `path:line` the shell printed opens it in the editor.
    private func linkScenario() async {
        let repo = scratch.appendingPathComponent("linkrepo")
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("src"), withIntermediateDirectories: true)
        try? "one\ntwo\nthree\nfour\n".write(to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        app.newTab(in: repo)
        guard let terminal = app.store.selected?.terminal else { return check("a tab", false) }
        // Every row starts with the path, so a click a few cells in hits it
        // whatever the padding and the row. A script keeps the typed command
        // short, and prints more rows than any screen's window holds (60
        // left a tall one's last rows empty).
        let script = scratch.appendingPathComponent("paths.sh")
        try? "clear\nfor i in $(seq 200); do echo src/main.swift:3; done\necho ok > \(out("printed").path)\n"
            .write(to: script, atomically: true, encoding: .utf8)
        await runAndExpect("sh \(script.path)", file: out("printed"), content: "ok", "the shell prints a path:line")
        guard let surface = terminal.surface else { return check("a surface", false) }
        let size = ghostty_surface_size(surface)
        // The file is written before libghostty's IO thread has necessarily
        // drawn the output: click only once the paths fill the screen.
        let drawn = await eventually(5) {
            (terminal.visibleText ?? "").split(separator: "\n").filter { $0.hasPrefix("src/main.swift:3") }.count
                >= Int(size.rows) - 3
        }
        check("the paths are on screen", drawn, terminal.visibleText ?? "nil")
        let scale = window.backingScaleFactor
        let inView = NSPoint(x: CGFloat(size.cell_width_px) / scale * 5, y: terminal.bounds.midY)
        let point = terminal.convert(inView, to: nil)
        func mouse(_ type: NSEvent.EventType) -> NSEvent {
            NSEvent.mouseEvent(
                with: type, location: point, modifierFlags: .command, timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        }
        terminal.mouseMoved(with: mouse(.mouseMoved))
        await pause(0.2)
        if ProcessInfo.processInfo.environment["OVERTERM_E2E_BACKGROUND"] == "1" {
            // Behind another app on purpose: through the window, a click on
            // a window that isn't key only asks to activate it. The
            // window's routing checked as a press asks it, then the click
            // given to the terminal itself.
            let hit = window.contentView?.superview?.hitTest(point)
            check(
                "the window gives a press there to the terminal", hit.map { $0 === terminal || $0.isDescendant(of: terminal) } == true,
                hit.map { "\(Swift.type(of: $0))" } ?? "nothing")
            terminal.mouseDown(with: mouse(.leftMouseDown))
            terminal.mouseUp(with: mouse(.leftMouseUp))
        } else {
            // Through the window, as a person's ⌘-click goes: its hit-testing
            // and routing are part of what is checked.
            if !window.isKeyWindow { window.makeKeyAndOrderFront(nil) }
            window.sendEvent(mouse(.leftMouseDown))
            window.sendEvent(mouse(.leftMouseUp))
        }
        check(
            "⌘-click opens the file in the editor, at that line",
            await eventually(3) {
                self.app.editor?.document.url?.lastPathComponent == "main.swift" && self.app.editor?.selectedLine == 3
            }, "\(app.editor?.document.url?.path ?? "nothing") line \(app.editor?.selectedLine ?? -1)")

        // Hovering reports the link. libghostty pushes the URL and no
        // rectangle, so the pane header is the only place it can be said.
        var nudge = false
        check(
            "hovering a link reports it",
            await eventually(10) {
                // The action comes when the hovered *cell* changes, so the
                // pointer has to actually move — polling one point reports
                // nothing after the first time.
                nudge.toggle()
                let at = NSPoint(x: point.x + (nudge ? CGFloat(size.cell_width_px) / scale : 0), y: point.y)
                terminal.mouseMoved(
                    with: NSEvent.mouseEvent(
                        with: .mouseMoved, location: at, modifierFlags: .command,
                        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: self.window.windowNumber,
                        context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!)
                return self.app.blocks(of: terminal).hoveredLink?.contains("main.swift") == true
            }, app.blocks(of: terminal).hoveredLink ?? "none")
    }

    private func cleanupScenario() async {
        let remote = scratch.appendingPathComponent("origin.git")
        let repo = scratch.appendingPathComponent("cleanrepo")
        for dir in [remote, repo] { try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true) }
        try? await git(["init", "-q", "--bare", "-b", "main"], in: remote)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["commit", "-q", "--allow-empty", "-m", "init"], in: repo)
        try? await git(["remote", "add", "origin", remote.path], in: repo)
        try? await git(["push", "-q", "-u", "origin", "main"], in: repo)
        try? await git(["remote", "set-head", "origin", "main"], in: repo)
        func worktree(_ branch: String, push: Bool = true) async -> URL {
            let path = scratch.appendingPathComponent("wt-\(branch)")
            try? await git(["worktree", "add", "-q", "-b", branch, path.path], in: repo)
            try? await git(["commit", "-q", "--allow-empty", "-m", branch], in: path)
            if push { try? await git(["push", "-q", "-u", "origin", branch], in: path) }
            return path
        }
        // Merged by a merge commit; merged, pushed, then deleted on the remote;
        // gone as after a squash but committed on and never pushed (stays);
        // merged but dirty; merged with a tab in it; still open.
        let merged = await worktree("merged")
        try? await git(["merge", "-q", "--no-ff", "-m", "Merge merged", "merged"], in: repo)
        let squashed = await worktree("goneMerged")
        try? await git(["merge", "-q", "--no-ff", "-m", "Merge goneMerged", "goneMerged"], in: repo)
        try? await git(["push", "-q", "origin", "--delete", "goneMerged"], in: repo)
        let continued = await worktree("continued")
        try? await git(["push", "-q", "origin", "--delete", "continued"], in: repo)
        try? await git(["commit", "-q", "--allow-empty", "-m", "more work, never pushed"], in: continued)
        let dirty = await worktree("dirty")
        try? await git(["merge", "-q", "--no-ff", "-m", "Merge dirty", "dirty"], in: repo)
        try? "wip\n".write(to: dirty.appendingPathComponent("wip.txt"), atomically: true, encoding: .utf8)
        let busy = await worktree("busy")
        try? await git(["merge", "-q", "--no-ff", "-m", "Merge busy", "busy"], in: repo)
        let open = await worktree("open")
        // ACT-G2: merged, and a process of the run's own runs in it —
        // reparented, in a session of its own, no terminal.
        let running = await worktree("running")
        try? await git(["merge", "-q", "--no-ff", "-m", "Merge running", "running"], in: repo)
        try? await git(["push", "-q", "origin", "main"], in: repo)

        app.newTab(in: busy)
        await eventually { self.app.store.selected?.workingDirectory != nil }
        app.newTab(in: repo)
        await eventually { self.app.worktrees.main != nil }
        let script = out("cleanup-held.py")
        let pidFile = out("cleanup-held.pid")
        try? """
        import os, sys, time
        os.chdir(sys.argv[1])
        if os.fork() == 0:
            os.setsid()
            if os.fork() == 0:
                fd = os.open("/dev/null", os.O_RDWR)
                for n in (0, 1, 2): os.dup2(fd, n)
                open(sys.argv[2], "w").write(str(os.getpid()))
                os.execv("/bin/sleep", ["sleep", "173"])
            os._exit(0)
        """.write(to: script, atomically: true, encoding: .utf8)
        _ = await waitForPrompt()
        await runAndExpect("python3 \(script.path) \(running.path) \(pidFile.path)", file: pidFile, content: nil, "a process held in a merged worktree")
        let held = contents(pidFile).flatMap { pid_t($0) }.flatMap { LiveActivityKernel().process($0)?.identity }
        if let held { ActivitySignalGate.shared.register(held) }
        defer {
            if let held {
                ActivitySignalGate.shared.unregister(held)
                _ = Self.stop([held])
            }
        }
        await app.worktrees.refresh(fetch: true)
        check(
            "the merged ones are marked — not the open one, nor one with unpushed commits",
            Set(app.worktrees.merged.keys) == ["merged", "goneMerged", "dirty", "busy", "running"],
            app.worktrees.merged.keys.sorted().joined(separator: ","))
        check(
            "and say why", app.worktrees.merged["goneMerged"] == .upstreamGone && app.worktrees.merged["merged"] == .mergedInto("origin/main"))

        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            AppEnvironment.defaults.set(SidebarPanel.git.rawValue, forKey: SidebarModel.panelKey)
            await pause(0.8)
            app.captureWindow(to: png)
        }
        app.cleanUpMergedWorktrees(nil)
        check("Clean Up asks first", await eventually(10) { self.window.attachedSheet != nil })
        let text = sheetTexts().joined(separator: " | ")
        check("listing the two it will remove", text.contains("Remove 2 merged worktrees?"), text)
        check("and why the others stay", text.contains("dirty — uncommitted changes") && text.contains("busy — open in a tab"), text)
        check("not the unmerged one", !text.contains("• open"), text)
        check(
            "one kept for what runs in it lists its processes",
            held != nil && text.contains("• running — 1 process runs in it:") && text.contains("sleep (pid \(held?.pid ?? 0))"), text)
        var stopBox: NSButton?
        func walk(_ view: NSView) {
            if let button = view as? NSButton, button.accessibilityIdentifier() == "cleanup.stopKept" { stopBox = button }
            view.subviews.forEach(walk)
        }
        if let root = window.attachedSheet?.contentView { walk(root) }
        check(
            "and offers to stop them and remove it, unticked",
            stopBox?.title == "Also stop its process and remove “running”…" && stopBox?.state == .off, stopBox?.title ?? "no box")
        stopBox?.state = .on
        clickSheetButton("Remove")
        let stopAsked = await eventually(10) { self.sheetTexts().contains { $0.hasPrefix("Stop 1 process and remove “running”?") } }
        check("stopping is asked again, each process listed", stopAsked && sheetTexts().joined().contains("(pid \(held?.pid ?? 0))"), "\(sheetTexts())")
        clickSheetButton("Stop and Remove")
        check(
            "the process is stopped by its identity and the worktree removed",
            await eventually(15) {
                !FileManager.default.fileExists(atPath: running.path) && held.map { LiveActivityKernel().process($0.pid)?.identity != $0 } == true
            })
        let gone = await eventually(10) {
            !FileManager.default.fileExists(atPath: merged.path) && !FileManager.default.fileExists(atPath: squashed.path)
        }
        check("removes the merged worktrees", gone)
        // Branches go after each folder, and the list refreshes last.
        await eventually(10) { self.app.worktrees.worktrees.count == 5 }
        let branches = (try? await Git.run(["branch", "--format=%(refname:short)"], in: repo)) ?? ""
        let names = Set(branches.split(separator: "\n").map(String.init))
        check("and their branches", !names.contains("merged") && !names.contains("goneMerged"), names.sorted().joined(separator: ","))
        check(
            "keeps the rest",
            [dirty, busy, open, continued].allSatisfy { FileManager.default.fileExists(atPath: $0.path) }
                && names.isSuperset(of: ["dirty", "busy", "open", "continued", "running"]))
        check(
            "the list updates", await eventually { self.app.worktrees.worktrees.count == 5 },
            app.worktrees.worktrees.map(\.displayName).joined(separator: ","))
    }

    /// Splits: made from the menu and from Ghostty's own bindings, the
    /// keyboard moved and the layout resized by them, a divider dragged,
    /// a pane zoomed, and panes closed by exit and by ⌘W.
    /// A pane filling its tab fills what is left under its header.
    @MainActor private static func underHeader(_ host: SplitHostView) -> CGSize {
        CGSize(width: host.bounds.width, height: host.bounds.height - SplitHostView.headerHeight)
    }

    private func splitsScenario() async {
        await waitForPrompt()
        guard let tab = app.store.selected, let host = app.host(of: tab) else { return check("a tab", false) }
        let first = tab.terminal
        await runAndExpect("sleep 71 & echo a > \(out("left").path)", file: out("left"), content: "a", "a job in the first pane")
        // A busy loop of the scenario's own, for Tab Info's CPU: it writes
        // its pid beside it, then spins until the stop file is there, 60 s
        // at most, so a crash can't leave it burning a core.
        let busy = out("busy.sh")
        try? "echo $$ > \"$0.$1\"\nwhile [ ! -e \"$0.stop\" ] && [ \"$SECONDS\" -lt 60 ]; do :; done\n".write(to: busy, atomically: true, encoding: .utf8)
        await runAndExpect("/bin/bash \(busy.path) left &", file: URL(fileURLWithPath: busy.path + ".left"), content: nil, "a busy loop in the first pane")

        app.splitRight(nil)
        check("Split Right makes a second pane", tab.terminals.count == 2)
        let right = tab.terminals[1]
        check("the new pane has the keyboard", await eventually(2) { self.window.firstResponder === right && tab.terminal === right })
        await eventually(2) { right.frame.width > 0 }
        check(
            "side by side, half each", abs(first.frame.width - right.frame.width) <= 1 && right.frame.minX > first.frame.maxX,
            "\(first.frame) | \(right.frame)")
        await paneMenuChecks(tab, menuPane: first, back: right)
        await runAndExpect(
            "sleep 72 & echo right > \(out("right").path)", file: out("right"), content: "right", "typing goes to the focused pane")
        await runAndExpect("/bin/bash \(busy.path) right &", file: URL(fileURLWithPath: busy.path + ".right"), content: nil, "and a busy loop in the second")
        let loops = ["left", "right"].compactMap { side -> (pid: pid_t, start: UInt64)? in
            guard let pid = contents(URL(fileURLWithPath: busy.path + "." + side)).flatMap({ pid_t($0) }), let start = ProcessInspector.kinfo(pid)?.start
            else { return nil }
            return (pid, start)
        }

        // Tab Info is the whole tab's: both panes' jobs.
        app.showInfo(for: tab)
        if let model = app.infoModel {
            let both = await eventually(8) {
                let commands = model.processes.flatMap(\.flattened).map(\.maskedCommand)
                return commands.contains { $0.hasPrefix("sleep 71") } && commands.contains { $0.hasPrefix("sleep 72") }
            }
            // A count: the panes run what the user's shell config starts too.
            check("Tab Info lists every pane's processes", both, "\(model.processes.flatMap(\.flattened).count) processes")
            // A group a pane: each pane's job under its own.
            func job(_ index: Int, _ command: String) -> Bool {
                model.panes.indices.contains(index) && model.panes[index].processes.flatMap(\.flattened).contains { $0.maskedCommand.hasPrefix(command) }
            }
            check(
                "a group a pane, each pane's job in its own", model.panes.map(\.id) == tab.terminals.map(\.processTag) && job(0, "sleep 71") && job(1, "sleep 72"),
                model.panes.map { "\($0.processes.flatMap(\.flattened).count)" }.joined(separator: " | "))
            // And measures them, though it reads the panes one after the
            // other: a read once kept only its own pane's CPU baselines, and
            // every pane's processes read 0%.
            func readings() -> [Double] { loops.map { loop in model.processes.flatMap(\.flattened).first { $0.pid == loop.pid }?.cpuPercent ?? 0 } }
            let measured = await eventually(10) { loops.count == 2 && readings().allSatisfy { $0 > 10 } }
            check("and measures every pane's CPU", measured, "\(loops.count) busy loops read \(readings().map { String(format: "%.1f%%", $0) }.joined(separator: ", "))")
        } else {
            check("Tab Info opens", false)
        }
        app.infoPopover?.performClose(nil)
        await eventually(2) { self.app.infoPopover?.isShown != true }
        try? Data().write(to: URL(fileURLWithPath: busy.path + ".stop"))
        check("the busy loops stop when told", await eventually(5) { loops.allSatisfy { ProcessInspector.kinfo($0.pid)?.start != $0.start } })
        window.makeFirstResponder(right)

        // A server in one pane is that pane's: its header says the port, its
        // neighbour's doesn't (the tab's ports were every header's).
        await runAndExpect(
            "nc -l 127.0.0.1 47819 >/dev/null 2>&1 & echo up > \(out("server").path)", file: out("server"), content: "up", "a server in the right pane")
        check(
            "its port is the right pane's", await eventually(15) { tab.ports(of: right).contains { $0.port == 47819 } },
            "\(tab.ports.map(\.port))")
        check("not the left one's", !tab.ports(of: first).contains { $0.port == 47819 }, "\(tab.ports(of: first).map(\.port))")

        // Stage 0's spikes (3.11): the pane's pty against the pairing, the
        // bridge in the socket walk, netstat in a pane.
        await paneTTYChecks(tab)
        await bridgeInSocketWalkCheck()
        await paneNetstatNote()
        window.makeFirstResponder(right)
        await eventually(2) { tab.terminal === right }

        right.perform(binding: "new_split:down")
        check("Ghostty's new_split makes a third", tab.terminals.count == 3)
        let below = tab.terminals[2]
        check("below the second", await eventually(2) { below.frame.minY > right.frame.maxY && abs(below.frame.minX - right.frame.minX) < 1 })

        below.perform(binding: "goto_split:left")
        check("goto_split moves the keyboard", await eventually(2) { self.window.firstResponder === first && tab.terminal === first })
        check("unfocused panes are dimmed", host.dimmedPanes == 2, "\(host.dimmedPanes)")

        // Every pane wears its own header, and it is the terminal that gives
        // up the room for it — not the pane's share of the tab.
        let headers = tab.terminals.map { host.header(of: $0) }
        check("every pane has a header", headers.allSatisfy { $0 != nil && !$0!.isHidden }, "\(headers.map { $0 == nil ? "none" : ($0!.isHidden ? "hidden" : "shown") })")
        let sits = zip(tab.terminals, headers).allSatisfy { pane, header in
            guard let header else { return false }
            return abs(header.frame.maxY - pane.frame.minY) < 0.5 && abs(header.frame.height - SplitHostView.headerHeight) < 0.5
                && abs(header.frame.width - pane.frame.width) < 0.5
        }
        check("directly above its terminal, full width", sits, zip(tab.terminals, headers).map { "\($1?.frame.integral.debugDescription ?? "none") / \($0.frame.integral)" }.joined(separator: " | "))
        app.toggleSplitZoom(first)
        let zoomedHeaders = await eventually(2) { tab.terminals.compactMap { host.header(of: $0) }.count { !$0.isHidden } == 1 }
        check("a zoomed pane leaves one header", zoomedHeaders, "\(tab.terminals.compactMap { host.header(of: $0) }.count { !$0.isHidden })")
        app.toggleSplitZoom(first)
        _ = await eventually(2) { host.header(of: right)?.isHidden == false }

        let before = first.frame.width
        first.perform(binding: "resize_split:right,60")
        check("resize_split moves the divider", await eventually(2) { first.frame.width > before + 40 }, "\(before) → \(first.frame.width)")
        first.perform(binding: "equalize_splits")
        check("equalize_splits evens it out", await eventually(2) { abs(first.frame.width - right.frame.width) <= 1 })

        // A real drag on the divider, 3 pt off the 1 pt line — a quarter of
        // the way down, clear of where the right column's divider meets it.
        let start = host.convert(NSPoint(x: first.frame.maxX + 3, y: host.bounds.height / 4), to: nil)
        let end = NSPoint(x: start.x - 80, y: start.y)
        let widthBefore = first.frame.width
        // The divider tracks the drag in its own loop: queued first, in
        // steps as a hand drags.
        await queuedDrag(from: start, to: end)
        check(
            "the divider drags", abs(first.frame.width - (widthBefore - 80)) <= 2,
            "\(widthBefore) → \(first.frame.width), the press answered by \(Self.answering(window, at: start))")

        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }

        first.perform(binding: "toggle_split_zoom")
        check(
            "zoom shows the pane alone, under its header",
            await eventually(2) { first.frame.size == Self.underHeader(host) && right.isHidden && below.isHidden },
            "\(first.frame.size) want \(Self.underHeader(host))")
        first.perform(binding: "toggle_split_zoom")
        check("and back", await eventually(2) { !right.isHidden && !below.isHidden && first.frame.width < host.bounds.width })

        // exit in a pane closes just that pane.
        window.makeFirstResponder(below)
        await eventually(2) { tab.terminal === below }
        let exited = await run("exit") { tab.terminals.count == 2 }
        check("exit closes only its pane", exited && !tab.terminals.contains { $0 === below }, "\(tab.terminals.count) panes")
        check("and the tab stays", app.store.tabs.contains { $0.id == tab.id })

        // ⌘W on an idle pane: closed without asking.
        window.makeFirstResponder(right)
        await eventually(2) { tab.terminal === right }
        app.closeSelectedTab(nil)
        check("⌘W closes the focused pane", await eventually(2) { tab.terminals.count == 1 } && window.attachedSheet == nil)
        check(
            "the last pane fills the tab again", await eventually(2) { first.frame.size == Self.underHeader(host) },
            "\(first.frame.size) want \(Self.underHeader(host))")
        check("and has the keyboard", await eventually(2) { self.window.firstResponder === first })
        // A close that arrives for a pane already gone (confirmed in a
        // sheet, an exit noticed late) must not take the tab with it.
        app.removePane(right, from: tab)
        check("a late close of a gone pane leaves the tab", app.store.tabs.contains { $0.id == tab.id } && tab.terminals == [first])
        await paneLayoutChecks()
        await paneNameChecks()
    }

    /// A stand-in gh (fixtures in, posts logged) drives the real calls:
    /// PR and CI on the worktrees, a merged PR counting as merged, the Pull
    /// Request pane's conversation and threads, commenting and replying.
    private func pullRequestScenario() async {
        let repo = scratch.appendingPathComponent("prrepo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? "a\nb\n".write(to: repo.appendingPathComponent("app.swift"), atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        let feature = scratch.appendingPathComponent("wt-feat")
        let done = scratch.appendingPathComponent("wt-done")
        try? await git(["worktree", "add", "-q", "-b", "feat/pr", feature.path], in: repo)
        try? await git(["worktree", "add", "-q", "-b", "done", done.path], in: repo)
        try? await git(["commit", "-q", "--allow-empty", "-m", "done"], in: done)
        let doneTip = ((try? await Git.run(["rev-parse", "done"], in: repo)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)

        let log = scratch.appendingPathComponent("gh.log")
        let gh = scratch.appendingPathComponent("gh")
        try? Self.fakeGh(log: log.path, doneTip: doneTip).write(to: gh, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh

        app.newTab(in: feature)
        await eventually { self.app.diff.branch == "feat/pr" && self.app.worktrees.main != nil }
        await app.worktrees.refresh()
        let pr = app.worktrees.pullRequests["feat/pr"]
        check("the worktree's pull request, with CI", pr?.number == 7 && pr?.checks.overall == .failing, "\(String(describing: pr))")
        check("a merged pull request counts as merged", app.worktrees.merged["done"] == .pullRequestMerged(5))
        // GIT-G4: the list's own fields, and gh's login asked once.
        check("the review verdict and a conflict come with the list", pr?.reviewDecision == .changesRequested && pr?.mergeable == .conflicting)
        check("gh's login is read once", await eventually(5) { self.app.worktrees.viewerLogin == "me" }, app.worktrees.viewerLogin ?? "none")
        let groups = PullRequestSummary.grouped(
            app.worktrees.pullRequests.values.filter { $0.state == .open }, me: app.worktrees.viewerLogin)
        check(
            "Pull Requests puts the one asking for your review first, then yours",
            groups.map(\.title) == ["Needs your review", "Yours"] && groups.map { $0.pullRequests.map(\.number) } == [[9], [7]],
            "\(groups.map(\.title))")

        app.showPullRequest(nil)
        check("the pane opens on it", app.rightPane.mode == .pullRequest && app.diffItem?.isCollapsed == false)
        let loaded = await eventually(8) { self.app.pullRequest.phase == .loaded }
        let detail = app.pullRequest.detail
        check("and loads it", loaded && detail?.summary.number == 7, "\(app.pullRequest.phase)")
        check("its conversation", detail?.conversation.map(\.body) == ["First look", "Needs a test"], "\(detail?.conversation.map(\.body) ?? [])")
        check("its review thread", app.pullRequest.threads.first?.path == "app.swift" && app.pullRequest.threads.first?.comments.count == 1)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }

        let commented = await app.pullRequest.comment("Ship it")
        let logged = (try? String(contentsOf: log, encoding: .utf8)) ?? ""
        check("a comment is posted with gh pr comment", commented && logged.contains("comment 7 Ship it"), logged)
        check("and shows after", app.pullRequest.detail?.conversation.last?.body == "Ship it")
        if let thread = app.pullRequest.threads.first {
            let replied = await app.pullRequest.reply(to: thread, "Added one")
            let logged = (try? String(contentsOf: log, encoding: .utf8)) ?? ""
            check("a reply goes to the thread's root", replied && logged.contains("reply 101 Added one"), logged)
            check("and joins the thread", app.pullRequest.threads.first?.comments.last?.body == "Added one")
        }

        app.newTab(in: repo)
        check("a branch without one says so", await eventually(8) { self.app.pullRequest.phase == .none })

        // Another branch's, picked in Overgit: in the pane, not on GitHub.
        if let pr {
            // Once the tab has its branch: a branch arriving lets go of a pick.
            _ = await eventually(5) { self.app.diff.branch == "main" }
            app.showPullRequest(number: pr)
            check(
                "a pull request picked in Overgit opens in the pane",
                await eventually(8) {
                    self.app.pullRequest.picked == 7 && self.app.pullRequest.detail?.summary.number == 7
                }, "\(app.pullRequest.phase)")
            app.pullRequest.unpick()
            check("and lets go, back to the branch's own", await eventually(8) { self.app.pullRequest.phase == .none })
        }

        // A tab outside any repository leaves no error behind for the next.
        let plain = scratch.appendingPathComponent("not-a-repo")
        try? FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        app.worktrees.setAnchor(plain)
        _ = await eventually(5) { self.app.worktrees.worktrees.isEmpty }
        check("outside a repository, no pull request error", app.worktrees.pullRequestError == nil, app.worktrees.pullRequestError ?? "")
        app.worktrees.setAnchor(repo)
        check("and the repository's list is back", await eventually(5) { self.app.worktrees.pullRequests["feat/pr"] != nil })
        await gitAgentReadChecks(feature: feature)
        await pullRequestLoopChecks(repo: repo, feature: feature, log: log)
        GitHub.executableOverride = nil
    }

    /// gh answering from fixtures; comments and replies it is sent are
    /// logged and come back in later answers.
    private static func fakeGh(log: String, doneTip: String) -> String {
        #"""
        #!/usr/bin/python3
        import json, sys
        LOG = "\#(log)"
        args = sys.argv[1:]
        def posted():
            try:
                return [l.rstrip("\n").split(" ", 2) for l in open(LOG)]
            except FileNotFoundError:
                return []
        def run(name, conclusion, url=None):
            item = {"__typename": "CheckRun", "name": name, "status": "COMPLETED" if conclusion else "IN_PROGRESS", "conclusion": conclusion,
                    "detailsUrl": url or "https://ci/" + name}
            if url: item["workflowName"] = "CI"
            return item
        LINT = "https://github.com/o/r/actions/runs/11/job/22"
        try:
            CHECKS = [run(n, c, LINT if n == "Lint" else None) for n, c in json.load(open(LOG + ".checks"))]
        except FileNotFoundError:
            CHECKS = [run("Go", "SUCCESS"), run("Lint", "FAILURE", LINT)]
        def write(line):
            open(LOG, "a").write("write " + line + "\n")
        if args[:2] == ["api", "user"]:
            print("me")
        elif args[:2] == ["pr", "list"]:
            print(json.dumps([
                {"number": 7, "title": "Add the thing", "headRefName": "feat/pr", "headRefOid": "x", "isCrossRepository": False, "state": "OPEN", "isDraft": False,
                 "url": "https://github.com/o/r/pull/7", "statusCheckRollup": CHECKS, "author": {"login": "me"},
                 "reviewDecision": "CHANGES_REQUESTED", "mergeable": "CONFLICTING", "reviewRequests": []},
                {"number": 9, "title": "Theirs", "headRefName": "fix/theirs", "headRefOid": "y", "state": "OPEN", "isDraft": False,
                 "url": "https://github.com/o/r/pull/9", "statusCheckRollup": [], "author": {"login": "rev"},
                 "reviewDecision": "REVIEW_REQUIRED", "mergeable": "MERGEABLE", "reviewRequests": [{"__typename": "User", "login": "me"}]},
                {"number": 5, "title": "Done", "headRefName": "done", "headRefOid": "\#(doneTip)", "state": "MERGED", "isDraft": False,
                 "url": "https://github.com/o/r/pull/5", "statusCheckRollup": []}]))
        elif args[:2] == ["pr", "view"]:
            if args[2] not in ("feat/pr", "7"):
                sys.stderr.write('no pull requests found for branch "%s"\n' % args[2])
                sys.exit(1)
            comments = [{"id": "IC_1", "author": {"login": "rev"}, "body": "First look", "createdAt": "2026-09-20T09:00:00Z", "url": "https://c/1"}]
            comments += [{"id": "IC_p%d" % i, "author": {"login": "me"}, "body": p[2], "createdAt": "2026-09-21T09:00:%02dZ" % i, "url": None}
                         for i, p in enumerate(posted()) if p[0] == "comment"]
            print(json.dumps({"number": 7, "title": "Add the thing", "headRefName": "feat/pr", "baseRefName": "main", "state": "OPEN",
                "isDraft": False, "url": "https://github.com/o/r/pull/7", "statusCheckRollup": CHECKS,
                "body": "<!-- template note -->\n## Summary\n\nAdds **the thing**.\n\n- [x] tests\n\n![shot](https://example.test/s.png)", "author": {"login": "me"}, "additions": 3, "deletions": 1, "changedFiles": 1, "comments": comments,
                "reviews": [{"id": "R_1", "author": {"login": "rev"}, "body": "Needs a test", "state": "CHANGES_REQUESTED",
                             "submittedAt": "2026-09-20T10:00:00Z"}]}))
        elif args[:2] == ["pr", "comment"]:
            open(LOG, "a").write("comment %s %s\n" % (args[2], args[args.index("--body") + 1]))
            print("https://github.com/o/r/pull/7#issuecomment-1")
        elif args[0] == "api" and args[1].endswith("/replies"):
            root = args[1].split("/")[-2]
            open(LOG, "a").write("reply %s %s\n" % (root, args[args.index("-f") + 1][len("body="):]))
            print("{}")
        elif args[0] == "api" and args[1].endswith("/pulls/7/comments"):
            thread = [{"id": 101, "path": "app.swift", "line": 2, "body": "Why b?", "user": {"login": "rev"},
                       "created_at": "2026-09-20T10:01:00Z", "html_url": "https://r/101", "diff_hunk": "@@ -1,1 +1,2 @@\n a\n+b"}]
            thread += [{"id": 200 + i, "in_reply_to_id": int(p[1]), "path": "app.swift", "line": 2, "body": p[2], "user": {"login": "me"},
                        "created_at": "2026-09-21T10:00:%02dZ" % i} for i, p in enumerate(posted()) if p[0] == "reply"]
            print(json.dumps(thread))
        elif args[:2] == ["pr", "create"]:
            write("create " + " ".join(args[2:]))
            print("https://github.com/o/r/pull/8")
        elif args[:2] in (["pr", "ready"], ["pr", "review"], ["pr", "merge"]) or args[:2] == ["run", "rerun"]:
            write(" ".join(args[1:]))
        elif args[:2] == ["run", "view"] and "--log-failed" in args:
            write("log " + " ".join(args[2:]))
            print("lint\tSet up job\t2026-11-27T10:00:00.0000000Z Runner ready")
            print("lint\tRun golangci-lint\t2026-11-27T10:00:01.0000000Z \x1b[31merror: lint failed in app.swift:2\x1b[0m")
            print("lint\tRun golangci-lint\t2026-11-27T10:00:02.0000000Z token=ghp_e2eFakeTokenValue0123456789abcdefABCD")
        elif args[0] == "api" and args[1].endswith("/actions/runs/11"):
            print(".github/workflows/ci.yml")
        else:
            sys.stderr.write("fake gh: unexpected %s\n" % args)
            sys.exit(2)
        """#
    }

    /// ⇧⌘A: a Claude tab waiting for you comes first, with what its
    /// session is about and what it is doing (from a prepared transcript);
    /// Esc closes; a card goes to its tab.
    private func overviewScenario() async {
        let projects = scratch.appendingPathComponent("claude-projects")
        ClaudeUsageReader.projectsDirectory = projects
        let dir = scratch.appendingPathComponent("agentproj")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "feat/overview"], in: dir)
        let transcript =
            [
                #"{"type":"ai-title","aiTitle":"Fix the flaky login"}"#,
                #"{"type":"user","message":{"role":"user","content":"make the login test pass"}}"#,
                #"{"type":"assistant","message":{"content":[{"type":"text","text":"I found the race."}]}}"#,
                #"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"make test"}}]}}"#,
            ].joined(separator: "\n") + "\n"
        for path in Set([dir.path, dir.resolvingSymlinksInPath().path]) {
            let folder = projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: path))
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? transcript.write(to: folder.appendingPathComponent("session.jsonl"), atomically: true, encoding: .utf8)
        }
        guard let shell = app.store.selected else { return check("a tab", false) }
        app.newTab(in: dir, agent: .claude, startAgent: false)
        guard let agentTab = app.store.selected, agentTab.id != shell.id else { return check("an agent tab", false) }
        await settledPrompt()
        // Claude Code's "needs you" notification, while another tab is selected.
        app.store.select(shell)
        await eventually(2) { self.app.store.selectedID == shell.id }
        emit("777;notify;Claude Code;Claude needs your permission", from: agentTab)
        await eventually(4) { agentTab.activity.mark == .waiting }

        app.showAgentOverview(nil)
        check("⇧⌘A opens the overview", app.overviewView?.isHidden == false)
        let first = await eventually(6) { self.app.overview.cards.first?.id == agentTab.id }
        check("the tab waiting for you comes first", first, app.overview.cards.map(\.title).joined(separator: ", "))
        let card = app.overview.cards.first { $0.id == agentTab.id }
        check("with its notification", card?.activity.note?.contains("needs your permission") == true, card?.activity.note ?? "nil")
        check("what the session is about", card?.claude?.title == "Fix the flaky login")
        check("what you asked, and what it is doing", card?.claude?.lastPrompt == "make the login test pass" && card?.claude?.currentTool == "Bash: make test")
        check("and where", card?.branch == "feat/overview" && card?.directory.map { ($0 as NSString).lastPathComponent } == "agentproj")
        check("the plain tab is there too", app.overview.cards.contains { $0.id == shell.id && $0.agent == nil })
        // How long it has waited, from the tab's own clock — whatever its agent (AGT-U7).
        check(
            "and how long it has waited",
            card?.activity.waitingSince.map { TabActivity.waited(since: $0) } == "waiting <1 min", String(describing: card?.activity.waitingSince))
        check("the chip's list puts it first too", AttentionWatch.waiting(in: app.store.tabs).first?.id == agentTab.id)
        // One count in one set of words: the overview's header, the strip's
        // chip and the Inbox say "1 waiting" alike (AGT-U5).
        let said = AttentionSummary(marks: AttentionWatch.waiting(in: app.store.tabs).map(\.activity.mark)).text
        app.refreshInbox()
        check("the Inbox says it in the same words", app.inbox.summary == said, "\(app.inbox.summary) / \(said)")
        Self.accessibilityTree(true)
        if let view = app.overviewView {
            let header = await eventually(3) { Self.accessibilityElement("overview.summary", in: view)?.text.hasPrefix(said + " · ") == true }
            check("the overview's header says it in the Inbox's words", header, Self.accessibilityElement("overview.summary", in: view)?.text ?? "not shown")
        }
        if let strip = window.toolbar?.items.first?.view {
            let chip = await eventually(3) { Self.accessibilityElement("strip.attention", in: strip)?.text.contains(said) == true }
            check("and the strip's chip", chip, Self.accessibilityElement("strip.attention", in: strip)?.text ?? "not shown")
        } else {
            check("the strip is in the toolbar", false)
        }
        // AGT-U11: each card one element, its state in words — never only a
        // coloured dot — and what it asks; the plain tab says it is a shell.
        if let view = app.overviewView {
            let cardID = "overview.card.\(agentTab.id.uuidString)"
            let spoken = await eventually(3) {
                Self.accessibilityActions(cardID, in: view)?.text.contains("Claude, waiting for you") == true
            }
            let element = Self.accessibilityActions(cardID, in: view)
            check(
                "an Agents card is one element that says its state in words",
                spoken && element?.text.contains("needs your permission") == true && element?.text.contains("on feat/overview") == true,
                element?.text ?? "no card element")
            check(
                "and nothing of it is said again inside it",
                Self.accessibilityElement("overview.waited", in: view) == nil && Self.accessibilityElement("overview.keys", in: view) != nil)
            check(
                "the shell's card says what it is",
                Self.accessibilityActions("overview.card.\(shell.id.uuidString)", in: view)?.text.contains(", shell, idle") == true,
                Self.accessibilityActions("overview.card.\(shell.id.uuidString)", in: view)?.text ?? "no card element")
        }
        Self.accessibilityTree(false)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }

        check("it has the keyboard", window.firstResponder === app.overviewView)
        key(53, "\u{1b}")
        check("Esc closes it", await eventually(2) { self.app.overviewView?.isHidden == true })

        // Seen by hand: something else had the keyboard and Esc did nothing.
        // Through the app's event path (its monitors), with the terminal focused.
        app.showAgentOverview(nil)
        window.makeFirstResponder(shell.terminal)
        let escape = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
            isARepeat: false, keyCode: 53)!
        NSApp.sendEvent(escape)
        check("Esc closes it even when it lost the keyboard", await eventually(2) { self.app.overviewView?.isHidden == true })

        app.showAgentOverview(nil)
        app.chooseOverviewCard(agentTab.id)
        check("a card goes to its tab", app.overviewView?.isHidden == true && app.store.selectedID == agentTab.id)
        check("with the keyboard", await eventually(3) { self.app.store.selected?.terminal === self.window.firstResponder })
        await overviewKeys(agentTab: agentTab, shell: shell)
        await overviewOtherAgents()
        await overviewOwnTranscripts(agentTab: agentTab, in: dir, projects: projects)
    }

    /// FLOW-G7: a second Claude tab in the same folder whose pane's
    /// conversation is known reads its own transcript — older than the
    /// folder's newest —, and the first tab keeps the newest one.
    private func overviewOwnTranscripts(agentTab: Tab, in dir: URL, projects: URL) async {
        let session = "0e2e0000-0000-4000-8000-00000000f1a7"
        let transcript =
            [
                #"{"type":"ai-title","aiTitle":"Write the release notes"}"#,
                #"{"type":"user","message":{"role":"user","content":"draft the notes for 1.6.9"}}"#,
            ].joined(separator: "\n") + "\n"
        for path in Set([dir.path, dir.resolvingSymlinksInPath().path]) {
            let file = projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: path)).appendingPathComponent("\(session).jsonl")
            try? transcript.write(to: file, atomically: true, encoding: .utf8)
            try? FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -600)], ofItemAtPath: file.path)
        }
        app.newTab(in: dir, agent: .claude, startAgent: false)
        guard let second = app.store.selected, second.id != agentTab.id else { return check("a second Claude tab in the folder", false) }
        // Its pane's conversation, as the census reads it off a running
        // Claude's session file; set just before each read, since no
        // Claude runs here for the census to keep it.
        let own = await eventuallyAsync(6) {
            second.paneResumes[ObjectIdentifier(second.terminal)] = AgentResume(agent: .claude, session: session)
            await self.app.overview.refresh(self.app.store.tabs)
            return self.app.overview.cards.first { $0.id == second.id }?.claude?.title == "Write the release notes"
        }
        let cards = app.overview.cards
        check(
            "two Claude tabs in one folder: the second's card reads its own conversation", own,
            cards.map { "\($0.title): \($0.claude?.title ?? "nil")" }.joined(separator: ", "))
        check(
            "and the first's keeps the folder's newest, never the second's",
            cards.first { $0.id == agentTab.id }?.claude?.title == "Fix the flaky login",
            cards.first { $0.id == agentTab.id }?.claude?.title ?? "nil")
    }

    /// AGT-U3: the cards by keyboard — the highlight on the first, moved
    /// by the arrows and h j k l, ↩ and 1–9 to a tab — and a waiting
    /// card's own answers, typed as the Inbox's are.
    private func overviewKeys(agentTab: Tab, shell: Tab) async {
        let question = """
            Do you want to make this edit?
            ❯ 1. Yes
              2. No, and tell Claude what to do differently
            """
        try? question.write(to: out("overview-prompt.txt"), atomically: true, encoding: .utf8)
        agentTab.terminal.insertText("clear; cat \(out("overview-prompt.txt").path)")
        agentTab.terminal.pressReturn()
        check("the agent asks", await eventually(10) { (agentTab.terminal.visibleText ?? "").contains("2. No, and tell") })
        app.store.select(shell)
        _ = await eventually(2) { self.app.store.selectedID == shell.id }
        agentTab.activity.handle(.notification(title: "Claude", body: "needs your permission"), visible: false)
        check("it waits again", agentTab.activity.mark == .waiting, "\(agentTab.activity.mark)")

        app.showAgentOverview(nil)
        let read = await eventually(6) { self.app.overview.cards.first?.id == agentTab.id && self.app.overview.cards.first?.prompt != nil }
        check("the waiting card has its question's answers", read, "\(app.overview.cards.first.map { "\($0.title) \($0.prompt as Any)" } ?? "none")")
        // Put there once the cards are read again: those above can be the last read's.
        check(
            "the highlight is on the first card",
            await eventually(10) { self.app.overview.highlighted != nil && self.app.overview.highlighted == self.app.overview.cards.first?.id },
            "\(app.overview.highlighted.map { "\($0)" } ?? "none"), reading \(app.overview.isRefreshing)")
        check("a card that asks nothing has none", app.overview.cards.first { $0.id == shell.id }?.prompt == nil)
        Self.accessibilityTree(true)
        let said = await eventually(4) {
            self.app.overviewView.map { Self.accessibilityPress("overview.keys", in: $0, press: false) } == true
        }
        Self.accessibilityTree(false)
        check("the keys are said", said)

        // Through the app's event path, as a press is: the overview takes
        // its keys whatever has the keyboard under it.
        func press(_ code: UInt16, _ characters: String) {
            if let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: characters, charactersIgnoringModifiers: characters,
                isARepeat: false, keyCode: code)
            {
                NSApp.sendEvent(event)
            }
        }
        let order = app.overview.cards.map(\.id)
        press(124, "\u{f703}")
        check("→ moves the highlight on", order.count > 1 && app.overview.highlighted == order[1], "\(order.count)")
        press(4, "h")
        check("h moves it back", app.overview.highlighted == order.first)
        press(123, "\u{f702}")
        check("← on the first stays", app.overview.highlighted == order.first)

        guard let prompt = app.overview.cards.first(where: { $0.id == agentTab.id })?.prompt,
            let card = app.overview.cards.first(where: { $0.id == agentTab.id })
        else { return check("a card to answer", false) }
        check("its choices are the screen's", prompt.choices.map(\.key) == ["1", "2"], "\(prompt.choices.map(\.key))")
        app.answerOverviewCard(card, prompt.choices[0])
        check(
            "answering types the choice into the agent",
            await eventually(8) {
                let text = agentTab.terminal.visibleText ?? ""
                return text.contains("command not found: 1") || text.contains("no such entry in dir stack")
            }, String((agentTab.terminal.visibleText ?? "").suffix(60)).debugDescription)
        check("and the overview stays open for the rest", app.overviewView?.isHidden == false)

        // 1–9: the nth card's tab.
        let second = app.overview.cards.count > 1 ? app.overview.cards[1].id : nil
        press(19, "2")
        check("2 goes to the second card's tab", await eventually(3) { self.app.overviewView?.isHidden == true && self.app.store.selectedID == second })
        // ↩: the highlighted card's.
        app.showAgentOverview(nil)
        _ = await eventually(4) { self.app.overview.highlighted != nil }
        let highlighted = app.overview.highlighted
        press(36, "\r")
        check("↩ goes to the highlighted card's tab", await eventually(3) { self.app.overviewView?.isHidden == true && self.app.store.selectedID == highlighted })
    }

    /// AGT-U4: a Codex card reads its rollout (a prepared one, in this
    /// run's own sessions folder); a Gemini card shows its pane's last
    /// lines and says its session isn't read.
    private func overviewOtherAgents() async {
        let codexDir = scratch.appendingPathComponent("codexproj")
        let geminiDir = scratch.appendingPathComponent("geminiproj")
        for dir in [codexDir, geminiDir] { try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true) }
        let dayFormat = DateFormatter()
        dayFormat.dateFormat = "yyyy/MM/dd"
        let day = AppEnvironment.codexSessionsDirectory.appendingPathComponent(dayFormat.string(from: Date()))
        try? FileManager.default.createDirectory(at: day, withIntermediateDirectories: true)
        let rollout =
            [
                #"{"timestamp":"2026-12-03T10:00:00.000Z","type":"session_meta","payload":{"id":"e2e","cwd":"\#(codexDir.path)","originator":"codex_cli_rs"}}"#,
                #"{"timestamp":"2026-12-03T10:00:02.000Z","type":"event_msg","payload":{"type":"user_message","message":"rename the config loader"}}"#,
                #"{"timestamp":"2026-12-03T10:00:05.000Z","type":"event_msg","payload":{"type":"agent_message","message":"Renaming it now."}}"#,
                #"{"timestamp":"2026-12-03T10:00:06.000Z","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"swift build\"]}","call_id":"c1"}}"#,
            ].joined(separator: "\n") + "\n"
        try? rollout.write(to: day.appendingPathComponent("rollout-e2e-overview.jsonl"), atomically: true, encoding: .utf8)

        app.newTab(in: codexDir, agent: .codex, startAgent: false)
        guard let codexTab = app.store.selected else { return check("a Codex tab", false) }
        app.newTab(in: geminiDir, agent: .gemini, startAgent: false)
        guard let geminiTab = app.store.selected, geminiTab.id != codexTab.id else { return check("a Gemini tab", false) }
        let printed = await run("echo gemini-said-this") {
            geminiTab.terminal.visibleText?.split(separator: "\n").contains { $0.trimmingCharacters(in: .whitespaces) == "gemini-said-this" } == true
        }
        check("the Gemini tab printed its line", printed)

        app.showAgentOverview(nil)
        let codexRead = await eventually(6) { self.app.overview.cards.first { $0.id == codexTab.id }?.codex?.lastPrompt == "rename the config loader" }
        let codexCard = app.overview.cards.first { $0.id == codexTab.id }
        check("a Codex card says what you asked, from its rollout", codexRead, "\(codexCard?.codex as Any)")
        check("and what it is doing", codexCard?.codex?.currentTool == "shell: swift build", codexCard?.codex?.currentTool ?? "nil")
        check("a Codex read says no sentence about its session", codexCard?.sessionNote == nil && codexCard?.readsScreen == false)
        let geminiRead = await eventually(6) { self.app.overview.cards.first { $0.id == geminiTab.id }?.screen.contains("gemini-said-this") == true }
        let geminiCard = app.overview.cards.first { $0.id == geminiTab.id }
        check("a Gemini card shows its screen's last lines", geminiRead, "\(geminiCard?.screen ?? [])")
        check("and says its session isn't read", geminiCard?.sessionNote == "Gemini's session isn't read here: the last lines on its screen", geminiCard?.sessionNote ?? "nil")
        // Only the Gemini card has either: Claude's and Codex's are read.
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        // The card is one element (AGT-U11): the sentence and its screen's last line are in its summary.
        let drawn = await eventually(4) {
            self.app.overviewView.flatMap { Self.accessibilityActions("overview.card.\(geminiTab.id.uuidString)", in: $0) }.map {
                $0.text.contains("isn't read here") && $0.text.contains("gemini-said-this")
            } == true
        }
        check(
            "its lines and the sentence are drawn on the card", drawn,
            "\(app.overview.cards.map(\.title)) \(app.overviewView.map { Self.accessibilityElementTexts($0).joined(separator: " | ") } ?? "")")
        app.hideAgentOverview()
        check("the overview put away stops reading", app.overviewView?.isHidden == true)
    }

    /// Tab peek: three fingers (here, its menu action) and every tab's live
    /// terminal becomes a card. Its whole promise is that the terminals are
    /// moved, never resized — so that is what this measures.
    private func peekScenario() async {
        await waitForPrompt()
        guard let first = app.store.selected else { return check("a tab", false) }
        app.newTab(from: first.terminal)
        guard let second = app.store.selected, second.id != first.id else { return check("a second tab", false) }
        app.splitRight(nil)
        check("a split tab to preview", second.terminals.count == 2)
        app.newTab(from: second.terminal)
        guard let third = app.store.selected else { return check("a third tab", false) }
        _ = await eventually(3) { first.terminal.frame.width > 0 }

        let panes = { self.app.store.tabs.flatMap { $0.terminals } }
        let sizes = panes().compactMap { $0.surface.map { ghostty_surface_size($0) } }
        let frames = panes().map(\.frame)

        app.toggleTabPeek(nil)
        check("⇧⌘E opens the peek", app.peekView?.isHidden == false)
        check("it has the keyboard", window.firstResponder === app.peekView)
        check("every tab gets a card", app.peek.model.cards.count == app.store.tabs.count, "\(app.peek.model.cards.count)")
        check("the selected tab is highlighted", app.peek.model.highlighted == third.id)
        check(
            "every host is scaled into its card", app.store.tabs.allSatisfy { !CATransform3DIsIdentity(app.host(of: $0)?.layer?.transform ?? CATransform3DIdentity) },
            app.store.tabs.map { "\(app.host(of: $0)?.layer?.transform.m11 ?? -1)" }.joined(separator: " "))

        // The point of the whole design: pixels move, the pty does not.
        await pause(0.4)
        let after = panes().compactMap { $0.surface.map { ghostty_surface_size($0) } }
        let sameGrid = sizes.count == after.count && zip(sizes, after).allSatisfy { $0.columns == $1.columns && $0.rows == $1.rows }
        check("no terminal is resized by the peek", sameGrid, "\(sizes.map(\.columns)) → \(after.map(\.columns))")
        check(
            "and no pane's frame moved", zip(frames, panes().map(\.frame)).allSatisfy { $0 == $1 },
            "a changed frame is a reflow")

        check("every tab is showing, not just the selected one", app.store.tabs.allSatisfy { app.host(of: $0)?.isHidden == false })
        let container = app.peekView?.superview
        check("the cards stay inside the terminal column", app.peek.model.cards.allSatisfy { container?.bounds.insetBy(dx: -2, dy: -2).contains($0.frame) ?? false })
        check("so the column clips what hangs out of it", container?.clipsToBounds == true)

        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }

        // The arrows move the highlight; Return goes there.
        let left = TabPeek.move(.left, from: third.id, in: app.peek.model.cards)
        check("there is a card to the left", left != third.id)
        key(123, "\u{1c}")
        check(
            "an arrow key moves the highlight", await eventually(2) { self.app.peek.model.highlighted == left },
            "responder=\(String(describing: window.firstResponder.map { String(describing: Swift.type(of: $0)) })) highlighted=\(String(describing: app.peek.model.highlighted)) want=\(left) open=\(app.peek.isOpen)"
        )
        key(36, "\r")
        check("Return goes to that tab", await eventually(2) { self.app.peekView?.isHidden == true && self.app.store.selectedID == left })
        check("with the keyboard", await eventually(3) { self.app.store.selected?.terminal === self.window.firstResponder })
        check(
            "and the other tabs go back to sleep",
            await eventually(2) { self.app.store.tabs.allSatisfy { $0.id == left || self.app.host(of: $0)?.isHidden == true } })
        check(
            "every host back where it was",
            app.store.tabs.allSatisfy { CATransform3DIsIdentity(app.host(of: $0)?.layer?.transform ?? CATransform3DIdentity) })

        // Seen by hand on the overview: something else had the keyboard and
        // Esc did nothing. The peek goes through the same monitor.
        app.toggleTabPeek(nil)
        check("it opens again", app.peekView?.isHidden == false)
        window.makeFirstResponder(app.store.selected?.terminal)
        let escape = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
            isARepeat: false, keyCode: 53)!
        NSApp.sendEvent(escape)
        check("Esc closes it even when it lost the keyboard", await eventually(2) { self.app.peekView?.isHidden == true })
        await reduceMotionChecks()
    }

    /// A shell pane's text is saved at quit and printed back into the pane
    /// on the next launch — whose shell still has Ghostty's integration.
    private func scrollbackScenario() async {
        guard let tab = app.store.selected else { return check("a tab", false) }
        await runAndExpect("echo marker-from-before > \(out("m").path); echo marker-from-before", file: out("m"), content: "marker-from-before", "output in the pane")
        await eventually(3) { tab.terminal.scrollbackText?.contains("marker-from-before\n") == true }

        let sessionFile = scratch.appendingPathComponent("session.json")
        await scrollbackCrashCopyChecks(tab: tab)
        app.saveFinalSession(to: sessionFile)
        let state = SessionState.load(from: sessionFile)
        let saved = Scrollback.file(named: state?.tabs.first?.scrollback)
        check("the final save keeps the pane's text", saved != nil, "\(String(describing: state?.tabs.first))")
        let text = saved.flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
        check("in a file", text.contains("marker-from-before"), text.suffix(200).description)

        // The next launch, in this window.
        guard let state else { return }
        app.restore(state)
        guard let restored = app.store.tabs.last, restored.id != tab.id else { return check("a restored tab", false) }
        app.store.select(restored)
        let shown = await eventually(10) { restored.terminal.visibleText?.contains("restored from the last session") == true }
        check("the new pane shows it", shown && restored.terminal.visibleText?.contains("marker-from-before") == true, restored.terminal.visibleText ?? "nil")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }
        check("printed once: the file is gone", saved.map { !FileManager.default.fileExists(atPath: $0.path) } ?? false)
        check("the shell still has its integration", await eventually(10) { restored.terminal.shellReported })
        let dir = scratch.appendingPathComponent("after")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let followed = await run("cd \(dir.path)") {
            restored.workingDirectory.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } == dir.resolvingSymlinksInPath().path
        }
        check("and reports its directory", followed, restored.workingDirectory ?? "nil")
        await runAndExpect("echo $0 > \(out("shell").path)", file: out("shell"), content: "-zsh", "as a login zsh")
        await reopenClosedTabChecks()
    }

    /// TERM-G5: the autosave's copy of a pane's text — with its colours —
    /// comes back after a crash, its time said; a tab's text size and its
    /// zoomed pane come back too. Run before the final save, after which
    /// no copy is taken.
    private func scrollbackCrashCopyChecks(tab: Tab) async {
        // "red-" plain, "marker2" red: only the output has them joined.
        await runAndExpect(
            "printf '%s\\033[31m%s\\033[0m\\n' red- marker2; echo done > \(out("red").path)", file: out("red"), content: "done", "coloured output in the pane")
        await eventually(3) { tab.terminal.scrollbackText?.contains("red-marker2") == true }
        let coloured = "red-(\u{1b}\\[[0-9;:]*m)+marker2"
        let styled = tab.terminal.styledScrollbackText ?? ""
        check("the pane's text is read with its colours", styled.range(of: coloured, options: .regularExpression) != nil, styled.suffix(300).debugDescription)
        let tmp = URL(fileURLWithPath: NSTemporaryDirectory())
        let left = ((try? FileManager.default.contentsOfDirectory(atPath: tmp.path)) ?? []).filter {
            FileManager.default.fileExists(atPath: tmp.appendingPathComponent($0).appendingPathComponent("screen.txt").path)
        }
        check("and Ghostty's dump is deleted after", left.isEmpty, "\(left)")

        // A tab split, its second pane zoomed, the text bigger.
        app.store.select(tab)
        app.splitRight(nil)
        guard tab.terminals.count == 2 else { return check("a split", false) }
        app.toggleSplitZoom(tab.terminals[1])
        tab.terminals[1].perform(binding: "increase_font_size:3")
        let size = tab.terminals[1].inheritedSettings().fontSize

        let crashFile = scratch.appendingPathComponent("crash-session.json")
        check("a round writes the changed panes' copies", app.snapshotScrollback(to: crashFile, limit: 10))
        // The split's new shell may still be printing its prompt; once quiet, a round writes nothing.
        check("a round over unchanged panes writes nothing", await eventually(8) { !self.app.snapshotScrollback(to: crashFile, limit: 10) })
        guard let crashed = SessionState.load(from: crashFile), let saved = crashed.tabs.first(where: { $0.panes != nil }) else {
            return check("the autosave's session", false)
        }
        check("the session says its text is the autosave's copy", crashed.scrollbackSavedAt != nil)
        let copies = saved.panes?.scrollbackFiles ?? []
        check("pointing at the copies", !copies.isEmpty && copies.allSatisfy { Scrollback.file(named: $0) != nil }, "\(copies)")
        check(
            "with the text size and the zoomed pane", size != nil && saved.fontSize == size && saved.zoomedPane == 1,
            "\(String(describing: saved.fontSize)) \(String(describing: size)) \(String(describing: saved.zoomedPane))")

        // The next launch after a crash, in this window.
        let before = Set(app.store.tabs.map(\.id))
        app.restore(SessionState(tabs: [saved], scrollbackSavedAt: crashed.scrollbackSavedAt))
        guard let back = app.store.tabs.first(where: { !before.contains($0.id) }), back.terminals.count == 2 else {
            return check("the crashed session's tab", false)
        }
        app.store.select(back)
        check("its pane comes back zoomed", back.zoomed === back.terminals[1])
        check(
            "at its text size", back.terminals[1].inheritedSettings().fontSize == size,
            "\(String(describing: back.terminals[1].inheritedSettings().fontSize))")
        let first = back.terminals[0]
        let said = await eventually(10) { first.scrollbackText?.contains("didn't quit cleanly") == true }
        check("the text comes back, its time said", said && first.scrollbackText?.contains("red-marker2") == true, first.scrollbackText?.suffix(400).description ?? "nil")
        let colour = first.styledScrollbackText ?? ""
        check("with its colours", colour.range(of: coloured, options: .regularExpression) != nil, colour.suffix(300).debugDescription)

        // The restored panes get copies too; their tab closed, its copies go.
        app.snapshotScrollback(to: crashFile, limit: 10)
        let backCopies = back.terminals.compactMap { app.scrollbackSnapshots.files[ObjectIdentifier($0)] }
        check("a restored pane is copied in its turn", !backCopies.isEmpty)
        app.closeTabsWithoutAsking([back])
        app.saveSession(to: crashFile)
        check("a closed pane's copy is deleted at the next save", backCopies.allSatisfy { Scrollback.file(named: $0) == nil }, "\(backCopies)")

        // Back as the scenario found it: one pane, the configured size.
        app.store.select(tab)
        tab.terminals[1].perform(binding: "reset_font_size")
        app.toggleSplitZoom(tab.terminals[1])
        app.removePane(tab.terminals[1], from: tab)
        check("the split closed again", await eventually(5) { tab.terminals.count == 1 })
    }

    /// Finder's Open With and "New Overterm Tab Here": a folder becomes a
    /// tab; a file opens in the editor, in the tab already in its checkout.
    private func openFromFinderScenario() async {
        let repo = scratch.appendingPathComponent("finderrepo")
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("src"), withIntermediateDirectories: true)
        try? "let x = 1\n".write(to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        let before = app.store.tabs.count

        app.open([repo])
        check("a folder opens as a tab there", app.store.tabs.count == before + 1 && app.store.selected?.workingDirectory == repo.path)
        let repoTab = app.store.selected

        app.open([repo.appendingPathComponent("src/main.swift")])
        check(
            "a file in an open checkout: that tab, in the editor",
            await eventually(3) { self.app.editor?.document.url?.lastPathComponent == "main.swift" }
                && app.store.selected?.id == repoTab?.id && app.store.tabs.count == before + 1)

        let elsewhere = scratch.appendingPathComponent("notes")
        try? FileManager.default.createDirectory(at: elsewhere, withIntermediateDirectories: true)
        try? "hello\n".write(to: elsewhere.appendingPathComponent("todo.md"), atomically: true, encoding: .utf8)
        app.open([elsewhere.appendingPathComponent("todo.md")])
        check(
            "a file elsewhere: a new tab in its folder",
            await eventually(3) { self.app.editor?.document.url?.lastPathComponent == "todo.md" }
                && app.store.selected?.workingDirectory == elsewhere.path)

        // The service Finder calls, with a pasteboard as Finder fills it.
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("overterm-e2e-\(UUID().uuidString)"))
        pasteboard.clearContents()
        let other = scratch.appendingPathComponent("service-dir")
        try? FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
        pasteboard.writeObjects([other as NSURL])
        var error: NSString = ""
        (NSApp.delegate as? AppDelegate)?.newTabHere(pasteboard, userData: nil, error: &error)
        check("New Overterm Tab Here opens one there", app.store.selected?.workingDirectory == other.path, error as String)
        pasteboard.releaseGlobally()
    }

    /// The Sessions panel lists the repository's Claude conversations
    /// (worktrees and subfolders, not look-alike folders), newest first; a
    /// running one switches to its tab, another resumes in a new tab.
    private func sessionsScenario() async {
        let projects = scratch.appendingPathComponent("claude-projects")
        ClaudeUsageReader.projectsDirectory = projects
        let repo = scratch.appendingPathComponent("sessrepo").resolvingSymlinksInPath()
        let worktree = scratch.appendingPathComponent("sessrepo-wt").resolvingSymlinksInPath()
        let lookalike = scratch.appendingPathComponent("sessrepo-other").resolvingSymlinksInPath()
        for dir in [repo.appendingPathComponent("sub"), lookalike] {
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["commit", "-q", "--allow-empty", "-m", "i"], in: repo)
        try? await git(["worktree", "add", "-q", "-b", "feat/s", worktree.path], in: repo)
        let ids = (
            old: "00000000-0000-0000-0000-00000000000a", feature: "00000000-0000-0000-0000-00000000000b",
            sub: "00000000-0000-0000-0000-00000000000c", other: "00000000-0000-0000-0000-00000000000d",
            empty: "00000000-0000-0000-0000-00000000000e"
        )
        func transcript(_ id: String, cwd: URL, title: String?, age: TimeInterval) {
            let folder = projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: cwd.path))
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            var lines = [#"{"type":"user","cwd":"\#(cwd.path)","message":{"role":"user","content":"\#(title ?? "")"}}"#]
            if let title { lines.append(#"{"type":"ai-title","aiTitle":"\#(title)"}"#) } else { lines = [#"{"type":"mode","cwd":"\#(cwd.path)"}"#] }
            let file = folder.appendingPathComponent("\(id).jsonl")
            try? (lines.joined(separator: "\n") + "\n").write(to: file, atomically: true, encoding: .utf8)
            try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(-age)], ofItemAtPath: file.path)
        }
        transcript(ids.old, cwd: repo, title: "Old work", age: 3600)
        transcript(ids.feature, cwd: worktree, title: "Feature work", age: 10)
        transcript(ids.sub, cwd: repo.appendingPathComponent("sub"), title: "Subfolder chat", age: 600)
        transcript(ids.other, cwd: lookalike, title: "Not this repo", age: 5)
        transcript(ids.empty, cwd: repo, title: nil, age: 1)

        app.newTab(in: repo)
        await eventually { self.app.worktrees.worktrees.count == 2 }
        app.refreshSessions()
        let listed = await eventually(5) { self.app.sessions.sessions.count == 3 }
        check(
            "the repo's sessions, newest first", listed && app.sessions.sessions.map(\.id) == [ids.feature, ids.sub, ids.old],
            app.sessions.sessions.map { $0.title ?? $0.id }.joined(separator: ", "))
        check("with their titles and where they ran", app.sessions.sessions.first?.title == "Feature work" && app.sessions.sessions.first?.directory == worktree.path)
        // The row's worktree label: sessrepo-wt starts with "sessrepo" too.
        check(
            "labelled with its own worktree",
            app.sessions.sessions.first.flatMap { Worktree.containing($0.directory, in: self.app.worktrees.worktrees) }?.branch == "feat/s")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            AppEnvironment.defaults.set(SidebarPanel.sessions.rawValue, forKey: SidebarModel.panelKey)
            await pause(1)
            app.captureWindow(to: png)
        }

        // A stand-in `claude --resume <feature>` running in its own tab.
        let script = scratch.appendingPathComponent("claude.sh")
        try? "cd '\(worktree.path)' && exec -a claude /bin/sh -c 'sleep 60; true' --resume \(ids.feature)\n"
            .write(to: script, atomically: true, encoding: .utf8)
        app.newTab(in: worktree)
        guard let claudeTab = app.store.selected else { return check("a tab", false) }
        await run("bash \(script.path) &", timeout: 6) {
            ProcessInspector().tree(root: SurfaceProcesses.shared.loginPID(of: claudeTab.terminal), tag: claudeTab.terminal.processTag)
                .flatMap(\.flattened).contains { $0.maskedCommand.contains("--resume") }
        }
        app.refreshSessions()
        check("the running one is known, by its --resume id", await eventually(5) { self.app.sessions.running[ids.feature] == claudeTab.id })

        guard let feature = app.sessions.sessions.first(where: { $0.id == ids.feature }),
            let old = app.sessions.sessions.first(where: { $0.id == ids.old })
        else { return check("sessions", false) }
        app.store.select(app.store.tabs[0])
        let count = app.store.tabs.count
        app.resume(feature)
        check("clicking it goes to its tab", app.store.selectedID == claudeTab.id && app.store.tabs.count == count)
        app.resume(old, start: false)
        check(
            "another resumes in a new tab, where it ran",
            app.store.tabs.count == count + 1 && app.store.selected?.workingDirectory == repo.path && app.store.selected?.agent == .claude)
        for node in ProcessInspector().tree(root: SurfaceProcesses.shared.loginPID(of: claudeTab.terminal), tag: claudeTab.terminal.processTag)
            .flatMap(\.flattened) where node.name != "login" && node.name != "zsh"
        {
            kill(node.pid, SIGTERM)
        }

        // opencode's, from its own database (the isolated run's fixture, never yours):
        // beside Claude's, newest first, resumed with `opencode --session`.
        await opencodeSessionsChecks(repo: repo)
        // Codex's, from its rollouts (the isolated run's own folder): the filter, the transcript (AGT-N5).
        await codexSessionsChecks(repo: repo)
    }

    /// Usage: what the agents say is left, and what their logs say it
    /// cost. Both are read off files they write themselves — here, files
    /// this scenario writes into its own directories (AppEnvironment keeps
    /// an isolated run away from the real ones).
    private func usageScenario() async {
        let claude = AppEnvironment.claudeConfigFile
        let projects = ClaudeUsageReader.projectsDirectory
        let folder = projects.appendingPathComponent("-tmp-usage")
        let rollouts = AppEnvironment.codexSessionsDirectory.appendingPathComponent("2026/10/15")
        for directory in [folder, rollouts] {
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        check("an isolated run reads its own files, not yours", !claude.path.hasPrefix(FileManager.default.homeDirectoryForCurrentUser.path + "/.claude"))

        // Claude: the limits it caches, and an hour of replies.
        let inFiveHours = Date().addingTimeInterval(5 * 3600)
        let iso = ISO8601DateFormatter()
        iso.formatOptions = [.withInternetDateTime]
        let claudeJSON = """
            {"cachedUsageUtilization":{"fetchedAtMs":\(Int(Date().timeIntervalSince1970 * 1000)),"utilization":{            "five_hour":{"utilization":42,"resets_at":"\(iso.string(from: inFiveHours))"},            "seven_day":{"utilization":7,"resets_at":"\(iso.string(from: inFiveHours.addingTimeInterval(86_400)))"},            "seven_day_opus":null}}}
            """
        try? claudeJSON.write(to: claude, atomically: true, encoding: .utf8)
        let stamp = iso.string(from: Date().addingTimeInterval(-600))
        let reply =
            #"{"type":"assistant","timestamp":"\#(stamp)","message":{"id":"msg_e2e","model":"claude-opus-5","usage":{"input_tokens":1000000,"output_tokens":1000000,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#
        // Written twice, as Claude Code writes a reply once per content
        // block: counted once, or every number here is doubled.
        try? (reply + "\n" + reply + "\n").write(to: folder.appendingPathComponent("session.jsonl"), atomically: true, encoding: .utf8)

        // Codex: one turn, with the server's own limits on it.
        let resets = Int(Date().addingTimeInterval(3600).timeIntervalSince1970)
        let event = #"""
            {"timestamp":"\#(stamp)","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":500,"cached_input_tokens":0,"output_tokens":100,"total_tokens":600},"last_token_usage":{"input_tokens":500,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":100,"total_tokens":600}},"rate_limits":{"primary":{"used_percent":88.0,"window_minutes":300,"resets_at":\#(resets)},"secondary":{"used_percent":9.0,"window_minutes":10080,"resets_at":\#(resets)},"plan_type":"plus"}}}
            """#
        let header = #"{"timestamp":"\#(stamp)","type":"session_meta","payload":{"model":"gpt-5.6-sol","cwd":"/tmp"}}"#
        try? (header + "\n" + event + "\n").write(
            to: rollouts.appendingPathComponent("rollout-2026-10-15T10-00-00-e2e.jsonl"), atomically: true, encoding: .utf8)

        // Nothing is walked while the pane is shut.
        check(
            "an isolated run never runs your own claude for its usage",
            AgentUsageCommand.executableOverride != nil || AgentUsageCommand.executable() == nil,
            AgentUsageCommand.executable()?.path ?? "")
        app.usage.refresh()
        check("the gauge reads the limits without the pane", await eventually(5) { self.app.usage.chipMeter() != nil })
        // The window you are in, not the weekly one that moves slowly:
        // the strip is a glance, and 88% of this session is the news.
        check(
            "and it shows the session you are in", app.usage.chipMeter()?.meter.reading() == "88%",
            "\(app.usage.chipMeter()?.meter as Any)")
        check("which is a session window", app.usage.chipMeter()?.meter.isSession == true)
        check("with nothing counted yet", app.usage.providers.allSatisfy { $0.spend.tokens.total == 0 })

        guard let item = menuItem("View", "Usage") else { return check("View ▸ Usage exists", false) }
        check("View ▸ Usage is ⌥⌘U", item.keyEquivalent == "u" && item.keyEquivalentModifierMask == [.command, .option])
        check("it opens the pane where the changes open", perform(item) && app.diffItem?.isCollapsed == false && app.rightPane.mode == .usage)
        check("and the model is told it is showing", app.usage.visible)
        // AGT-U11: a gauge says its reading, its colour's meaning and its
        // reset in words; the pane's icon buttons have names; so does the strip's gauge.
        if let pane = app.diffItem?.viewController.view {
            Self.accessibilityTree(true)
            let worded = await eventually(6) { Self.accessibilityElement("usage.meter", in: pane)?.text.contains("% used") == true }
            check("each gauge says its reading in words", worded, Self.accessibilityElement("usage.meter", in: pane)?.text ?? "not shown")
            check(
                "the pane's icon buttons have names",
                Self.accessibilityElement("usage.refresh", in: pane)?.text.contains("Refresh Usage") == true
                    && Self.accessibilityElement("usage.close", in: pane)?.text.contains("Close Usage") == true,
                Self.accessibilityElementTexts(pane).prefix(12).joined(separator: " | "))
            if let strip = app.window?.toolbar?.items.first?.view {
                func chip() -> String { Self.accessibilityElement("strip.usage", in: strip)?.text ?? "not shown" }
                check(
                    "the strip's gauge is named Usage and says 88% near the limit",
                    await eventually(6) { chip().contains("Usage") && chip().contains("88% used, near the limit") }, chip())
            }
            Self.accessibilityTree(false)
        }

        check("both agents are found", await eventually(6) { self.app.usage.providers.map(\.provider) == [.claude, .codex] }, "\(app.usage.providers.map(\.provider))")
        let claudeUsage = app.usage.providers.first { $0.provider == .claude }
        check(
            "Claude's windows are read", claudeUsage?.meters.map(\.name) == ["Session", "Week (all models)"],
            "\(claudeUsage?.meters.map(\.name) as Any)")
        check("with its percentage", claudeUsage?.meters.first?.usedPercent == 42)
        // 1 M in and 1 M out of Opus 5 is $5 + $25, and the repeated line
        // must not make it $60.
        check(
            "and a day's spend at list prices", await eventually(6) { (self.app.usage.providers.first { $0.provider == .claude }?.spend.dollars ?? 0) == 30 },
            "\(claudeUsage?.spend as Any)")
        let codex = app.usage.providers.first { $0.provider == .codex }
        check("Codex's plan comes off its rollout", codex?.plan == "plus")
        check("its windows too", codex?.meters.map(\.name).sorted() == ["5-hour", "Weekly"], "\(codex?.meters.map(\.name) as Any)")
        check("and the five-hour one is the session", codex?.meters.first { $0.isSession }?.name == "5-hour")
        check("and the turn's own tokens, not the session's running total", codex?.spend.tokens.total == 600, "\(codex?.spend.tokens as Any)")
        // AGT-U10: the agents without a card are said, opencode and pi
        // plainly not readable.
        let missing = UsageReadability.missing(shown: app.usage.providers.map(\.provider))
        check("opencode, pi and Gemini CLI have no card and say why", missing.map(\.agent) == [.opencode, .pi, .gemini], "\(missing.map(\.agent))")
        if let view = app.diffItem?.viewController.view {
            Self.accessibilityTree(true)
            check(
                "…drawn under the cards: \"usage not readable\"",
                await eventually(5) {
                    Self.accessibilityElementTexts(view).contains { $0 == UsageReadability.line(.pi).text }
                        && Self.accessibilityElementTexts(view).contains { $0 == UsageReadability.line(.opencode).text }
                })
            Self.accessibilityTree(false)
        }
        await usageBreakdownChecks()

        app.toggleDiff(nil)
        check("closing the pane stops the walking", !app.usage.visible && app.diffItem?.isCollapsed == true)
    }

    /// Settings ▸ Themes: the gallery. Every theme on this Mac — the ones
    /// Ghostty ships, the ones we bundle beside them, the user's own — each
    /// read from its file so it can be drawn rather than named. Picking one
    /// reaches the terminals that are already open, and a pair of them
    /// follows macOS between light and dark.
    private func themesScenario() async {
        let settings = Settings.shared
        let catalog = ThemeCatalog.shared
        await settledPrompt()
        func overrides() -> String { (try? String(contentsOf: Settings.ghosttyOverridesFile, encoding: .utf8)) ?? "" }
        /// The terminal's background as the theme file writes it.
        func background() -> String {
            let colour = GhosttyRuntime.shared.backgroundColor.usingColorSpace(.sRGB) ?? .black
            return String(
                format: "#%02x%02x%02x", Int((colour.redComponent * 255).rounded()), Int((colour.greenComponent * 255).rounded()),
                Int((colour.blueComponent * 255).rounded()))
        }

        (NSApp.delegate as? AppDelegate)?.showSettings(nil)
        app.settingsPage.show(.themes)
        check("Themes is a page of its own", app.settingsPage.section == .themes)

        catalog.load()
        check("the catalogue reads them off disk", await eventually(5) { catalog.isLoaded }, "\(catalog.entries.count)")
        check("Ghostty's own are there", catalog.theme(named: "Dracula") != nil)
        check("and the ones we fetched beside them", catalog.theme(named: "Claude Dark") != nil, "\(catalog.entries.count) themes")
        check("all of them", catalog.entries.count >= 473, "\(catalog.entries.count)")
        // Drawn from the file, which is what makes 473 previews free.
        let claude = catalog.theme(named: "Claude Dark")
        check("each with its colours", claude?.background == ThemeColor("#262624") && claude?.isDark == true, "\(claude?.background as Any)")

        // The gallery opens on ten of them; the catalogue is a click away.
        check("it opens on the popular ten", app.settingsPage.themeShowing == .popular)
        let ten = ThemeCatalog.filter(catalog.entries, search: "", showing: .popular)
        check("which are ten, and all there", ten.count == 10, "\(ten.map(\.id))")
        check("in the order the list names them", ten.map(\.id) == ThemeCatalog.popular, "\(ten.map(\.id))")
        let dark = ThemeCatalog.filter(catalog.entries, search: "", showing: .dark).count
        let light = ThemeCatalog.filter(catalog.entries, search: "", showing: .light).count
        check("dark and light split the lot", dark > 200 && light > 50 && dark + light == catalog.entries.count, "\(dark) dark, \(light) light")
        check(
            "and the search is by name",
            // Ghostty 1.4 ships "Claude" too, a light one, beside ours.
            Set(ThemeCatalog.filter(catalog.entries, search: " CLAUDE ", showing: .light).map(\.id)).isSuperset(of: ["Claude Light"])
                && ThemeCatalog.filter(catalog.entries, search: " CLAUDE ", showing: .light).allSatisfy { $0.id.localizedCaseInsensitiveContains("claude") },
            "\(ThemeCatalog.filter(catalog.entries, search: " CLAUDE ", showing: .light).map(\.id))")

        // Picking one is the only way to judge it: it applies at once.
        settings.set("appearance.theme", .string("Claude Dark"))
        check("picking one writes the Ghostty override", await eventually(3) { overrides().contains("theme = \"Claude Dark\"") }, overrides())
        check("and the open terminals take it", await eventually(3) { background() == "#262624" }, background())
        // Not just the config: a surface keeps the one it was made with
        // until it is handed another, so a theme used to show up only in
        // the next tab.
        check(
            "the surfaces already open are handed the new config",
            await eventually(3) { app.store.tabs.allSatisfy { $0.terminals.allSatisfy { $0.appliedConfigs > 0 } } },
            "\(app.store.tabs.flatMap(\.terminals).map(\.appliedConfigs))")

        // SET-U7: each card is one button VoiceOver names — its name, its
        // kind, picked or not — with its menu's verbs as its actions.
        Self.accessibilityTree(true)
        await pause(0.5)
        let picked = app.settingsView.flatMap { Self.accessibilityActions("theme.Claude Dark", in: $0) }
        check("a card says its name, its kind and that it is the one picked", picked?.text.contains("Claude Dark, dark, selected") == true, "\(picked as Any)")
        check("and offers its menu's verbs to VoiceOver", picked?.actions.contains("Duplicate and Edit…") == true, "\(picked?.actions ?? [])")
        let other = app.settingsView.flatMap { Self.accessibilityActions("theme.Dracula", in: $0) }
        check(
            "another, bundled and not picked, says so, with no Edit or Delete",
            other?.text.contains("Dracula, dark") == true && other?.text.contains("selected") == false && other?.actions.contains("Delete…") == false,
            "\(other as Any)")
        // SET-U6: a pick from the page can be taken back — Back beside the
        // current card goes to the theme before, and is a pick itself.
        app.settingsPage.setTheme("Dracula", in: .dark, settings: settings)
        check("a pick from the page remembers the theme before it", app.settingsPage.themeHistory.previous(in: .dark) == "Claude Dark")
        let back = await eventually(3) { self.app.settingsView.map { Self.accessibilityPress("themes.back.dark", in: $0, press: false) } ?? false }
        check("and the current card offers Back to it", back)
        _ = app.settingsView.map { Self.accessibilityPress("themes.back.dark", in: $0) }
        check("Back puts it back", await eventually(3) { settings.value("appearance.theme")?.string == "Claude Dark" }, "\(settings.value("appearance.theme") as Any)")
        check("and a second Back would go forward again", app.settingsPage.themeHistory.previous(in: .dark) == "Dracula")
        Self.accessibilityTree(false)

        // The chrome is drawn from the terminal's theme, and used to wait
        // for the next launch to say so.
        check(
            "the window itself takes the theme's colours", await eventually(3) { self.app.window?.backgroundColor == self.app.theme?.winNS },
            "\(app.window?.backgroundColor as Any) vs \(app.theme?.winNS as Any)")
        check("and the chrome is dressed as dark", app.theme?.isDark == true)
        // The title bar's material is AppKit's to paint, in the window's
        // appearance: left to the system's, a dark terminal wore a white
        // header all through a light-mode afternoon.
        check("the title bar is told which it is", app.window?.appearance?.name == .darkAqua, "\(app.window?.appearance?.name as Any)")
        check(
            "the cards are repainted with it",
            app.split.splitViewItems.compactMap { $0.viewController.view as? CardColumn }.count >= 2
                && app.sidebarCardFill == app.theme?.cardNS, "\(app.sidebarCardFill as Any)")
        // A light theme is the other way round, and the chrome follows it.
        settings.set("appearance.theme", .string("Claude Light"))
        check("a light theme turns the chrome light", await eventually(3) { self.app.theme?.isDark == false })
        check("and the window with it", app.window?.backgroundColor == app.theme?.winNS)
        check("the title bar too", app.window?.appearance?.name == .aqua, "\(app.window?.appearance?.name as Any)")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            await pause(0.6)
            app.captureWindow(to: (png as NSString).deletingPathExtension + "-light.png")
        }
        // The editor keeps its own vocabulary for the same colours.
        let file = out("themed.swift")
        try? "let hello = \"hi\"\n".write(to: file, atomically: true, encoding: .utf8)
        app.openInEditor(file)
        check("a file opens in the editor", await eventually(3) { self.app.editor?.document.url == file })
        check("painted light with everything else", app.editor?.theme.isDark == false, "\(app.editor?.theme.isDark as Any)")
        settings.set("appearance.theme", .string("Claude Dark"))
        check(
            "and it follows the theme where it stands", await eventually(3) { self.app.editor?.theme.isDark == true },
            "\(app.editor?.theme.background as Any)")
        check("and back", await eventually(3) { self.app.theme?.isDark == true })

        // As it is done: the page closed, the terminal in hand, a theme
        // changed from the palette or a hand-edited settings.json. Every
        // view around the terminal is redrawn — and must not take the
        // keyboard off it, which a SwiftUI root rebuilt under a text field
        // has done before.
        app.closeOverlay(.settings)
        settings.set("appearance.theme", .string("Claude Light"))
        check("a theme set while the page is closed still arrives", await eventually(3) { self.app.theme?.isDark == false })
        await runAndExpect(
            "echo themed > \(out("themed").path)", file: out("themed"), content: "themed",
            "and the keyboard is still the terminal's")
        settings.set("appearance.theme", .string("Claude Dark"))

        // The pair: one line, which Ghostty switches between as macOS does.
        app.settingsPage.themeSlot = .light
        settings.set("appearance.themeLight", .string("Claude Light"))
        settings.set("appearance.followSystemAppearance", .bool(true))
        check(
            "a light theme beside it is one line", await eventually(3) { overrides().contains("theme = light:Claude Light,dark:Claude Dark") },
            overrides())
        // libghostty resolves a pair per surface, not into the config, so
        // the chrome reads the theme file itself; this is what the window
        // around the terminal will be dressed in.
        let systemIsDark = NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        check(
            "and the half for this appearance is the one the chrome takes",
            await eventually(3) { background() == (systemIsDark ? "#262624" : "#faf9f5") }, "\(background()), system dark: \(systemIsDark)")

        // Unset: back to whatever the user's own Ghostty config says.
        settings.set("appearance.followSystemAppearance", nil)
        settings.set("appearance.themeLight", nil)
        settings.set("appearance.theme", nil)
        check("and unset leaves your own Ghostty config in charge", await eventually(3) { !overrides().contains("theme") }, overrides())
    }

    /// Settings (⌘,): a tab, as Warp's; settings.json behind it, as VS
    /// Code's — the page and the file edited by hand both apply at once, the
    /// file keeps what a person wrote, and one that doesn't parse is never
    /// written over. Appearance reaches terminals already open; General and
    /// Agents change what tabs and New Task do; Keyboard Shortcuts rebinds
    /// menus and Ghostty's keys.
    private func settingsScenario() async {
        let settings = Settings.shared
        let keys = Keybindings.shared
        await settledPrompt()
        guard let tab = app.store.selected, let surface = tab.terminal.surface else { return check("a tab", false) }
        func fileText() -> String { (try? String(contentsOf: settings.url, encoding: .utf8)) ?? "" }
        func overrides() -> String { (try? String(contentsOf: Settings.ghosttyOverridesFile, encoding: .utf8)) ?? "" }

        // The tab.
        (NSApp.delegate as? AppDelegate)?.showSettings(nil)
        check("⌘, opens the Settings tab", app.store.settingsOpen && app.store.settingsShowing && app.settingsView?.isHidden == false)
        check("the terminal tab under it isn't drawn selected, but still is", app.store.selectedID == tab.id)
        app.settingsPage.search = "theme"
        // Themes first; Editor too, for its Colours (`editor.theme`: the
        // terminal theme's colours for the code).
        check("its search finds Themes by a setting in it", app.settingsPage.sections == [.themes, .editor], "\(app.settingsPage.sections)")
        app.settingsPage.search = "split"
        check("and Keyboard Shortcuts by a command", app.settingsPage.sections.contains(.shortcuts), "\(app.settingsPage.sections)")
        app.settingsPage.search = "kubeconfig"
        check("and Kubernetes by its kubeconfigs", app.settingsPage.sections.contains(.kubernetes), "\(app.settingsPage.sections)")
        app.settingsPage.search = "kubectl"
        check("and by which kubectl its proxies run", app.settingsPage.sections.contains(.kubernetes), "\(app.settingsPage.sections)")
        await accessibilitySettingsChecks()
        await agentTableChecks()
        app.settingsPage.search = ""
        app.settingsPage.show(.kubernetes)
        await pause(0.3)
        check("Kubernetes' page shows", app.settingsPage.section == .kubernetes && app.settingsView?.isHidden == false)
        // This Mac's current context is production: an isolated run sees no
        // kubeconfig of the user's — not ~/.kube/config, not the setting's.
        check(
            "an isolated run reads no kubeconfig of the user's",
            AppEnvironment.guardsKubeconfig && AppEnvironment.kubeconfigs(extra: ["~/.kube/config"]).isEmpty
                && KubeContextList.fromEnvironment(extra: ["~/.kube/config"], settings: [:]).contexts.isEmpty)
        // So no proxy can start: the planner refuses before it asks for a kubectl.
        let noProxy = await Task.detached {
            do {
                _ = try await KubeProxyPlanner().plan(
                    KubeContext(
                        name: "fake-dev", cluster: "fake", server: nil, namespace: nil, user: "u", auth: nil, file: nil, contextClass: .remote,
                        settings: KubeContextSettings()),
                    configuration: KubeProxies.Configuration(extraKubeconfigs: ["~/.kube/config"]), serverMinor: nil)
                return false
            } catch {
                return (error as? KubeProxyProblem) == .noKubeconfig
            }
        }.value
        check("and starts no kubectl proxy without OVERTERM_KUBECONFIG", noProxy)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            app.settingsPage.show(.appearance)
            await pause(0.8)
            app.captureWindow(to: png)
        }

        // A value from the page reaches open terminals, through settings.json.
        let configured = GhosttyRuntime.shared.configNumber("font-size") ?? 13
        let before = ghostty_surface_size(surface).cell_width_px
        settings.set("appearance.fontSize", .int(Int(configured) + 8))
        let grew = await eventually(4) { ghostty_surface_size(surface).cell_width_px > before }
        check("a font size reaches the terminal already open", grew, "\(before) → \(ghostty_surface_size(surface).cell_width_px)")
        check("settings.json holds it", fileText().contains("\"appearance.fontSize\": \(Int(configured) + 8)"), fileText())
        check("written as a Ghostty override", overrides().contains("font-size = \(Int(configured) + 8)"), overrides())
        settings.set("appearance.fontSize", nil)
        check(
            "Reset hands it back to the Ghostty config",
            // The overrides file stays: the keys the menu takes off Ghostty
            // are written there too, and they are not settings.
            await eventually(4) { ghostty_surface_size(surface).cell_width_px == before }
                && !fileText().contains("appearance.fontSize") && !overrides().contains("font-size"),
            fileText() + " / " + overrides())

        // settings.json by hand: applies at once, and keeps its comments when the page changes something.
        try? "{\n  // mine\n  \"appearance.unfocusedPaneDim\": 0.6\n}\n".write(to: settings.url, atomically: true, encoding: .utf8)
        check(
            "a hand edit applies at once (the pane dim)",
            await eventually(4) { abs((self.app.host(of: tab)?.dimColor.alphaComponent ?? 0) - 0.6) < 0.01 })
        await heldSettingsChecks()
        await securityPatchSettingsChecks()
        settings.set("general.newTabDirectory", .string("home"))
        check(
            "the page edits the file in place, comments kept",
            fileText().contains("// mine") && fileText().contains("\"general.newTabDirectory\": \"home\"")
                && fileText().contains("\"appearance.unfocusedPaneDim\": 0.6"), fileText())

        // New tabs open at home, not in the current tab's folder.
        let folder = scratch.appendingPathComponent("somewhere")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        app.newTab(in: folder)
        check("a new tab comes out from under Settings", !app.store.settingsShowing && app.store.settingsOpen && app.settingsView?.isHidden == true)
        app.newTab(nil)
        check(
            "New tabs open in: Home",
            app.store.selected?.workingDirectory == FileManager.default.homeDirectoryForCurrentUser.path,
            app.store.selected?.workingDirectory ?? "nil")

        // A file that doesn't parse: the last good settings stay, it isn't written over.
        let broken = "{\n  \"general.newTabDirectory\": \"current\",\n  oops\n"
        try? broken.write(to: settings.url, atomically: true, encoding: .utf8)
        check("a broken file is reported", await eventually(4) { settings.problems.first?.contains("doesn't parse") == true }, "\(settings.problems)")
        check("and the last good settings stay", settings.newTabDirectory == .home)
        settings.set("general.confirmClose", .string("whenRunning"))
        check("the page doesn't write over it", fileText() == broken, fileText())
        settings.save(text: "{\n  \"general.confirmClose\": \"whenRunning\",\n  \"general.nonsense\": 1\n}\n")
        check(
            "saved from the JSON view: what is good applies, the rest is listed",
            settings.confirmClose == .whenRunning && settings.newTabDirectory == .current
                && settings.problems.contains { $0.contains("general.nonsense") }, "\(settings.problems)")

        // Ask before closing: only when something runs — an idle tab just closes.
        guard let idle = app.store.selected else { return check("a tab to close", false) }
        await settledPrompt()
        let count = app.store.tabs.count
        app.closeTab(idle)
        check(
            "an idle tab closes without asking", await eventually(2) { self.app.store.tabs.count == count - 1 } && window.attachedSheet == nil)
        // Ghostty's own close_tab binding, from inside the terminal it closes,
        // with nothing to ask: must not free the surface mid-callback.
        app.newTab(nil)
        await settledPrompt()
        if let bound = app.store.selected {
            let before = app.store.tabs.count
            bound.terminal.perform(binding: "close_tab")
            check(
                "Ghostty's close_tab closes an idle tab, and the app lives",
                await eventually(3) { self.app.store.tabs.count == before - 1 && !self.app.store.tabs.contains { $0.id == bound.id } })
        }
        settings.set("general.confirmClose", nil)
        if let another = app.store.selected {
            app.closeTab(another)
            check("Always asks again", await eventually(2) { self.window.attachedSheet != nil })
            clickSheetButton("Cancel")
        }

        // Agents ▸ New Task's worktrees inside the repository, locally ignored.
        let repo = scratch.appendingPathComponent("taskrepo")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["commit", "-q", "--allow-empty", "-m", "i"], in: repo)
        settings.set("agents.worktreeLocation", .string("inside"))
        do {
            try await app.createTask(repo: repo, branch: "feat/inside", base: "main", agent: nil)
        } catch {
            check("New Task creates it", false, error.localizedDescription)
        }
        let inside = repo.appendingPathComponent(".worktrees/feat-inside").standardizedFileURL.path
        check("New Task's worktree goes inside the repository", app.store.selected?.workingDirectory == inside, app.store.selected?.workingDirectory ?? "nil")
        let status = (try? await Git.run(["status", "--porcelain"], in: repo)) ?? "?"
        check("and the main checkout stays clean", status.isEmpty, status)
        settings.set("agents.worktreeLocation", nil)

        // Keyboard Shortcuts: a menu command moves to a new key; Ghostty lets go of both.
        let diagnosticsBefore = GhosttyRuntime.shared.configDiagnostics
        guard let newTab = KeyCommands.byID["tabs.new"], let splitRight = KeyCommands.byID["splits.right"],
            let clear = KeyCommands.byID["terminal.clear"]
        else { return check("the commands", false) }
        check("a menu item starts with its command's key", menuItem("tabs.new")?.keyEquivalent.lowercased() == "t")
        // A key nobody has: AppKit takes one off the item that had it first
        // (⌘Y became Browser History's).
        keys.set(newTab, to: KeyCombo("cmd+u"))
        check(
            "a new key goes on the menu item", menuItem("tabs.new")?.keyEquivalent.lowercased() == "u",
            menuItem("tabs.new")?.keyEquivalent ?? "nil")
        let bindings = (try? String(contentsOf: keys.url, encoding: .utf8)) ?? ""
        check("keybindings.json holds it", bindings.contains("{ \"key\": \"cmd+u\", \"command\": \"tabs.new\" }"), bindings)
        check(
            "Ghostty lets go of the old key and the new one",
            await eventually(3) { overrides().contains("keybind = super+t=unbind") && overrides().contains("keybind = super+u=unbind") },
            overrides())
        // A terminal-only command is bound in Ghostty itself.
        keys.set(clear, to: KeyCombo("ctrl+alt+l"))
        check(
            "a terminal command's new key is Ghostty's",
            await eventually(3) {
                GhosttyRuntime.shared.trigger(for: "clear_screen").flatMap(KeyCombo.init(trigger:)) == KeyCombo("ctrl+alt+l")
            }, overrides())
        // Removed: no key at all.
        keys.set(splitRight, to: nil)
        check("a removed shortcut leaves the menu item without one", menuItem("splits.right")?.keyEquivalent == "")
        check(
            "and Ghostty's binding goes too",
            await eventually(3) { GhosttyRuntime.shared.trigger(for: "new_split:right").flatMap(KeyCombo.init(trigger:)) == nil })
        check(
            "Ghostty takes the lines without complaint", GhosttyRuntime.shared.configDiagnostics == diagnosticsBefore,
            GhosttyRuntime.shared.configDiagnostics.joined(separator: " | "))
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            app.openSettings(.shortcuts)
            await pause(0.8)
            app.captureWindow(to: png.replacingOccurrences(of: ".png", with: "-shortcuts.png"))
        }
        // The JSON view shows the section's file, as saved.
        app.openSettings(.general)
        app.settingsPage.mode = .json
        check(
            "JSON shows settings.json itself", await eventually(2) { self.app.settingsPage.draft == fileText() },
            app.settingsPage.draft ?? "nil")
        app.settingsPage.show(.shortcuts)
        app.settingsPage.mode = .json
        check(
            "and Keyboard Shortcuts' JSON is keybindings.json",
            await eventually(2) { self.app.settingsPage.draft?.contains("\"command\": \"tabs.new\"") == true })
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.6)
            app.captureWindow(to: png.replacingOccurrences(of: ".png", with: "-json.png"))
        }
        app.settingsPage.show(.general)
        keys.resetAll()
        check(
            "Reset All puts the defaults back",
            await eventually(3) {
                self.menuItem("tabs.new")?.keyEquivalent.lowercased() == "t"
                    && self.menuItem("splits.right")?.keyEquivalent.lowercased() == "d"
                    // Only the unbinds the defaults themselves need are
                    // left: nothing anyone chose.
                    && !overrides().contains("=new_tab") && !overrides().contains("=new_split")
            }, overrides())

        await settingsPageChecks()

        // Clicking the terminal tab uncovers it; ⌘W on the Settings tab closes only that.
        app.openSettings()
        let tabs = app.store.tabs.count
        app.closeSelectedTab(nil)
        check(
            "⌘W closes the Settings tab, not a terminal one",
            !app.store.settingsOpen && app.settingsView?.isHidden == true && app.store.tabs.count == tabs && window.attachedSheet == nil)
        settings.save(text: "{\n}\n")
    }

    func menuItem(_ id: String) -> NSMenuItem? {
        func find(_ menu: NSMenu?) -> NSMenuItem? {
            for item in menu?.items ?? [] {
                if item.identifier?.rawValue == id { return item }
                if let found = find(item.submenu) { return found }
            }
            return nil
        }
        return find(NSApp.mainMenu)
    }

    /// Settings ▸ About: a newer release (a stand-in gh answering for
    /// GitHub) shows as available — a chip in the title bar too — and
    /// downloads; none published yet is "up to date"; this version's
    /// changelog entry is in the app.
    private func updatesScenario() async {
        let log = scratch.appendingPathComponent("gh-updates.log")
        let mode = scratch.appendingPathComponent("gh-mode")
        let gh = scratch.appendingPathComponent("gh")
        try? #"""
        #!/usr/bin/python3
        import json, os, sys
        args = sys.argv[1:]
        open("\#(log.path)", "a").write(" ".join(args) + "\n")
        mode = open("\#(mode.path)").read().strip() if os.path.exists("\#(mode.path)") else "newer"
        if args[:1] == ["api"] and args[1].endswith("/releases/latest"):
            if mode == "none":
                sys.stderr.write("gh: Not Found (HTTP 404)\n"); sys.exit(1)
            if mode == "signedout":
                sys.stderr.write("To get started with GitHub CLI, please run:  gh auth login\n"); sys.exit(4)
            print(json.dumps({"tag_name": "v99.0.0", "html_url": "https://example.invalid/v99.0.0",
                              "assets": [{"name": "Overterm-99.0.0.dmg"}]}))
        elif args[:2] == ["release", "download"]:
            folder = args[args.index("-D") + 1]
            open(os.path.join(folder, "Overterm-99.0.0.dmg"), "w").write("dmg")
        else:
            sys.stderr.write("fake gh: unexpected %s\n" % args); sys.exit(2)
        """#.write(to: gh, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        defer { GitHub.executableOverride = nil }
        let updates = UpdateChecker.shared

        await updates.check()
        check("a newer release shows as available", updates.available?.version == "99.0.0", "\(updates.state)")
        let asked = (try? String(contentsOf: log, encoding: .utf8)) ?? ""
        check("asked for the release repository's latest", asked.contains("api repos/\(UpdateChecker.repository)/releases/latest"), asked)

        (NSApp.delegate as? AppDelegate)?.checkForUpdates(nil)
        check(
            "Check for Updates opens the Settings tab on About",
            await eventually(3) { self.app.settingsPage.section == .about && self.app.store.settingsShowing })
        await eventually(3) { updates.available != nil }
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.8)
            app.captureWindow(to: png)
        }

        if let release = updates.available {
            let downloads = scratch.appendingPathComponent("Downloads")
            try? FileManager.default.createDirectory(at: downloads, withIntermediateDirectories: true)
            await updates.download(release, into: downloads)
            check(
                "Download fetches its DMG",
                updates.state == .downloaded(downloads.appendingPathComponent("Overterm-99.0.0.dmg"))
                    && FileManager.default.fileExists(atPath: downloads.appendingPathComponent("Overterm-99.0.0.dmg").path), "\(updates.state)")
            // SET-G3: this release publishes no SHA-256, so it opens said unchecked.
            check(
                "a release with no SHA-256 opens, said unchecked", updates.downloadCheck == .unpublished,
                String(describing: updates.downloadCheck))
        }

        try? "none".write(to: mode, atomically: true, encoding: .utf8)
        await updates.check()
        check("no release yet reads as up to date", updates.state == .upToDate, "\(updates.state)")

        // SET-U12: gh signed out is said once, beside the switch, not in red
        // below; a Homebrew install is offered its upgrade line, typed, never run.
        try? "signedout".write(to: mode, atomically: true, encoding: .utf8)
        await updates.check()
        check("a signed-out gh is told apart from a failure", updates.ghProblem == .signedOut, "\(updates.state)")
        updates.caskroomOverride = "/opt/homebrew/Caskroom/overterm"
        app.settingsPage.show(.about)
        Self.accessibilityTree(true)
        if let root = app.settingsView {
            check(
                "About says it beside the update switch",
                await eventually(3) { Self.accessibilityElement("about.updates.gh", in: root)?.text.contains("gh auth login") == true },
                "\(Self.accessibilityElement("about.updates.gh", in: root) as Any)")
            // The recorder gets the request the real path opens: its `run`
            // flag is what types the line rather than running it.
            var typed: [ActivityTerminalRequest] = []
            app.settingsTabRecorder = { typed.append($0) }
            let pressed = await eventually(3) { Self.accessibilityPress("about.updates.brew", in: root, press: false) }
            _ = Self.accessibilityPress("about.updates.brew", in: root)
            check(
                "a cask install's Upgrade in a Tab types brew upgrade, not run",
                pressed && typed.map(\.command) == [UpdateChecker.brewUpgrade] && typed.allSatisfy { !$0.run }, "\(typed)")
            app.settingsTabRecorder = nil
        } else {
            check("the Settings page", false)
        }
        Self.accessibilityTree(false)
        updates.caskroomOverride = nil
        try? "none".write(to: mode, atomically: true, encoding: .utf8)
        await updates.check()
        check("a check that reaches GitHub forgets it", updates.ghProblem == nil, "\(updates.state)")

        let entry = Changelog.bundled.map { Changelog.entry(for: updates.currentVersion, in: $0) } ?? []
        check("the app carries this version's changelog entry", !entry.isEmpty, "\(updates.currentVersion): \(entry)")
        (NSApp.delegate as? AppDelegate)?.showChangelog(nil)
        check("View Latest Changelog opens it", await eventually(2) { ChangelogWindowController.shared.window?.isVisible == true })
        ChangelogWindowController.shared.window?.close()
        await pause(0.3)
        // Closed, it opens again — About's button is pressed more than once.
        ChangelogWindowController.shared.show()
        check("and again once closed", await eventually(2) { ChangelogWindowController.shared.window?.isVisible == true })
        ChangelogWindowController.shared.window?.close()

        // About ▸ Acknowledgements: the bundled list, each with its licence.
        check("the app carries its acknowledgements", Acknowledgement.load().count > 50, "\(Acknowledgement.load().count)")
        check("Ghostty's licence among them", Acknowledgement.load().first { $0.name == "Ghostty" }?.text().contains("MIT License") == true)
        AcknowledgementsWindowController.shared.show()
        check("Acknowledgements opens", await eventually(2) { AcknowledgementsWindowController.shared.window?.isVisible == true })
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty,
            let view = AcknowledgementsWindowController.shared.window?.contentView
        {
            await pause(0.6)
            if let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                view.cacheDisplay(in: view.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: (png as NSString).deletingPathExtension + "-acknowledgements.png"))
            }
        }
        AcknowledgementsWindowController.shared.window?.close()
        app.closeOverlay(.settings)
        await menusAndWhatsNewChecks()
    }

    /// How heavy Overterm is to live in: idle with ten tabs (two split),
    /// then a flood of output. Measures this process's CPU time, its memory
    /// footprint, and the longest the main thread went without running a
    /// 50 ms timer — what you'd feel as a hitch.
    /// Throughput, as the terminal benchmarks measure it: how fast the pty
    /// is drained, in one window with one tab — what another terminal is
    /// opened to do, so the numbers can be put beside each other. The
    /// `performance` scenario runs the same three with ten tabs open, which
    /// is the more honest number for this app and the less comparable one.
    private func throughputScenario() async {
        let fullSpeed = Self.measuredAtFullSpeed()
        defer { ProcessInfo.processInfo.endActivity(fullSpeed) }
        await settledPrompt()
        await pause(1)
        let stalls = StallMeter()
        await measureThroughput(stalls)
        stalls.stop()
    }

    /// The three floods every terminal benchmark runs, and what they cost.
    /// Notes, not thresholds: the numbers are the machine's as much as the
    /// app's, and a loaded Mac would fail a limit that means nothing. What
    /// is checked is that the window still answers while they pour in.
    private func measureThroughput(_ stalls: StallMeter) async {
        let plain = scratch.appendingPathComponent("plain.txt")
        let line = String(String(repeating: "lorem ipsum dolor sit amet consectetur ", count: 2).prefix(78)) + "\n"
        try? Data(String(repeating: line, count: 10 * 1024 * 1024 / line.utf8.count).utf8).write(to: plain)
        let colourful = scratch.appendingPathComponent("ansi.txt")
        var sgr = ""
        for i in 0..<12000 {
            for cell in 0..<20 { sgr += "\u{1B}[38;5;\((i + cell) % 256);48;5;\((i * 3 + cell) % 256)mlorem" }
            sgr += "\u{1B}[0m\n"
        }
        try? Data(sgr.utf8).write(to: colourful)
        // The grid is the work: a wider pane has more cells to draw, and a
        // number without it can't be compared with another terminal's.
        var grid = "?"
        if let pane = app.store.selected?.terminal {
            grid = "\(Int(pane.bounds.width / max(pane.cellSize.width, 1)))×\(pane.rowCount)"
        }
        let runs: [(String, String, Double)] = [
            ("300 000 lines", "seq 1 300000", 300_000 * 7 / 1_048_576.0),
            ("10 MB of plain text", "cat \(plain.path)", Double((try? Data(contentsOf: plain).count) ?? 0) / 1_048_576),
            ("5 MB of coloured cells", "cat \(colourful.path)", Double((try? Data(contentsOf: colourful).count) ?? 0) / 1_048_576),
        ]
        for (name, command, megabytes) in runs {
            stalls.reset()
            // The shell times itself, as it would in any other terminal:
            // typing the command and noticing the file it writes costs the
            // better part of a second here, and that is this harness's, not
            // the terminal's. What is left is what the other terminal's
            // `time` would have printed.
            await runAndExpect(
                "zmodload zsh/datetime; t=$EPOCHREALTIME; \(command); print $((EPOCHREALTIME-t)) > \(out("flow").path)",
                file: out("flow"), content: nil, name)
            let seconds = Double((try? String(contentsOf: out("flow"), encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "") ?? 0
            guard seconds > 0 else {
                // The command never ran (the harness retypes after 8 s and
                // can lose a race): a lost measurement, not a slow one.
                note("\(name): no measurement — the command was lost, not slow")
                continue
            }
            note(
                String(
                    format: "%@ in %.2f s (%.1f MB/s) at %@ cells, worst stall %.0f ms", name, seconds, megabytes / seconds, grid,
                    stalls.worst * 1000))
            check("the window answers while \(name) floods it (< 400 ms)", stalls.worst < 0.4, String(format: "%.0f ms", stalls.worst * 1000))
            try? FileManager.default.removeItem(at: out("flow"))
        }
    }

    private func performanceScenario() async {
        let fullSpeed = Self.measuredAtFullSpeed()
        defer { ProcessInfo.processInfo.endActivity(fullSpeed) }
        await settledPrompt()
        for i in 0..<9 {
            app.newTab(nil)
            if i == 3 || i == 6 { app.splitRight(nil) }
        }
        await settledPrompt()
        await pause(3)  // shells started, first prompts drawn, polls warmed up

        let stalls = StallMeter()
        let cpu0 = Self.cpuSeconds()
        let wall0 = Date()
        await pause(20)
        let idleCPU = (Self.cpuSeconds() - cpu0) / Date().timeIntervalSince(wall0) * 100
        let idleStall = stalls.worst
        let footprint = Self.footprintMB()
        note(
            String(
                format: "idle, %d tabs / %d panes: CPU %.2f%%, footprint %.0f MB, worst main-thread stall %.0f ms, window %@",
                app.store.tabs.count, app.store.tabs.map(\.terminals.count).reduce(0, +), idleCPU, footprint, idleStall * 1000,
                app.window?.occlusionState.contains(.visible) == true ? "on screen" : "covered"))
        check("idle with ten tabs costs little CPU (< 3%)", idleCPU < 3, String(format: "%.2f%%", idleCPU))
        check("and never stalls the main thread (< 150 ms)", idleStall < 0.15, String(format: "%.0f ms", idleStall * 1000))
        check("in a sane amount of memory (< 900 MB)", footprint < 900, String(format: "%.0f MB", footprint))

        // Five agents at work (as OSC 9;4 marks them): their tabs animate.
        let working = app.store.tabs.suffix(5)
        for tab in working { tab.activity.handle(.progress(active: true, failed: false), visible: false) }
        await pause(1)
        let busy0 = Self.cpuSeconds()
        let busyWall0 = Date()
        await pause(10)
        let busyCPU = (Self.cpuSeconds() - busy0) / Date().timeIntervalSince(busyWall0) * 100
        note(String(format: "five working tabs: CPU %.2f%%", busyCPU))
        check("five working agents' tabs cost little CPU (< 5%)", busyCPU < 5, String(format: "%.2f%%", busyCPU))
        for tab in working { tab.activity.handle(.progress(active: false, failed: false), visible: true) }

        // A tab in ~ watches everything under it, and ~/Library never stops
        // changing: events for folders nobody opened must cost nearly nothing.
        let churnRoot = scratch.appendingPathComponent("churn")
        let folders = (0..<200).map { churnRoot.appendingPathComponent("d\($0)") }
        for folder in folders { try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        app.newTab(in: churnRoot)
        await eventually(5) { self.app.tree.root?.lastPathComponent == "churn" }
        await pause(1)
        // Written from another process, so this one's CPU is the watching alone.
        let churning = Process()
        churning.executableURL = URL(fileURLWithPath: "/bin/sh")
        churning.arguments = ["-c", "i=0; while :; do echo x > d$((i % 200))/f$((i % 7)); i=$((i + 1)); done"]
        churning.currentDirectoryURL = churnRoot
        try? churning.run()
        let churn0 = Self.cpuSeconds()
        let churnWall0 = Date()
        await pause(8)
        let churnCPU = (Self.cpuSeconds() - churn0) / Date().timeIntervalSince(churnWall0) * 100
        churning.terminate()
        note(String(format: "a watched folder churning: CPU %.2f%%", churnCPU))
        check("changes in folders never opened cost little (< 10%)", churnCPU < 10, String(format: "%.2f%%", churnCPU))

        // A build writing steadily into an ignored folder of a repo: the
        // badge must still move for a real edit, and refreshes must not
        // stack up (the app's CPU and its git processes').
        let buildRepo = scratch.appendingPathComponent("building")
        try? FileManager.default.createDirectory(at: buildRepo.appendingPathComponent("out"), withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: buildRepo)
        try? "out/\n".write(to: buildRepo.appendingPathComponent(".gitignore"), atomically: true, encoding: .utf8)
        try? "one\n".write(to: buildRepo.appendingPathComponent("tracked.txt"), atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: buildRepo)
        try? await git(["commit", "-q", "-m", "init"], in: buildRepo)
        app.newTab(in: buildRepo)
        await eventually(5) { self.app.diff.root?.lastPathComponent == "building" }
        await pause(1)
        let build = Process()
        build.executableURL = URL(fileURLWithPath: "/bin/sh")
        build.arguments = ["-c", "i=0; while :; do echo x > out/o$((i % 50)); i=$((i + 1)); sleep 0.01; done"]
        build.currentDirectoryURL = buildRepo
        try? build.run()
        let build0 = Self.cpuSeconds(children: true)
        let buildWall0 = Date()
        await pause(3)
        try? "one\ntwo\n".write(to: buildRepo.appendingPathComponent("tracked.txt"), atomically: true, encoding: .utf8)
        let seen = await eventually(4) { self.app.diff.totals.added == 1 }
        await pause(3)
        let buildCPU = (Self.cpuSeconds(children: true) - build0) / Date().timeIntervalSince(buildWall0) * 100
        build.terminate()
        note(String(format: "a build writing into an ignored folder: CPU %.2f%% (with git's)", buildCPU))
        check("an edit reaches the badge while a build writes (< 4 s)", seen, "\(app.diff.totals)")
        check("and refreshing costs little meanwhile (< 25%)", buildCPU < 25, String(format: "%.2f%%", buildCPU))
        try? FileManager.default.removeItem(at: buildRepo)

        // An agent leaves a thousand new files: counting their lines for
        // the ± badge must not hold up the window.
        let busyRepo = scratch.appendingPathComponent("many-files")
        try? FileManager.default.createDirectory(at: busyRepo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: busyRepo)
        let body = Data(String(repeating: "a line of generated output\n", count: 3000).utf8)  // ~80 KB
        await Task.detached { for i in 0..<1000 { try? body.write(to: busyRepo.appendingPathComponent("gen-\(i).txt")) } }.value
        await pause(0.3)  // let the meter tick past the setup before measuring
        stalls.reset()
        app.newTab(in: busyRepo)
        let countedAll = await eventually(30) { self.app.diff.files.count == 1000 && self.app.diff.totals.added == 3_000_000 }
        note(String(format: "1000 untracked files counted: worst main-thread stall %.0f ms", stalls.worst * 1000))
        check("a thousand new files are counted", countedAll, "\(app.diff.files.count) files, \(app.diff.totals)")
        // Counting on the main thread stalled 2 s, on every refresh. What
        // remains (~0.2-0.4 s, once) is showing a 1000-entry folder: the
        // file tree's sort and SwiftUI laying out its rows.
        check("without stalling the main thread for long (< 600 ms)", stalls.worst < 0.6, String(format: "%.0f ms", stalls.worst * 1000))
        try? FileManager.default.removeItem(at: busyRepo)


        stalls.reset()
        let started = Date()
        await runAndExpect("seq 1 300000; echo done > \(out("flood").path)", file: out("flood"), content: "done", "300 000 lines of output")
        let flood = Date().timeIntervalSince(started)
        let floodStall = stalls.worst
        note(String(format: "flood: 300 000 lines in %.1f s, worst main-thread stall %.0f ms", flood, floodStall * 1000))
        check("the window stays responsive while output floods (< 250 ms)", floodStall < 0.25, String(format: "%.0f ms", floodStall * 1000))

        // Throughput, as the terminal benchmarks measure it: how fast the
        // pty is drained. Two shapes, because they cost differently — plain
        // ASCII lines, and cells carrying colour (vtebench's "dense cells").
        // The numbers are notes, not checks: they are the machine's as much
        // as the app's, and a loaded Mac would fail a threshold that means
        // nothing. What is checked is that the window still answers.
        await measureThroughput(stalls)
        stalls.stop()
    }

    /// Big files in the editor: opening one, then typing in it (each pause
    /// re-highlights) — just under the highlighting cap, and far over it.
    private func bigFilesScenario() async {
        await settledPrompt()
        let stalls = StallMeter()
        let codeLine = "    let value = compute(\"a string\", 42) // a comment here\n"
        for size in [290_000, 4_000_000] {
            let bigSource = scratch.appendingPathComponent("big-\(size).swift")
            try? String(repeating: codeLine, count: size / codeLine.utf8.count).write(to: bigSource, atomically: true, encoding: .utf8)
            await pause(0.3)
            stalls.reset()
            app.openInEditor(bigSource)
            await eventually(10) { self.app.editor?.document.url == bigSource }
            await pause(1)
            let openStall = stalls.worst
            if let textView = Self.find(NSTextView.self, in: app.editor?.view, where: { _ in true }),
                let clip = textView.enclosingScrollView?.contentView
            {
                // The gutter floats over the clip view: the first character
                // (after the inset and padding) must start right of it.
                let firstCharacter =
                    textView.textContainerInset.width + (textView.textContainer?.lineFragmentPadding ?? 0) - clip.bounds.minX
                check(
                    "the gutter covers none of the \(size / 1000) KB file's text", firstCharacter >= clip.contentInsets.left,
                    "first character at \(firstCharacter), gutter \(clip.contentInsets.left)")
            }
            if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
                app.captureWindow(to: png.replacingOccurrences(of: ".png", with: "-\(size / 1000)k.png"))
            }
            stalls.reset()
            if let editor = app.editor, let textView = Self.find(NSTextView.self, in: editor.view, where: { _ in true }) {
                let expected = (try? String(contentsOf: bigSource, encoding: .utf8))?.utf16.count ?? -1
                check("the \(size / 1000) KB file is all in the editor", textView.string.utf16.count == expected, "\(textView.string.utf16.count) of \(expected)")
                textView.setSelectedRange(NSRange(location: 100, length: 0))
                for _ in 0..<5 {
                    textView.insertText("x", replacementRange: textView.selectedRange())
                    await pause(0.3)  // past the highlight debounce
                }
                check("and the typing landed", textView.string.utf16.count == expected + 5)
                textView.undoManager?.removeAllActions()
            }
            let typeStall = stalls.worst
            note(
                String(
                    format: "editor, %d KB: open stall %.0f ms, typing stall %.0f ms", size / 1000, openStall * 1000, typeStall * 1000))
            check("typing in a \(size / 1000) KB file stays responsive (< 100 ms)", typeStall < 0.1, String(format: "%.0f ms", typeStall * 1000))
            app.editor?.document.close()
        }


        // An agent rewrites a big file: its 3000-line diff (the cap) opens in
        // the changes pane.
        let bigRepo = scratch.appendingPathComponent("big-diff")
        try? FileManager.default.createDirectory(at: bigRepo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: bigRepo)
        let bigFile = bigRepo.appendingPathComponent("big.swift")
        try? (0..<3000).map { "let value\($0) = \($0)" }.joined(separator: "\n").write(to: bigFile, atomically: true, encoding: .utf8)
        try? await git(["add", "."], in: bigRepo)
        try? await git(["commit", "-q", "-m", "init"], in: bigRepo)
        try? (0..<3000).map { "let value\($0) = \($0 * 2)" }.joined(separator: "\n").write(to: bigFile, atomically: true, encoding: .utf8)
        app.newTab(in: bigRepo)
        await eventually(10) { self.app.diff.files.count == 1 }
        await pause(0.3)
        stalls.reset()
        if app.diffItem?.isCollapsed == true { app.toggleDiff(nil) }
        let shown = await eventually(15) { self.app.diff.diffs["big.swift"]?.truncated == true }
        await pause(1)  // drawn
        note(String(format: "3000-line diff opened: worst main-thread stall %.0f ms", stalls.worst * 1000))
        check("a diff at the line cap loads", shown, "\(app.diff.diffs["big.swift"]?.lines.count ?? 0) lines")
        check("and opens without freezing the window (< 500 ms)", stalls.worst < 0.5, String(format: "%.0f ms", stalls.worst * 1000))
        stalls.reset()
        if app.diffItem?.isCollapsed == false { app.toggleDiff(nil) }
        await pause(1)
        note(String(format: "closing the pane on it: worst main-thread stall %.0f ms", stalls.worst * 1000))
        check("and closes without freezing the window (< 250 ms)", stalls.worst < 0.25, String(format: "%.0f ms", stalls.worst * 1000))
        check("closed, the pane renders nothing", app.diff.panelVisible == false)
        // Opened by dragging its divider (not ⌥⌘D): its content comes back.
        app.diffItem?.isCollapsed = false
        check("dragged open, it has its content again", await eventually(3) { self.app.diff.panelVisible })
        app.toggleDiff(nil)
        try? FileManager.default.removeItem(at: bigRepo)
        stalls.stop()
    }

    /// The app kept out of App Nap while a scenario measures what it costs.
    /// An isolated run never takes the focus, so its window opens behind
    /// whatever the person has in front; once covered, macOS naps the app —
    /// every thread, the main one too, moved to the efficiency cores and
    /// slowed — and the same work then costs three to five times the CPU
    /// seconds. Whether it was covered was the person's desktop, not the
    /// app: a window at the screen's size peeked out from behind theirs and
    /// measured 2.4% busy, at 1400×880 it was hidden and measured 6%, and
    /// the main thread slowed enough that FSEvents dropped events. What
    /// these checks compare against is the app's own work, so it is
    /// measured awake.
    package static func measuredAtFullSpeed() -> NSObjectProtocol {
        ProcessInfo.processInfo.beginActivity(options: [.userInitiated], reason: "Overterm's performance scenario measures CPU time")
    }

    /// This process's user + system CPU time, in seconds.
    /// `children`: plus the processes it ran that have ended (git).
    package static func cpuSeconds(children: Bool = false) -> Double {
        func seconds(_ t: timeval) -> Double { Double(t.tv_sec) + Double(t.tv_usec) / 1_000_000 }
        var total = 0.0
        for who in children ? [RUSAGE_SELF, RUSAGE_CHILDREN] : [RUSAGE_SELF] {
            var usage = rusage()
            getrusage(who, &usage)
            total += seconds(usage.ru_utime) + seconds(usage.ru_stime)
        }
        return total
    }

    /// Memory as Activity Monitor's "Memory" column counts it.
    package static func footprintMB() -> Double {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
        }
        return result == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : -1
    }

    /// ⌘P shows, searches across kinds, and hides.
    /// SET-N1: a plain toggle turned from ⌘K, the file saying so; a held
    /// one only opening its row; a theme found and used.
    private func paletteSettingsInPlaceChecks() async {
        let settings = Settings.shared
        app.palette.query = "vim"
        let vim = app.palette.results.first
        check("\"vim\" finds Vim mode first", vim?.id == "setting.editor.vimMode", "\(app.palette.results.prefix(3).map(\.id))")
        if let vim {
            let was = settings.bool("editor.vimMode")
            check("its row says Return turns it", PaletteView.verb(vim) == (was ? "turn it off" : "turn it on") && vim.alternate != nil, PaletteView.verb(vim))
            app.choosePaletteItem(vim, run: true)
            check(
                "Return turns Vim mode in place",
                await eventually(2) { settings.bool("editor.vimMode") == !was && settings.fileText.contains("\"editor.vimMode\"") }, settings.fileText)
            check("…without opening Settings", app.store.showingOverlay != .settings, "\(String(describing: app.store.showingOverlay))")
            settings.set("editor.vimMode", was ? .bool(true) : nil)
            app.showPalette(nil)
        }
        app.palette.query = "Agents can read Docker"
        let held = app.palette.results.first { $0.id == "setting.docker.agentAccess" }
        check("a held setting is a row", held != nil, "\(app.palette.results.prefix(3).map(\.id))")
        if let held {
            let before = settings.fileText
            check("a held setting says it opens", PaletteView.verb(held) == "open it in Settings" && held.alternate == nil, PaletteView.verb(held))
            app.choosePaletteItem(held, run: true)
            check(
                "Return on a held setting only opens its row",
                await eventually(2) { self.app.store.showingOverlay == .settings && self.app.settingsPage.focus == "docker.agentAccess" }
                    && settings.fileText == before,
                "\(String(describing: app.store.showingOverlay)) \(app.settingsPage.focus ?? "nil")")
            app.closeOverlay(.settings)
            app.showPalette(nil)
        }
        // Themes come once the catalogue is read — the first ⌘K reads it.
        app.palette.query = "Dracula"
        check(
            "⌘K finds a theme", await eventually(5) { self.app.palette.results.contains { $0.id == "theme.Dracula" } },
            "\(app.palette.results.prefix(5).map(\.id))")
        if let dracula = app.palette.results.first(where: { $0.id == "theme.Dracula" }) {
            let dark = settings.value("appearance.theme")
            let light = settings.value("appearance.themeLight")
            app.choosePaletteItem(dracula, run: true)
            check(
                "Return uses the theme",
                await eventually(2) { settings.string("appearance.theme") == "Dracula" || settings.string("appearance.themeLight") == "Dracula" },
                "\(settings.string("appearance.theme")) / \(settings.string("appearance.themeLight"))")
            settings.set("appearance.theme", dark)
            settings.set("appearance.themeLight", light)
            app.showPalette(nil)
        }
        app.palette.query = ""
    }

    private func paletteScenario() async {
        // ⌘K is Ghostty's clear_screen; the palette only ever opens on it
        // if Overterm writes the unbind.
        check(
            "⌘K is handed to the menu, not kept by Ghostty",
            Keybindings.shared.ghosttyLines.contains("keybind = super+k=unbind"),
            Keybindings.shared.ghosttyLines.filter { $0.contains("+k=") }.joined(separator: " / "))

        app.showPalette(nil)
        check("⌘K shows the palette", app.paletteView?.isHidden == false)
        check("it lists actions and tabs", app.palette.results.contains { $0.group == .action } && app.palette.results.contains { $0.group == .tab })
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.5)
            app.captureWindow(to: (png as NSString).deletingPathExtension + "-all.png")
        }
        // ⇥ in the field steps to the next tab: History, after All.
        if let view = app.paletteView, let field = TerminalWindowController.firstTextField(in: view) { window.makeFirstResponder(field) }
        await pause(0.2)
        NSApp.sendEvent(
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: "\t", charactersIgnoringModifiers: "\t", isARepeat: false,
                keyCode: 48)!)
        check("⇥ steps from All to the next tab", await eventually(2) { self.app.palette.scope == self.app.palette.tabs[1] }, "\(String(describing: app.palette.scope))")
        app.palette.scope = nil
        app.palette.query = "ncl"
        check("fuzzy search finds New Claude Tab", app.palette.results.first?.title == "New Claude Tab")
        // A first run has no snippets; the palette searches the ones you save.
        app.snippets.upsert(Snippet(name: "Validate everything", command: "mise run validate"))
        app.snippets.upsert(Snippet(name: "Deploy a service", command: "infra/deploy.sh release {{service}}"))
        app.palette.query = "validate"
        check("snippets are searchable", app.palette.results.first?.group == .snippet, "\(app.palette.results.map(\.title))")
        app.palette.query = "changes"
        check("the changes pane is Changes", app.palette.results.first?.title == "Changes", app.palette.results.first?.title ?? "nil")
        // Every menu command a row (issue-tracker#22), its key the one bound now.
        for title in ["Inbox", "Tab Info", "Usage", "Presentation Mode", "Keys Here"] {
            app.palette.query = title
            check("⌘K finds \(title)", app.palette.results.contains { $0.title == title }, "\(app.palette.results.prefix(5).map(\.title))")
        }
        app.palette.query = "Inbox"
        let inboxKey = KeyCommands.byID["inbox.show"].flatMap { Keybindings.shared.key(for: $0)?.display } ?? "?"
        check(
            "the Inbox row shows its key", app.palette.results.first { $0.title == "Inbox" }?.subtitle?.hasSuffix(inboxKey) == true,
            app.palette.results.first { $0.title == "Inbox" }?.subtitle ?? "nil")
        // Onboarding stage 1: the rows' keys from their commands, Help's rows.
        await onboardingPaletteChecks()
        // Every setting a row; Return opens Settings at it.
        app.palette.query = "font size"
        let fontSize = app.palette.results.first { $0.group == .setting }
        check("\"font size\" finds a setting", fontSize != nil, "\(app.palette.results.prefix(5).map(\.title))")
        if let fontSize {
            let key = String(fontSize.id.dropFirst("setting.".count))
            app.hidePalette()
            fontSize.perform(false, [:])
            check(
                "Return opens Settings at its row",
                await eventually(2) { self.app.store.showingOverlay == .settings && self.app.settingsPage.focus == key },
                "\(String(describing: app.store.showingOverlay)) \(app.settingsPage.focus ?? "nil")")
            app.closeOverlay(.settings)
            app.showPalette(nil)
        }
        await paletteSettingsInPlaceChecks()
        // History: what this pane has run, nearest folder first.
        app.palette.query = ""
        app.history.record(
            CommandBlock(id: 0, command: "pnpm --filter api build", startRow: 0, endRow: 9, exit: 2, seconds: 8),
            folder: "/src/app")
        app.history.record(
            CommandBlock(id: 1, command: "pnpm --filter web build", startRow: 0, endRow: 9, exit: 0, seconds: 3),
            folder: "/elsewhere")
        app.palette.query = "pnpm"
        // Not an exact count: Overterm's panes are real login shells, so
        // what the scenarios type lands in the user's own history file,
        // which is also seeded from.
        let history = app.palette.results.filter { $0.group == .history }
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.5)
            app.captureWindow(to: png)
        }
        check(
            "history is searchable",
            history.contains { $0.title.contains("--filter api") } && history.contains { $0.title.contains("--filter web") },
            "\(history.prefix(4).map(\.title))")
        check("a failed one is marked as failed", history.first { $0.title.contains("--filter api") }?.failed == true)
        check(
            "and the detail says when and how",
            history.first { $0.title.contains("--filter api") }?.detail?.contains("Last run") == true,
            history.first { $0.title.contains("--filter api") }?.detail ?? "none")

        // Scopes narrow what is searched.
        app.palette.scope = .history
        check("the History scope shows only history", app.palette.results.allSatisfy { $0.group == .history })
        app.palette.scope = .action
        check("the Actions scope shows only actions", app.palette.results.allSatisfy { $0.group == .action })
        app.palette.scope = nil

        // A snippet with a placeholder is not ready until it is filled.
        app.palette.query = "deploy"
        if let snippet = app.palette.results.first(where: { $0.group == .snippet && !$0.placeholders.isEmpty }) {
            app.palette.selectedIndex = app.palette.results.firstIndex { $0.id == snippet.id } ?? 0
            check("a snippet's fields are offered", !snippet.placeholders.isEmpty, "\(snippet.placeholders)")
            check("and it is not ready while they are empty", !app.palette.isReady)
            for name in snippet.placeholders { app.palette.values[name] = "api" }
            check("ready once they are filled", app.palette.isReady)
        } else {
            check("a snippet with placeholders is offered", false, "\(app.palette.results.map(\.title))")
        }

        app.showPalette(nil)
        check("⌘K again hides it", app.paletteView?.isHidden == true)
    }

    /// A program reading the clipboard (OSC 52) and a paste that could run
    /// commands ask first, in a sheet, and either answer ends the request —
    /// answering "not confirmed" made libghostty ask again until the app
    /// crashed. The run's clipboard is its own, never the user's.
    private func clipboardScenario() async {
        guard let clipboard = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD), clipboard != .general else {
            return check("an isolated run has its own clipboard", false)
        }
        let reader = scratch.appendingPathComponent("osc52.py")
        try? Self.osc52Reader.write(to: reader, atomically: true, encoding: .utf8)
        func contents(_ file: URL) -> String? { (try? Data(contentsOf: file)).map { String(decoding: $0, as: UTF8.self) } }

        clipboard.clearContents()
        clipboard.setString("e2e-clipboard-secret", forType: .string)
        for (button, file, encoded) in [("Deny", out("denied"), ""), ("Allow", out("allowed"), "ZTJlLWNsaXBib2FyZC1zZWNyZXQ=")] {
            let asked = await run("python3 \(reader.path) \(file.path)") { self.window.attachedSheet != nil }
            check("\(button): a program reading the clipboard asks first", asked, String(terminal?.visibleText?.suffix(400) ?? "no text"))
            check("\(button): the sheet shows what it would get", sheetPreview == "e2e-clipboard-secret", sheetPreview ?? "no preview")
            check("\(button): only a click allows it, no key does", await onlyAClickPresses("Allow"), "\(sheetButtons)")
            if button == "Allow", let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], let sheet = window.attachedSheet {
                await pause(0.8)
                app.captureWindow(to: png, window: sheet)
            }
            check("\(button): answered", clickSheetButton(button))
            await eventually { contents(file) != nil }
            check(
                "\(button): the program gets \(encoded.isEmpty ? "an empty reply" : "the clipboard")", contents(file) == "\u{1b}]52;c;\(encoded)\u{1b}\\",
                contents(file)?.debugDescription ?? "no reply")
        }

        // While a sheet is up, another request is refused at once — not
        // queued behind it, not pasted into the waiting program.
        clipboard.clearContents()
        clipboard.setString("one\ntwo", forType: .string)
        let third = out("third")
        check("a read asks again", await run("python3 \(reader.path) \(third.path)") { self.window.attachedSheet != nil })
        terminal?.paste(nil)
        await pause(0.5)
        check("Deny answers it", clickSheetButton("Deny"))
        await eventually { contents(third) != nil }
        check("the program got only the empty reply", contents(third) == "\u{1b}]52;c;\u{1b}\\", contents(third)?.debugDescription ?? "no reply")
        await pause(1)
        check("the paste meanwhile was refused, not queued", window.attachedSheet == nil)

        // A paste with line breaks into a program without bracketed paste
        // (cat): Cancel pastes nothing, Paste hands it over.
        clipboard.clearContents()
        clipboard.setString("first line\nsecond line\n", forType: .string)
        let pasted = out("pasted")
        // Started for sure: `cat > file` makes the file as it starts. A
        // running process alone (needsConfirmClose) could be the shell's
        // own, and the paste then went to the prompt — no sheet, no file.
        check(
            "cat reads the terminal",
            await run("cat > \(pasted.path)") {
                FileManager.default.fileExists(atPath: pasted.path) && self.terminal?.needsConfirmClose == true
            })
        terminal?.paste(nil)
        check("a paste that could run commands asks first", await eventually(5) { self.window.attachedSheet != nil })
        check("the sheet shows the paste", sheetPreview == "first line\nsecond line\n", sheetPreview?.debugDescription ?? "no preview")
        check("only a click pastes it, no key does", await onlyAClickPresses("Paste"), "\(sheetButtons)")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], let sheet = window.attachedSheet {
            await pause(0.8)
            app.captureWindow(to: (png as NSString).deletingPathExtension + "-paste.png", window: sheet)
        }
        check("Cancel answers", clickSheetButton("Cancel"))
        await pause(0.5)
        check("Cancel pastes nothing", contents(pasted) == "", contents(pasted)?.debugDescription ?? "missing")
        terminal?.paste(nil)
        check("asked again", await eventually(5) { self.window.attachedSheet != nil })
        check("Paste answers", clickSheetButton("Paste"))
        check("the terminal has the keyboard back", await eventually(3) { self.window.firstResponder === self.terminal })
        await pause(0.3)
        key(kVK_ANSI_D, "\u{4}", modifiers: .control, ignoringModifiers: "d")
        check(
            "Paste hands it over", await eventually { contents(pasted) == "first line\nsecond line\n" },
            contents(pasted)?.debugDescription ?? "missing")

        await clipboardBackgroundChecks(reader: reader, contents: contents)
    }

    /// TERM-U13: a program in a tab you aren't looking at is neither
    /// answered nor refused silently — kept, said in its pane's header and
    /// on its tab, asked when you look; refused, and said, if nobody does
    /// in time.
    private func clipboardBackgroundChecks(reader: URL, contents: (URL) -> String?) async {
        guard let asking = app.store.selected else { return check("a tab to ask from", false) }
        let blocks = app.blocks(of: asking.terminal)
        let background = out("background")
        let waiting = out("background-waiting")
        check(
            "a reader waits in this tab",
            await run("touch \(waiting.path); sleep 2; python3 \(reader.path) \(background.path)") {
                FileManager.default.fileExists(atPath: waiting.path)
            })
        app.newTab(nil)
        check(
            "a background tab's read is kept, said in its pane's header",
            await eventually(15) { blocks.clipboardWord?.held == true }, blocks.clipboardWord?.text ?? "nothing said")
        check("with no sheet over the tab in front", window.attachedSheet == nil)
        check("and nothing answered yet", contents(background) == nil, contents(background)?.debugDescription ?? "")
        check(
            "its tab is marked as waiting for you", asking.activity.mark == .waiting && asking.activity.note == "Wants to read the clipboard",
            "\(asking.activity.mark) \(asking.activity.note ?? "")")
        app.store.select(asking)
        check("looking at it asks", await eventually(5) { self.window.attachedSheet != nil })
        check("the header's word goes once asked", blocks.clipboardWord == nil, blocks.clipboardWord?.text ?? "")
        check("Allow answers it", clickSheetButton("Allow"))
        let encoded = Data((GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD)?.string(forType: .string) ?? "").utf8).base64EncodedString()
        await eventually { contents(background) != nil }
        check(
            "the program gets the clipboard once you allowed it", contents(background) == "\u{1b}]52;c;\(encoded)\u{1b}\\",
            contents(background)?.debugDescription ?? "no reply")

        // Nobody looks in time: refused, and said — never silently.
        app.clipboardHoldLimit = .seconds(2)
        let late = out("background-late")
        let lateWaiting = out("background-late-waiting")
        check(
            "another reader waits in this tab",
            await run("touch \(lateWaiting.path); sleep 2; python3 \(reader.path) \(late.path)") {
                FileManager.default.fileExists(atPath: lateWaiting.path)
            })
        app.newTab(nil)
        await eventually(15) { contents(late) != nil }
        check(
            "unlooked at, it is refused in time", window.attachedSheet == nil && contents(late) == "\u{1b}]52;c;\u{1b}\\",
            "sheet: \(window.attachedSheet != nil), reply: \(contents(late)?.debugDescription ?? "none")")
        check(
            "and its pane's header says so", blocks.clipboardWord == .init(text: "Asked to read the clipboard, refused in the background", held: false),
            blocks.clipboardWord?.text ?? "nothing said")
        check("its tab's mark went with it", asking.activity.note != "Wants to read the clipboard", asking.activity.note ?? "")
        app.store.select(asking)
        await pause(0.5)
        check("looking at it shows the word, no sheet", window.attachedSheet == nil && blocks.clipboardWord?.held == false)
        app.clipboardHoldLimit = ClipboardConfirmation.holdLimit
    }

    /// The attached sheet's preview: the text view in its accessory.
    private var sheetPreview: String? {
        Self.find(NSTextView.self, in: window.attachedSheet?.contentView, where: { _ in true })?.string
    }

    /// The attached sheet's buttons, each with the key that presses it ("" for none).
    package var sheetButtons: [(title: String, key: String)] {
        var found: [(title: String, key: String)] = []
        func walk(_ view: NSView) {
            if let button = view as? NSButton { found.append((button.title, button.keyEquivalent)) }
            view.subviews.forEach(walk)
        }
        window.attachedSheet?.contentView.map(walk)
        return found
    }

    /// Only a click presses the sheet's `title` button: it has no key, now
    /// or after AppKit has had a moment to hand keys out. Whether Return
    /// then refuses is AppKit's to decide — it drops the keys when the app
    /// isn't frontmost — and either way nothing is handed over.
    private func onlyAClickPresses(_ title: String) async -> Bool {
        await pause(0.5)
        return sheetButtons.contains { $0.title == title && $0.key.isEmpty }
    }

    /// Asks the terminal for the clipboard (OSC 52), as a remote editor
    /// does, and writes the reply as it came to argv[1].
    private static let osc52Reader = #"""
        import os, select, sys, termios, time, tty
        fd = os.open("/dev/tty", os.O_RDWR)
        saved = termios.tcgetattr(fd)
        tty.setraw(fd)
        reply = b""
        try:
            os.write(fd, b"\x1b]52;c;?\x07")
            deadline = time.time() + 30
            while time.time() < deadline and not reply.endswith((b"\x1b\\", b"\x07")):
                if select.select([fd], [], [], 0.2)[0]:
                    reply += os.read(fd, 4096)
        finally:
            termios.tcsetattr(fd, termios.TCSADRAIN, saved)
        open(sys.argv[1], "wb").write(reply)
        """#

    /// Opening a file outside Overterm (the file tree's double-click, the
    /// editor's ↗): the first time a sheet asks which app, the answer is
    /// remembered and later opens go straight there; Open With switches it;
    /// an app that is gone is asked about again. Nothing is launched — an
    /// isolated run's apps are stand-ins that only record.
    private func openWithScenario() async {
        guard let apps = app.opener.apps as? IsolatedApps else { return check("an isolated run has stand-in apps", false) }
        let alpha = ExternalApp(bundleID: "e2e.overterm.alpha", name: "Alpha", url: scratch.appendingPathComponent("Alpha.app"))
        let beta = ExternalApp(bundleID: "e2e.overterm.beta", name: "Beta", url: scratch.appendingPathComponent("Beta.app"))
        apps.installed = [alpha, beta]
        apps.defaultBundleID = beta.bundleID
        let file = out("notes.md")
        try? "# notes\n".write(to: file, atomically: true, encoding: .utf8)
        func remembered() -> String? { AppEnvironment.defaults.string(forKey: OpenWith.rememberedKey) }
        func opened(_ count: Int, with app: ExternalApp) async -> Bool {
            await eventually(3) { apps.opened.count == count } && apps.opened.last == .init(file: file, bundleID: app.bundleID)
        }

        // Nothing picked yet: the file tree's double-click asks.
        app.openExternally(file)
        check("with nothing remembered, opening a file asks which app", await eventually(3) { self.window.attachedSheet != nil })
        check("the sheet asks it", sheetTexts().contains(OpenWith.question), sheetTexts().joined(separator: " | "))
        let popup = Self.find(NSPopUpButton.self, in: window.attachedSheet?.contentView) { _ in true }
        check(
            "it offers the apps with their icons, the system's default marked, then Other…",
            popup?.itemTitles == ["Beta (default)", "Alpha", "", "Other…"] && popup?.itemArray.first?.image != nil,
            "\(popup?.itemTitles ?? [])")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], let sheet = window.attachedSheet {
            await pause(0.8)
            app.captureWindow(to: png, window: sheet)
        }
        popup?.selectItem(withTitle: "Alpha")
        check("Open answers", clickSheetButton("Open"))
        check("the file opens in the chosen app", await opened(1, with: alpha), "\(apps.opened)")
        check("and the choice is remembered", remembered() == alpha.bundleID, remembered() ?? "nil")

        app.openExternally(file)
        check("opening again goes straight there, without asking", await opened(2, with: alpha) && window.attachedSheet == nil, "\(apps.opened)")

        // The editor's ↗ names the app; its right-click is Open With.
        app.openInEditor(file)
        await eventually(2) { self.app.editor?.document.url == file }
        guard let editor = app.editor, let reveal = Self.find(NSButton.self, in: editor.view, where: { $0.identifier?.rawValue == "openExternally" })
        else { return check("the editor header has ↗", false) }
        check("↗ says where it opens", reveal.toolTip == "Open in Alpha", reveal.toolTip ?? "nil")
        let rightClick = NSEvent.mouseEvent(
            with: .rightMouseDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
        let menu = rightClick.flatMap { reveal.menu(for: $0) }
        check(
            "its Open With menu: Reveal in Files, File History, Run…, the apps, the one in use ticked, then Other…",
            menu?.items.map(\.title) == ["Reveal in Files", "File History", "Run…", "", "Beta (default)", "Alpha", "", "Other…"]
                && menu?.items[5].state == .on && menu?.items[4].state == .off,
            "\(menu?.items.map { "\($0.title) \($0.state.rawValue)" } ?? [])")
        menu?.items.first { $0.title == "Beta (default)" }.map { item in _ = (item.target as? NSObject)?.perform(item.action, with: item) }
        check("choosing another app from Open With opens it there", await opened(3, with: beta), "\(apps.opened)")
        check(
            "and switches to it", remembered() == beta.bundleID && reveal.toolTip == "Open in Beta",
            "\(remembered() ?? "nil"), \(reveal.toolTip ?? "nil")")
        reveal.performClick(nil)
        check("↗ then goes to the new one, without asking", await opened(4, with: beta) && window.attachedSheet == nil, "\(apps.opened)")

        // The remembered app was uninstalled: ask again, never fall back.
        apps.installed = [alpha]
        reveal.performClick(nil)
        check("an app that is gone is asked about again", await eventually(3) { self.window.attachedSheet != nil })
        check("↗ no longer names it", reveal.toolTip == "Open With…", reveal.toolTip ?? "nil")
        check("Cancel answers", clickSheetButton("Cancel"))
        await pause(0.3)
        check("and opens nothing", apps.opened.count == 4 && window.attachedSheet == nil, "\(apps.opened)")
        check("no real app was launched", SystemApps.launched == 0)
    }

    // MARK: Dropping onto a terminal

    /// A 1×1 PNG: an image Claude Code would read.
    private static let tinyPNG = Data(
        base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==")!

    /// A drag of `objects` over a private pasteboard (never the system's
    /// drag pasteboard or clipboard).
    private func drag(_ objects: [NSPasteboardWriting]) -> E2EDraggingInfo {
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("overterm-e2e-drag-\(UUID().uuidString)"))
        pasteboard.clearContents()
        pasteboard.writeObjects(objects)
        return E2EDraggingInfo(pasteboard: pasteboard, window: window)
    }

    /// Drops as AppKit calls a destination: entered, updated, prepare,
    /// perform, conclude, ended.
    @discardableResult
    private func drop(_ info: E2EDraggingInfo, on pane: TerminalView) -> Bool {
        guard pane.draggingEntered(info) != [], pane.draggingUpdated(info) != [], pane.prepareForDragOperation(info) else { return false }
        let performed = pane.performDragOperation(info)
        pane.concludeDragOperation(info)
        pane.draggingEnded(info)
        return performed
    }

    /// What the pane finds running in it, as a drop looks.
    private func program(of pane: TerminalView) async -> TerminalDrop.Program {
        await withCheckedContinuation { continuation in pane.lookAtProgram { continuation.resume(returning: $0) } }
    }

    private func controlD() {
        key(kVK_ANSI_D, "\u{4}", modifiers: .control, ignoringModifiers: "d")
    }

    /// Dragging files onto a terminal types in references to them, with a
    /// trailing space and no Return: shell-quoted paths in a shell;
    /// @-mentions and image paths where Claude Code runs (a stand-in, found
    /// as a real one is: by its process, per pane); plain paths with ⌥.
    /// Each drop goes through the pane's own NSDraggingDestination methods
    /// with a private pasteboard: nothing touches the system's drag.
    private func dropFilesScenario() async {
        let dir = scratch.appendingPathComponent("drops")
        let folder = dir.appendingPathComponent("folder")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let plain = dir.appendingPathComponent("plain.txt")
        let spaced = dir.appendingPathComponent("with space.md")
        let image = dir.appendingPathComponent("shot.png")
        try? "plain\n".write(to: plain, atomically: true, encoding: .utf8)
        try? "# spaced\n".write(to: spaced, atomically: true, encoding: .utf8)
        try? Self.tinyPNG.write(to: image)
        func quoted(_ url: URL) -> String { TerminalWindowController.shellQuoted(url.path) }

        app.newTab(in: dir)
        guard let tab = app.store.selected, let host = app.host(of: tab) else { return check("a tab", false) }
        let shell = tab.terminal
        await settledPrompt()
        let shellOut = out("shell-drop")
        check(
            "cat reads the shell pane",
            await run("cat > \(shellOut.path)") { shell.needsConfirmClose == true && FileManager.default.fileExists(atPath: shellOut.path) })

        // Over the pane: highlighted, saying what a drop does; gone when it leaves.
        let files = drag([plain as NSURL, spaced as NSURL, folder as NSURL])
        let firstResponder = window.firstResponder
        check("a drag of files is taken", shell.draggingEntered(files) == .copy)
        let highlight = shell.dropHighlight
        check("the pane is highlighted", highlight?.superview === host && highlight?.isHidden == false)
        check("saying what a drop does", await eventually(3) { highlight?.text == "Drop to insert 3 paths" }, highlight?.text ?? "nil")
        let clips = highlight?.clipsToBounds == true
        check("drawn over the pane only", highlight?.frame == shell.frame && clips, "\(String(describing: highlight?.frame)) vs \(shell.frame)")
        check("it doesn't take the keyboard", window.firstResponder === firstResponder && !(highlight?.acceptsFirstResponder ?? true))
        shell.draggingExited(files)
        check("it goes when the drag leaves", shell.dropHighlight == nil && highlight?.superview == nil)

        // A shell: shell-quoted absolute paths, as Terminal writes them — typed
        // in, not run: cat gets them only at a Ctrl-D, without a newline.
        func contents(_ file: URL) -> String? { (try? Data(contentsOf: file)).map { String(decoding: $0, as: UTF8.self) } }
        check("the files are dropped", drop(files, on: shell))
        check("the highlight goes with the drop", shell.dropHighlight == nil && !host.subviews.contains { $0 is DropHighlightView })
        let shellFiles = "\(quoted(plain)) \(quoted(spaced)) \(quoted(folder)) "
        await eventually { !shell.hasPendingDrops }
        await pause(0.3)
        controlD()
        check(
            "the shell pane got exactly the quoted paths and a trailing space", await eventually { contents(shellOut) == shellFiles },
            (contents(shellOut) ?? "missing").debugDescription + " want " + shellFiles.debugDescription)

        // A promised file (Photos, Safari, the screenshot thumbnail): written
        // into the drops folder first. A real source writes it at the end of
        // its drag, which a run can't start: the stand-in does the same.
        let promise = E2EPromise(data: Self.tinyPNG)
        let provider = NSFilePromiseProvider(fileType: UTType.png.identifier, delegate: promise)
        TerminalDrop.keepPromise = { _, folder, arrived in
            let url = folder.appendingPathComponent(promise.filePromiseProvider(provider, fileNameForType: UTType.png.identifier))
            promise.filePromiseProvider(provider, writePromiseTo: url) { _ in arrived(url) }
        }
        let promised = drag([provider])
        _ = shell.draggingEntered(promised)
        check("a promise is taken, and counted", shell.dropHighlight?.text == "Drop to insert path", shell.dropHighlight?.text ?? "nil")
        shell.draggingExited(promised)
        check("the promise is dropped", drop(promised, on: shell))
        let received = await eventually(5) {
            ((try? FileManager.default.subpathsOfDirectory(atPath: AppEnvironment.dropsDirectory.path)) ?? []).contains { $0.hasSuffix("/promised.png") }
        }
        let receivedFile = ((try? FileManager.default.subpathsOfDirectory(atPath: AppEnvironment.dropsDirectory.path)) ?? [])
            .first { $0.hasSuffix("/promised.png") }.map { AppEnvironment.dropsDirectory.appendingPathComponent($0) }
        check(
            "the promised file is written into a folder of its own under the drops directory",
            received && receivedFile.flatMap { try? Data(contentsOf: $0) } == Self.tinyPNG, AppEnvironment.dropsDirectory.path)
        TerminalDrop.keepPromise = nil

        // A web link goes in as text.
        let link = drag([URL(string: "https://example.com/a?b=1")! as NSURL])
        _ = shell.draggingEntered(link)
        check("a link is taken as text", shell.dropHighlight?.text == "Drop to insert text", shell.dropHighlight?.text ?? "nil")
        shell.draggingExited(link)
        check("the link is dropped", drop(link, on: shell))

        let expectedShell = shellFiles + (receivedFile.map { quoted($0) + " " } ?? "promised? ") + "https://example.com/a?b=1 "
        await eventually { !shell.hasPendingDrops }
        await pause(0.3)
        controlD()
        check(
            "then the promised file's path and the link, in the order dropped", await eventually { contents(shellOut) == expectedShell },
            (contents(shellOut) ?? "missing").debugDescription + " want " + expectedShell.debugDescription)
        controlD()

        // Claude Code in the other pane of the tab: found by its process, in
        // that pane only.
        let claudeOut = out("claude-drop")
        let script = scratch.appendingPathComponent("claude.sh")
        try? "exec -a claude cat > '\(claudeOut.path)'\n".write(to: script, atomically: true, encoding: .utf8)
        app.splitRight(nil)
        let right = tab.terminals[1]
        check("a second pane", tab.terminals.count == 2 && tab.terminal === right)
        check(
            "the stand-in Claude Code runs there",
            await run("bash \(script.path)") { right.needsConfirmClose == true && FileManager.default.fileExists(atPath: claudeOut.path) })
        var seen: TerminalDrop.Program = .other
        for _ in 0..<40 {
            seen = await program(of: right)
            if case .claude = seen { break }
            await pause(0.25)
        }
        check("its pane finds Claude Code", { if case .claude = seen { return true } else { return false } }(), "\(seen)")
        check("the shell's pane doesn't", await program(of: shell) == .other)

        window.makeFirstResponder(shell)
        let mixed = drag([spaced as NSURL, image as NSURL, plain as NSURL, folder as NSURL])
        _ = right.draggingEntered(mixed)
        check(
            "over Claude Code, the label says @ references", await eventually(3) { right.dropHighlight?.text == "Drop to insert 4 @ references" },
            right.dropHighlight?.text ?? "nil")
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] {
            await pause(0.6)
            app.captureWindow(to: png)
        }
        right.draggingExited(mixed)
        check("dropped on Claude Code", drop(mixed, on: right))
        check("the drop gives that pane the keyboard", await eventually(2) { self.window.firstResponder === right && tab.terminal === right })
        let expectedClaude = " @\"with space.md\" @plain.txt @folder/ \(image.path) "

        // ⌥: plain quoted paths, Claude Code or not.
        TerminalView.dropModifierFlags = { .option }
        let optioned = drag([plain as NSURL, spaced as NSURL])
        _ = right.draggingEntered(optioned)
        check("with ⌥ the label says paths", await eventually(3) { right.dropHighlight?.text == "Drop to insert 2 paths" }, right.dropHighlight?.text ?? "nil")
        right.draggingExited(optioned)
        check("dropped with ⌥", drop(optioned, on: right))
        TerminalView.dropModifierFlags = { NSEvent.modifierFlags }
        let expectedOption = "\(quoted(plain)) \(quoted(spaced)) "

        await eventually { !right.hasPendingDrops }
        await pause(0.3)
        controlD()
        let expected = expectedClaude + expectedOption
        check(
            "Claude Code got the @-mentions, relative to where it works, the image's path, then ⌥'s plain paths",
            await eventually { contents(claudeOut) == expected },
            (contents(claudeOut) ?? "missing").debugDescription + " want " + expected.debugDescription)
        controlD()

        // The sidebar's rows are drag sources: a file URL, as Finder's.
        let item = FileTreeDrag.item(for: plain)
        check("a sidebar row drags a file URL", item.registeredTypeIdentifiers.contains(UTType.fileURL.identifier), "\(item.registeredTypeIdentifiers)")
        let dragged: URL? = await withCheckedContinuation { continuation in
            _ = item.loadObject(ofClass: NSURL.self) { object, _ in continuation.resume(returning: (object as? NSURL) as URL?) }
        }
        check("of that file", dragged?.standardizedFileURL == plain.standardizedFileURL, dragged?.path ?? "nil")

        // And the rows still click, double-click and have their menu: in-process
        // mouse events at the row, as the window dispatches them.
        guard let sidebar = app.sidebarItem?.viewController.view, app.sidebarItem?.isCollapsed == false else { return check("the sidebar shows", false) }
        let resolvedDir = dir.resolvingSymlinksInPath()
        let listed = await eventually {
            self.app.tree.root?.resolvingSymlinksInPath() == resolvedDir && self.app.tree.rows.map(\.entry.name) == ["folder", "plain.txt", "shot.png", "with space.md"]
        }
        check("the sidebar lists the folder", listed, app.tree.rows.map(\.entry.name).joined(separator: ", "))
        // The rail down the edge, then header 34, list padding 4, then 26 a
        // row: the middle of the second, plain.txt.
        let top: CGFloat = 34 + 4
        let rowCentre = sidebar.convert(NSPoint(x: SidebarRail.width + 60, y: top + 26 + 13), to: nil)
        func mouse(_ type: NSEvent.EventType, clicks: Int) -> NSEvent {
            NSEvent.mouseEvent(
                with: type, location: rowCentre, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: clicks, pressure: 1)!
        }
        window.sendEvent(mouse(.leftMouseDown, clicks: 1))
        window.sendEvent(mouse(.leftMouseUp, clicks: 1))
        check(
            "a click on a row still opens it in the editor",
            await eventually(3) { self.app.editor?.document.url?.lastPathComponent == "plain.txt" },
            app.editor?.document.url?.path ?? "nothing open")
        // A double-click of its own: past the interval in which the click
        // above would count as its first, and each event in a turn of its
        // own, as the window gets them — all four at once, 0.3 s after
        // that click, were three taps to SwiftUI some of the time, and no
        // double-click.
        await pause(NSEvent.doubleClickInterval + 0.3)
        for (type, clicks) in [(NSEvent.EventType.leftMouseDown, 1), (.leftMouseUp, 1), (.leftMouseDown, 2), (.leftMouseUp, 2)] {
            window.sendEvent(mouse(type, clicks: clicks))
            await pause(0.04)
        }
        // Six seconds, not three: the sheet is put up after an async look
        // at what can open the file, and under a full parallel run that
        // has gone past three.
        // (20 s: CI's Mac took more than six once, its Launch Services cold.)
        check(
            "a double-click still opens it outside (asking which app first)", await eventually(20) { self.window.attachedSheet != nil },
            "no sheet; open \(app.editor?.document.url?.lastPathComponent ?? "nothing")")
        clickSheetButton("Cancel")
        let menu = sidebar.menu(for: mouse(.rightMouseDown, clicks: 1))
        check(
            "and its menu is still there", menu?.items.map(\.title).contains("Insert Path in Terminal") == true,
            menu.map { $0.items.map(\.title).joined(separator: ", ") } ?? "no menu")
    }

    // MARK: Keyboard map (US)

    private static let unshifted: [Character: Int] = [
        "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C, "d": kVK_ANSI_D, "e": kVK_ANSI_E, "f": kVK_ANSI_F, "g": kVK_ANSI_G,
        "h": kVK_ANSI_H, "i": kVK_ANSI_I, "j": kVK_ANSI_J, "k": kVK_ANSI_K, "l": kVK_ANSI_L, "m": kVK_ANSI_M, "n": kVK_ANSI_N,
        "o": kVK_ANSI_O, "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R, "s": kVK_ANSI_S, "t": kVK_ANSI_T, "u": kVK_ANSI_U,
        "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X, "y": kVK_ANSI_Y, "z": kVK_ANSI_Z,
        "0": kVK_ANSI_0, "1": kVK_ANSI_1, "2": kVK_ANSI_2, "3": kVK_ANSI_3, "4": kVK_ANSI_4, "5": kVK_ANSI_5, "6": kVK_ANSI_6,
        "7": kVK_ANSI_7, "8": kVK_ANSI_8, "9": kVK_ANSI_9,
        " ": kVK_Space, "-": kVK_ANSI_Minus, "=": kVK_ANSI_Equal, "[": kVK_ANSI_LeftBracket, "]": kVK_ANSI_RightBracket,
        "\\": kVK_ANSI_Backslash, ";": kVK_ANSI_Semicolon, "'": kVK_ANSI_Quote, ",": kVK_ANSI_Comma, ".": kVK_ANSI_Period,
        "/": kVK_ANSI_Slash, "`": kVK_ANSI_Grave,
    ]
    private static let shifted: [Character: Character] = [
        "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0",
        "_": "-", "+": "=", "{": "[", "}": "]", "|": "\\", ":": ";", "\"": "'", "<": ",", ">": ".", "?": "/", "~": "`",
    ]

    package static func keyCode(for char: Character) -> (UInt16, Bool)? {
        if let code = unshifted[char] { return (UInt16(code), false) }
        if let base = shifted[char], let code = unshifted[base] { return (UInt16(code), true) }
        if char.isUppercase, let lower = char.lowercased().first, let code = unshifted[lower] { return (UInt16(code), true) }
        return nil
    }
}

/// A drag as AppKit hands one to a destination, over a private pasteboard.
/// The E2E drives a pane's NSDraggingDestination methods with it; nothing
/// goes through the system's drag machinery.
@MainActor
package final class E2EDraggingInfo: NSObject, NSDraggingInfo {
    package let draggingPasteboard: NSPasteboard
    package let draggingDestinationWindow: NSWindow?
    package let draggingSequenceNumber = Int.random(in: 1...1_000_000)
    package var draggingSourceOperationMask: NSDragOperation { [.copy, .link, .generic] }
    package var draggingLocation: NSPoint { .zero }
    package var draggedImageLocation: NSPoint { .zero }
    package nonisolated var draggedImage: NSImage? { nil }
    package var draggingSource: Any? { nil }
    package var draggingFormation: NSDraggingFormation = .default
    package var animatesToDestination = false
    package var numberOfValidItemsForDrop = 0
    package var springLoadingHighlight: NSSpringLoadingHighlight { .none }

    package init(pasteboard: NSPasteboard, window: NSWindow?) {
        draggingPasteboard = pasteboard
        draggingDestinationWindow = window
    }

    package func slideDraggedImage(to screenPoint: NSPoint) {}
    package func enumerateDraggingItems(
        options enumOpts: NSDraggingItemEnumerationOptions = [], for view: NSView?, classes classArray: [AnyClass],
        searchOptions: [NSPasteboard.ReadingOptionKey: Any] = [:], using block: @escaping (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void
    ) {}
    package func resetSpringLoading() {}
}

/// The source side of a file promise: names the file and writes it when
/// asked, as Photos or Safari do.
package final class E2EPromise: NSObject, NSFilePromiseProviderDelegate {
    package let data: Data

    package init(data: Data) { self.data = data }

    package func filePromiseProvider(_ filePromiseProvider: NSFilePromiseProvider, fileNameForType fileType: String) -> String { "promised.png" }

    package func filePromiseProvider(_ filePromiseProvider: NSFilePromiseProvider, writePromiseTo url: URL, completionHandler: @escaping ((any Error)?) -> Void) {
        do {
            try data.write(to: url)
            completionHandler(nil)
        } catch {
            completionHandler(error)
        }
    }
}

/// The longest the main thread went without running a 50 ms timer.
@MainActor
private final class StallMeter {
    private var timer: Timer?
    private var last = Date()
    private(set) var worst: TimeInterval = 0

    init() {
        timer = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                let now = Date()
                self.worst = max(self.worst, now.timeIntervalSince(self.last) - 0.05)
                self.last = now
            }
        }
        RunLoop.main.add(timer!, forMode: .common)
    }

    func reset() {
        worst = 0
        last = Date()
    }

    func stop() { timer?.invalidate() }
}
#endif
