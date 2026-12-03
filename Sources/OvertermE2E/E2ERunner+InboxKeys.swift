#if E2E
import AppKit

/// The Inbox's keys (AGT-U1, AGT-U2) and Clear Finished (AGT-U6),
/// Overcraft-hq/issue-tracker#77: A answers "don't ask again", the header
/// lists every key and the way in, the keyboard goes back to the terminal
/// after the last answer, and every finished entry goes at once.
extension E2ERunner {
    func inboxKeysChecks(agent: Tab, shell: Tab) async {
        guard let column = app.inboxItem?.viewController.view,
            let host = Self.find(NSView.self, in: column, where: { String(describing: type(of: $0)).hasPrefix("InboxHostingView") })
        else { return check("the Inbox is open", false) }
        // The legend as the header draws it, from the keys bound now. (The
        // Inbox's SwiftUI exposes no accessibility tree to read it back here.)
        let legend = InboxModel.keyLegend(focus: KeyHints.key("columns.inbox"), close: KeyHints.key("inbox.show")).joined(separator: " · ")
        check("the header lists every key", legend.contains("A always · ⌫ deny · X dismiss"), legend)
        check("and the key that gives the Inbox the keyboard", legend.contains("\(KeyHints.key("columns.inbox") ?? "?") gives the Inbox the keyboard"), legend)

        // The question again, the tab waiting; the Inbox given the keyboard.
        agent.terminal.insertText("clear; cat \(out("prompt.txt").path)")
        agent.terminal.pressReturn()
        // The screen holds ⌫'s answer until `clear` runs: wait for the question alone.
        _ = await eventually(10) {
            let text = agent.terminal.visibleText ?? ""
            return text.contains("3. No, and tell") && !text.contains("command not found: 3") && !text.contains("dir stack")
        }
        agent.activity.seen()
        agent.activity.handle(.notification(title: "Claude", body: "needs your permission"), visible: false)
        let read = await eventually(5) {
            self.app.refreshInbox()
            self.app.inbox.highlighted = agent.id
            return self.app.inbox.choice(for: .always) != nil
        }
        check(
            "A is the card's don't-ask-again", read && app.inbox.choice(for: .always)?.1.key == "2",
            String((agent.terminal.visibleText ?? "").suffix(200)).debugDescription)
        check("Focus the Inbox gives it the keyboard", app.focusColumn(.inbox) && app.focusedColumn == .inbox)

        guard
            let a = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: app.window?.windowNumber ?? 0, context: nil,
                characters: "a", charactersIgnoringModifiers: "a", isARepeat: false, keyCode: 0)
        else { return check("the Inbox's host takes keys", false) }
        host.keyDown(with: a)
        check(
            "A types the don't-ask-again choice",
            await eventually(8) {
                let text = agent.terminal.visibleText ?? ""
                return text.contains("command not found: 2") || text.contains("no such entry in dir stack")
            }, String((agent.terminal.visibleText ?? "").suffix(80)).debugDescription)
        check("nothing else waits: the keyboard is the terminal's again", app.focusedColumn == .terminal, "\(app.focusedColumn)")

        // Clear Finished: a failed and a finished entry go at once; the waiting one stays.
        shell.activity.handle(.commandFinished(exitCode: 1, seconds: 30), visible: false)
        app.refreshInbox()
        check("a finished entry offers Clear Finished", app.inbox.finished == [shell.id], "\(app.inbox.finished.count)")
        app.clearFinishedInboxEntries()
        check("Clear Finished lets it go", !app.inbox.entries.contains { $0.id == shell.id } && shell.activity.mark == .none)
        check("the waiting one stays", app.inbox.entries.contains { $0.id == agent.id })
    }
}
#endif
