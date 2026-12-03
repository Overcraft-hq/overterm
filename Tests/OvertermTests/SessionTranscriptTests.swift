import XCTest

@testable import Overterm
@testable import OvertermAgents

/// AGT-N5: Codex's sessions beside Claude's, the panel's filter, and a
/// session's transcript read only — Claude Code's and Codex's formats.
/// Fixtures only: never the user's ~/.claude or ~/.codex.
final class SessionTranscriptTests: XCTestCase {
    private func lines(_ objects: [String]) -> [Data] { objects.map { Data($0.utf8) } }

    func testClaudesTranscriptKeepsWhatWasSaidAndTheTools() {
        let transcript = AgentTranscript.claude(
            lines: lines([
                #"{"type":"user","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>…</local-command-caveat>"}}"#,
                #"{"type":"user","message":{"role":"user","content":"fix the login test"}}"#,
                #"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"Looking at it."},{"type":"tool_use","name":"Bash","input":{"command":"make test"}}]}}"#,
                #"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}"#,
                #"{"type":"assistant","message":{"content":[{"type":"text","text":"Fixed."}]}}"#,
                #"{"type":"ai-title","aiTitle":"Login"}"#,
            ]))
        XCTAssertEqual(transcript.entries.map(\.role), [.you, .agent, .tool, .agent])
        XCTAssertEqual(transcript.entries.first?.text, "fix the login test")
        XCTAssertEqual(transcript.entries[2].text, ClaudeActivity.describe(tool: ["type": "tool_use", "name": "Bash", "input": ["command": "make test"]]))
        XCTAssertFalse(transcript.truncated)
    }

    func testCodexsRolloutKeepsWhatWasSaidAndTheTools() {
        let transcript = AgentTranscript.codex(
            lines: lines([
                #"{"type":"session_meta","payload":{"id":"x","cwd":"/tmp/fake-acme"}}"#,
                #"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context/>"}]}}"#,
                #"{"type":"event_msg","payload":{"type":"user_message","message":"fix the flaky test"}}"#,
                #"{"type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"make test\"]}"}}"#,
                #"{"type":"response_item","payload":{"type":"function_call_output","output":"ok"}}"#,
                #"{"type":"event_msg","payload":{"type":"agent_message","message":"Done."}}"#,
            ]))
        XCTAssertEqual(transcript.entries.map(\.role), [.you, .tool, .agent])
        XCTAssertEqual(transcript.entries.map(\.text), ["fix the flaky test", "shell: make test", "Done."])
    }

    func testALongConversationKeepsItsEnd() {
        let many = (0..<(AgentTranscript.limit + 5)).map { #"{"type":"event_msg","payload":{"type":"user_message","message":"turn \#($0)"}}"# }
        let transcript = AgentTranscript.codex(lines: lines(many))
        XCTAssertEqual(transcript.entries.count, AgentTranscript.limit)
        XCTAssertEqual(transcript.entries.last?.text, "turn \(AgentTranscript.limit + 4)")
        XCTAssertTrue(transcript.truncated)
        let long = String(repeating: "a", count: AgentTranscript.maxCharacters + 10)
        let cut = AgentTranscript.codex(lines: lines([#"{"type":"event_msg","payload":{"type":"agent_message","message":"\#(long)"}}"#]))
        XCTAssertEqual(cut.entries.first?.text.count, AgentTranscript.maxCharacters + 1)
    }

    func testReadingFromTheEndOfAFileSaysEarlierTurnsWereLeftOut() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-transcript-\(UUID().uuidString).jsonl")
        defer { try? FileManager.default.removeItem(at: file) }
        let text = (0..<50).map { #"{"type":"user","message":{"role":"user","content":"prompt \#($0)"}}"# }.joined(separator: "\n") + "\n"
        try text.write(to: file, atomically: true, encoding: .utf8)
        let whole = try XCTUnwrap(AgentTranscript.read(file, agent: .claude))
        XCTAssertEqual(whole.entries.count, 50)
        XCTAssertFalse(whole.truncated)
        let tail = try XCTUnwrap(AgentTranscript.read(file, agent: .claude, tail: 200))
        XCTAssertTrue(tail.truncated)
        XCTAssertEqual(tail.entries.last?.text, "prompt 49")
        XCTAssertNil(AgentTranscript.read(file, agent: .pi), "pi's sessions aren't read")
    }

    func testCodexSessionsInTheFoldersAreListedWithTheirResume() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-codex-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let day = root.appendingPathComponent("2026/12/03")
        try FileManager.default.createDirectory(at: day, withIntermediateDirectories: true)
        let id = "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b"
        func rollout(_ name: String, cwd: String, prompt: String?) throws -> URL {
            let file = day.appendingPathComponent(name)
            var text = #"{"type":"session_meta","payload":{"id":"x","cwd":"\#(cwd)"}}"# + "\n"
            if let prompt { text += #"{"type":"event_msg","payload":{"type":"user_message","message":"\#(prompt)"}}"# + "\n" }
            try text.write(to: file, atomically: true, encoding: .utf8)
            return file
        }
        _ = try rollout("rollout-2026-12-03T10-00-00-\(id).jsonl", cwd: "/tmp/fake-acme/sub", prompt: "fix the flaky test")
        _ = try rollout("rollout-2026-12-03T11-00-00-1199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b.jsonl", cwd: "/tmp/fake-other", prompt: "elsewhere")
        _ = try rollout("rollout-2026-12-03T12-00-00-2199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b.jsonl", cwd: "/tmp/fake-acme", prompt: nil)
        _ = try rollout("notes.jsonl", cwd: "/tmp/fake-acme", prompt: "not a rollout")

        let sessions = CodexSessions.list(in: ["/tmp/fake-acme"], root: root)
        XCTAssertEqual(sessions.map(\.id), [id], "the folder's, with something typed in it")
        XCTAssertEqual(sessions.first?.agent, .codex)
        XCTAssertEqual(sessions.first?.lastPrompt, "fix the flaky test")
        XCTAssertEqual(sessions.first?.directory, "/tmp/fake-acme/sub")
        XCTAssertEqual(sessions.first?.resumeCommand(AgentLaunch()), "codex resume \(id)")
        XCTAssertNil(CodexSessions.id(of: URL(fileURLWithPath: "/x/rollout-2026-12-03T10-00-00-0199.jsonl")))
        let bogus = AgentSession(agent: .codex, id: "x; rm -rf ~", directory: "/tmp", updated: Date(), title: nil, lastPrompt: nil, file: nil)
        XCTAssertNil(bogus.resumeCommand(AgentLaunch()), "never anything but a UUID typed into a shell")
    }

    func testTheFilterLooksInTitlesPromptsFoldersAndAgents() {
        let session = AgentSession(
            agent: .codex, id: "1", directory: "/tmp/acme-api", updated: Date(), title: "Fix the Login race", lastPrompt: "make the tést pass",
            file: nil)
        XCTAssertTrue(AgentSessionFilter.matches(session, ""))
        XCTAssertTrue(AgentSessionFilter.matches(session, "login"))
        XCTAssertTrue(AgentSessionFilter.matches(session, "test pass"), "accents aside")
        XCTAssertTrue(AgentSessionFilter.matches(session, "acme codex"))
        XCTAssertFalse(AgentSessionFilter.matches(session, "login billing"), "every word")
    }

    func testOnlyClaudeAndCodexHaveATranscriptHereTheRestSaySo() {
        let opencode = AgentSession(agent: .opencode, id: "ses_1", directory: "/tmp", updated: Date(), title: "t", lastPrompt: nil, file: nil)
        guard case .failure(let reason) = SessionTranscriptModel.read(opencode) else { return XCTFail("opencode's isn't read") }
        XCTAssertTrue(reason.text.contains("aren't read here"), reason.text)
        XCTAssertTrue(SessionsModel.unread.contains("pi") && SessionsModel.unread.contains("Gemini"))
    }
}
