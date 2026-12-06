import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell
@testable import OvertermSimulator

/// The browser column's and the simulator's UX items (issue-tracker#78):
/// their pure halves, and what the menu says.
@MainActor
final class BrowserUXTests: XCTestCase {
    private func items(of menu: NSMenu) -> [NSMenuItem] {
        menu.items.flatMap { [$0] + ($0.submenu.map(items(of:)) ?? []) }
    }

    /// BROW-U3: Focus the Browser's Address is a command in the menu, with
    /// no key by default (D-21) — bindable.
    func testFocusTheAddressIsACommandWithNoKey() throws {
        let command = try XCTUnwrap(KeyCommands.byID["browser.focusAddress"])
        XCTAssertNil(command.defaultKey)
        let item = try XCTUnwrap(items(of: MainMenu.build()).first { $0.identifier?.rawValue == "browser.focusAddress" })
        XCTAssertEqual(item.action, #selector(TerminalWindowController.focusBrowserAddress(_:)))
        XCTAssertEqual(item.keyEquivalent, "")
    }
}
