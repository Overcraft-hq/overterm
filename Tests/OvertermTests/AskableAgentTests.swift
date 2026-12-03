import XCTest

@testable import Overterm
@testable import OvertermCore

/// AGT-U8 (Overcraft-hq/issue-tracker#77): Ask Agent's targets are the
/// agents the census saw in the panes, not only the tabs opened for one.
@MainActor
final class AskableAgentTests: XCTestCase {
    /// A plain tab nobody saw an agent in offers none.
    func testAPlainShellIsNoTarget() {
        XCTAssertNil(Tab(terminal: TerminalView()).askableAgent)
    }

    /// A tab opened for an agent offers it in its focused pane until the
    /// census has read the tab.
    func testTheOpenedAgentStandsUntilTheCensusReads() {
        let pane = TerminalView()
        let tab = Tab(terminal: pane, agent: .codex)
        XCTAssertEqual(tab.askableAgent?.agent, .codex)
        XCTAssertTrue(tab.askableAgent?.pane === pane)
    }

    /// A `claude` typed into a plain shell's second pane is a target, and
    /// text goes to that pane, not the focused shell.
    func testAnAgentSeenInAnotherPaneIsTypedIntoThatPane() {
        let shell = TerminalView()
        let tab = Tab(terminal: shell)
        let agentPane = TerminalView()
        tab.setSplits(.split(axis: .horizontal, ratio: 0.5, first: .leaf(shell), second: .leaf(agentPane)))
        tab.focus(shell)
        tab.paneResumes[ObjectIdentifier(agentPane)] = AgentResume(agent: .gemini)
        XCTAssertEqual(tab.askableAgent?.agent, .gemini)
        XCTAssertTrue(tab.askableAgent?.pane === agentPane)
    }

    /// The focused pane's agent comes first, and what the census saw wins
    /// over what the tab was opened for.
    func testTheFocusedPanesAgentComesFirst() {
        let first = TerminalView()
        let tab = Tab(terminal: first, agent: .claude)
        let second = TerminalView()
        tab.setSplits(.split(axis: .horizontal, ratio: 0.5, first: .leaf(first), second: .leaf(second)))
        tab.focus(second)
        tab.paneResumes[ObjectIdentifier(first)] = AgentResume(agent: .claude)
        tab.paneResumes[ObjectIdentifier(second)] = AgentResume(agent: .opencode)
        XCTAssertEqual(tab.askableAgent?.agent, .opencode)
        XCTAssertTrue(tab.askableAgent?.pane === second)
    }
}
