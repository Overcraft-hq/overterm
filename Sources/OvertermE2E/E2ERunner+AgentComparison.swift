#if E2E
import AppKit
import Foundation

/// ERA-N9: Try with… — one task to three agents on sibling branches from
/// the same base, one island, compared in the right slot (state, changes
/// since the base, cost where the agent's log is read), heads compared in
/// a review tab, one kept — and the others' tabs and worktrees only ever
/// through the questions that already ask. No agent is started: the tabs
/// are opened with their agents' commands untyped.
extension E2ERunner {
    func agentComparisonChecks(repo: URL) async {
        let text = "Sepete kupon alanı ekle"
        let agents: [Agent] = [.claude, .codex, .gemini]
        func path(_ agent: Agent) -> String { TaskRecord.key(scratch.appendingPathComponent("proj-wt-feat-try-\(agent.rawValue)")) }

        // Claude's log for its sibling (the run's own folder, never ~/.claude): its cost is read.
        let projects = ClaudeUsageReader.projectsDirectory
        let line =
            #"{"type":"assistant","timestamp":"2026-09-23T10:00:00.000Z","message":{"id":"msg_t","model":"claude-opus-4-8","usage":{"input_tokens":1200,"output_tokens":300,"cache_read_input_tokens":40000,"cache_creation_input_tokens":0}}}"#
            + "\n"
        let claudePath = path(.claude)
        for folder in Set([claudePath, URL(fileURLWithPath: claudePath).resolvingSymlinksInPath().path]) {
            let dir = projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: folder))
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try? line.write(to: dir.appendingPathComponent("session.jsonl"), atomically: true, encoding: .utf8)
        }

        // A refusal makes nothing: one agent isn't a comparison; an existing branch is refused before anything.
        do {
            try await app.createComparison(repo: repo, branch: "feat/try", base: "main", agents: [.claude], startAgents: false)
            check("Try with… refuses one agent", false)
        } catch {
            check("Try with… refuses one agent", error.localizedDescription.contains("two or three"), error.localizedDescription)
        }
        try? await git(["branch", "feat/taken-codex", "main"], in: repo)
        do {
            try await app.createComparison(repo: repo, branch: "feat/taken", base: "main", agents: [.claude, .codex], startAgents: false)
            check("an existing sibling branch is refused", false)
        } catch {
            let made = FileManager.default.fileExists(atPath: scratch.appendingPathComponent("proj-wt-feat-taken-claude").path)
            check("an existing sibling branch is refused, making nothing", error.localizedDescription.contains("feat/taken-codex") && !made, error.localizedDescription)
        }

        let id: String
        do {
            id = try await app.createComparison(repo: repo, branch: "feat/try", base: "main", agents: agents, task: text, startAgents: false)
        } catch {
            return check("Try with… makes the siblings", false, error.localizedDescription)
        }
        let records = TaskRecords.shared.records.filter { $0.comparison == id }
        check(
            "a sibling a record, each on <branch>-<agent> from the same base with the same task",
            records.map(\.branch).sorted() == ["feat/try-claude", "feat/try-codex", "feat/try-gemini"] && records.allSatisfy { $0.base == "main" && $0.task == text },
            "\(records.map { "\($0.branch) \($0.base) \($0.task)" })")
        check("each a worktree of its own", agents.allSatisfy { FileManager.default.fileExists(atPath: path($0) + "/.git") })
        let tabs = agents.compactMap { agent in app.store.tabs.first { $0.customTitle == "feat/try-\(agent.rawValue)" } }
        check("each its agent's tab", tabs.map(\.agent) == agents.map { Optional($0) }, "\(tabs.map { String(describing: $0.agent) })")
        let groups = Set(tabs.compactMap(\.groupID))
        check(
            "all in one island named after the branch", tabs.count == 3 && groups.count == 1 && app.store.group(groups.first)?.name == "feat/try",
            "\(groups.count) \(app.store.group(groups.first)?.name ?? "none")")
        check("each launch guarded as New Task's is", tabs.allSatisfy { $0.terminal.killGuard == app.agentCommand($0.agent!, in: URL(fileURLWithPath: path($0.agent!))).kills })
        if let first = tabs.first { check("its tab offers Compare Agents", app.agentComparisonMenuItem(for: first) != nil) }

        // The comparison in the right slot.
        let model = app.agentComparison
        check("the comparison opens in the right slot", app.rightPane.mode == .agents && app.rightPane.agentsOpened)
        check("one card a sibling", await eventually(5) { model.entries.map(\.agent) == agents.map { Optional($0) } }, "\(model.entries.map(\.branch))")
        try? "kupon\nalanı\n".write(to: URL(fileURLWithPath: path(.codex)).appendingPathComponent("coupon.txt"), atomically: true, encoding: .utf8)
        await model.reload(costs: true)
        let codex = model.entries.first { $0.agent == .codex }
        let claude = model.entries.first { $0.agent == .claude }
        let gemini = model.entries.first { $0.agent == .gemini }
        check("Codex's change counted as Branch counts it", codex?.count == AgentComparison.Count(files: 1, added: 2, removed: 0), "\(String(describing: codex?.count))")
        check("Claude's: none since main", claude.map(AgentComparison.countText) == "no changes since main", claude.map(AgentComparison.countText) ?? "")
        check("Claude's cost read from its own log", claude.map { AgentComparison.costText($0.cost).contains("tokens") } == true, claude.map { AgentComparison.costText($0.cost) } ?? "")
        check("Codex's said not found", codex?.cost == .notFound(.codex), "\(String(describing: codex?.cost))")
        check("Gemini's said not read", gemini?.cost == .notRead(.gemini), "\(String(describing: gemini?.cost))")
        if let view = app.diffItem?.viewController.view {
            Self.accessibilityTree(true)
            defer { Self.accessibilityTree(false) }
            let card = { Self.accessibilityElementTexts(view).joined(separator: " ") }
            let drawn = await eventually(5) { card().contains("feat/try-codex") && card().contains("1 file +2 −0") && card().contains("cost not read") }
            check("the cards draw each sibling, its changes and cost", drawn, String(card().prefix(400)))
        }

        // Heads compared: what Codex has that Claude hasn't, the branches' commits.
        try? await git(["add", "coupon.txt"], in: URL(fileURLWithPath: path(.codex)))
        try? await git(["commit", "-q", "-m", "coupon"], in: URL(fileURLWithPath: path(.codex)))
        if let claude, let codex {
            model.compare(claude, codex)
            let review = app.shownReview
            check("Compare with… opens the two heads in a review tab", review?.source == .paths(base: "feat/try-claude", head: "feat/try-codex", paths: ["."]))
            let listed = await eventually(10) { review?.files.map(\.path) == ["coupon.txt"] }
            check("…listing what one has that the other hasn't", listed, "\(review?.files.map(\.path) ?? [])")
            if let review { app.closeReview(review) }
        }

        // Keep This One: asked, nothing removed.
        guard let claudeEntry = model.entries.first(where: { $0.agent == .claude }) else { return check("Claude's card", false) }
        model.act(.keep, claudeEntry)
        let asked = await eventually(5) { self.app.window?.attachedSheet != nil }
        check("Keep This One asks, saying nothing is removed", asked && sheetTexts().contains { $0.contains("Nothing is removed by this answer") }, "\(sheetTexts())")
        _ = clickSheetButton("Keep This One")
        _ = await eventually(3) { self.app.window?.attachedSheet == nil }
        check("…the one kept marked", await eventually(3) { AgentComparison.kept(model.entries)?.agent == .claude })
        check("…every worktree still there", agents.allSatisfy { FileManager.default.fileExists(atPath: path($0)) })
        let codexNow = model.entries.first { $0.agent == .codex }
        check("the others' first step is their tabs", codexNow.map(AgentComparison.windDown) == .closeTabs(1), "\(String(describing: codexNow.map(AgentComparison.windDown)))")

        // Their tabs closed (the scenario's own close), the removal is the existing question.
        app.closeTabsWithoutAsking(tabs.filter { $0.agent != .claude })
        let removable = await eventually(5) {
            model.entries.first { $0.agent == .gemini }.map(AgentComparison.windDown) == .remove(uncommitted: model.entries.first { $0.agent == .gemini }?.uncommitted)
        }
        check("with no tab left, the removal is offered", removable)
        if let geminiEntry = model.entries.first(where: { $0.agent == .gemini }) {
            model.act(.remove, geminiEntry)
            let removing = await eventually(8) { self.app.window?.attachedSheet != nil }
            check("Remove Worktree… asks first", removing && sheetTexts().contains { $0.contains("proj-wt-feat-try-gemini") || $0.contains("worktree") }, "\(sheetTexts())")
            _ = clickSheetButton("Cancel")
            _ = await eventually(3) { self.app.window?.attachedSheet == nil }
            check("…cancelled, nothing is removed", FileManager.default.fileExists(atPath: path(.gemini)))
        }

        // Cleaned up as a person would, outside: the records go with their worktrees.
        app.closeTabsWithoutAsking(app.store.tabs.filter { $0.customTitle?.hasPrefix("feat/try-") == true })
        for agent in agents { try? await git(["worktree", "remove", "--force", path(agent)], in: repo) }
        await app.worktrees.refresh()
        check("the siblings' records go with their worktrees", await eventually(5) { !TaskRecords.shared.records.contains { $0.comparison == id } })
        app.rightPane.agentsOpened = false
        app.rightPane.mode = .changes
    }
}
#endif
