import AppKit
import SwiftUI
import XCTest

@testable import Overterm
@testable import OvertermCore

/// The log's bar in the right-hand slot at its narrowest: wider than the
/// slot, it pushed the container's whole detail out past both edges.
@MainActor
final class LogsPaneWidthTests: XCTestCase {
    private func width(sources: [String]) -> CGFloat {
        let feed = LogFeed()
        feed.following = true
        let pane = LogsPane(
            feed: feed, theme: ChromeTheme(background: .black, foreground: .white), identifier: "test", runInTerminal: { _ in }, sources: sources, source: .constant(nil), save: { _ in })
        return NSHostingController(rootView: pane).sizeThatFits(in: CGSize(width: 320, height: 400)).width
    }

    func testTheBarFitsTheNarrowestSlot() {
        XCTAssertLessThanOrEqual(width(sources: []), 320)
    }

    func testTheBarFitsWithAProjectsServices() {
        XCTAssertLessThanOrEqual(width(sources: ["web", "a-service-with-a-long-name"]), 320)
    }
}
