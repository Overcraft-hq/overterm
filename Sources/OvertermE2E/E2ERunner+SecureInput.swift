#if E2E
import AppKit

/// Secure Keyboard Entry (TERM-N7), in the `blocks` scenario: a real
/// password prompt (`read -s`) protects its pane — libghostty's
/// `SECURE_INPUT` — and Overterm ▸ Secure Keyboard Entry protects every
/// pane; the header's lock says so. The run's window is never key, so
/// secure input itself is never held here: what is checked is what it
/// would be held for, and that nothing is held with the keyboard elsewhere.
extension E2ERunner {
    func secureInputChecks(_ pane: TerminalView) async {
        let secure = SecureKeyboardEntry.shared
        // What the header draws its lock on (`PaneHeaderView`): the
        // focused pane, protected. Read from the model: a header's
        // accessibility tree isn't reachable in every run (blocks' "drawn
        // in the header" fails there too, on main).
        func lockShown() -> Bool { app.store.selected?.terminal === pane && secure.protects(pane) }
        defer { Settings.shared.set("terminal.secureKeyboardEntry", nil) }
        await waitForPrompt()
        check("no lock on a pane typing nothing secret", !pane.passwordPrompt && !lockShown())

        pane.insertText("read -s secret")
        pane.pressReturn()
        check("a password prompt protects its pane (libghostty's SECURE_INPUT)", await eventually(8) { pane.passwordPrompt })
        check("the header shows the lock", await eventually(5) { lockShown() })
        // Held only while Overterm is active with the pane's keyboard: a run
        // the app came to the front in holds it, rightly; one behind holds nothing.
        let hasKeyboard = NSApp.isActive && NSApp.keyWindow?.firstResponder === pane
        check(
            "nothing is held with the keyboard outside Overterm's key window", secure.isHeld == hasKeyboard,
            "held \(secure.isHeld), active \(NSApp.isActive), keyboard \(NSApp.keyWindow?.firstResponder === pane)")
        pane.insertText("x")
        pane.pressReturn()
        check("answered, the pane is no longer protected", await eventually(8) { !pane.passwordPrompt })
        check("and the lock goes", await eventually(5) { !lockShown() })

        guard let item = menuItem("Overterm", "Secure Keyboard Entry") ?? NSApp.mainMenu?.items.first?.submenu?.items.first(where: { $0.title == "Secure Keyboard Entry" })
        else { return check("Overterm ▸ Secure Keyboard Entry exists", false) }
        check("it is off by default", item.state == .off && !Settings.shared.secureKeyboardEntry)
        _ = NSApp.sendAction(item.action!, to: item.target, from: item)
        _ = secure.validateMenuItem(item)
        check("choosing it turns the switch on, ticked", Settings.shared.secureKeyboardEntry && item.state == .on)
        check("every focused pane shows the lock", await eventually(5) { lockShown() })
        _ = NSApp.sendAction(item.action!, to: item.target, from: item)
        _ = secure.validateMenuItem(item)
        check("choosing it again turns it off", !Settings.shared.secureKeyboardEntry && item.state == .off)
        check("and the lock goes", await eventually(5) { !lockShown() })
    }
}
#endif
