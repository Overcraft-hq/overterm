#if E2E
import AppKit
import Carbon.HIToolbox

extension E2ERunner {
    /// TERM-N3: a pane locked by hand takes nothing typed — keys, text
    /// Overterm types for something else, a broadcast — says so in its
    /// header, and takes it all again once unlocked.
    package func paneInputLockChecks() async {
        app.newTab(in: scratch)
        guard let tab = app.store.selected, let window = app.window, let content = window.contentView else {
            return check("a tab to lock", false)
        }
        let pane = tab.terminal
        check("its shell is up", await eventually { pane.shellReported })
        let blocks = app.blocks(of: pane)
        // The header's lock is read and pressed through the accessibility tree.
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }

        check("the pane's menu offers Lock Pane Input", app.paneMenuState(for: pane)?.isLocked == false)
        app.perform(.lockInput, on: pane)
        check("Lock Pane Input locks it", pane.inputLocked && app.paneMenuState(for: pane)?.isLocked == true)
        check("its header says so", await eventually(5) { Self.accessibilityPress("pane.inputLocked", in: content, press: false) })
        check("its header's lock button", Self.accessibilityPress("pane.lockInput", in: content, press: false))
        check("a broadcast leaves it out", TerminalWindowController.broadcastHold(tab) == .locked)

        // Overterm typing for something else (a snippet, Rerun, Ask Agent).
        let typed = out("locked-typed")
        check("text typed for it is refused", !pane.insertText("echo typed > \(typed.path)"))
        pane.pressReturn()
        check("and said", blocks.notice?.text == PaneInputLock.refusal(.typed), "\(String(describing: blocks.notice))")

        // Keys pressed in it.
        window.makeFirstResponder(pane)
        let keyed = out("locked-keyed")
        for character in "echo k > \(keyed.path)" { key(0, String(character)) }
        key(kVK_Return, "\r")
        check("keys pressed in it are refused", blocks.notice?.text == PaneInputLock.refusal(.key), "\(String(describing: blocks.notice))")
        await pause(1)
        check(
            "nothing reached the shell",
            !FileManager.default.fileExists(atPath: typed.path) && !FileManager.default.fileExists(atPath: keyed.path))

        // A click on the header's lock unlocks it.
        check("the header's lock unlocks", Self.accessibilityPress("pane.inputLocked", in: content, press: true))
        check("unlocked", await eventually(5) { !pane.inputLocked } && TerminalWindowController.broadcastHold(tab) == nil)
        await runAndExpect("echo open > \(out("unlocked").path)", file: out("unlocked"), content: "open", "it takes typing again")
        app.closeTabsWithoutAsking([tab])
    }
}
#endif
