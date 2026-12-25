import CoreGraphics
import XCTest

@testable import Overterm

final class TimePlotTickSpacingTests: XCTestCase {
    func testATallChartKeepsEveryTick() {
        let ticks = [0.0, 20, 40, 60, 80, 100]
        XCTAssertEqual(TimePlot.spaced(ticks, height: 200), ticks)
    }

    func testAShortChartKeepsEveryOtherOrEveryThird() {
        // Activity's meters: about 60 pt for five steps put labels 12 pt apart.
        XCTAssertEqual(TimePlot.spaced([0, 20, 40, 60, 80, 100], height: 60), [0, 40, 80])
        XCTAssertEqual(TimePlot.spaced([0, 5, 10, 15], height: 30), [0, 10])
    }

    func testNeverFewerThanTwo() {
        XCTAssertEqual(TimePlot.spaced([0, 1, 2, 3, 4], height: 10), [0, 4])
    }

    func testTwoTicksAreLeftAlone() {
        XCTAssertEqual(TimePlot.spaced([0, 1], height: 5), [0, 1])
    }
}
