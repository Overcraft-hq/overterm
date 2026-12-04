#if E2E
import AppKit

/// AGT-N5: Codex's sessions in the Sessions panel — a rollout written where
/// an isolated run reads them (`AppEnvironment.codexSessionsDirectory`, the
/// support folder's, never the user's ~/.codex) —, the panel's filter, and
/// a session's transcript read only in the right slot with its Resume.
extension E2ERunner {
    func codexSessionsChecks(repo: URL) async {
        let id = "0199e2e0-c0de-7e5f-8a9b-0c1d2e3f4a5b"
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy/MM/dd"
        let day = AppEnvironment.codexSessionsDirectory.appendingPathComponent(formatter.string(from: Date()), isDirectory: true)
        try? FileManager.default.createDirectory(at: day, withIntermediateDirectories: true)
        let file = day.appendingPathComponent("rollout-2026-12-03T10-00-00-\(id).jsonl")
        let lines = [
            #"{"type":"session_meta","payload":{"id":"\#(id)","cwd":"\#(repo.path)"}}"#,
            #"{"type":"event_msg","payload":{"type":"user_message","message":"tidy the billing export"}}"#,
            #"{"type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"make export\"]}"}}"#,
            #"{"type":"event_msg","payload":{"type":"agent_message","message":"The export now streams its rows."}}"#,
        ]
        try? (lines.joined(separator: "\n") + "\n").write(to: file, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: file) }

        app.refreshSessions()
        let listed = await eventually(5) { self.app.sessions.sessions.contains { $0.id == id } }
        let row = app.sessions.sessions.first { $0.id == id }
        check("Codex's session is listed beside the others", listed && row?.agent == .codex, app.sessions.sessions.map(\.id).joined(separator: ", "))
        check("by what was typed", row?.lastPrompt == "tidy the billing export")
        check("resumed by its own id", row?.resumeCommand(Settings.shared.launch(for: .codex))?.contains("codex resume \(id)") == true)
        check("what isn't read is said", SessionsModel.unread.contains("pi") && SessionsModel.unread.contains("Gemini"))

        // The filter: words in titles and prompts.
        app.sessions.filter = "billing"
        check("the filter keeps the session it names", app.sessions.shown.map(\.id) == [id], app.sessions.shown.map(\.id).joined(separator: ", "))
        app.sessions.filter = "billing nowhere-at-all"
        check("every word must match", app.sessions.shown.isEmpty)
        app.sessions.filter = ""
        check("an empty filter keeps them all", app.sessions.shown.count == app.sessions.sessions.count)
        // AGT-U10: what the panel says when it has none, by agent.
        app.sessions.filter = "codex nowhere-at-all"
        check(
            "a filter naming Codex that keeps nothing says so", app.sessions.shown.isEmpty && SessionsModel.noMatch(app.sessions.filter) == "No Codex session matches “nowhere-at-all”")
        app.sessions.filter = ""
        check("the empty panel names the agents it reads", SessionsModel.empty(in: "sessrepo").hasPrefix("No Claude, Codex or opencode sessions"))
        check("a short list offers no older page", !app.sessions.canShowOlder && app.sessions.limit == SessionsModel.page)

        // Its transcript, read only, in the right slot.
        guard let row else { return }
        app.showSessionTranscript(row)
        check("the transcript takes the right slot", app.rightPane.mode == .session && app.rightPane.sessionOpened)
        let read = await eventually(5) { self.app.sessionTranscript.transcript != nil }
        let entries = app.sessionTranscript.transcript?.entries ?? []
        check(
            "who said what, and the tool it ran",
            read && entries.map(\.role) == [.you, .tool, .agent]
                && entries.last?.text == "The export now streams its rows.", entries.map(\.text).joined(separator: " | "))
        let count = app.store.tabs.count
        app.resume(row, inNewTab: true, start: false)
        check(
            "Resume in New Tab opens a Codex tab where it ran",
            app.store.tabs.count == count + 1 && app.store.selected?.agent == .codex && app.store.selected?.workingDirectory == repo.path)
    }
}
#endif
