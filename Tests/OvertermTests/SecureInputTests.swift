import XCTest

@testable import OvertermCore

/// TERM-N7: when Secure Keyboard Entry is held, and that the system's
/// counted call is always balanced.
final class SecureInputTests: XCTestCase {
    func testAPromptFollowsLibghosttysRequests() {
        XCTAssertTrue(SecureInput.prompt(false, after: .on))
        XCTAssertFalse(SecureInput.prompt(true, after: .off))
        XCTAssertTrue(SecureInput.prompt(false, after: .toggle))
        XCTAssertFalse(SecureInput.prompt(true, after: .toggle))
    }

    func testHeldOnlyWhileActiveWithAProtectedPaneFocused() {
        XCTAssertTrue(SecureInput.wanted(appActive: true, focusedPaneProtected: true))
        XCTAssertFalse(SecureInput.wanted(appActive: false, focusedPaneProtected: true), "another app in front: given back")
        XCTAssertFalse(SecureInput.wanted(appActive: true, focusedPaneProtected: false))
        XCTAssertFalse(SecureInput.wanted(appActive: true, focusedPaneProtected: nil), "the keyboard is not in a pane")
        XCTAssertTrue(SecureInput.protects(setting: true, passwordPrompt: false))
        XCTAssertTrue(SecureInput.protects(setting: false, passwordPrompt: true))
        XCTAssertFalse(SecureInput.protects(setting: false, passwordPrompt: false))
    }

    func testTheLatchNeverEnablesTwice() {
        var latch = SecureInput.Latch()
        XCTAssertNil(latch.want(false), "nothing to give back")
        XCTAssertEqual(latch.want(true), .enable)
        XCTAssertNil(latch.want(true), "already held: no second enable to balance")
        XCTAssertEqual(latch.want(false), .disable)
        XCTAssertNil(latch.want(false))
        XCTAssertFalse(latch.held)
    }
}
