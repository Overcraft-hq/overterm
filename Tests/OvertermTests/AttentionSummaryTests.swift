import XCTest

@testable import OvertermAgents
@testable import OvertermCore

/// One count of what waits on you, in the same words for the strip's chip,
/// the Inbox, the Agents overview and the menu bar's tooltip (AGT-U5).
final class AttentionSummaryTests: XCTestCase {
    func testCountsEachMarkInTheOrderTheyAreDealtWith() {
        let summary = AttentionSummary(marks: [.done, .waiting, .none, .failed, .waiting])
        XCTAssertEqual(summary, AttentionSummary(waiting: 2, failed: 1, finished: 1))
        XCTAssertEqual(summary.total, 4)
        XCTAssertEqual(summary.text, "2 waiting · 1 failed · 1 finished")
    }

    func testLeavesOutWhatIsZero() {
        XCTAssertEqual(AttentionSummary(marks: [.waiting]).text, "1 waiting")
        XCTAssertEqual(AttentionSummary(marks: [.done, .done]).text, "2 finished")
    }

    func testNothingWaiting() {
        XCTAssertEqual(AttentionSummary(marks: [.none]).text, "Nothing waiting")
        XCTAssertEqual(AttentionSummary(marks: []).total, 0)
    }

    func testTheOverviewSaysTheSameWordsFirst() {
        let attention = AttentionSummary(waiting: 1, failed: 2)
        XCTAssertEqual(
            AgentOverviewModel.summary(attention: attention, working: 3, agents: 4, tabs: 5), "1 waiting · 2 failed · 3 working · 4 agents · 5 tabs")
        XCTAssertEqual(AgentOverviewModel.summary(attention: AttentionSummary(), working: 0, agents: 1, tabs: 1), "1 agent · 1 tab")
    }
}
