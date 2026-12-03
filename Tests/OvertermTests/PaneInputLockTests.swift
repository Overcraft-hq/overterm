import XCTest

@testable import Overterm
@testable import OvertermShell

/// TERM-N3: a pane locked by hand against typing into it by accident.
@MainActor
final class PaneInputLockTests: XCTestCase {
    private let bound: [(id: String, key: KeyCombo?)] = [
        ("edit.copy", KeyCombo("cmd+c")), ("edit.paste", KeyCombo("cmd+v")), ("terminal.clear", KeyCombo("shift+cmd+k")),
        ("splits.zoom", KeyCombo("shift+cmd+enter")), ("terminal.fontBigger", nil),
    ]

    func testOnlyCommandsThatWriteNothingPassALockedPane() {
        XCTAssertTrue(PaneInputLock.passes(KeyCombo("cmd+c"), bound: bound))
        XCTAssertTrue(PaneInputLock.passes(KeyCombo("shift+cmd+enter"), bound: bound))
        XCTAssertFalse(PaneInputLock.passes(KeyCombo("cmd+v"), bound: bound), "the paste writes into it")
        XCTAssertFalse(PaneInputLock.passes(KeyCombo("shift+cmd+k"), bound: bound), "Clear the Screen types a form feed")
        // Ghostty's own ⌘← sends ⌃A to the shell: no command of ours, refused.
        XCTAssertFalse(PaneInputLock.passes(KeyCombo("cmd+left"), bound: bound))
        XCTAssertFalse(PaneInputLock.passes(nil, bound: bound))
    }

    func testTheRefusalSaysWhatAndHowToUnlock() {
        XCTAssertEqual(PaneInputLock.refusal(.paste), "Locked: Nothing pasted. Unlock the pane to type here")
        for attempt in [PaneInputLock.Attempt.key, .paste, .drop, .typed] {
            XCTAssertTrue(PaneInputLock.refusal(attempt).hasSuffix("Unlock the pane to type here"))
        }
    }

    func testALockedPaneTypesNothingAndSaysSo() {
        let pane = TerminalView()
        var said: [PaneInputLock.Attempt] = []
        pane.onLockedInput = { said.append($0) }
        XCTAssertFalse(pane.refusesInput(.typed), "unlocked: nothing refused")
        pane.inputLocked = true
        XCTAssertTrue(pane.refusesInput(.paste))
        XCTAssertFalse(pane.insertText("rm -rf build"))
        XCTAssertEqual(said, [.paste, .typed])
    }

    func testABroadcastLeavesALockedPaneOut() {
        let pane = TerminalView()
        let tab = Tab(terminal: pane)
        XCTAssertNil(TerminalWindowController.broadcastHold(tab))
        pane.inputLocked = true
        XCTAssertEqual(TerminalWindowController.broadcastHold(tab), .locked)
        XCTAssertEqual(BroadcastModel.Held.locked.said, "input locked")
    }

    func testTheLockIsAPanesCommandWithNoKey() {
        let command = KeyCommands.all.first { $0.id == "splits.lockInput" }
        XCTAssertEqual(command?.group, "Panes")
        XCTAssertNil(command?.defaultKey, "opt-in: nothing locks a pane by a stray key")
    }
}
