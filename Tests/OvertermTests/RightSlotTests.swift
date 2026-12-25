import XCTest

@testable import Overterm
@testable import OvertermShell

/// The right slot (`RightSlot`): its card's divider, and every pane it can
/// show closing.
final class RightSlotTests: XCTestCase {
    // The window's columns: sidebar, terminal, editor, browser, Inbox, the right pane.

    func testTheRightCardPastShutColumnsIsMovedByTheDividerAfterTheTerminal() {
        // Editor, browser and Inbox shut: AppKit's press took the Inbox's
        // divider, which moves nothing; the terminal's moves the card.
        XCTAssertEqual(GapSplitView.movableDivider(before: 5, collapsed: [false, false, true, true, true, false]), 1)
        // The editor open: the divider after it.
        XCTAssertEqual(GapSplitView.movableDivider(before: 5, collapsed: [false, false, false, true, true, false]), 2)
        // The sidebar shut too: still the terminal's.
        XCTAssertEqual(GapSplitView.movableDivider(before: 5, collapsed: [true, false, true, true, true, false]), 1)
    }

    func testAPressAppKitHandlesItselfIsLeftToIt() {
        // The column before is open: AppKit's own divider works.
        XCTAssertNil(GapSplitView.movableDivider(before: 1, collapsed: [false, false, true, true, true, true]))
        XCTAssertNil(GapSplitView.movableDivider(before: 5, collapsed: [false, false, true, true, false, false]))
        // Nothing open before it, or no column before it at all.
        XCTAssertNil(GapSplitView.movableDivider(before: 0, collapsed: [false, false]))
        XCTAssertNil(GapSplitView.movableDivider(before: 2, collapsed: [true, true, false]))
        XCTAssertNil(GapSplitView.movableDivider(before: 9, collapsed: [false, false]))
    }
}
