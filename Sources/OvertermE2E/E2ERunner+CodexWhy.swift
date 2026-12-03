#if E2E
import AppKit
import Foundation

/// GIT-G6, in the `why` scenario: a Codex session's edit says why on its
/// card, in Codex's name — a rollout in Codex's own shape written into the
/// isolated run's sessions folder (`AppEnvironment.codexSessionsDirectory`,
/// never ~/.codex) — and a tab whose agent's sessions aren't read (pi)
/// says so on a card with no reason, instead of an empty strip.
extension E2ERunner {
    func codexWhyChecks() async {
        let repo = scratch.appendingPathComponent("whycodex")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for name in ["a.txt", "b.txt"] { try? "one\n".write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8) }
        try? await git(["add", "."], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        try? "one\ntwo\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        try? "one\nmore\n".write(to: repo.appendingPathComponent("b.txt"), atomically: true, encoding: .utf8)
        let said = "a.txt gets its second line."
        writeCodexRollout(cwd: repo.path, said: said, file: "a.txt")

        let diff = app.diff
        app.newTab(in: repo, agent: .pi, startAgent: false)
        check(
            "the changes pane follows the tab into the Codex checkout",
            await eventually { diff.root?.resolvingSymlinksInPath() == repo.resolvingSymlinksInPath() && diff.files.count == 2 },
            "\(String(describing: diff.root)) \(diff.files.map(\.path))")
        if diff.groupByReason { diff.groupByReason = false }
        let reason = { diff.why(for: "a.txt").shownReasons.first }
        check("a.txt's card says what Codex said making its edit", await eventually(8) { reason()?.reason?.text == said }, "\(String(describing: reason()))")
        check("in Codex's name, never Claude's", reason()?.reason?.agent == .codex && reason()?.reasonHelp.hasPrefix("What Codex said") == true, reason()?.reasonHelp ?? "")
        check("the tab's agent is pi", await eventually { diff.agents.contains(.pi) }, "\(diff.agents)")
        let note = diff.why(for: "b.txt").unreadNote
        check("b.txt, no read session's, says pi's session isn't read", note == "pi's session isn't read: why it changed isn't shown", note ?? "nil")

        Self.accessibilityTree(true)
        let drawn = await eventually(5) {
            guard let root = self.window.contentView else { return false }
            let texts = Self.accessibilityElementTexts(root)
            return texts.contains(where: { $0.contains(said) }) && texts.contains(where: { $0.contains("pi's session isn't read") })
        }
        Self.accessibilityTree(false)
        check("the pane draws Codex's words and the unread note", drawn)
    }

    /// A rollout in Codex's shape (codex-rs `RolloutLine`): session_meta,
    /// turn_context, the prompt, what it said, an apply_patch call and its
    /// output.
    private func writeCodexRollout(cwd: String, said: String, file: String) {
        let sessions = AppEnvironment.codexSessionsDirectory.appendingPathComponent("2026/12/03")
        try? FileManager.default.createDirectory(at: sessions, withIntermediateDirectories: true)
        let start = Date()
        func line(_ type: String, _ payload: [String: Any], at second: Int) -> String {
            let stamp = start.addingTimeInterval(TimeInterval(second)).formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
            let data = (try? JSONSerialization.data(withJSONObject: ["timestamp": stamp, "type": type, "payload": payload])) ?? Data()
            return String(decoding: data, as: UTF8.self)
        }
        let id = "019a0000-0000-0000-0000-0000000000c1"
        let patch = "*** Begin Patch\n*** Update File: \(file)\n@@\n one\n+two\n*** End Patch\n"
        let lines = [
            line("session_meta", ["id": id, "cwd": cwd, "originator": "codex_cli_rs", "cli_version": "0.63.0"], at: 0),
            line("turn_context", ["cwd": cwd, "model": "gpt-5-codex"], at: 0),
            line("response_item", ["type": "message", "role": "user", "content": [["type": "input_text", "text": "Count in a"]]], at: 1),
            line("event_msg", ["type": "user_message", "message": "Count in a"], at: 1),
            line("response_item", ["type": "message", "role": "assistant", "content": [["type": "output_text", "text": said]]], at: 2),
            line("response_item", ["type": "custom_tool_call", "status": "completed", "call_id": "call_1", "name": "apply_patch", "input": patch], at: 3),
            line("response_item", ["type": "custom_tool_call_output", "call_id": "call_1", "output": "Success. Updated the following files:\nM \(file)\n"], at: 4),
        ]
        try? (lines.joined(separator: "\n") + "\n").write(
            to: sessions.appendingPathComponent("rollout-2026-12-03T10-00-00-\(id).jsonl"), atomically: true, encoding: .utf8)
    }
}
#endif
