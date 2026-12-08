import XCTest

@testable import OvertermCore
@testable import OvertermTerraform

/// FLOW-N4: the Verify row under an apply — the outputs that lead
/// somewhere, never a sensitive one, and what the row says at each step.
final class TerraformApplyVerifyTests: XCTestCase {
    private func output(_ name: String, _ value: TerraformValue?, sensitive: Bool = false) -> TerraformState.Output {
        .init(name: name, type: "string", sensitive: sensitive, value: value)
    }

    func testOnlyOutputsThatOpenSomewhereAreOffered() {
        var state = TerraformState(formatVersion: "1.0")
        state.outputs = [
            output("zone", .string("eu-west-1a")),
            output("api_url", .string("https://api.example.test/v1")),
            output("db_password", nil, sensitive: true),
            output("db", .string("postgres://acme-db.internal:5432/app")),
        ]
        let links = TerraformApplyVerify.links(state)
        XCTAssertEqual(links.map(\.id), ["api_url", "db"], "by name; a plain value and a sensitive one offer nothing")
        XCTAssertTrue(links[0].offers.contains(.browser(URL(string: "https://api.example.test/v1")!)))
        XCTAssertTrue(TerraformApplyVerify.links(nil).isEmpty)
    }

    func testWhatTheRowSays() {
        XCTAssertEqual(
            TerraformApplyVerify.summary(phase: .reading, resources: 0, outputs: 0, links: 0, workspace: "default"), "Reading the state of workspace default…")
        XCTAssertEqual(
            TerraformApplyVerify.summary(phase: .read, resources: 12, outputs: 3, links: 2, workspace: "prod"), "12 resources in workspace prod · 2 outputs to open")
        XCTAssertEqual(
            TerraformApplyVerify.summary(phase: .read, resources: 1, outputs: 1, links: 0, workspace: "dev"), "1 resource in workspace dev · 1 output, none to open")
        XCTAssertEqual(TerraformApplyVerify.summary(phase: .read, resources: 0, outputs: 0, links: 0, workspace: "dev"), "0 resources in workspace dev · no outputs")
        XCTAssertEqual(
            TerraformApplyVerify.summary(phase: .failed("exit 1"), resources: 0, outputs: 0, links: 0, workspace: "dev"), "Couldn't read the state: exit 1")
    }
}
