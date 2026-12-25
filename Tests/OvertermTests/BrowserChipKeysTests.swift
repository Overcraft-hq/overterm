import XCTest

@testable import Overterm

/// Keys follow the Browser chip: Safari's page keys are browser-scoped
/// commands — rebindable, no menu key, never the terminal's meaning.
final class BrowserChipKeysTests: XCTestCase {
    private let pageKeys: [String: String] = [
        "browser.newPage": "cmd+t", "browser.closePage": "cmd+w", "browser.reopenPage": "shift+cmd+t", "browser.openLocation": "cmd+l",
        "browser.reload": "cmd+r", "browser.reloadFromOrigin": "shift+cmd+r", "browser.back": "cmd+[", "browser.forward": "cmd+]",
        "browser.printKey": "cmd+p", "browser.saveAddress": "cmd+d", "browser.find": "cmd+f",
    ]

    func testThePageKeysAreBrowserScopedCommands() throws {
        for (id, key) in pageKeys {
            let command = try XCTUnwrap(KeyCommands.byID[id], id)
            XCTAssertTrue(command.browser, "\(id) acts only in the browser")
            XCTAssertFalse(command.menu, "\(id) carries no menu key: ⌘T stays New Tab in the menu")
            XCTAssertEqual(command.defaultKey, key)
            XCTAssertNil(command.menuKey(KeyCombo(key)), "\(id): no key on a menu item")
        }
    }

    func testNoTwoBrowserCommandsShareAKey() {
        let browser = KeyCommands.all.filter(\.browser).compactMap { command in command.defaultKey.map { (command.id, $0) } }
        let keys = browser.map(\.1)
        XCTAssertEqual(keys.count, Set(keys).count, "\(browser)")
    }

    func testTheTerminalKeepsItsMeaningOutsideTheBrowser() throws {
        // The same keys in the window's scope are still the terminal's and the tabs'.
        let newTab = try XCTUnwrap(KeyCommands.all.first { !$0.browser && !$0.editor && $0.defaultKey == "cmd+t" })
        XCTAssertFalse(newTab.sharesScope(with: try XCTUnwrap(KeyCommands.byID["browser.newPage"])))
    }

    @MainActor
    func testTheKeySheetListsThemAsBound() {
        let groups = KeySheet.Surface.browser.groups { Keybindings.shared.key(for: $0)?.display }
        let rows = groups.flatMap(\.rows)
        XCTAssertTrue(rows.contains { $0.title == "New Page" && $0.key == "⌘T" }, "\(rows.map(\.title))")
        XCTAssertTrue(rows.contains { $0.title == "Reload Page from Origin" })
    }
}
