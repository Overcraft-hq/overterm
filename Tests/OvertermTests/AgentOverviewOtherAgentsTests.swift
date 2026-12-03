import XCTest

@testable import Overterm
@testable import OvertermAgents

/// AGT-U4: the overview's cards for agents other than Claude — Codex's
/// rollout read like Claude's transcript (the lines in Codex's own format,
/// codex-rs `RolloutItem`), and the screen's last lines with a sentence
/// for the agents whose session isn't read. Fixtures only: never the
/// user's ~/.codex.
final class AgentOverviewOtherAgentsTests: XCTestCase {
    private func lines(_ objects: [String]) -> [Data] { objects.map { Data($0.utf8) } }

    private let meta =
        #"{"timestamp":"2026-12-03T10:00:00.000Z","type":"session_meta","payload":{"id":"0199","timestamp":"2026-12-03T10:00:00.000Z","cwd":"/tmp/fake-acme","originator":"codex_cli_rs","cli_version":"0.80.0","base_instructions":{"text":"You are Codex."}}}"#
    private let context =
        #"{"timestamp":"2026-12-03T10:00:01.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>\n  <cwd>/tmp/fake-acme</cwd>\n</environment_context>"}]}}"#
    private let prompt = #"{"timestamp":"2026-12-03T10:00:02.000Z","type":"event_msg","payload":{"type":"user_message","message":"fix the flaky login test"}}"#
    private let reply = #"{"timestamp":"2026-12-03T10:00:05.000Z","type":"event_msg","payload":{"type":"agent_message","message":"I found the race in the session store."}}"#
    private let replyItem =
        #"{"timestamp":"2026-12-03T10:00:05.000Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"I found the race in the session store."}]}}"#
    private let shell =
        #"{"timestamp":"2026-12-03T10:00:06.000Z","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"make test\\nmake lint\"],\"workdir\":\"/tmp/fake-acme\"}","call_id":"call_1"}}"#
    private let output =
        #"{"timestamp":"2026-12-03T10:00:09.000Z","type":"response_item","payload":{"type":"function_call_output","call_id":"call_1","output":"ok"}}"#
    private let patch =
        #"{"timestamp":"2026-12-03T10:00:10.000Z","type":"response_item","payload":{"type":"custom_tool_call","status":"completed","call_id":"call_2","name":"apply_patch","input":"*** Begin Patch\n*** Update File: Sources/Login.swift\n@@\n-a\n+b\n*** End Patch\n"}}"#
    private let tokens =
        #"{"timestamp":"2026-12-03T10:00:11.000Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":null}}"#

    func testCodexWhatItIsDoingNow() {
        let activity = CodexSessionActivity.parse(lines: lines([meta, context, prompt, replyItem, reply, shell, output, tokens]))
        XCTAssertEqual(activity.lastPrompt, "fix the flaky login test", "the environment context is not a prompt")
        XCTAssertEqual(activity.lastReply, "I found the race in the session store.")
        XCTAssertEqual(activity.currentTool, "shell: make test", "bash -lc's script, its first line")
        XCTAssertEqual(activity.cwd, "/tmp/fake-acme")
    }

    func testCodexApplyPatchSaysTheFile() {
        let activity = CodexSessionActivity.parse(lines: lines([meta, prompt, reply, patch]))
        XCTAssertEqual(activity.currentTool, "apply_patch: Sources/Login.swift")
    }

    func testCodexWordsOrAPromptAfterTheToolMeanItIsNotRunningOne() {
        XCTAssertNil(CodexSessionActivity.parse(lines: lines([meta, prompt, shell, output, reply])).currentTool)
        let asked = #"{"type":"event_msg","payload":{"type":"user_message","message":"now the docs"}}"#
        let activity = CodexSessionActivity.parse(lines: lines([meta, prompt, reply, shell, asked]))
        XCTAssertNil(activity.currentTool, "a new prompt came after it")
        XCTAssertEqual(activity.lastPrompt, "now the docs")
    }

    func testCodexOlderRolloutsWithoutEventsStillGiveItsWords() {
        let activity = CodexSessionActivity.parse(lines: lines([meta, replyItem]))
        XCTAssertEqual(activity.lastReply, "I found the race in the session store.")
        XCTAssertFalse(activity.isEmpty)
        XCTAssertTrue(CodexSessionActivity.parse(lines: lines([meta, "not json", tokens])).isEmpty, "nothing a card shows")
    }

    func testCodexToolsDescribed() {
        XCTAssertEqual(
            CodexSessionActivity.describe(tool: ["type": "local_shell_call", "action": ["type": "exec", "command": ["ls", "-la"]]]), "shell: ls -la")
        XCTAssertEqual(
            CodexSessionActivity.describe(tool: ["type": "function_call", "name": "exec_command", "arguments": #"{"cmd":"swift build"}"#]),
            "exec_command: swift build")
        XCTAssertEqual(CodexSessionActivity.describe(tool: ["type": "function_call", "name": "update_plan", "arguments": "{}"]), "update_plan")
    }

    /// The newest rollout whose `session_meta` names the card's folder, in
    /// the newest day folders: another folder's is passed over.
    func testCodexFindsTheFoldersRollout() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-codex-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let day = root.appendingPathComponent("2026/12/03")
        try FileManager.default.createDirectory(at: day, withIntermediateDirectories: true)
        let other = meta.replacingOccurrences(of: "/tmp/fake-acme", with: "/tmp/fake-other")
        let ours = day.appendingPathComponent("rollout-2026-12-03T10-00-00-0199.jsonl")
        try ([meta, prompt, reply, shell].joined(separator: "\n") + "\n").write(to: ours, atomically: true, encoding: .utf8)
        let theirs = day.appendingPathComponent("rollout-2026-12-03T11-00-00-0200.jsonl")
        try ([other, #"{"type":"event_msg","payload":{"type":"user_message","message":"elsewhere"}}"#].joined(separator: "\n") + "\n")
            .write(to: theirs, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: theirs.path)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(-60)], ofItemAtPath: ours.path)

        let found = CodexSessionActivity.latest(for: "/tmp/fake-acme/", in: root)
        XCTAssertEqual(found?.lastPrompt, "fix the flaky login test", "the folder's, though another is newer")
        XCTAssertEqual(found?.currentTool, "shell: make test")
        XCTAssertNotNil(found?.updated)
        XCTAssertNil(CodexSessionActivity.latest(for: "/tmp/fake-nowhere", in: root))
        XCTAssertEqual(CodexSessionActivity.cwd(of: theirs), "/tmp/fake-other")
        XCTAssertEqual(CodexSessionActivity.rollouts(in: root, days: 0), [], "no day folder looked at")
    }

    // MARK: The screen

    func testTheScreensLastLinesWithoutTheFrame() {
        let screen = """
            ╭──────────────────────────────╮
            │ > fix the login test         │
            ╰──────────────────────────────╯

            • Ran make test
              └ 12 passed

            ▌ Ask anything
            ────────────────────────────────

            """
        XCTAssertEqual(AgentScreenLines.last(screen, count: 3), ["• Ran make test", "12 passed", "Ask anything"], "box drawing and block marks off both ends")
        XCTAssertEqual(AgentScreenLines.last(screen, count: 10).first, "> fix the login test", "a box's borders off")
        XCTAssertEqual(AgentScreenLines.last("\n\n───\n  \n"), [], "nothing but the frame")
        XCTAssertEqual(AgentScreenLines.last(String(repeating: "a", count: 300), width: 10), ["aaaaaaaaa…"])
    }

    func testCardsSayWhatTheyShow() {
        func card(_ agent: Agent?, codex: CodexSessionActivity? = nil, screen: [String] = []) -> AgentOverviewModel.Card {
            var card = AgentOverviewModel.Card(
                id: UUID(), title: "t", color: nil, agent: agent, agentRunning: true, activity: TabActivity(), directory: "/tmp/fake-acme",
                branch: nil, claude: nil, codex: codex, panes: 1)
            card.screen = screen
            return card
        }
        XCTAssertFalse(card(.claude).readsScreen)
        XCTAssertNil(card(.claude).sessionNote)
        XCTAssertFalse(card(nil).readsScreen, "a shell's card reads no screen")
        XCTAssertFalse(card(.codex, codex: CodexSessionActivity(lastPrompt: "x")).readsScreen)
        XCTAssertTrue(card(.codex).readsScreen, "a Codex with no rollout found falls back to its screen")
        XCTAssertEqual(card(.codex, screen: ["a"]).sessionNote, "No Codex session found for this folder: the last lines on its screen")
        for agent in [Agent.opencode, .pi, .gemini] {
            XCTAssertTrue(card(agent).readsScreen)
            XCTAssertEqual(card(agent, screen: ["a"]).sessionNote, "\(agent.name)'s session isn't read here: the last lines on its screen")
            XCTAssertEqual(card(agent).sessionNote, "\(agent.name)'s session isn't read here, and its screen shows nothing yet")
        }
    }
}
