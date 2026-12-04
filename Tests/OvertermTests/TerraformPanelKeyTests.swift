import XCTest

@testable import OvertermTerraform

/// TF-U1: the roots panel's keys, read from a press, and the walk.
final class TerraformPanelKeyTests: XCTestCase {
    func testLettersAreTheDesignsAndShiftKeepsTestApartFromTerminal() {
        let read: [(UInt16, String, TerraformPanelKey)] = [
            (126, "", .up), (125, "", .down), (36, "\r", .open), (76, "\r", .open), (40, "k", .up), (38, "j", .down),
            (35, "p", .plan), (9, "v", .validate), (34, "i", .initialize), (17, "t", .terminal), (13, "w", .workspace),
            (0, "a", .askWhy), (1, "s", .state), (2, "d", .drift), (17, "T", .test), (44, "?", .help),
            (46, "m", .menu), (109, "", .menu),
        ]
        for (code, characters, key) in read {
            XCTAssertEqual(TerraformPanelKey(keyCode: code, characters: characters), key, characters)
        }
        XCTAssertNil(TerraformPanelKey(keyCode: 53, characters: "\u{1b}"), "Esc is the sidebar's: back to the terminal")
        XCTAssertNil(TerraformPanelKey(keyCode: 4, characters: "h"))
        XCTAssertEqual(Set(TerraformPanelKey.allCases.map(\.keys)).count, TerraformPanelKey.allCases.count, "each key once on the sheet")
    }

    func testOnlyWhatRunsInTheRootWaitsForNewTasksInit() {
        XCTAssertEqual(TerraformPanelKey.allCases.filter(\.runsInRoot), [.plan, .initialize, .state, .drift, .test])
    }

    func testTheWalkStartsAtAnEndAndStopsAtTheOther() {
        let paths = ["envs/dev", "envs/prod", "envs/staging"]
        XCTAssertEqual(TerraformPanelKey.move(from: nil, by: 1, in: paths), "envs/dev")
        XCTAssertEqual(TerraformPanelKey.move(from: nil, by: -1, in: paths), "envs/staging")
        XCTAssertEqual(TerraformPanelKey.move(from: "envs/dev", by: 1, in: paths), "envs/prod")
        XCTAssertEqual(TerraformPanelKey.move(from: "envs/staging", by: 1, in: paths), "envs/staging")
        XCTAssertEqual(TerraformPanelKey.move(from: "envs/dev", by: -1, in: paths), "envs/dev")
        XCTAssertEqual(TerraformPanelKey.move(from: "gone", by: 1, in: paths), "envs/dev", "a root that went: from the top again")
        XCTAssertNil(TerraformPanelKey.move(from: nil, by: 1, in: []))
    }
}
