import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// P08 (Overcraft-hq/issue-tracker#18), TERM-G2: every pane comes back
/// with its own agent and — a Claude's — its own conversation.
@MainActor
final class PaneResumeTests: XCTestCase {
    // MARK: TERM-G2

    /// Claude's file says the conversation; an earlier process's file with
    /// the same pid, another pid's, or a name that isn't an id says none.
    func testAClaudeProcessSessionFileNamesItsConversation() {
        let id = "0b3c4d5e-1111-4222-8333-944445555666"
        func file(pid: Int, session: String = id, startedAt: Double = 1_700_000_100_000) -> Data {
            Data(#"{"pid":\#(pid),"sessionId":"\#(session)","cwd":"/tmp/x","startedAt":\#(startedAt)}"#.utf8)
        }
        let started: UInt64 = 1_700_000_099_000_000  // µs, a second before it wrote
        XCTAssertEqual(ClaudeProcessSession.sessionID(in: file(pid: 42), pid: 42, started: started), id)
        XCTAssertNil(ClaudeProcessSession.sessionID(in: file(pid: 43), pid: 42, started: started), "another pid's")
        XCTAssertNil(
            ClaudeProcessSession.sessionID(in: file(pid: 42, startedAt: 1_600_000_000_000), pid: 42, started: started),
            "begun before this process: an earlier one with the same pid")
        XCTAssertNil(ClaudeProcessSession.sessionID(in: file(pid: 42, session: "x; rm -rf ~"), pid: 42), "not an id")
        XCTAssertNil(ClaudeProcessSession.sessionID(in: Data("nope".utf8), pid: 42))
    }

    /// Typed after `--resume`, a flag in an id's place would be read as one:
    /// `-c` goes on with the last conversation, whosever that is.
    func testAnIdNeverBeginsWithADash() {
        for flag in ["-c", "-", "--", "-d", "-a1b2", "--add"] {
            XCTAssertFalse(ClaudeSession.isValidID(flag), flag)
            XCTAssertNil(Agent.claudeResume(session: flag), flag)
            XCTAssertEqual(AgentResume(agent: .claude, session: flag).command(AgentLaunch()), "claude --continue", flag)
            XCTAssertNil(ProcessArguments.resumedSession(in: ["claude", "--resume", flag]), flag)
            XCTAssertNil(ClaudeProcessSession.sessionID(in: Data(#"{"pid":42,"sessionId":"\#(flag)"}"#.utf8), pid: 42), flag)
        }
        for id in ["0b3c4d5e-1111-4222-8333-944445555666", "a", "c-"] { XCTAssertTrue(ClaudeSession.isValidID(id), id) }
    }

    func testTheFileIsReadFromTheSessionsFolder() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let id = "0b3c4d5e-1111-4222-8333-944445555666"
        try Data(#"{"pid":4242,"sessionId":"\#(id)"}"#.utf8).write(to: folder.appendingPathComponent("4242.json"))
        XCTAssertEqual(ClaudeProcessSession.sessionID(pid: 4242, in: folder), id)
        XCTAssertNil(ClaudeProcessSession.sessionID(pid: 4243, in: folder))
    }

    /// Claude by its conversation's id; without one, and every other
    /// agent, the folder's last conversation.
    func testAResumeTypesItsOwnConversation() {
        let id = "0b3c4d5e-1111-4222-8333-944445555666"
        let launch = AgentLaunch()
        XCTAssertEqual(AgentResume(agent: .claude, session: id).command(launch), "claude --resume \(id)")
        XCTAssertEqual(AgentResume(agent: .claude).command(launch), "claude --continue")
        XCTAssertEqual(AgentResume(agent: .claude, session: "$(boom)").command(launch), "claude --continue")
        XCTAssertEqual(AgentResume(agent: .codex, session: id).command(launch), "codex resume --last")
    }

    // MARK: Two of one kind in one folder

    private let a = "0b3c4d5e-1111-4222-8333-944445555666"
    private let b = "0b3c4d5e-1111-4222-8333-944445555777"

    private func beginnings(_ kept: (Agent, String, String?)...) -> [AgentBeginning] {
        AgentRestore.beginnings(kept.map { .init(agent: $0.0, folder: $0.1, session: $0.2) })
    }

    /// Two that go on with "the last conversation" of a folder write into
    /// the same one: that is only for a pane alone there with its agent.
    func testNoTwoPanesGoOnWithOneConversation() {
        // Alone in its folder: its own where it is known, else the last.
        XCTAssertEqual(beginnings((.claude, "/r", a)), [.own])
        XCTAssertEqual(beginnings((.claude, "/r", nil), (.codex, "/r", nil), (.claude, "/s", nil)), [.last, .last, .last])
        // Nobody knows which was whose: the person picks.
        XCTAssertEqual(beginnings((.codex, "/r", nil), (.codex, "/r", nil), (.codex, "/s", nil)), [.choose, .choose, .last])
        XCTAssertEqual(beginnings((.pi, "/r", nil), (.pi, "/r", nil)), [.choose, .choose])
        // The last one may be the known one's: the other doesn't take it.
        XCTAssertEqual(beginnings((.claude, "/r", a), (.claude, "/r", nil)), [.own, .choose])
        XCTAssertEqual(beginnings((.claude, "/r", a), (.claude, "/r", b)), [.own, .own])
        // One conversation named twice goes to the first alone.
        XCTAssertEqual(beginnings((.claude, "/r", a), (.claude, "/r", a)), [.own, .choose])
        XCTAssertEqual(beginnings((.claude, "/r", a), (.claude, "/s", a)), [.own, .last])
        // What isn't an id names none.
        XCTAssertEqual(beginnings((.claude, "/r", "-c"), (.claude, "/r", "$(boom)")), [.choose, .choose])
        // No list to pick from as they start: one goes on, the others begin anew.
        XCTAssertEqual(beginnings((.gemini, "/r", nil), (.gemini, "/r", nil), (.gemini, "/r", nil)), [.last, .new, .new])
        XCTAssertEqual(beginnings((.opencode, "/r", nil), (.opencode, "/r", nil)), [.last, .new])
        // opencode's id is what it was started with: older than its last, so
        // used only where the last could be another's.
        XCTAssertEqual(beginnings((.opencode, "/r", "ses_1")), [.last])
        XCTAssertEqual(beginnings((.opencode, "/r", "ses_1"), (.opencode, "/r", "ses_2")), [.own, .own])
        XCTAssertEqual(beginnings((.opencode, "/r", "ses_1"), (.opencode, "/r", nil)), [.own, .new])
        XCTAssertEqual(beginnings(), [])
    }

    func testWhatEachBeginningTypes() {
        let launch = AgentLaunch(environment: ["X=1"], arguments: "--model m")
        func typed(_ agent: Agent, _ beginning: AgentBeginning, session: String? = nil) -> String {
            AgentResume(agent: agent, session: session).command(launch, beginning: beginning)
        }
        XCTAssertEqual(typed(.claude, .own, session: a), "X=1 claude --resume \(a) --model m")
        XCTAssertEqual(typed(.opencode, .own, session: "ses_1"), "X=1 opencode --session ses_1 --model m")
        XCTAssertEqual(typed(.codex, .own, session: a), "X=1 codex resume \(a) --model m")
        XCTAssertEqual(typed(.claude, .choose), "X=1 claude --resume --model m")
        XCTAssertEqual(typed(.codex, .choose), "X=1 codex resume --model m")
        XCTAssertEqual(typed(.pi, .choose), "X=1 pi --resume --model m")
        for agent in Agent.allCases {
            XCTAssertEqual(typed(agent, .last, session: a), "X=1 \(agent.resumeCommand) --model m")
            XCTAssertEqual(typed(agent, .new, session: a), "X=1 \(agent.command) --model m")
            XCTAssertEqual(AgentRestore.hasList(agent), agent.chooseCommand != nil)
        }
        XCTAssertEqual(Agent.allCases.filter(AgentRestore.hasList), [.claude, .codex, .pi])
    }

    /// Counted over every window, tab and pane that comes back — a file
    /// from before panes had their own agents too, a group left closed not.
    func testThePanesOfEveryWindowAreCountedTogether() {
        func split(_ first: String, _ second: String) -> SessionState.PaneLayout {
            .split(axis: "horizontal", ratio: 0.5, first: .pane(directory: first), second: .pane(directory: second))
        }
        func group(restores: Bool) -> SessionState.GroupState {
            .init(name: "g", color: "blue", isCollapsed: false, isStashed: false, restoresOnLaunch: restores)
        }
        let codex = AgentResume(agent: .codex)
        let boxed = AgentResume(agent: .codex, session: a, isolation: .container)
        let windows = [
            SessionState(
                tabs: [
                    .init(workingDirectory: "/r", isPinned: false),
                    .init(isPinned: false, agent: .codex, panes: split("/r", "/gone"), paneAgents: [codex, codex]),
                    .init(workingDirectory: "/q", isPinned: false, agent: .codex, group: 0),
                ], groups: [group(restores: false)]),
            SessionState(
                tabs: [
                    .init(workingDirectory: "/link", isPinned: false, agent: .codex),
                    .init(workingDirectory: "/q", isPinned: false, agent: .codex),
                    .init(workingDirectory: "/q", isPinned: false, agent: .codex, paneAgents: [boxed]),
                ], groups: [group(restores: true)]),
        ]
        let found = SessionState.agentBeginnings(of: windows) { path in
            switch path {
            case "/link": "/r"
            case "/gone", nil: "/home"
            default: path!
            }
        }
        XCTAssertEqual(
            found,
            [
                [[nil], [.choose, .last], [nil]],
                [[.choose], [.last], [.last]],
            ], "/link is /r; the group left closed and the container's are apart")
    }

    /// Each pane says its own; a file from before says the tab's agent,
    /// in its first pane alone — and reads as it did.
    func testEachPaneResumesItsOwnAgent() throws {
        let id = "0b3c4d5e-1111-4222-8333-944445555666"
        let state = SessionState.TabState(
            isPinned: false, agent: .claude,
            panes: .split(axis: "horizontal", ratio: 0.5, first: .pane(directory: "/a"), second: .pane(directory: "/a")),
            paneAgents: [AgentResume(agent: .claude, session: id), AgentResume(agent: .codex)])
        XCTAssertEqual(state.resume(ofPane: 0), AgentResume(agent: .claude, session: id))
        XCTAssertEqual(state.resume(ofPane: 1), AgentResume(agent: .codex))
        XCTAssertNil(state.resume(ofPane: 2))

        let older = try JSONDecoder().decode(SessionState.TabState.self, from: Data(#"{"isPinned":false,"agent":"claude"}"#.utf8))
        XCTAssertEqual(older.resume(ofPane: 0), AgentResume(agent: .claude))
        XCTAssertNil(older.resume(ofPane: 1), "only the first pane resumed it")

        let decoded = try JSONDecoder().decode(SessionState.TabState.self, from: JSONEncoder().encode(state))
        XCTAssertEqual(decoded, state)
    }

    /// What a tab saves: its panes' records, in reading order, or nothing
    /// when none was read (the file then says what older ones said).
    func testATabSavesItsPanesAgents() {
        let first = TerminalView()
        let tab = Tab(terminal: first)
        let second = TerminalView()
        tab.setSplits(.split(axis: .horizontal, ratio: 0.5, first: .leaf(first), second: .leaf(second)))
        XCTAssertNil(TerminalWindowController.savedPaneAgents(tab))
        tab.paneResumes[ObjectIdentifier(second)] = AgentResume(agent: .codex)
        XCTAssertEqual(TerminalWindowController.savedPaneAgents(tab), [nil, AgentResume(agent: .codex)])
    }
}
