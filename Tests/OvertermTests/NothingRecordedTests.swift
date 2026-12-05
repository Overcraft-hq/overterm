import XCTest

@testable import Overterm
@testable import OvertermCore

/// TERM-G8: a block command with no finished command to act on says why —
/// shell integration — once a pane, rather than doing nothing.
@MainActor
final class NothingRecordedTests: XCTestCase {
    func testAShellWithoutIntegrationIsToldOnceAPane() {
        let blocks = PaneBlocks()
        blocks.sayNothingRecorded(shellReported: false)
        XCTAssertEqual(blocks.notice, PaneBlocks.Notice(text: PaneBlocks.noIntegration, done: false))
        XCTAssertTrue(blocks.explainedIntegration)
        blocks.sayNothingRecorded(shellReported: false)
        XCTAssertEqual(blocks.notice?.text, "No command recorded here")
        // Another pane is told again.
        let other = PaneBlocks()
        other.sayNothingRecorded(shellReported: false)
        XCTAssertEqual(other.notice?.text, PaneBlocks.noIntegration)
    }

    /// A shell whose integration reported, with nothing run yet: no blame
    /// on the integration.
    func testAFreshShellWithIntegrationJustHasNothingYet() {
        let words = PaneBlocks.nothingRecorded(ledger: CommandLedger(), shellReported: true, explained: false)
        XCTAssertEqual(words.text, "No command recorded here yet")
        XCTAssertFalse(words.explains)
    }

    /// ssh (or any shell inside a command): the command is still running,
    /// and nothing inside it is recorded.
    func testACommandStillRunningIsNamed() {
        var ledger = CommandLedger()
        ledger.began(command: "ssh build-box")
        let first = PaneBlocks.nothingRecorded(ledger: ledger, shellReported: true, explained: false)
        XCTAssertEqual(
            first.text, "Nothing finished here yet: ssh build-box is still running. What runs inside it isn't recorded without shell integration")
        XCTAssertTrue(first.explains)
        let later = PaneBlocks.nothingRecorded(ledger: ledger, shellReported: true, explained: true)
        XCTAssertEqual(later.text, "Nothing finished here yet: ssh build-box is still running")
        XCTAssertFalse(later.explains)
    }
}
