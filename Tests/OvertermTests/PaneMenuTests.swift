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
                "Split Right", "Split Down", "(Zoom Pane)", "Clear the Screen", "—",
                "Suspend Tab", "Tab Info", "—",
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
}
