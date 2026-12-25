import XCTest

@testable import OvertermSettingsPage

/// Settings ▸ General ▸ "Panels in the rail": the moves its rows make, by a
/// drag, a row's menu or ⌥⌘↑/↓.
final class SettingOrderTests: XCTestCase {
    private let list = ["files", "git", "database", "api"]

    func testOrderedFollowsTheFileThenTheRest() {
        XCTAssertEqual(
            SettingOrder.ordered(["api", "nope", "api", "git"], options: list), ["api", "git", "files", "database"],
            "unknown names passed over, each once, the rest at the end")
        XCTAssertEqual(SettingOrder.ordered([], options: list), list)
    }

    func testSteps() {
        XCTAssertEqual(SettingOrder.move("database", .up, in: list), ["files", "database", "git", "api"])
        XCTAssertEqual(SettingOrder.move("git", .down, in: list), ["files", "database", "git", "api"])
        XCTAssertEqual(SettingOrder.move("api", .top, in: list), ["api", "files", "git", "database"])
        XCTAssertEqual(SettingOrder.move("files", .bottom, in: list), ["git", "database", "api", "files"])
    }

    func testStepsAtTheEndsChangeNothing() {
        XCTAssertEqual(SettingOrder.move("files", .up, in: list), list)
        XCTAssertEqual(SettingOrder.move("files", .top, in: list), list)
        XCTAssertEqual(SettingOrder.move("api", .down, in: list), list)
        XCTAssertEqual(SettingOrder.move("api", .bottom, in: list), list)
        XCTAssertFalse(SettingOrder.can(.up, "files", in: list))
        XCTAssertTrue(SettingOrder.can(.down, "files", in: list))
        XCTAssertEqual(SettingOrder.move("missing", .top, in: list), list, "a value not there moves nothing")
    }

    func testDropAtAnIndex() {
        XCTAssertEqual(SettingOrder.move("files", to: 2, in: list), ["git", "database", "files", "api"])
        XCTAssertEqual(SettingOrder.move("api", to: 0, in: list), ["api", "files", "git", "database"])
        XCTAssertEqual(SettingOrder.move("git", to: 99, in: list), ["files", "database", "api", "git"], "clamped to the end")
        XCTAssertEqual(SettingOrder.move("git", to: -3, in: list), ["git", "files", "database", "api"], "clamped to the top")
    }

    func testTheRowUnderThePointer() {
        XCTAssertEqual(SettingOrder.index(atY: 0, rowHeight: 30, inset: 4, count: 4), 0, "the inset is the first row's")
        XCTAssertEqual(SettingOrder.index(atY: 33, rowHeight: 30, inset: 4, count: 4), 0)
        XCTAssertEqual(SettingOrder.index(atY: 35, rowHeight: 30, inset: 4, count: 4), 1)
        XCTAssertEqual(SettingOrder.index(atY: 500, rowHeight: 30, inset: 4, count: 4), 3, "below the list is its last row")
        XCTAssertEqual(SettingOrder.index(atY: 10, rowHeight: 30, inset: 4, count: 0), 0)
    }
}
