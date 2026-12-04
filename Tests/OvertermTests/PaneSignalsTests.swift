import XCTest

@testable import Overterm

/// TERM-G9: what a pane keeps of libghostty's renderer health and key
/// sequences.
@MainActor
final class PaneSignalsTests: XCTestCase {
    func testKeySequenceGathersItsKeysAndEndsWhole() {
        XCTAssertEqual(PaneBlocks.pendingKeys(after: nil, active: true, key: "⌃A"), "⌃A")
        XCTAssertEqual(PaneBlocks.pendingKeys(after: "⌃A", active: true, key: "X"), "⌃A X")
        XCTAssertEqual(PaneBlocks.pendingKeys(after: nil, active: true, key: nil), "a key")
        XCTAssertNil(PaneBlocks.pendingKeys(after: "⌃A X", active: false, key: nil))
        XCTAssertEqual(PaneBlocks.waiting(for: "⌃A"), "⌃A … waiting for the next key")
    }

    func testPaneKeepsTheSequenceUntilItEnds() {
        let blocks = PaneBlocks()
        blocks.keySequence(active: true, key: "⌃A")
        blocks.keySequence(active: true, key: "B")
        XCTAssertEqual(blocks.pendingKeys, "⌃A B")
        blocks.keySequence(active: false, key: nil)
        XCTAssertNil(blocks.pendingKeys)
    }

    func testRendererHealthTogglesOnlyOnChange() {
        let blocks = PaneBlocks()
        XCTAssertFalse(blocks.rendererUnhealthy)
        var published = 0
        let sink = blocks.$rendererUnhealthy.dropFirst().sink { _ in published += 1 }
        blocks.rendererHealth(healthy: true)
        XCTAssertEqual(published, 0, "healthy while healthy says nothing")
        blocks.rendererHealth(healthy: false)
        blocks.rendererHealth(healthy: false)
        XCTAssertTrue(blocks.rendererUnhealthy)
        XCTAssertEqual(published, 1)
        blocks.rendererHealth(healthy: true)
        XCTAssertFalse(blocks.rendererUnhealthy)
        XCTAssertEqual(published, 2)
        sink.cancel()
    }
}
