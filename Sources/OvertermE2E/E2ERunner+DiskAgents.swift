#if E2E
import AppKit
import Foundation

/// Disk's stage 4 (docs/design/disk/analysis.md, 6.5, 6.9, 8): over the
/// run's own home and checkouts — never the user's `~/.claude` or
/// `~/.codex` (`AppEnvironment`'s isolated folders) — and the guard's
/// stand-in figures, as an isolated run reads no volume.
extension E2ERunner {
    /// A repository of the run's own with a Swift build's output, a tab in it.
    private func diskAgentsRepository(_ name: String) async -> (URL, String) {
        let repo = AppEnvironment.diskHome.standardizedFileURL.appendingPathComponent("projects/\(name)")
        let files = FileManager.default
        try? files.createDirectory(at: repo.appendingPathComponent(".build/debug"), withIntermediateDirectories: true)
        try? Data(count: 1_500_000).write(to: repo.appendingPathComponent(".build/debug/app"))
        try? Data("// swift-tools-version:5.9\n".utf8).write(to: repo.appendingPathComponent("Package.swift"))
        try? Data(count: 20_000).write(to: repo.appendingPathComponent("main.swift"))
        try? Data(".build\n".utf8).write(to: repo.appendingPathComponent(".gitignore"))
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "."], in: repo)
        try? await git(["-c", "user.email=e2e@example.com", "-c", "user.name=e2e", "commit", "-q", "-m", "init"], in: repo)
        return (repo, DiskCensus.standard(FileTreeModel.realPath(repo)))
    }

    /// A command typed into `tab` that fails after a moment saying the
    /// disk is full, then the other tab selected so nobody looks at it.
    @discardableResult
    private func diskFailInBackground(_ tab: Tab, then other: Tab, says: String = "write error: No space left on device") async -> Bool {
        let started = out("disk-fail-\(UUID().uuidString)")
        var typed = false
        for _ in 0..<2 where !typed {
            app.reveal(tabID: tab.id)
            await settledPrompt()
            tab.terminal.insertText("touch \(started.path); sleep 2; echo '\(says)' >&2; false")
            tab.terminal.pressReturn()
            typed = await eventually(3) { FileManager.default.fileExists(atPath: started.path) }
        }
        app.reveal(tabID: other.id)
        check("the failing command started", typed)
        return typed
    }

    /// `diskAgents`: the three tools from the run's own pane, the setting,
    /// an agent's view of a failed build; the Agents section.
    package func diskAgentsScenario() async {
        await waitForPrompt()
        DiskSpaceGuard.shared.override = DiskSpace(free: 40_000_000_000, total: 494_000_000_000)
        let (repo, repoPath) = await diskAgentsRepository("agentsapp")
        app.newTab(in: repo)
        guard let agentTab = app.store.selected else { return check("a tab in the run's repository", false) }
        check("its shell is up", await eventually(15) { agentTab.terminal.shellReported })
        await eventually(10) { self.app.diskCheckout(of: agentTab) == repoPath }
        let pane = agentTab.terminal.processTag
        func call(_ name: String, _ arguments: [String: Any] = [:], from: String? = nil) async -> (text: String, isError: Bool, protocolError: Bool) {
            let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]
            let answer = await BrowserMCP.handle(message, browser: { nil }, pane: from ?? pane)
            if answer?["error"] != nil { return ("", true, true) }
            let result = answer?["result"] as? [String: Any]
            let text = ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
            return (text, result?["isError"] as? Bool == true, false)
        }
        func listed() async -> [String] {
            let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil })
            return ((answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]])?.compactMap { $0["name"] as? String } ?? []
        }
        let home = NSHomeDirectory()
        func clean(_ text: String) -> Bool { !text.contains(repo.path) && !text.contains(repoPath) && !text.contains(home) && !text.contains(NSUserName()) }

        let tools = await listed()
        check("agents are offered Disk's three reads and disk_trash", DiskMCP.names.allSatisfy(tools.contains), "\(tools.filter { $0.hasPrefix("disk_") })")
        check("and nothing else that removes", !tools.contains { $0.hasPrefix("disk_") && !DiskMCP.names.contains($0) })
        check("the instructions say when to ask", BrowserMCP.instructions.contains("disk_free"))

        let free = await call("disk_free")
        check("disk_free says the volume's room and the line", !free.isError && free.text.contains("40 GB available of 494 GB") && free.text.contains("Above the low-space line"), free.text)
        check("…that nothing was removed", free.text.contains(DiskAgentText.readOnly))

        let checkout = await call("disk_checkout")
        check("disk_checkout names the build output, relative to the checkout", !checkout.isError && checkout.text.contains(".build/"), checkout.text)
        check("…with what brings it back", checkout.text.contains("Build output (a build makes it again)"), checkout.text)
        check("…and no absolute path or the home's name", clean(checkout.text))
        let narrowed = await call("disk_checkout", ["path": ".build", "limit": 5])
        check("path narrows it", narrowed.text.contains("Only what is inside .build/"), narrowed.text)
        let outside = await call("disk_checkout", ["path": "../../.."])
        check("a path outside the checkout is refused", outside.isError)

        let worktrees = await call("disk_worktrees")
        check("disk_worktrees lists the repository's by name", !worktrees.isError && worktrees.text.contains("main (main checkout, yours)"), worktrees.text)
        check("…names and totals only", clean(worktrees.text))

        await diskTrashChecks(repo: repo, repoPath: repoPath, pane: pane, call: { name, arguments in await call(name, arguments) }, clean: clean)

        let lost = await call("disk_free", from: "pane-\(UUID().uuidString)")
        check("a pane no window has gets nothing", lost.isError)

        // An agent's build fails for want of space: the tab marked, and
        // disk_free from that pane says so — what the agent tells the person.
        app.newTab(in: repo)
        guard let other = app.store.selected, other !== agentTab else { return check("a second tab", false) }
        await diskFailInBackground(agentTab, then: other)
        check(
            "the build's tab is marked for the disk", await eventually(10) { agentTab.activity.fromDisk },
            "\(agentTab.activity.mark) \(agentTab.activity.note ?? "no note"), label \(DiskPaneMarks.shared.marks[pane]?.label ?? "none")")
        let why = await call("disk_free")
        check("disk_free tells the agent its tab's command failed for want of space", why.text.contains("This tab: disk full — 40 GB available"), why.text)

        // The setting: off, the tools go and a call says where to turn them on.
        Settings.shared.set("disk.agentAccess", .bool(false))
        let off = await listed()
        check("switched off, the tools go", DiskMCP.names.allSatisfy { !off.contains($0) })
        let refused = await call("disk_free")
        check("…and a call is refused, naming Settings ▸ Disk", refused.isError || refused.protocolError)
        Settings.shared.set("disk.agentAccess", .bool(true))

        // The Agents section (5): transcripts by checkout, read only.
        let projects = AppEnvironment.claudeProjectsDirectory
        check("the transcripts' folder is the run's own", projects.path.hasPrefix(AppEnvironment.supportDirectory.path))
        let folder = projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: repoPath))
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? Data(count: 1_100_000).write(to: folder.appendingPathComponent("\(UUID().uuidString).jsonl"))
        let sessions = AppEnvironment.codexSessionsDirectory.appendingPathComponent("2026/11")
        try? FileManager.default.createDirectory(at: sessions, withIntermediateDirectories: true)
        try? Data(count: 10_000).write(to: sessions.appendingPathComponent("rollout.jsonl"))
        let page = app.diskPage
        app.showDiskPage(.agents)
        check("5 is Agents", await eventually(3) { page.isShown && page.section == .agents })
        let read = await eventually(15) {
            page.agentRows.contains { $0.entry.name == "Claude Code · agentsapp · main" && ($0.bytes ?? 0) >= 1_000_000 }
                && page.agentRows.contains { $0.entry.name == "Codex · 2026-11" }
        }
        check("Claude's transcripts by the checkout's name, Codex's by month, measured", read, "\(page.agentRows.map(\.entry.name))")
        check("each says who keeps it, none offers a clean", page.agentRows.allSatisfy { !$0.entry.clean.cleans })
        if let row = page.agentRows.first {
            let verbs = page.verbs(for: ["cache:" + row.id]).map(\.title)
            check("its verbs read only: Reveal, Copy Path, Measure Again", Set(verbs).isSubset(of: ["Reveal in Finder", "Copy Path", "Measure Again", "Show in Checkouts"]), "\(verbs)")
        }
        check("4 is still Volume", page.press("4") && page.section == .volume)
        app.toggleDiskPage(nil)
        check("hidden, the section reads nothing more", await eventually(3) { !page.isShown })
        DiskSpaceGuard.shared.override = DiskSpace(free: 40_000_000_000, total: 994_000_000_000)
    }

    /// `disk_trash` (stage 6) from the agent's own pane: a folder outside
    /// its checkout, source and a repository refused unasked; `.build`
    /// asked through `AgentToolGate` — naming the tab and agent, the folder
    /// and what it frees —; Deny moves nothing; a second ask within the
    /// minute refused; Allow moves it into the run's own Trash.
    private func diskTrashChecks(
        repo: URL, repoPath: String, pane: String, call: @escaping (String, [String: Any]) async -> (text: String, isError: Bool, protocolError: Bool),
        clean: (String) -> Bool
    ) async {
        E2EToolQuestions.paused = true
        MCPApprovals.shared.inFront = { _ in false }
        AgentToolGate.shared.reset()
        DiskMCP.lastAsked = [:]
        defer {
            AgentToolGate.shared.reset()
            MCPApprovals.shared.inFront = nil
            E2EToolQuestions.paused = false
        }
        // A repository inside the checkout, and a folder no rule names.
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("vendor/lib/.git"), withIntermediateDirectories: true)
        try? Data(count: 1_200_000).write(to: repo.appendingPathComponent("vendor/lib/blob"))
        func questions() -> [MCPApprovals.Request] { MCPApprovals.shared.pending.filter(E2EToolQuestions.isToolQuestion) }
        let title = "Let the agent move folders of its checkout to the Trash?"
        func started(_ paths: [String]) -> Task<(text: String, isError: Bool, protocolError: Bool), Never> {
            Task { @MainActor in await call("disk_trash", ["paths": paths]) }
        }
        let outside = await call("disk_trash", ["paths": ["../../elsewhere"]])
        check("disk_trash refuses a folder outside its checkout", outside.isError || outside.protocolError, outside.text)
        let refused = await call("disk_trash", ["paths": ["main.swift", "vendor/lib"]])
        check("…refuses source and a repository, unasked, saying why", refused.isError && questions().isEmpty && refused.text.contains("Not moved"), refused.text)
        check("…in words with no absolute path", clean(refused.text), refused.text)

        // Deny: nothing moves.
        let denied = started([".build"])
        _ = await eventually(30) { questions().contains { $0.confirmation.title == title } }
        guard let asked = questions().first(where: { $0.confirmation.title == title }) else {
            _ = await denied.value
            return check("disk_trash asks the person", false, "\(MCPApprovals.shared.pending.map(\.summary))")
        }
        check("disk_trash asks the person", true)
        check("…naming the tab and agent", asked.confirmation.asker?.contains("Asked through MCP") == true, asked.confirmation.asker ?? "-")
        check("…the folder and what it frees", asked.confirmation.detail.contains(".build/") && asked.confirmation.detail.contains("frees"), asked.confirmation.detail)
        check(
            "…with Allow, Allow for This Session, Always Allow and Deny",
            asked.confirmation.button == AgentToolGate.allowOnce && asked.confirmation.choices == [AgentToolGate.allowSession, AgentToolGate.alwaysAllow]
                && asked.confirmation.cancel == AgentToolGate.deny)
        MCPApprovals.shared.answer(asked.id, typed: nil)
        let no = await denied.value
        check("Deny: the agent is told, nothing moved", no.isError && no.text.contains("declined disk_trash"), no.text)
        check("….build still there", FileManager.default.fileExists(atPath: repoPath + "/.build/debug/app"))
        let soon = await call("disk_trash", ["paths": [".build"]])
        check("asked again within the minute: refused, not asked", soon.isError && soon.text.contains("less than a minute") && questions().isEmpty, soon.text)

        // Allow: into the run's own Trash.
        DiskMCP.lastAsked = [:]
        let allowed = started([".build"])
        _ = await eventually(30) { questions().contains { $0.confirmation.title == title } }
        if let again = questions().first(where: { $0.confirmation.title == title }) {
            MCPApprovals.shared.answer(again.id, typed: "")
        } else {
            check("asked again a minute later", false)
        }
        let yes = await allowed.value
        check("Allow: moved, and said", !yes.isError && yes.text.contains("Moved to the Trash") && yes.text.contains(".build/"), yes.text)
        check("…gone from the checkout", !FileManager.default.fileExists(atPath: repoPath + "/.build"))
        let trashed = (try? FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)) ?? []
        check("…into the run's own Trash", trashed.contains { $0.hasPrefix(".build") }, "\(trashed)")
        check("…nothing else moved", FileManager.default.fileExists(atPath: repoPath + "/main.swift") && FileManager.default.fileExists(atPath: repoPath + "/vendor/lib/blob"))
        // The rest of the scenario reads .build again.
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent(".build/debug"), withIntermediateDirectories: true)
        try? Data(count: 1_500_000).write(to: repo.appendingPathComponent(".build/debug/app"))
        DiskMCP.census.markStale(repoPath)
    }

    /// `diskLow`: a failed command marked only when the disk is the
    /// reason, its pane's label and Inbox card, the mark gone with room;
    /// one notification a crossing, another volume's too, and its switch.
    package func diskLowScenario() async {
        await waitForPrompt()
        let guarded = DiskSpaceGuard.shared
        guarded.override = DiskSpace(free: 40_000_000_000, total: 494_000_000_000)
        AttentionNotifier.lowDiskPosted = []
        let (repo, _) = await diskAgentsRepository("lowapp")
        app.newTab(in: repo)
        guard let build = app.store.selected else { return check("a tab for the build", false) }
        app.newTab(in: repo)
        guard let other = app.store.selected, other !== build else { return check("a second tab", false) }

        // A failure that isn't the disk's: no disk mark.
        await diskFailInBackground(build, then: other, says: "error: 3 tests failed")
        await pause(3.5)
        check("a failure the disk didn't cause isn't the disk's", !build.activity.fromDisk && DiskPaneMarks.shared.marks[build.terminal.processTag] == nil)

        // The screen says so: marked, with the figure.
        await diskFailInBackground(build, then: other)
        let marked = await eventually(10) { build.activity.fromDisk }
        check("a command that failed with ENOSPC marks its tab", marked && build.activity.mark == .failed, build.activity.note ?? "no note")
        check("\"disk full — 40 GB available\"", build.activity.note == "disk full — 40 GB available", build.activity.note ?? "")
        check("its pane is labelled", DiskPaneMarks.shared.marks[build.terminal.processTag]?.label == "disk full — 40 GB")
        app.refreshInbox()
        check("the Inbox's card offers Show in Disk", app.inbox.entries.contains { $0.id == build.id && $0.disk })
        // The pane's header says it, as the window draws it.
        app.store.select(build)
        Self.accessibilityTree(true)
        var texts: [String] = []
        let drawn = await eventually(5) {
            texts = Self.accessibilityElementTexts(self.window.contentView ?? NSView())
            return texts.contains { $0.contains("disk full — 40 GB") }
        }
        check("the label is drawn in the pane's header", drawn, texts.filter { $0.contains("disk") }.joined(separator: " | "))
        Self.accessibilityTree(false)
        app.reveal(tabID: other.id)

        // Under 1 GB, any failure is the disk's — the screen not needed.
        guarded.override = DiskSpace(free: 500_000_000, total: 494_000_000_000)
        build.activity.seen()
        await diskFailInBackground(build, then: other, says: "error: link failed")
        check("under 1 GB, a plain failure is the disk's", await eventually(10) { build.activity.note == "disk full — 500 MB available" }, build.activity.note ?? "")
        check("one notification when the volume went under the line", await eventually(3) { AttentionNotifier.lowDiskPosted.count == 1 }, "\(AttentionNotifier.lowDiskPosted)")
        guarded.override = DiskSpace(free: 400_000_000, total: 494_000_000_000)
        await pause(0.5)
        check("not again while it stays under", AttentionNotifier.lowDiskPosted.count == 1)
        check("the label stays while there is no room", DiskPaneMarks.shared.marks[build.terminal.processTag] != nil)

        // Room again: the label and the mark go.
        guarded.override = DiskSpace(free: 40_000_000_000, total: 494_000_000_000)
        check("room again: the label goes", await eventually(3) { DiskPaneMarks.shared.marks[build.terminal.processTag] == nil })
        check("…and the tab's disk mark", !build.activity.fromDisk && build.activity.mark == .none, "\(build.activity.mark)")
        guarded.override = DiskSpace(free: 5_000_000_000, total: 494_000_000_000)
        check("under the line again after being above: told again", await eventually(3) { AttentionNotifier.lowDiskPosted.count == 2 }, "\(AttentionNotifier.lowDiskPosted)")

        // Another volume a checkout is on: its own crossing, its own words.
        guarded.override = DiskSpace(free: 40_000_000_000, total: 494_000_000_000)
        guarded.othersOverride = [DiskVolumeReading(key: "device:9", name: "Projects", device: 9, space: DiskSpace(free: 2_000_000_000, total: 1_000_000_000_000))]
        check("another volume under the line is told by its name", await eventually(3) { AttentionNotifier.lowDiskPosted.last == "Low disk: Projects" }, "\(AttentionNotifier.lowDiskPosted)")
        check("…and the rail's warning says it", guarded.warning?.contains("Projects") == true, guarded.warning ?? "none")

        // The switch: off, no notice.
        guarded.othersOverride = []
        Settings.shared.set("disk.lowSpaceNotifies", .bool(false))
        let posted = AttentionNotifier.lowDiskPosted.count
        guarded.override = DiskSpace(free: 3_000_000_000, total: 494_000_000_000)
        await pause(0.5)
        check("disk.lowSpaceNotifies off: no notification", AttentionNotifier.lowDiskPosted.count == posted)
        Settings.shared.set("disk.lowSpaceNotifies", .bool(true))
        guarded.override = DiskSpace(free: 40_000_000_000, total: 994_000_000_000)
    }
}
#endif
