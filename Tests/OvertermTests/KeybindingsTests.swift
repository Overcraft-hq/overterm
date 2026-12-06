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

/// The keys the menu owns and Ghostty does not.
///
/// Ghostty consumes its own bindings in `performKeyEquivalent`, before the
/// menu ever sees the key — so a menu command on a key Ghostty binds does
/// nothing at all, silently. The only thing that stops that is an unbind
/// line in the config Overterm writes.
@MainActor
final class KeybindingsTests: XCTestCase {
    /// ⌘K is Ghostty's `clear_screen` on macOS. The palette takes it, so
    /// clearing moves to ⇧⌘K, and the menu's own key is unbound in
    /// Ghostty whatever happens (`ghosttyLines`).
    func testClearMovesOffTheKeyThePaletteTakes() {
        let clear = KeyCommands.byID["terminal.clear"]
        XCTAssertEqual(clear?.defaultKey, "shift+cmd+k")
        XCTAssertEqual(KeyCommands.byID["palette.show"]?.defaultKey, "cmd+k")
    }

    /// A menu command's key must not also be a Ghostty action's, or
    /// whichever Ghostty binds wins and the menu item is dead.
    func testNoMenuCommandSharesAKeyWithATerminalCommand() {
        // The editor's keys are their own scope: they act only while it has
        // the keyboard, before the menu (CodeTextView.performKeyEquivalent).
        var byKey: [String: String] = [:]
        for command in KeyCommands.all {
            guard let key = command.defaultKey else { continue }
            let scoped = (command.editor ? "editor " : "") + (command.browser ? "browser " : "") + key
            if let other = byKey[scoped] {
                XCTFail("\(command.id) and \(other) are both on \(key)")
            }
            byKey[scoped] = command.id
        }
    }

    /// Activity's commands (docs/design/activity/analysis.md, 6.3): Free a
    /// Port… has no key by default, but can be bound — a menu command.
    func testActivitysCommands() {
        XCTAssertEqual(KeyCommands.byID["activity.page"]?.defaultKey, "alt+cmd+a")
        XCTAssertEqual(KeyCommands.byID["activity.switch"]?.defaultKey, "ctrl+cmd+a")
        let free = KeyCommands.byID["activity.freePort"]
        XCTAssertEqual(free?.title, "Free a Port…")
        XCTAssertNil(free?.defaultKey)
        XCTAssertEqual(free?.group, "Panels")
    }

    /// Onboarding's commands: menu commands that can be bound, with no key
    /// by default (D-10 for Open Folder…).
    func testOnboardingsCommandsHaveNoDefaultKey() {
        for id in ["file.openFolder", "help.shortcuts", "help.whatsNew", "help.gettingStarted", "help.resetTips", "help.setup"] {
            let command = KeyCommands.byID[id]
            XCTAssertNotNil(command, id)
            XCTAssertNil(command?.defaultKey, id)
            XCTAssertEqual(command?.menu, true, id)
        }
        XCTAssertEqual(KeyCommands.byID["file.openFolder"]?.title, "Open Folder…")
        XCTAssertEqual(KeyCommands.byID["help.shortcuts"]?.title, "Keyboard Shortcuts")
        XCTAssertEqual(KeyCommands.byID["help.whatsNew"]?.title, "What's New")
        XCTAssertEqual(KeyCommands.byID["help.gettingStarted"]?.title, "Getting Started")
        XCTAssertEqual(KeyCommands.byID["help.resetTips"]?.title, "Reset Tips")
        XCTAssertEqual(KeyCommands.byID["help.setup"]?.title, "Check Setup")
    }

    /// GIT-U2: Overgit's everyday commands, each on ⌃⌥⌘ and a letter that
    /// no other command takes (D-21) — Check Out has no key.
    func testGitsCommands() {
        let keys = [
            "git.fetch": "ctrl+alt+cmd+f", "git.pull": "ctrl+alt+cmd+p", "git.pullRebase": "shift+ctrl+alt+cmd+p", "git.push": "ctrl+alt+cmd+u",
            "git.commit": "ctrl+alt+cmd+c", "git.stash": "ctrl+alt+cmd+s", "git.newBranch": "ctrl+alt+cmd+b",
        ]
        for (id, key) in keys {
            XCTAssertEqual(KeyCommands.byID[id]?.defaultKey, key, id)
            XCTAssertEqual(KeyCommands.byID[id]?.group, "Git", id)
            let combo = KeyCombo(key)
            let others = KeyCommands.all.filter { $0.id != id && $0.defaultKey.flatMap(KeyCombo.init) == combo }
            XCTAssertEqual(others.map(\.id), [], "\(id)'s key is taken")
        }
        XCTAssertNil(KeyCommands.byID["git.checkOut"]?.defaultKey)
    }

    /// Every id is unique — `byID` is a dictionary, so a duplicate would
    /// silently lose one of them.
    func testEveryCommandHasItsOwnID() {
        XCTAssertEqual(KeyCommands.all.count, Set(KeyCommands.all.map(\.id)).count)
    }

    /// Each command is in a group the Settings page knows how to show.
    func testEveryCommandIsInAListedGroup() {
        for command in KeyCommands.all {
            XCTAssertTrue(KeyCommands.groups.contains(command.group), "\(command.id) is in \(command.group)")
        }
    }

    /// ⌘F is the editor's find and the terminal's search at once, which
    /// is deliberate — so it must not be unbound for the menu's sake.
    func testTheTerminalKeepsTheKeysItSharesWithTheMenu() {
        let find = KeyCommands.byID["edit.find"]
        let search = KeyCommands.byID["search.terminal"]
        XCTAssertEqual(find?.defaultKey, "cmd+f")
        XCTAssertTrue(find?.menu == true)
        XCTAssertNil(search?.defaultKey, "the terminal's search takes Ghostty's own key")
        XCTAssertEqual(search?.ghostty, "start_search")
        XCTAssertFalse(search?.menu == true)
    }

    /// EDIT-U4: Search Terminal & Files has a key of its own that works
    /// from any focus — the editor's ⌘F is its find bar. ⇧⌘F stays
    /// Ghostty's end_search (D-21: a new default takes a free key, none
    /// moves), so it is ⌥⌘F, which no other command and no Ghostty
    /// v1.4.0 macOS default holds.
    @MainActor
    func testSearchTerminalAndFilesHasAFreeKeyOfItsOwn() throws {
        let command = try XCTUnwrap(KeyCommands.byID["search.files"])
        XCTAssertEqual(command.defaultKey, "alt+cmd+f")
        XCTAssertTrue(command.menu, "a menu item's key works from any focus")
        XCTAssertFalse(command.editor)
        XCTAssertNil(command.ghostty)
        let combo = KeyCombo("alt+cmd+f")
        let others = KeyCommands.all.filter { $0.id != command.id && $0.defaultKey.flatMap(KeyCombo.init) == combo }
        XCTAssertEqual(others.map(\.id), [], "⌥⌘F is taken")
        XCTAssertEqual(Keybindings.performableDefaults["end_search"], "shift+cmd+f", "⇧⌘F is Ghostty's, not moved")
        XCTAssertFalse(Keybindings.performableDefaults.values.contains { KeyCombo($0) == combo })
        // Ghostty is told to let go of it, so the terminal passes it to the menu.
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        XCTAssertTrue(keys.ghosttyLines.contains("keybind = alt+super+f=unbind"), "\(keys.ghosttyLines)")
        XCTAssertEqual(keys.key(for: KeyCommands.byID["search.terminal"]!)?.text, "cmd+f", "⌘F stays the terminal's")
    }

    /// Ghostty doesn't report the key of a "performable" binding (⌘F,
    /// start_search): ⌘F must still stay the terminal's, not be unbound for
    /// the editor's Find….
    @MainActor
    func testTheTerminalKeepsCmdFWhenGhosttyDoesntReportIt() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        XCTAssertFalse(keys.ghosttyLines.contains("keybind = super+f=unbind"), "\(keys.ghosttyLines)")
        XCTAssertEqual(keys.key(for: KeyCommands.byID["search.terminal"]!)?.text, "cmd+f")
    }

    /// A key reassigned from a command later in the list (⌘↑, Previous
    /// Prompt's, to Clear the Screen) is bound after Ghostty lets go of it:
    /// Ghostty applies its lines in order, so an unbind after the bind left
    /// the key doing nothing.
    func testAReassignedTerminalKeyIsBoundAfterItsUnbind() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appendingPathComponent("keybindings.json")
        try "[\n]\n".write(to: file, atomically: true, encoding: .utf8)
        let keys = Keybindings(
            url: file,
            ghosttyDefault: { action in
                ["jump_to_prompt:-1": KeyCombo("cmd+up"), "clear_screen": KeyCombo("cmd+k")][action] ?? nil
            }, watch: false)
        let clear = try XCTUnwrap(KeyCommands.byID["terminal.clear"])
        let previous = try XCTUnwrap(KeyCommands.byID["terminal.promptPrevious"])
        let up = try XCTUnwrap(KeyCombo("cmd+up"))
        keys.reassign(clear, to: up, from: [previous])
        let lines = keys.ghosttyLines
        let bind = try XCTUnwrap(lines.lastIndex(of: "keybind = \(up.ghostty)=clear_screen"), "\(lines)")
        let unbind = try XCTUnwrap(lines.lastIndex(of: "keybind = \(up.ghostty)=unbind"), "\(lines)")
        XCTAssertLessThan(unbind, bind, "\(lines)")
    }

    /// Every key parses — one that does not would silently never bind.
    func testEveryDefaultKeyParses() {
        for command in KeyCommands.all {
            guard let key = command.defaultKey else { continue }
            XCTAssertNotNil(KeyCombo(key), "\(command.id): \(key)")
        }
    }
}
