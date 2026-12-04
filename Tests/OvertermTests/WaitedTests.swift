import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermAgents
@testable import OvertermShell

/// How long a tab has waited, said and ordered alike in the Inbox, the
/// attention chip and the Agents overview (AGT-U7,
/// Overcraft-hq/issue-tracker#77).
@MainActor
final class WaitedTests: XCTestCase {
    private func waiting(_ title: String) -> Tab {
        let tab = Tab(terminal: TerminalView())
        tab.customTitle = title
        tab.activity.handle(.bell, visible: false)
        usleep(2000)
        return tab
    }

    func testTheWaitIsSaidOneWayEverywhere() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        XCTAssertEqual(TabActivity.waited(since: now.addingTimeInterval(-12 * 60), now: now), "waiting 12 min")
        XCTAssertEqual(InboxModel.waited(since: now.addingTimeInterval(-12 * 60), now: now), TabActivity.waited(since: now.addingTimeInterval(-12 * 60), now: now))
    }

    func testTheLongestWaitingComesFirst() {
        // b began to wait before a, though a is first in the strip.
        let b = waiting("b")
        let a = waiting("a")
        let failed = Tab(terminal: TerminalView())
        failed.customTitle = "failed"
        failed.activity.handle(.commandFinished(exitCode: 1, seconds: 30), visible: false)
        let tabs = [failed, a, b]
        XCTAssertEqual(InboxModel.ordered(tabs).map(\.title), ["b", "a", "failed"])
        XCTAssertEqual(AttentionWatch.waiting(in: tabs).map(\.title), ["b", "a", "failed"])
    }

    func testComesFirstLeavesTheRestToTheCaller() {
        var done = TabActivity()
        done.handle(.commandFinished(exitCode: 0, seconds: 30), visible: false)
        var other = TabActivity()
        other.handle(.commandFinished(exitCode: 0, seconds: 30), visible: false)
        XCTAssertNil(TabActivity.comesFirst(done, other), "two finished: tab order decides")
        var asking = TabActivity()
        asking.handle(.bell, visible: false)
        XCTAssertEqual(TabActivity.comesFirst(asking, done), true)
        XCTAssertEqual(TabActivity.comesFirst(done, asking), false)
    }

    func testTheOverviewPutsTheLongestWaitingFirst() {
        let b = waiting("b")
        let a = waiting("a")
        func card(_ tab: Tab) -> AgentOverviewModel.Card {
            AgentOverviewModel.Card(
                id: tab.id, title: tab.title, color: nil, agent: .claude, agentRunning: true, activity: tab.activity, directory: nil, branch: nil,
                claude: nil, panes: 1)
        }
        XCTAssertEqual(AgentOverviewModel.ordered([card(a), card(b)]).map(\.title), ["b", "a"])
    }

    func testAWaitBegunAgainIsCountedFromItsNewStart() throws {
        let tab = waiting("agent")
        let inbox = InboxModel()
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in "" })
        let first = try XCTUnwrap(inbox.entries.first?.since)
        tab.activity.seen()
        usleep(2000)
        tab.activity.handle(.bell, visible: false)
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in "" })
        let again = try XCTUnwrap(inbox.entries.first?.since)
        XCTAssertGreaterThan(again, first, "an entry otherwise the same still takes the new start")
        XCTAssertEqual(again, tab.activity.waitingSince)
    }
}
