import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// The card resting on a tab shows (`TabHoverCard`, `TabHoverPanel`).
final class TabHoverCardTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    func testHowLong() {
        func lasting(_ seconds: TimeInterval) -> String { TabHoverCard.lasting(since: now.addingTimeInterval(-seconds), now: now) }
        XCTAssertEqual(lasting(20), "<1 min")
        XCTAssertEqual(lasting(240), "4 min")
        XCTAssertEqual(lasting(7500), "2 h 5 min")
        XCTAssertEqual(lasting(200_000), "2 d")
        XCTAssertEqual(lasting(-50), "<1 min", "a clock set back")
    }

    func testAPanesState() {
        XCTAssertEqual(TabHoverCard.state(activity: nil, runningSince: nil, isRunning: false, now: now), "Idle")
        XCTAssertEqual(TabHoverCard.state(activity: nil, runningSince: now.addingTimeInterval(-120), isRunning: true, now: now), "Running · 2 min")
        XCTAssertEqual(TabHoverCard.state(activity: TabActivity(), runningSince: nil, isRunning: true, now: now), "Running")
        var failed = TabActivity()
        failed.handle(.commandFinished(exitCode: 1, seconds: 60), visible: false)
        XCTAssertEqual(TabHoverCard.state(activity: failed, runningSince: nil, isRunning: false, now: now), "Failed")
        var working = TabActivity()
        working.handle(.progress(active: true, failed: false, percent: 40), visible: false)
        XCTAssertEqual(TabHoverCard.state(activity: working, runningSince: nil, isRunning: true, now: Date()), "Working 40% · <1 min")
    }

    @MainActor func testATabsCard() {
        let pane = TerminalView()
        let tab = Tab(terminal: pane)
        tab.customTitle = "payments"
        tab.noteCommand("frobnicate --watch", in: pane)
        tab.ports = []
        tab.isMuted = true
        tab.activity.handle(.notification(title: "Claude Code", body: "Allow the deploy?"), visible: false)
        let card = TabHoverCard.of(tab, worktrees: [], pullRequests: [:])
        XCTAssertEqual(card.title, "payments")
        XCTAssertEqual(card.question, "Allow the deploy?")
        XCTAssertEqual(card.panes.map(\.name), ["frobnicate"], "a program the table doesn't know is named")
        XCTAssertEqual(card.panes.first?.state, "Waiting for you · <1 min")
        XCTAssertTrue(card.notes.contains { $0.hasPrefix("Muted") })
        XCTAssertNil(card.ports)
        XCTAssertNil(card.pullRequest)
    }

    func testTheCardStaysOnTheScreen() {
        let screen = CGRect(x: 0, y: 0, width: 1000, height: 800)
        let size = CGSize(width: 320, height: 200)
        let under = TabHoverPanel.frame(size: size, under: CGRect(x: 100, y: 760, width: 150, height: 30), in: screen)
        XCTAssertEqual(under, CGRect(x: 100, y: 554, width: 320, height: 200))
        XCTAssertEqual(TabHoverPanel.frame(size: size, under: CGRect(x: 950, y: 760, width: 150, height: 30), in: screen).maxX, 992)
        XCTAssertEqual(TabHoverPanel.frame(size: size, under: CGRect(x: -40, y: 60, width: 150, height: 30), in: screen).origin, CGPoint(x: 8, y: 0))
    }
}
