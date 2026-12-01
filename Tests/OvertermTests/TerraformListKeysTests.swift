import XCTest

@testable import OvertermTerraform

final class TerraformListKeysTests: XCTestCase {
    func testThePlansKeys() {
        XCTAssertEqual(TerraformListKeys.key(code: 125, characters: nil), .down)
        XCTAssertEqual(TerraformListKeys.key(code: 0, characters: "j"), .down)
        XCTAssertEqual(TerraformListKeys.key(code: 126, characters: nil), .up)
        XCTAssertEqual(TerraformListKeys.key(code: 0, characters: "k"), .up)
        XCTAssertEqual(TerraformListKeys.key(code: 36, characters: "\r"), .open)
        XCTAssertEqual(TerraformListKeys.key(code: 0, characters: "/"), .filter)
        XCTAssertEqual(TerraformListKeys.key(code: 0, characters: "o"), .block)
        XCTAssertNil(TerraformListKeys.key(code: 0, characters: "x"), "the rest go on to the window")
    }

    func testSteppingStopsAtTheEnds() {
        let rows = ["a", "b", "c"]
        XCTAssertEqual(TerraformListKeys.step(rows, from: nil, by: 1), "a")
        XCTAssertEqual(TerraformListKeys.step(rows, from: nil, by: -1), "c")
        XCTAssertEqual(TerraformListKeys.step(rows, from: "a", by: 1), "b")
        XCTAssertEqual(TerraformListKeys.step(rows, from: "c", by: 1), "c")
        XCTAssertEqual(TerraformListKeys.step(rows, from: "a", by: -1), "a")
        XCTAssertEqual(TerraformListKeys.step(rows, from: "gone", by: 1), "a", "filtered away: from the top")
        XCTAssertNil(TerraformListKeys.step([String](), from: nil, by: 1))
    }
}
