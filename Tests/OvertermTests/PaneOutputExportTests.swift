import XCTest

@testable import OvertermCore

/// TERM-N5: what a pane's output becomes in the editor or a file.
final class PaneOutputExportTests: XCTestCase {
    func testTheScreenBelowThePromptIsLeftOut() {
        XCTAssertEqual(PaneOutputExport.trimmed("make test  \nok\n\n\n   \n"), "make test\nok\n")
        XCTAssertEqual(PaneOutputExport.trimmed("\n\n"), "")
    }

    func testTerraformSecretsAreRefusedAndAnEmptyPaneSaysSo() {
        XCTAssertEqual(
            PaneOutputExport.decide(text: "token = abc", terraformSensitive: true) { $0 },
            .refused("Not opened: this pane printed Terraform's secrets"))
        XCTAssertEqual(PaneOutputExport.decide(text: "\n \n", terraformSensitive: false) { $0 }, .refused("Nothing in this pane yet"))
        XCTAssertEqual(PaneOutputExport.decide(text: nil, terraformSensitive: false) { $0 }, .refused("Nothing in this pane yet"))
    }

    func testThePinnedPanesScrubIsApplied() {
        XCTAssertEqual(
            PaneOutputExport.decide(text: "password=hunter2\n", terraformSensitive: false) { $0.replacingOccurrences(of: "hunter2", with: "•••") },
            .text("password=•••\n"))
    }

    func testTheFileNameIsTheTitleAndWhen() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let date = calendar.date(from: DateComponents(year: 2026, month: 12, day: 1, hour: 14, minute: 5))!
        XCTAssertEqual(PaneOutputExport.fileName(title: "make test — web", at: date), "output-make-test-web-20261201-1405.txt")
        XCTAssertEqual(PaneOutputExport.fileName(title: "", at: date), "output-20261201-1405.txt")
        XCTAssertEqual(PaneOutputExport.fileName(title: "../../etc/passwd", at: date), "output-etc-passwd-20261201-1405.txt")
    }
}
