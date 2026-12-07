import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// What AppKit asks of the window's views off the main thread — a note
/// printed to PDF is drawn on WebKit's print thread, which walks the print
/// view's ancestors. A main-actor getter there trapped in Swift 6's
/// isolation check and took the app down at Export as PDF.
@MainActor
final class OffMainViewTests: XCTestCase {
    func testTheCardsAnswerOffTheMainThread() {
        let theme = ChromeTheme(background: .black, foreground: .white)
        nonisolated(unsafe) let card: NSView = CardColumn(content: NSView(), fill: .terminal, theme: theme)
        nonisolated(unsafe) let split: NSSplitView = GapSplitView(frame: .zero)
        nonisolated(unsafe) let ground: NSView = WindowGroundView(frame: .zero)
        let answered = expectation(description: "answered on another thread")
        nonisolated(unsafe) var flipped: [Bool] = []
        nonisolated(unsafe) var divider: CGFloat = -1
        Thread {
            flipped = [card.isFlipped, ground.isFlipped]
            divider = split.dividerThickness
            answered.fulfill()
        }.start()
        wait(for: [answered], timeout: 5)
        XCTAssertEqual(flipped, [true, true])
        XCTAssertEqual(divider, 0)
    }
}
