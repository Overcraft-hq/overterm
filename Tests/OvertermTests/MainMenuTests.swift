import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// The menu bar as it is built. A command whose key never reaches its item
/// is a shortcut that does nothing, and that is invisible from the model
/// alone — these walk the real menu.
@MainActor
final class MainMenuTests: XCTestCase {
    override func setUp() async throws {
        // MainMenu.build() sets NSApp.windowsMenu; without an application
        // object that is a nil force-unwrap. Making it does not run a loop.
        _ = NSApplication.shared
    }

    private func items(of menu: NSMenu) -> [NSMenuItem] {
        menu.items.flatMap { [$0] + ($0.submenu.map(items(of:)) ?? []) }
    }

    func testEveryMenuCommandCarriesItsKey() {
        let built = items(of: MainMenu.build())
        let byID = Dictionary(uniqueKeysWithValues: built.compactMap { item in item.identifier.map { ($0.rawValue, item) } })
        for command in KeyCommands.all where command.menu {
            guard let item = byID[command.id] else {
                XCTFail("\(command.id) has no menu item")
                continue
            }
            guard let key = command.menuKey(command.defaultKey.flatMap(KeyCombo.init)) else {
                XCTAssertEqual(item.keyEquivalent, "", "\(command.id) has no default key (or only the browser's) but its item carries one")
                continue
            }
            let (equivalent, modifiers) = key.menuKey
            XCTAssertEqual(item.keyEquivalent, equivalent, "\(command.id)")
            XCTAssertEqual(item.keyEquivalentModifierMask, modifiers, "\(command.id)")
        }
    }

    /// Two items on one key: AppKit fires the first it finds and the other
    /// silently never works.
    func testNoTwoMenuItemsAnswerTheSameKey() {
        var seen: [String: String] = [:]
        for item in items(of: MainMenu.build()) where !item.keyEquivalent.isEmpty {
            let key = "\(item.keyEquivalentModifierMask.rawValue):\(item.keyEquivalent)"
            if let other = seen[key] { XCTFail("\(item.title) and \(other) share \(key)") }
            seen[key] = item.title
        }
    }

    /// Every id we set ourselves is a command, or Keybindings can neither
    /// show it in Settings nor rebind it. AppKit gives the items we don't
    /// identify an id of its own (the selector, `showAbout:`); ours are the
    /// dotted ones.
    func testEveryIdentifierWeSetIsAKnownCommand() {
        for item in items(of: MainMenu.build()) {
            guard let id = item.identifier?.rawValue, id.contains("."), !id.hasSuffix(":") else { continue }
            XCTAssertNotNil(KeyCommands.byID[id], "\(item.title) claims \(id), which is not a command")
        }
    }

    /// CON-G6: an item that does something is a command, so a key can be
    /// bound to it in Settings ▸ Keyboard Shortcuts. The exceptions are
    /// named, each with why.
    func testEveryMenuItemWithAnActionIsACommand() {
        let exceptions: [String: String] = [
            // Help's mirror of the app menu's item: a key belongs on one item.
            "View Latest Changelog": "app.changelog"
        ]
        var missing: [String] = []
        for item in items(of: MainMenu.build()) where item.action != nil && item.submenu == nil && !item.isSeparatorItem {
            let id = item.identifier?.rawValue ?? ""
            if KeyCommands.byID[id] != nil { continue }
            if let command = exceptions[item.title], KeyCommands.byID[command] != nil { continue }
            missing.append("\(item.title) (\(item.action.map(NSStringFromSelector) ?? ""))")
        }
        XCTAssertEqual(missing, [], "menu items with an action but no command id")
        let ids = Set(items(of: MainMenu.build()).compactMap { $0.identifier?.rawValue })
        for id in [
            "tabs.pin", "tabs.suspend", "tabs.mute", "tabs.markUnread", "pullRequest.show", "worktrees.cleanUp", "files.show", "sessions.show", "snippets.show", "docker.panel", "kubernetes.panel",
        ] {
            XCTAssertTrue(ids.contains(id), id)
            XCTAssertNil(KeyCommands.byID[id]?.defaultKey, "\(id) has no default key")
        }
    }

    /// TERM-U4: Suspend Tab has a command of its own, in the File menu
    /// beside Pin / Unpin Tab, with no default key.
    func testSuspendTabIsAMenuCommand() throws {
        let command = try XCTUnwrap(KeyCommands.byID["tabs.suspend"])
        XCTAssertEqual(command.title, "Suspend / Resume Tab")
        XCTAssertEqual(command.group, "Tabs")
        XCTAssertNil(command.defaultKey)
        let file = try XCTUnwrap(MainMenu.build().items.first { $0.submenu?.title == "File" }?.submenu)
        let item = try XCTUnwrap(file.items.first { $0.identifier?.rawValue == "tabs.suspend" })
        XCTAssertEqual(item.title, command.title)
        XCTAssertEqual(item.action, #selector(TerminalWindowController.toggleSuspendTab(_:)))
        let pin = try XCTUnwrap(file.items.firstIndex { $0.identifier?.rawValue == "tabs.pin" })
        XCTAssertEqual(file.index(of: item), pin + 1, "beside Pin / Unpin Tab")
    }

    // MARK: Help and View's submenus (DISC-U1, DISC-U2)

    private func menu(_ title: String, in main: NSMenu) -> NSMenu? { main.items.first { $0.submenu?.title == title }?.submenu }

    func testTheHelpMenuIsTheAppsHelpMenu() throws {
        let main = MainMenu.build()
        let help = try XCTUnwrap(menu("Help", in: main))
        XCTAssertTrue(NSApp.helpMenu === help, "macOS's menu search goes in NSApp.helpMenu")
        XCTAssertEqual(main.items.last?.submenu, help, "Help is the last menu")
        let titles = help.items.map(\.title)
        XCTAssertTrue(titles.contains("Keyboard Shortcuts") && titles.contains("Overterm on GitHub") && titles.contains("View Latest Changelog"), "\(titles)")
        XCTAssertNil(help.items.first { $0.title == "View Latest Changelog" }?.identifier.map(\.rawValue).flatMap { KeyCommands.byID[$0] }, "the mirror carries no command id")
        XCTAssertEqual(AppDelegate.gitHubURL.absoluteString, "https://github.com/Overcraft-hq/overterm")
        // Onboarding 7.8: Keyboard Shortcuts is a command of its own; the
        // changelog's mirror keeps no id, so no id or key is on two menus.
        XCTAssertEqual(help.items.first { $0.title == "Keyboard Shortcuts" }?.identifier?.rawValue, "help.shortcuts")
        XCTAssertEqual(help.items.first { $0.title == "Keyboard Shortcuts" }?.action, #selector(AppDelegate.showKeyboardShortcuts(_:)))
        XCTAssertEqual(help.items.first { $0.title == "View Latest Changelog" }?.keyEquivalent, "")
        // Onboarding 7.8: What's New in ‹version›, a command with no key.
        let whatsNew = try XCTUnwrap(help.items.first { $0.identifier?.rawValue == "help.whatsNew" })
        XCTAssertEqual(whatsNew.title, "What's New in \(FirstRun.currentVersion)")
        XCTAssertEqual(whatsNew.title, MainMenu.whatsNewTitle(FirstRun.currentVersion))
        XCTAssertEqual(whatsNew.action, #selector(AppDelegate.showWhatsNew(_:)))
        XCTAssertEqual(whatsNew.keyEquivalent, "")
        // Onboarding 7.10: Getting Started, a command with no key.
        let gettingStarted = try XCTUnwrap(help.items.first { $0.identifier?.rawValue == "help.gettingStarted" })
        XCTAssertEqual(gettingStarted.title, "Getting Started")
        XCTAssertEqual(gettingStarted.action, #selector(TerminalWindowController.showGettingStarted(_:)))
        XCTAssertEqual(gettingStarted.keyEquivalent, "")
        // Onboarding 7.6: Reset Tips, a command with no key.
        let resetTips = try XCTUnwrap(help.items.first { $0.identifier?.rawValue == "help.resetTips" })
        XCTAssertEqual(resetTips.title, "Reset Tips")
        XCTAssertEqual(resetTips.action, #selector(TerminalWindowController.resetTips(_:)))
        XCTAssertEqual(resetTips.keyEquivalent, "")
        // Onboarding 7.7: Check Setup…, a command with no key — the page only when asked.
        let setup = try XCTUnwrap(help.items.first { $0.identifier?.rawValue == "help.setup" })
        XCTAssertEqual(setup.title, "Check Setup…")
        XCTAssertEqual(setup.action, #selector(TerminalWindowController.showSetup(_:)))
        XCTAssertEqual(setup.keyEquivalent, "")
        let ours = items(of: main).compactMap(\.identifier?.rawValue).filter { $0.contains(".") && !$0.hasSuffix(":") }
        XCTAssertEqual(ours.count, Set(ours).count, "no command id on two items")
    }

    /// Onboarding 7.4: into a folder without `cd` — no key by default (D-10).
    func testFileOpensAFolder() throws {
        let file = try XCTUnwrap(menu("File", in: MainMenu.build()))
        let item = try XCTUnwrap(file.items.first { $0.title == "Open Folder…" })
        XCTAssertEqual(item.identifier?.rawValue, "file.openFolder")
        XCTAssertEqual(item.action, #selector(TerminalWindowController.openFolder(_:)))
        XCTAssertEqual(item.keyEquivalent, "")
    }

    func testViewGroupsEachFeatureInASubmenu() throws {
        let view = try XCTUnwrap(menu("View", in: MainMenu.build()))
        let submenus = view.items.compactMap(\.submenu).map(\.title)
        XCTAssertEqual(submenus, ["Develop", "Git", "Groups", "Panes", "Columns", "Docker", "Kubernetes", "Activity", "Disk", "Terraform", "Notes"])
        let top = Set(view.items.filter { $0.submenu == nil && !$0.isSeparatorItem }.compactMap(\.identifier?.rawValue))
        for id in ["palette.show", "inbox.show", "agents.overview", "sidebar.toggle", "changes.toggle", "browser.toggle", "review.branch", "tabs.peek", "view.presentation"] {
            XCTAssertTrue(top.contains(id), "\(id) stays at View's top level")
        }
        // 35 with the browser's Develop submenu (browser analysis, Stage 7);
        // room for the inspector's beside it; 37 with the Browser Page (Stage 3);
        // 38 with Disk's submenu (docs/design/disk/analysis.md, stage 2).
        XCTAssertLessThan(view.items.count, 39, "View is no longer one long list")
        let groups = try XCTUnwrap(view.items.first { $0.title == "Groups" }?.submenu)
        XCTAssertEqual(groups.items.filter { $0.identifier?.rawValue.hasPrefix("groups.goto") == true }.map(\.tag), Array(1...9))
    }

    /// Go to Table…: a command with no key of its own, beside the browser's.
    func testGoToTableIsACommandWithNoKey() throws {
        let columns = try XCTUnwrap(menu("View", in: MainMenu.build())?.items.first { $0.title == "Columns" }?.submenu)
        let item = try XCTUnwrap(columns.items.first { $0.identifier?.rawValue == "database.goToTable" })
        XCTAssertEqual(item.action, #selector(TerminalWindowController.goToDatabaseTable(_:)))
        XCTAssertEqual(item.keyEquivalent, "")
    }

    /// View ▸ Develop opens with Safari's inspector rows, in Safari's order,
    /// each a command (so a ⌘K row and bindable); no Web Inspector submenu
    /// of its own any more.
    func testDevelopStartsWithTheInspectorsRows() throws {
        let main = MainMenu.build()
        let view = try XCTUnwrap(main.items.first { $0.submenu?.title == "View" }?.submenu)
        XCTAssertNil(view.items.first { $0.title == "Web Inspector" })
        let develop = try XCTUnwrap(view.items.first { $0.title == "Develop" }?.submenu)
        let rows = develop.items.prefix { !$0.isSeparatorItem }
        XCTAssertEqual(
            rows.map(\.title), ["Show Web Inspector", "Show JavaScript Console", "Show Page Source", "Start Element Selection", "Start Timeline Recording"])
        XCTAssertEqual(
            rows.compactMap(\.identifier?.rawValue),
            ["browser.inspector", "browser.console", "browser.pageSource", "browser.selectElement", "browser.timeline"])
        XCTAssertTrue(rows.allSatisfy { $0.keyEquivalent.isEmpty && $0.toolTip?.contains("while the browser has the keyboard") == true })
    }

    /// A key put on a command in a submenu lands on its item, as at the top.
    func testRebindingReachesASubmenusItem() throws {
        let main = MainMenu.build()
        let item = try XCTUnwrap(items(of: main).first { $0.identifier?.rawValue == "splits.zoom" })
        item.keyEquivalent = ""
        Keybindings.shared.apply(to: main)
        let expected = Keybindings.shared.key(for: try XCTUnwrap(KeyCommands.byID["splits.zoom"]))?.menuKey.0 ?? ""
        XCTAssertEqual(item.keyEquivalent, expected)
        XCTAssertFalse(expected.isEmpty, "Zoom Pane has a key")
    }
}
