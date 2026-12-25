import AppKit
import XCTest

@testable import Overterm

@MainActor
final class PaneLedgersTests: XCTestCase {
    func testAPanesRecordIsItsOwnUntilItGoes() {
        var ledgers = PaneLedgers()
        let (one, two) = (NSView(), NSView())
        let blocks = PaneBlocks()
        ledgers[one] = blocks
        XCTAssertTrue(ledgers[one] === blocks)
        XCTAssertNil(ledgers[two])
        XCTAssertTrue(ledgers.remove(one) === blocks)
        XCTAssertNil(ledgers[one])
        XCTAssertEqual(ledgers.count, 0)
    }

    /// Made and gone many times, views take each other's addresses: none
    /// finds the record of one before it.
    func testANewPaneNeverFindsAGoneOnesRecord() {
        var ledgers = PaneLedgers()
        for _ in 0..<500 {
            autoreleasepool {
                let pane = NSView()
                XCTAssertNil(ledgers[pane])
                ledgers[pane] = PaneBlocks()
            }
        }
        XCTAssertLessThanOrEqual(ledgers.count, 1, "the gone ones' let go")
    }
}
