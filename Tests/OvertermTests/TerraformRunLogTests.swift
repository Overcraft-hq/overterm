import XCTest

@testable import OvertermTerraform

final class TerraformRunLogTests: XCTestCase {
    func testWhatTheCapLetsGoIsCounted() {
        var log: [String] = []
        var dropped = 0
        TerraformRunLog.append((1...5).map { "line \($0)" }, to: &log, dropped: &dropped, max: 3)
        XCTAssertEqual(log, ["line 3", "line 4", "line 5"])
        XCTAssertEqual(dropped, 2)
        TerraformRunLog.append(["line 6"], to: &log, dropped: &dropped, max: 3)
        XCTAssertEqual(log.first, "line 4")
        XCTAssertEqual(dropped, 3)
    }

    func testItIsSaidOnlyWhenSomethingWent() {
        XCTAssertNil(TerraformRunLog.droppedNote(0))
        XCTAssertEqual(TerraformRunLog.droppedNote(1), "1 earlier line not kept")
        XCTAssertEqual(TerraformRunLog.droppedNote(1_200), "1200 earlier lines not kept")
    }

    func testTheFilterKeepsTheLinesThatHoldIt() {
        let lines = ["aws_s3_bucket.logs: Creating...", "aws_s3_bucket.logs: Creation complete", "Apply complete! Resources: 1 added"]
        XCTAssertEqual(TerraformRunLog.filtered(lines, "COMPLETE"), Array(lines.dropFirst()))
        XCTAssertEqual(TerraformRunLog.filtered(lines, "  "), lines)
        XCTAssertEqual(TerraformRunLog.filterNote(shown: 2, of: 3, filter: "complete"), "2 of 3 lines")
        XCTAssertNil(TerraformRunLog.filterNote(shown: 3, of: 3, filter: ""))
    }
}
