#if E2E
import AppKit

/// AGT-N6: Ask Another Agent to Review… — a Codex tab's work (its branch's
/// commit, what isn't committed, what it was asked and said, from a
/// fixture rollout in the isolated run's Codex folder) handed through the
/// Ask Agent sheet, its whole prompt shown; never offered to itself.
extension E2ERunner {
    func agentReviewChecks(piTab: Tab) async {
        let repo = scratch.appendingPathComponent("review-repo", isDirectory: true).resolvingSymlinksInPath()
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        let file = repo.appendingPathComponent("export.swift")
        try? "let rows = load()\n".write(to: file, atomically: true, encoding: .utf8)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "Start"], in: repo)
        try? await git(["checkout", "-q", "-b", "feat/export"], in: repo)
        try? "let rows = load()\nfor row in rows { stream(row) }\n".write(to: file, atomically: true, encoding: .utf8)
        try? await git(["commit", "-qam", "Stream the export rows"], in: repo)
        try? "let rows = load()\nfor row in rows { stream(row) }\nflush()\n".write(to: file, atomically: true, encoding: .utf8)

        // What the agent was asked and said: its rollout, a fixture.
        let id = "0199e2e0-4e71-7e5f-8a9b-0c1d2e3f4a5b"
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy/MM/dd"
        let day = AppEnvironment.codexSessionsDirectory.appendingPathComponent(formatter.string(from: Date()), isDirectory: true)
        try? FileManager.default.createDirectory(at: day, withIntermediateDirectories: true)
        let rollout = day.appendingPathComponent("rollout-2026-12-04T10-00-00-\(id).jsonl")
        let lines = [
            #"{"type":"session_meta","payload":{"id":"\#(id)","cwd":"\#(repo.path)"}}"#,
            #"{"type":"event_msg","payload":{"type":"user_message","message":"stream the export instead of loading it"}}"#,
            #"{"type":"event_msg","payload":{"type":"agent_message","message":"The export streams its rows now."}}"#,
        ]
        try? (lines.joined(separator: "\n") + "\n").write(to: rollout, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: rollout) }

        app.newTab(in: repo, agent: .codex, startAgent: false)
        guard let codexTab = app.store.selected, codexTab.agent == .codex else { return check("a Codex tab in the checkout", false) }
        app.newTab(in: scratch)
        guard let shellTab = app.store.selected else { return check("a shell tab", false) }
        let title = TerminalWindowController.reviewMenuTitle
        check("an agent tab's menu offers the review", app.menu(for: codexTab).items.contains { $0.title == title })
        check("a shell's doesn't", !app.menu(for: shellTab).items.contains { $0.title == title })

        app.askForReview(of: codexTab)
        let shown = await eventually(10) { self.app.askAgent.isOpen && self.window.attachedSheet != nil }
        check("the Ask Agent sheet opens over the work", shown)
        let model = app.askAgent
        check("named as Codex's work", model.subject == "Codex's work in “\(codexTab.title)”", model.subject ?? "none")
        check("its whole prompt shown before it goes", model.showsBrief)
        check(
            "the branch, its commit, since it left main",
            model.selection.contains("branch feat/export since it left main (1 commit")
                && model.selection.contains("- Stream the export rows"), model.selection)
        check("what it was asked, said, and the diff", model.parts.map(\.title) == ["What it was asked", "What it said last", "The diff"], "\(model.parts.map(\.title))")
        check(
            "read from its own session file",
            model.parts.first?.text.contains("stream the export instead of loading it") == true
                && model.parts.dropFirst().first?.text.contains("The export streams its rows now.") == true)
        check("never offered to itself", !model.targets.contains { $0.id == codexTab.id } && model.targets.last?.id == nil)
        let prompt = await app.askAgentPrompt()
        check(
            "the diff since the base, what isn't committed too", prompt.contains("+for row in rows { stream(row) }") && prompt.contains("+flush()"),
            String(prompt.suffix(400)))
        check("asks for a review, not a change", prompt.contains("Don't change any files"))
        model.stop()
        if let sheet = window.attachedSheet { window.endSheet(sheet) }
        _ = await eventually(5) { self.window.attachedSheet == nil }

        // Outside a checkout there is nothing to hand on: said, no sheet.
        var said: String?
        app.askAgentHintRecorder = { said = $0 }
        app.askForReview(of: piTab)
        check("outside a checkout it says there's nothing to review", await eventually(5) { said == "Nothing to review" }, said ?? "nothing said")
        app.askAgentHintRecorder = nil
        check("and no sheet", !app.askAgent.isOpen && window.attachedSheet == nil)
    }
}
#endif
