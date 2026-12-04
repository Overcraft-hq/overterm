import XCTest

@testable import Overterm
@testable import OvertermAgents
@testable import OvertermUsage

/// AGT-U10: the Usage pane says, per agent, what is read and what isn't,
/// and the Sessions panel names whose sessions it has none of. Pure: no
/// file of the user's (~/.claude, ~/.codex) is read.
final class UsageAndSessionsEmptyStateTests: XCTestCase {
    func testEveryAgentHasALineAndTheUnreadOnesSaySo() {
        let lines = UsageReadability.all
        XCTAssertEqual(lines.map(\.agent), Agent.allCases)
        for agent in [Agent.opencode, .pi, .gemini] {
            let line = UsageReadability.line(agent)
            XCTAssertFalse(line.readable, "\(agent)")
            XCTAssertTrue(line.text.contains("usage not readable"), line.text)
        }
        XCTAssertTrue(UsageReadability.line(.opencode).text.hasPrefix("opencode"))
        XCTAssertTrue(UsageReadability.line(.pi).text.hasPrefix("pi"))
        XCTAssertTrue(UsageReadability.line(.claude).readable)
        XCTAssertTrue(UsageReadability.line(.codex).readable)
    }

    func testMissingListsTheAgentsWithoutACard() {
        // Claude's card shown, nothing else: Codex has written nothing
        // yet, the other three aren't readable.
        let missing = UsageReadability.missing(shown: [.claude])
        XCTAssertEqual(missing.map(\.agent), [.codex, .opencode, .pi, .gemini])
        XCTAssertTrue(missing[0].readable && missing[0].text.contains("nothing written"), missing[0].text)
        // Gemini's own card (its "on its own servers" row) stands for it.
        XCTAssertEqual(UsageReadability.missing(shown: [.claude, .codex, .gemini]).map(\.agent), [.opencode, .pi])
    }

    func testSessionsEmptyStateNamesTheAgents() {
        XCTAssertEqual(SessionsModel.empty(in: "acme"), "No Claude, Codex or opencode sessions in acme yet")
    }

    func testANoMatchNamesTheAgentTheFilterNamed() {
        XCTAssertEqual(SessionsModel.noMatch("claude"), "No Claude sessions here")
        XCTAssertEqual(SessionsModel.noMatch("Codex billing"), "No Codex session matches “billing”")
        XCTAssertEqual(SessionsModel.noMatch("billing"), "No session matches “billing”")
        XCTAssertEqual(SessionsModel.noMatch("pi"), "pi's conversations aren't listed here.")
        XCTAssertEqual(SessionsModel.noMatch("gemini"), "Gemini CLI's conversations aren't listed here.")
    }

    @MainActor func testShowOlderAsksForAnotherPage() {
        let model = SessionsModel()
        XCTAssertEqual(model.limit, SessionsModel.page)
        XCTAssertFalse(model.canShowOlder)
        model.showOlder()
        XCTAssertEqual(model.limit, SessionsModel.page * 2)
    }
}
