import AppKit
import XCTest

@testable import Overterm
@testable import OvertermAgents

/// AGT-U3 (Overcraft-hq/issue-tracker#77): the overview's keys.
@MainActor
final class AgentOverviewKeysTests: XCTestCase {
    private func action(_ keyCode: UInt16, _ characters: String = "", _ modifiers: NSEvent.ModifierFlags = [], columns: Int = 3)
        -> AgentOverviewKeys.Action?
    {
        AgentOverviewKeys.action(keyCode: keyCode, characters: characters, modifiers: modifiers, columns: columns)
    }

    func testArrowsAndVimKeysMoveByCardAndByRow() {
        XCTAssertEqual(action(123), .move(-1))
        XCTAssertEqual(action(124), .move(1))
        XCTAssertEqual(action(125), .move(3))
        XCTAssertEqual(action(126), .move(-3))
        XCTAssertEqual(action(4, "h"), .move(-1))
        XCTAssertEqual(action(37, "l"), .move(1))
        XCTAssertEqual(action(38, "j", columns: 2), .move(2))
        XCTAssertEqual(action(40, "k", columns: 2), .move(-2))
    }

    func testReturnOpensDigitsOpenTheNthEscCloses() {
        XCTAssertEqual(action(36, "\r"), .choose)
        XCTAssertEqual(action(76, "\u{3}"), .choose)
        XCTAssertEqual(action(18, "1"), .chooseNth(0))
        XCTAssertEqual(action(25, "9"), .chooseNth(8))
        XCTAssertNil(action(29, "0"))
        XCTAssertEqual(action(53, "\u{1b}"), .close)
    }

    /// ⌘, ⌃ and ⌥ go on to the menus: ⌘1 is still the first tab.
    func testModifiedKeysAreLeftAlone() {
        XCTAssertNil(action(18, "1", .command))
        XCTAssertNil(action(124, "", .control))
        XCTAssertNil(action(4, "h", .option))
        XCTAssertNil(action(0, "a"))
    }

    /// As the adaptive grid counts them: 280-pt cards 12 apart in a panel
    /// at most 1,100 wide, 28 + 16 in on each side.
    func testColumnsFollowTheGrid() {
        XCTAssertEqual(AgentOverviewKeys.columns(width: 400), 1)
        XCTAssertEqual(AgentOverviewKeys.columns(width: 700), 2)
        XCTAssertEqual(AgentOverviewKeys.columns(width: 1000), 3)
        XCTAssertEqual(AgentOverviewKeys.columns(width: 3000), 3)
        XCTAssertEqual(AgentOverviewKeys.columns(width: 0), 1)
    }

    /// In bounds, never wrapping; nothing highlighted, the first.
    func testMovesStayInBounds() {
        XCTAssertEqual(AgentOverviewKeys.moved(from: nil, by: 1, count: 4), 0)
        XCTAssertEqual(AgentOverviewKeys.moved(from: 0, by: -1, count: 4), 0)
        XCTAssertEqual(AgentOverviewKeys.moved(from: 1, by: 3, count: 4), 1)
        XCTAssertEqual(AgentOverviewKeys.moved(from: 0, by: 3, count: 4), 3)
        XCTAssertNil(AgentOverviewKeys.moved(from: nil, by: 1, count: 0))
    }
}
