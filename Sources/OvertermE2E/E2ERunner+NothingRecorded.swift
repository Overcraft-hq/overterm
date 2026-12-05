#if E2E
import AppKit

extension E2ERunner {
    /// TERM-G8: a shell inside a command — `sh` here, `ssh host` for real —
    /// records nothing of what runs in it. A block command there says why,
    /// in full once a pane, rather than doing nothing.
    package func nothingRecordedChecks() async {
        app.newTab(in: scratch)
        guard let pane = app.store.selected?.terminal else { return check("a tab for a shell without integration", false) }
        check("its shell is up", await eventually(15) { pane.shellReported })
        let blocks = app.blocks(of: pane)
        pane.insertText("sh")
        pane.pressReturn()
        check("sh runs as the pane's command", await eventually(5) { blocks.ledger.running?.command == "sh" }, blocks.ledger.running?.command ?? "none")
        await pause(0.5)
        pane.insertText("echo inside-sh")
        pane.pressReturn()
        check("what sh runs is shown", await eventually(5) { (pane.visibleText ?? "").contains("inside-sh") })
        check("and not recorded", blocks.ledger.lastFinished == nil, blocks.ledger.blocks.map(\.command).joined(separator: ", "))

        app.copyOutput(of: pane)
        check(
            "⇧⌘C says sh is still running and why nothing in it is recorded",
            blocks.notice?.text == "Nothing finished here yet: sh is still running. What runs inside it isn't recorded without shell integration",
            blocks.notice?.text ?? "nothing said")
        app.rerun(in: pane)
        check(
            "⌘R then says it briefly", blocks.notice?.text == "Nothing finished here yet: sh is still running", blocks.notice?.text ?? "nothing said")
        pane.insertText("exit")
        pane.pressReturn()
        _ = await eventually(5) { blocks.ledger.running == nil }
    }
}
#endif
