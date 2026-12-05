import XCTest

@testable import Overterm
@testable import OvertermCore

/// MCP-U5: an agent started by hand is told it has no Overterm tools.
final class AgentBridgeHintTests: XCTestCase {
    private let run = ActivityProcessID(pid: 4242, start: 1)

    private func hint(_ agent: Agent, _ command: String, tab: Agent? = nil, serving: Bool = true) -> AgentBridgeHint? {
        AgentBridgeHint.of(agent, identity: run, command: command, tabAgent: tab, serving: serving)
    }

    func testClaudeTypedByHandHasNone() {
        XCTAssertEqual(hint(.claude, "claude")?.agent, .claude)
        XCTAssertEqual(hint(.claude, "claude --model opus")?.identity, run)
    }

    func testClaudeOvertermStartedHasTheBridge() {
        let line = AgentLaunch.make(.claude, .init(serving: true)).line(Agent.claude.command)
        XCTAssertTrue(line.contains("--mcp-config"))
        XCTAssertNil(hint(.claude, "claude --mcp-config /tmp/x/pane.json"))
        XCTAssertNil(hint(.claude, "claude --mcp-config=/tmp/x/pane.json --resume abc"))
    }

    func testCodexByItsOverride() {
        XCTAssertNotNil(hint(.codex, "codex"))
        XCTAssertNil(hint(.codex, "codex -c mcp_servers.overterm-browser.url=\"http://127.0.0.1:1/p\" -c mcp_servers.overterm-browser.bearer_token_env_var=***"))
    }

    func testOpencodeAndGeminiByTheTabTheyRunIn() {
        XCTAssertNotNil(hint(.opencode, "opencode"), "a plain tab: started by hand")
        XCTAssertNil(hint(.opencode, "opencode", tab: .opencode), "Overterm's own opencode tab got the bridge in its environment")
        XCTAssertNotNil(hint(.gemini, "gemini", tab: .claude))
        XCTAssertNil(hint(.gemini, "gemini", tab: .gemini))
    }

    func testNeverForPiNorWithoutABridgeNorUnread() {
        XCTAssertNil(hint(.pi, "pi"), "pi has no MCP")
        XCTAssertNil(hint(.claude, "claude", serving: false), "nothing to give: the pane has no bridge")
        XCTAssertNil(hint(.claude, ""), "a command not read says nothing")
    }

    func testItsWords() {
        let said = AgentBridgeHint(agent: .codex, identity: run)
        XCTAssertEqual(said.text, "Codex has no Overterm tools")
        XCTAssertTrue(said.copied.hasPrefix("Copied: quit Codex"))
    }

    @MainActor func testDismissedForItsRunOnly() {
        let blocks = PaneBlocks()
        blocks.noteBridgeHint(AgentBridgeHint(agent: .claude, identity: run))
        XCTAssertNotNil(blocks.shownBridgeHint)
        blocks.bridgeHintDismissed = run
        XCTAssertNil(blocks.shownBridgeHint)
        blocks.noteBridgeHint(AgentBridgeHint(agent: .claude, identity: ActivityProcessID(pid: 4243, start: 2)))
        XCTAssertNotNil(blocks.shownBridgeHint, "a new run is said again")
        blocks.noteBridgeHint(nil)
        XCTAssertNil(blocks.shownBridgeHint)
    }
}
