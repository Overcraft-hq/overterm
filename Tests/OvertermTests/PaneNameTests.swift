import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

@MainActor
final class PaneNameTests: XCTestCase {
    func testTheSessionKeepsNamesByPaneAndReadsOlderFiles() throws {
        let tab = Tab(terminal: TerminalView())
        XCTAssertNil(TerminalWindowController.savedPaneNames(tab), "nothing written when none is named")
        let second = TerminalView()
        tab.setSplits(tab.splits.inserting(second, at: tab.terminal, .right))
        second.givenName = "logs"
        let names = TerminalWindowController.savedPaneNames(tab)
        XCTAssertEqual(names, [nil, "logs"])

        let data = try JSONEncoder().encode(SessionState.TabState(isPinned: false, paneNames: names))
        let read = try JSONDecoder().decode(SessionState.TabState.self, from: data)
        XCTAssertNil(read.name(ofPane: 0))
        XCTAssertEqual(read.name(ofPane: 1), "logs")
        XCTAssertNil(read.name(ofPane: 2))
        XCTAssertNil(try JSONDecoder().decode(SessionState.TabState.self, from: Data(#"{"isPinned":false}"#.utf8)).name(ofPane: 0))
    }

    func testBestFitSplitsAlongTheLongerSide() {
        XCTAssertEqual(SplitTree<TerminalView>.Direction.bestFit(for: CGSize(width: 900, height: 500)), .right)
        XCTAssertEqual(SplitTree<TerminalView>.Direction.bestFit(for: CGSize(width: 400, height: 500)), .down)
        XCTAssertEqual(SplitTree<TerminalView>.Direction.bestFit(for: CGSize(width: 500, height: 500)), .right)
    }

    func testBothAreBindableMenuCommandsWithNoKeyOfTheirOwn() {
        for id in ["splits.rename", "splits.bestFit"] {
            XCTAssertNotNil(KeyCommands.byID[id], id)
            XCTAssertNil(KeyCommands.byID[id]?.defaultKey, id)
        }
    }
}
