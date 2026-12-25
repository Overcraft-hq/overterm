import XCTest

@testable import Overterm

/// Back and Forward across tabs and panes (`TabHistory`): as a browser's,
/// closed places skipped, bounded.
final class TabHistoryTests: XCTestCase {
    private let a = TabHistory.Place(tab: UUID(), pane: "a")
    private let b = TabHistory.Place(tab: UUID(), pane: "b")
    private let c = TabHistory.Place(tab: UUID(), pane: "c")

    private func history(_ places: TabHistory.Place...) -> TabHistory {
        var history = TabHistory()
        places.forEach { history.visit($0) }
        return history
    }

    func testBackAndForward() {
        var history = history(a, b, c)
        XCTAssertEqual(history.step(-1) { $0 }, b)
        history.visit(b)  // arriving is a visit too, and changes nothing
        XCTAssertEqual(history.step(-1) { $0 }, a)
        XCTAssertNil(history.step(-1) { $0 }, "nowhere before the first")
        XCTAssertEqual(history.current, a)
        XCTAssertEqual(history.step(1) { $0 }, b)
        XCTAssertEqual(history.step(1) { $0 }, c)
        XCTAssertFalse(history.canStep(1) { $0 })
    }

    func testGoingSomewhereNewDropsWhatWasAhead() {
        var history = history(a, b)
        _ = history.step(-1) { $0 }
        history.visit(c)
        XCTAssertEqual(history.places, [a, c])
        XCTAssertFalse(history.canStep(1) { $0 })
    }

    func testClosedPlacesAreSkipped() {
        var history = history(a, b, c)
        XCTAssertEqual(history.step(-1) { $0 == self.b ? nil : $0 }, a)
        var alone = self.history(a, b)
        XCTAssertNil(alone.step(-1) { $0 == self.a ? nil : $0 })
        XCTAssertEqual(alone.current, b, "and nothing moved")
    }

    func testAClosedPaneIsItsTab() {
        let left = TabHistory.Place(tab: a.tab, pane: "left")
        let right = TabHistory.Place(tab: a.tab, pane: "right")
        var history = history(b, left, right)
        // `left` closed: its tab's focused pane is where you already are.
        XCTAssertEqual(history.step(-1) { $0 == left ? right : $0 }, b)
    }

    func testItIsBounded() {
        var history = TabHistory()
        for i in 0..<(TabHistory.limit * 2) { history.visit(.init(tab: a.tab, pane: "\(i)")) }
        XCTAssertEqual(history.places.count, TabHistory.limit)
        XCTAssertEqual(history.current?.pane, "\(TabHistory.limit * 2 - 1)")
    }
}
