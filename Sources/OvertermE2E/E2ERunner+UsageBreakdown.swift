#if E2E
import AppKit
import Foundation

/// AGT-N3: where the spend went — by worktree, session, model and day —
/// from the same logs the pane already reads (this scenario's own, never
/// yours), and the near-limit notice: off until set, once a window, never
/// for one that rolled over.
extension E2ERunner {
    func usageBreakdownChecks() async {
        let project = ClaudeUsageReader.projectsDirectory.appendingPathComponent("-tmp-fake-acme-api")
        try? FileManager.default.createDirectory(at: project.appendingPathComponent("7d3e0c11/subagents"), withIntermediateDirectories: true)
        let iso = ISO8601DateFormatter()
        iso.formatOptions = [.withInternetDateTime]
        let stamp = iso.string(from: Date().addingTimeInterval(-300))
        func reply(_ id: String, model: String) -> String {
            #"{"type":"assistant","cwd":"/tmp/fake-acme/api","sessionId":"7d3e0c11","timestamp":"\#(stamp)","message":{"id":"\#(id)","model":"\#(model)","usage":{"input_tokens":2000000,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#
        }
        try? (reply("msg_api", model: "claude-opus-5") + "\n").write(
            to: project.appendingPathComponent("7d3e0c11.jsonl"), atomically: true, encoding: .utf8)
        // A subagent's transcript counts under the session that started it.
        try? (reply("msg_sub", model: "claude-sonnet-5") + "\n").write(
            to: project.appendingPathComponent("7d3e0c11/subagents/agent-1.jsonl"), atomically: true, encoding: .utf8)
        app.usage.worktreeRoots = ["/tmp/fake-acme"]
        app.usage.scope = .week

        let read = await eventually(8) {
            self.app.usage.breakdown.byWorktree(roots: self.app.usage.worktreeRoots).contains { $0.title == "fake-acme" }
        }
        let worktrees = app.usage.breakdown.byWorktree(roots: app.usage.worktreeRoots)
        check("the spend is cut by worktree, a subfolder under its checkout", read, "\(worktrees.map(\.title))")
        check("…the earlier logs' folders their own rows", worktrees.contains { $0.title == "No folder in its log" } && worktrees.contains { $0.title == "tmp" })
        let sessions = app.usage.breakdown.bySession(roots: app.usage.worktreeRoots)
        let session = sessions.first { $0.title.hasSuffix("7d3e0c11") }
        check("by session, its subagent in it", session?.spend.models.count == 2, "\(sessions.map(\.title))")
        check("…Codex's rollout a session of its own", sessions.contains { $0.provider == .codex })
        let models = app.usage.breakdown.byModel().map(\.detail)
        check("by model", models.contains("claude-opus-5") && models.contains("claude-sonnet-5") && models.contains("gpt-5.6-sol"), "\(models)")
        let days = app.usage.breakdown.byDay(from: app.usage.scope.start())
        check("by day, a bar for every day of the week", days.count == 8 && (days.last?.spend.tokens.total ?? 0) > 0, "\(days.count)")
        check("the cards' totals are the cuts' sum", app.usage.breakdown.spend.tokens.total == app.usage.providers.map(\.spend.tokens.total).reduce(0, +))
        if let view = app.diffItem?.viewController.view {
            Self.accessibilityTree(true)
            check("the pane shows where it went", await eventually(5) { Self.accessibilityPress("usage.breakdown", in: view, press: false) })
            app.usage.cut = .day
            check("…and the days as bars", await eventually(5) { Self.accessibilityPress("usage.days", in: view, press: false) })
            Self.accessibilityTree(false)
        }

        // The notice: off by default; set, Codex's 88% says so once.
        let before = AttentionNotifier.usagePosted
        UsageModel.alert(app.usage.providers)
        check("no notice while the setting is off", AttentionNotifier.usagePosted == before)
        Settings.shared.set("general.usageWarnAt", .string("80"))
        UsageModel.alert(app.usage.providers)
        let posted = AttentionNotifier.usagePosted.dropFirst(before.count)
        check("set at 80%, Codex's 88% window notifies", posted.contains { $0.hasPrefix("Codex: 5-hour at 88%") }, "\(Array(posted))")
        check("…and Claude's 42% doesn't", !posted.contains { $0.hasPrefix("Claude") })
        UsageModel.alert(app.usage.providers)
        check("…once a window", AttentionNotifier.usagePosted.count == before.count + posted.count)
        Settings.shared.set("general.usageWarnAt", .string("off"))
        app.usage.scope = .today
        app.usage.cut = .worktree
    }
}
#endif
