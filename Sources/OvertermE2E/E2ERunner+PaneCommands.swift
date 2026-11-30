#if E2E
import AppKit

/// A pane's commands as a list (TERM-N1), in the `blocks` scenario: the
/// three it ran, newest first, the failure alone when filtered; an older
/// command's own output (not the last one's) copied; Jump scrolls to a
/// command whose output scrolled; Rerun types an older one without running
/// it; the sheet drawn on the window, closed by Esc's button.
extension E2ERunner {
    func paneCommandsChecks(_ pane: TerminalView, ok: CommandBlock, big: CommandBlock, bad: CommandBlock) async {
        var listed: [CommandBlock]?
        app.paneCommandsRecorder = { listed = $0 }
        app.showCommands(of: pane)
        app.paneCommandsRecorder = nil
        let rows = PaneCommandList.rows(listed ?? [])
        check("the list has the pane's three commands, newest first", rows.map(\.id) == [bad.id, big.id, ok.id], rows.map(\.command).joined(separator: " | "))
        check("failures only: the one that failed", PaneCommandList.rows(listed ?? [], failuresOnly: true).map(\.id) == [bad.id])

        // An older command's own output, not the last one's.
        app.perform(.copyOutput, on: ok, in: pane)
        let copied = NSPasteboard.general.string(forType: .string) ?? ""
        check("Copy Output of the first command: its own lines", copied.contains("line 1") && copied.contains("line 5") && !copied.contains("filler"), String(copied.prefix(80)).debugDescription)
        app.perform(.copyOutput, on: big, in: pane)
        let middle = NSPasteboard.general.string(forType: .string) ?? ""
        check("the second's: its own, none of the failure's", middle.contains("filler 120") && !middle.contains("broke"), String(middle.suffix(80)).debugDescription)

        // Jump: the viewport to the scrolled command's rows.
        let ledger = app.blocks(of: pane)
        let before = ledger.ledger.offset
        app.perform(.jump, on: big, in: pane)
        check(
            "Jump scrolls to it",
            await eventually(5) {
                pane.drawNow()
                return ledger.ledger.offset != before && ledger.ledger.offset <= big.startRow + 1
            }, "offset \(before) → \(ledger.ledger.offset), its rows \(big.startRow)…\(big.endRow)")
        pane.perform(binding: "scroll_to_bottom")

        // Rerun of an older one: typed, not run.
        let count = ledger.ledger.blocks.count
        app.perform(.rerun, on: ok, in: pane)
        check(
            "Rerun types an older command back",
            await eventually(5) { (pane.visibleText ?? "").components(separatedBy: "\n").last { !$0.trimmingCharacters(in: .whitespaces).isEmpty }?.contains("echo line") == true })
        check("and doesn't run it", ledger.ledger.blocks.count == count)
        pane.pressControlC()

        // The sheet itself.
        app.showCommands(of: pane)
        check("the list's sheet is on the window", await eventually(5) { self.app.window?.attachedSheet != nil })
        if let sheet = app.window?.attachedSheet { app.window?.endSheet(sheet) }
        check("and closes", await eventually(5) { self.app.window?.attachedSheet == nil })
    }
}
#endif
