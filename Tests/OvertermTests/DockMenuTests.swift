import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

@MainActor
final class DockMenuTests: XCTestCase {
    func testTheDockListsWhoNeedsYouMostUrgentFirst() {
        // A menu item's action is sent through NSApp, which a test process
        // only has once something asks for it.
        _ = NSApplication.shared
        func tab(_ name: String, _ event: TerminalEvent?) -> Tab {
            let tab = Tab(terminal: TerminalView())
            tab.customTitle = name
            if let event { tab.activity.handle(event, visible: false) }
            return tab
        }
        let tabs = [tab("quiet", nil), tab("failed", .commandFinished(exitCode: 1, seconds: 30)), tab("asks", .bell)]
        XCTAssertEqual(DockMenu.entries(tabs).map(\.id), [tabs[2].id, tabs[1].id])
        var went: Tab.ID?
        let menu = DockMenu.menu(tabs: tabs) { went = $0 }
        XCTAssertEqual(menu?.items.first?.title, "2 need you")
        XCTAssertEqual(menu?.items.first?.isEnabled, false)
        XCTAssertTrue(menu?.items[1].title.hasPrefix("asks") == true, menu?.items[1].title ?? "")
        menu?.performActionForItem(at: 1)
        XCTAssertEqual(went, tabs[2].id)
        XCTAssertNil(DockMenu.menu(tabs: [tabs[0]]) { _ in }, "nothing waits: the Dock's own menu alone")
        XCTAssertEqual(DockMenu.menu(tabs: (0..<20).map { tab("t\($0)", .bell) }) { _ in }?.items.last?.title, "and 8 more")
        XCTAssertEqual(DockMenu.title("api", said: "one\ntwo"), "api — one two")
        XCTAssertEqual(DockMenu.title("api", said: String(repeating: "x", count: 90)).count, 66)
    }
}
