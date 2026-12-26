#if E2E
import AppKit
import Foundation

/// `task_start`: a second agent proposed by the one in a pane. Both agents
/// are a stand-in (a program called claude that writes what it reads to a
/// file) and the repository is a scratch one.
extension E2ERunner {
    private func taskCall(_ arguments: [String: Any], pane: String) async -> (text: String, isError: Bool) {
        let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "task_start", "arguments": arguments] as [String: Any]]
        let result = await BrowserMCP.handle(message, browser: { nil }, pane: pane)?["result"] as? [String: Any]
        return (((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "", result?["isError"] as? Bool == true)
    }

    private func taskListed(pane: String) async -> Bool {
        let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil }, pane: pane)
        let tools = (answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]] ?? []
        return tools.contains { $0["name"] as? String == "task_start" }
    }

    /// The window, or the sheet over it, dark then light.
    private func taskPictures(_ name: String, sheet: Bool) async {
        guard let folder = ProcessInfo.processInfo.environment["OVERTERM_E2E_READ_DIR"], !folder.isEmpty else { return }
        try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        func picture(_ suffix: String) {
            let path = (folder as NSString).appendingPathComponent("task-start-\(name)-\(suffix).png")
            guard sheet, let over = window.attachedSheet, app.windowImage(over) == nil else {
                return app.captureWindow(to: path, window: sheet ? window.attachedSheet : nil)
            }
            // The window server gives no picture of an alert's window here: drawn by its views, on its background.
            guard let view = over.contentView, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
            view.effectiveAppearance.performAsCurrentDrawingAppearance {
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
                NSColor.windowBackgroundColor.setFill()
                NSRect(origin: .zero, size: view.bounds.size).fill()
                NSGraphicsContext.restoreGraphicsState()
                view.cacheDisplay(in: view.bounds, to: rep)
            }
            try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
        }
        await pause(0.8)
        picture("dark")
        Settings.shared.set("appearance.theme", .string("Catppuccin Latte"))
        _ = await eventually(3) { self.app.theme?.isDark == false }
        await pause(0.8)
        picture("light")
        Settings.shared.set("appearance.theme", nil)
        _ = await eventually(3) { self.app.theme?.isDark == true }
        await pause(0.4)
    }

    private func taskText() -> NSTextView? {
        Self.find(NSTextView.self, in: window.attachedSheet?.contentView) { $0.accessibilityIdentifier() == "newTask.task" }
    }

    private func taskNote(_ identifier: String) -> String? {
        window.attachedSheet?.contentView.flatMap { Self.accessibilityElement(identifier, in: $0)?.text }
    }

    package func agentTaskScenario() async {
        let repo = scratch.appendingPathComponent("shop")
        let mine = scratch.appendingPathComponent("shop-login")
        let stand = scratch.appendingPathComponent("claude")
        let got = scratch.appendingPathComponent("task-got")
        do {
            try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
            try await git(["init", "-q", "-b", "main"], in: repo)
            try Data("shop\n".utf8).write(to: repo.appendingPathComponent("README"))
            try await git(["add", "."], in: repo)
            try await git(["commit", "-q", "-m", "init"], in: repo)
            try await git(["worktree", "add", "-q", "-b", "feat/login", mine.path], in: repo)
            // Raw, as an agent is: a prompt, then every byte it reads — the
            // caller's go to a file of its own.
            let source = scratch.appendingPathComponent("claude.c")
            try Data(
                """
                #include <stdio.h>
                #include <termios.h>
                #include <unistd.h>
                int main(int c, char **v) {
                    struct termios t;
                    tcgetattr(0, &t); cfmakeraw(&t); tcsetattr(0, TCSANOW, &t);
                    FILE *f = fopen(c > 1 && v[1][0] == '/' ? v[1] : "\(got.path)", "w");
                    write(1, "> ", 2);
                    char b[4096]; ssize_t n;
                    while ((n = read(0, b, sizeof b)) > 0) { fwrite(b, 1, n, f); fflush(f); }
                }
                """.utf8
            ).write(to: source)
            _ = try await Git.run(URL(fileURLWithPath: "/usr/bin/cc"), ["-o", stand.path, source.path], in: scratch)
        } catch { return check("a repository and a stand-in agent", false, "\(error)") }

        Self.accessibilityTree(true)
        app.newTab(in: mine)
        guard let tab = app.store.selected else { return check("a tab to propose from", false) }
        tab.customTitle = "api"
        let pane = tab.terminal.processTag
        let approvals = MCPApprovals.shared
        let find = app.findAgent
        var skipped: TimeInterval = 0
        AgentTaskMCP.now = { Date().addingTimeInterval(skipped) }
        app.findAgent = { _ in .found(stand, onPath: true) }
        app.taskStandInAgent = stand.path
        defer {
            app.findAgent = find
            app.taskStandInAgent = nil
            approvals.inFront = nil
            AgentTaskMCP.reset()
            Settings.shared.set(AgentTaskProposal.settingKey, nil)
            Self.accessibilityTree(false)
        }

        let short: [String: Any] = ["branch": "fix/cart", "task": "Fix the cart's total\u{1B}[8m when a coupon is used."]
        check("off by default: the tool isn't listed", !(await taskListed(pane: pane)))
        let off = await taskCall(short, pane: pane)
        check("and a call is refused", off.isError && off.text == AgentTaskProposal.unavailable, off.text)
        Settings.shared.set(AgentTaskProposal.settingKey, .bool(true))
        check("on, it is", await taskListed(pane: pane))
        await settledPrompt()
        let shell = await taskCall(short, pane: pane)
        check("a shell with no agent proposes nothing", shell.isError && shell.text == AgentTaskProposal.noAgent, shell.text)
        tab.terminal.insertText("\(stand.path) \(scratch.path)/caller-got")
        tab.terminal.pressReturn()
        check(
            "the caller's agent is up",
            await eventuallyAsync(10) { await PaneAgent.read([(id: tab.id, tags: [pane])], folders: false)[tab.id] != nil })

        // In front: the sheet, Return on Not Now.
        approvals.inFront = { _ in true }
        let first = Task { @MainActor in await self.taskCall(short, pane: pane) }
        check("in front, the proposal is the pane's sheet", await eventually(10) { self.window.attachedSheet != nil })
        let texts = sheetTexts()
        check("it names the agent and the branch", texts.contains("Claude Code proposes a task on fix/cart"), "\(texts)")
        check("and the tab asking", texts.contains { $0.hasPrefix("Asked through MCP by") && $0.contains("api") }, "\(texts)")
        check(
            "the text is said to be the agent's, its hidden characters shown",
            texts.contains(AgentQuestion.wordsNote) && texts.contains("Fix the cart's total\\u{1B}[8m when a coupon is used."), "\(texts)")
        let button = Self.find(NSButton.self, in: window.attachedSheet?.contentView) { $0.title == AgentTaskProposal.button }
        let no = Self.find(NSButton.self, in: window.attachedSheet?.contentView) { $0.title == AgentTaskProposal.notNow }
        // Over the sheet's first second: its button never has a key, Not Now has Return once it settles.
        var keyed = false
        for _ in 0..<20 {
            if button?.keyEquivalent != "" { keyed = true }
            await pause(0.05)
        }
        check("Return is Not Now's, and never its button's", !keyed && no?.keyEquivalent == "\r", "\(keyed) \(no?.keyEquivalent.debugDescription ?? "none")")
        check("its button takes a click a moment later", await eventually(3) { button?.isEnabled == true })
        await taskPictures("sheet", sheet: true)
        check("Not Now", clickSheetButton(AgentTaskProposal.notNow))
        let declined = await first.value
        check("a No starts nothing and says so", !declined.isError && declined.text == AgentTaskProposal.declined && window.attachedSheet == nil, declined.text)
        skipped += 120
        let again = await taskCall(short, pane: pane)
        check("the same proposal isn't asked again", again.isError && approvals.pending.isEmpty && window.attachedSheet == nil, again.text)

        // Not in front: the Inbox's card.
        approvals.inFront = { _ in false }
        let words = (1...30).map { "\($0). Look at step \($0) of the checkout and note what it does with a coupon." }.joined(separator: "\n")
        let long: [String: Any] = ["branch": "fix/coupon", "base": "feat/login", "task": words]
        let second = Task { @MainActor in await self.taskCall(long, pane: pane) }
        check("not in front, it waits as a card", await eventually(10) { approvals.pending.contains { $0.proposesTask } })
        let another = await taskCall(["branch": "fix/other", "task": "Something else"], pane: pane)
        check("one proposal waits a pane", another.isError && another.text == AgentTaskProposal.waiting, another.text)
        if app.inboxItem?.isCollapsed != false { app.toggleInbox(nil) }
        check(
            "the Inbox has it, its words whole",
            await eventually(3) { self.app.inbox.entries.first { $0.id == tab.id }?.approval?.confirmation.words == words })
        await taskPictures("card", sheet: false)
        if app.inboxItem?.isCollapsed == false { app.toggleInbox(nil) }
        check("nothing was made yet", app.store.tabs.count(where: { $0.workingDirectory?.contains("coupon") == true }) == 0 && window.attachedSheet == nil)
        if let card = approvals.pending.first(where: { $0.proposesTask }) { approvals.answer(card.id, typed: "") }

        // New Task, filled in.
        check("its button opens New Task", await eventually(10) { self.taskText() != nil })
        let fields = sheetTexts()
        check("with the branch, where it starts and the text", fields.contains("fix/coupon") && taskText()?.string == words, "\(fields)")
        check(
            "it says who it is from", await eventually(3) { self.taskNote("newTask.proposal")?.contains("Claude Code in “api”") == true },
            taskNote("newTask.proposal") ?? "nothing")
        let folder = TaskCreator.worktreePath(repo: repo, branch: "fix/coupon", location: Settings.shared.worktreeLocation)
        check("a long text asks to be read", await eventually(3) { self.taskNote("newTask.words")?.contains("Scroll to the end") == true }, taskNote("newTask.words") ?? "nothing")
        if let root = window.attachedSheet?.contentView { _ = Self.accessibilityPress("newTask.create", in: root) }
        await pause(0.8)
        check("and Create does nothing before it is", window.attachedSheet != nil && !FileManager.default.fileExists(atPath: folder.path))
        await taskPictures("new-task", sheet: true)
        if let view = taskText() { view.scrollToEndOfDocument(nil) }
        check("read to its end, it can be created", await eventually(5) { self.taskNote("newTask.words")?.contains("as they are") == true }, taskNote("newTask.words") ?? "nothing")
        if let view = taskText() {
            view.insertText("\nRun the tests after.", replacementRange: NSRange(location: (view.string as NSString).length, length: 0))
        }
        check("an edit is the person's", await eventually(3) { self.taskNote("newTask.words") == "Changed by you." }, taskNote("newTask.words") ?? "nothing")
        await pause(0.3)
        let before = app.store.tabs.count
        if let root = window.attachedSheet?.contentView { check("Create", Self.accessibilityPress("newTask.create", in: root)) }
        let made = await second.value
        check(
            "the caller hears the branch, the folder and what changed",
            !made.isError && made.text.contains("fix/coupon") && made.text.contains(folder.path) && made.text.contains("the task's text") && !made.text.contains("Run the tests"),
            made.text)
        check("the worktree is there", FileManager.default.fileExists(atPath: folder.path) && app.store.tabs.count == before + 1)
        guard let task = app.store.selected, task !== tab else { return check("the task's tab", false) }
        let read = await eventually(40) {
            (try? String(contentsOf: got, encoding: .utf8)).map { $0.contains("Run the tests after.") && $0.hasSuffix("\r") } == true
        }
        let bytes = (try? String(contentsOf: got, encoding: .utf8)) ?? "nothing"
        check("its agent reads the edited text, under whose it is", read && bytes.contains("Proposed by Claude Code in another worktree and approved by the person:"), bytes.debugDescription)

        // A sandboxed proposer's: the sandbox to start with, and a weaker choice said.
        for (agent, weaker) in [(Agent.pi, true), (.claude, false)] {
            app.presentNewTask(
                repo: repo, base: "main",
                proposal: NewTaskProposal(branch: "fix/sandboxed", base: "main", agent: agent, text: "Fix it", by: "Claude Code", tab: "api", isolation: .sandbox))
            _ = await eventually(5) { self.taskText() != nil }
            await pause(0.5)
            check("\(agent.name), proposed from a sandbox: \(weaker ? "said to be weaker" : "starts in it")", (taskNote("newTask.weaker") != nil) == weaker, taskNote("newTask.weaker") ?? "nothing")
            if weaker { await taskPictures("weaker", sheet: true) }
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(3) { self.window.attachedSheet == nil }
        }

        // No chains.
        let started = task.terminal.processTag
        check("the new pane is given no task_start", !(await taskListed(pane: started)))
        let chained = await taskCall(["branch": "fix/more", "task": "More"], pane: started)
        check("and a call from it is refused", chained.isError && chained.text == AgentTaskProposal.noChains, chained.text)
        check(
            "the session keeps its mark", TerminalWindowController.savedStartedByAgent(task) == [true] && TaskRecords.shared.record(for: folder.path)?.startedByAgent?.pane == pane)
        check("the caller still has it", await taskListed(pane: pane))

        // Three No's: held, until Allow Again on the pane's header.
        app.store.select(tab)
        for branch in ["fix/a", "fix/b"] {
            skipped += 120
            let asking = Task { @MainActor in await self.taskCall(["branch": branch, "task": "Do \(branch)"], pane: pane) }
            _ = await eventually(10) { approvals.pending.contains { $0.proposesTask } }
            if let card = approvals.pending.first(where: { $0.proposesTask }) { approvals.answer(card.id, typed: nil) }
            _ = await asking.value
        }
        let blocks = app.blocks(of: tab.terminal)
        check("three No's hold the pane's proposals", blocks.taskProposalsHeld)
        skipped += 60
        let held = await taskCall(["branch": "fix/c", "task": "Do c"], pane: pane)
        check("and the next is refused unasked", held.isError && approvals.pending.isEmpty, held.text)
        await taskPictures("held", sheet: false)
        if let root = window.contentView { check("the header's Allow Again", Self.accessibilityPress("pane.tasksHeld.allow", in: root)) }
        check("lets it ask again", await eventually(3) { !blocks.taskProposalsHeld } && !AgentTaskMCP.isHeld(pane: pane))
        app.closeTabsWithoutAsking([task, tab])
    }
}
#endif
