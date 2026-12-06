#if E2E
import AppKit
import Foundation

/// NOTE-N4: Quick Note — a one-line field that puts the line at the end of
/// today's note or the tab's branch note, under the time and the checkout,
/// the keyboard given back to the terminal.
extension E2ERunner {
    func quickNoteChecks(daily: URL) async {
        let command = KeyCommands.all.first { $0.id == "notes.quickNote" }
        check("Quick Note is a command with no key of its own", command != nil && command?.defaultKey == nil)
        func items(_ menu: NSMenu?) -> [NSMenuItem] { (menu?.items ?? []).flatMap { [$0] + items($0.submenu) } }
        let item = items(NSApp.mainMenu).first { $0.action == #selector(TerminalWindowController.showQuickNote(_:)) }
        check("…in View ▸ Notes, and so in ⌘K", item?.title == "Quick Note…" && item.flatMap { PaletteCommands.key(of: $0) } == nil)

        app.showQuickNote(nil)
        guard let field = app.quickNotePopover?.contentViewController as? QuickNoteViewController else {
            return check("Quick Note opens its field", false)
        }
        _ = field.view
        check("Quick Note opens its field over the pane", app.quickNotePopover != nil)
        let hasCheckout = app.store.selected?.checkoutSource != nil
        check(
            "…Today chosen, Branch Note offered only for a checkout",
            field.target == .today && field.targets.isEnabled(forSegment: 1) == hasCheckout)
        field.field.stringValue = "call the payments team"
        field.taskBox.state = .on
        field.submit()
        check("Return closes it", app.quickNotePopover == nil)
        let written = await eventually(5) {
            let text = self.noteText(daily)
            return text.contains("- [ ] call the payments team")
        }
        let text = noteText(daily)
        check("the line goes to today's note as a task", written, text)
        let lines = text.components(separatedBy: "\n")
        let index = lines.firstIndex { $0 == "- [ ] call the payments team" } ?? 0
        check("…under the time", index > 0 && lines[index - 1].hasPrefix("#### "), text)
        check("the choice is offered again next time", app.quickNoteChoice.target == .today && app.quickNoteChoice.task)
        app.quickNoteChoice = (.today, false)

        // An empty line writes nothing.
        let before = noteText(daily)
        let none = await app.submitQuickNote("   ", target: .today, task: false, from: app.store.selected)
        check("an empty line writes nothing", none == nil && noteText(daily) == before)
    }

    func quickNoteBranchChecks(tab: Tab, note: URL, worktree: Worktree) async {
        let url = await app.submitQuickNote("retry once more", target: .branch, task: false, from: tab)
        check(
            "Quick Note's Branch Note goes to the tab's branch note",
            url?.standardizedFileURL.resolvingSymlinksInPath() == note.standardizedFileURL.resolvingSymlinksInPath(), url?.path ?? "none")
        let text = noteText(note)
        check("…as a line under the time", text.contains("\n- retry once more\n") && text.contains("\n#### "), text)
        let today = await app.submitQuickNote("seen in the worktree", target: .today, task: false, from: tab)
        let daily = today.map(noteText) ?? ""
        check(
            "today's line names the tab's checkout",
            daily.contains("/\(worktree.path.lastPathComponent) (\(worktree.branch ?? ""))\n- seen in the worktree"), daily)
    }

    /// A note as the app has it: its open buffer's text, else the file's.
    private func noteText(_ url: URL) -> String {
        if let (_, buffer) = app.openNoteBuffers(url).first { return buffer.storage.string }
        return (try? String(contentsOf: url, encoding: .utf8)) ?? ""
    }
}
#endif
