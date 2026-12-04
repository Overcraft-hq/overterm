import XCTest

@testable import OvertermAgents
@testable import OvertermCore
@testable import OvertermUsage

/// What assistive apps hear where the eye gets a colour, a glyph or a bar
/// (AGT-U11): a mark's state, a button's name, a gauge's reading, a card's summary.
final class AccessibleWordsTests: XCTestCase {
    func testAMarkInWords() {
        XCTAssertEqual(StatusWords.mark(.waiting), "Waiting for you")
        XCTAssertEqual(StatusWords.mark(.failed), "Failed")
        XCTAssertEqual(StatusWords.mark(.done), "Finished")
        XCTAssertNil(StatusWords.mark(.none))
        XCTAssertEqual(StatusWords.state(TabActivity()), "Idle")
        var asking = TabActivity()
        asking.handle(.bell, visible: false)
        XCTAssertEqual(StatusWords.state(asking), "Waiting for you")
    }

    func testAButtonIsNamedWithoutItsKey() {
        XCTAssertEqual(StatusWords.buttonName("Deny  ⌫"), "Deny")
        XCTAssertEqual(StatusWords.buttonName("Yes, and don't ask again  A"), "Yes, and don't ask again")
        XCTAssertEqual(StatusWords.buttonName("Open tab"), "Open tab")
    }

    func testAGaugeSaysItsReadingItsLevelAndItsReset() {
        let now = Date()
        let close = UsageMeter(name: "5-hour", usedPercent: 88, resetsAt: now.addingTimeInterval(2 * 3600 + 30))
        XCTAssertEqual(close.spoken(now), "88% used, near the limit, resets in 2 h")
        XCTAssertEqual(UsageMeter(name: "Weekly", usedPercent: 97, resetsAt: nil).spoken(now), "97% used, at the limit")
        XCTAssertEqual(UsageMeter(name: "Weekly", usedPercent: 12, resetsAt: nil).spoken(now), "12% used")
        let rolled = UsageMeter(name: "5-hour", usedPercent: 99, resetsAt: now.addingTimeInterval(-60))
        XCTAssertFalse(rolled.spoken(now).contains("%"), "a window that started again gives no percentage")
    }

    func testACardIsOneSummary() {
        var activity = TabActivity()
        activity.handle(.notification(title: "Claude", body: "needs your permission"), visible: false)
        var card = AgentOverviewModel.Card(
            id: UUID(), title: "api", color: .purple, agent: .claude, agentRunning: true, activity: activity, directory: "/work/api",
            branch: "feat/login", claude: ClaudeActivity(title: "Fix the login", lastPrompt: "make it pass", currentTool: "Bash: make test"), panes: 2)
        card.left = 1
        let said = AgentOverviewModel.spokenSummary(of: card, pullRequest: 12)
        XCTAssertTrue(said.hasPrefix("api, Claude, waiting for you"), said)
        for part in ["in api on feat/login pull request 12 2 panes", "Fix the login", "You asked: make it pass", "Now: Bash: make test", "left 1 behind"] {
            XCTAssertTrue(said.contains(part), "\(part) — \(said)")
        }
        XCTAssertTrue(said.contains("waiting <1 min"), said)

        let shell = AgentOverviewModel.Card(
            id: UUID(), title: "zsh", color: nil, agent: nil, agentRunning: false, activity: TabActivity(), directory: nil, branch: nil, claude: nil,
            panes: 1)
        XCTAssertEqual(AgentOverviewModel.spokenSummary(of: shell), "zsh, shell, idle")

        let stopped = AgentOverviewModel.Card(
            id: UUID(), title: "old", color: nil, agent: .codex, agentRunning: false, activity: TabActivity(), directory: nil, branch: nil, claude: nil,
            panes: 1)
        XCTAssertTrue(AgentOverviewModel.spokenSummary(of: stopped).hasPrefix("old, Codex, not running. No Codex session found"))
    }
}
