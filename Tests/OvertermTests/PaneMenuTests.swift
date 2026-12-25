import XCTest

@testable import OvertermShell

final class PaneMenuTests: XCTestCase {
    func testTheMenuKeepsItsShapeAndGreysWhatCantBeDone() {
        let idle = PaneMenu.State(hasSelection: false, hasLastCommand: false, isSplit: false, isZoomed: false, isSuspended: false)
        XCTAssertEqual(
            PaneMenu.titles(idle),
            [
                "(Copy)", "Paste", "Select All", "—",
                "(Ask an Agent About the Selection…)", "(Copy the Last Command's Output)", "(Run the Last Command Again)", "(Commands Run in This Pane…)", "Open Output in Editor", "Save Output As…",
                "Search Terminal & Files…", "—",
                "Split Right", "Split Down", "Split Best Fit", "(Zoom Pane)", "Rename Pane…", "Clear the Screen", "—",
                "Suspend Tab", "Lock Pane Input", "Tab Info", "—",
                "Close Tab",
            ])
    }

    func testASplitZoomedSuspendedPaneWithASelection() {
        let busy = PaneMenu.State(hasSelection: true, hasLastCommand: true, isSplit: true, isZoomed: true, isSuspended: true)
        let titles = PaneMenu.titles(busy)
        XCTAssertFalse(titles.contains { $0.hasPrefix("(") }, "\(titles)")
        XCTAssertTrue(titles.contains("Unzoom Pane"))
        XCTAssertTrue(titles.contains("Resume Tab"))
        XCTAssertEqual(titles.last, "Close Pane")
    }

    /// TERM-N3: a locked pane greys what would type into it, and offers Unlock.
    func testALockedPaneGreysWhatWouldTypeIntoIt() {
        let locked = PaneMenu.State(hasSelection: true, hasLastCommand: true, isSplit: false, isZoomed: false, isSuspended: false, isLocked: true)
        let titles = PaneMenu.titles(locked)
        XCTAssertTrue(titles.contains("(Paste)"))
        XCTAssertTrue(titles.contains("(Run the Last Command Again)"))
        XCTAssertTrue(titles.contains("(Clear the Screen)"))
        XCTAssertTrue(titles.contains("Unlock Pane Input"))
        XCTAssertFalse(titles.contains("Lock Pane Input"))
        XCTAssertTrue(titles.contains("Copy"))
    }
}
