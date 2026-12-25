#if E2E
import AppKit

extension E2ERunner {
    /// A program that retitles itself while it runs — Claude Code does all
    /// the time ("✳ Working…", "✳ Port") — opens no block of its own: its
    /// titles were taken for commands, each opened a block mid-output, and
    /// its exit framed its own text red. Its exit is its command's.
    package func agentRetitleChecks() async {
        let script = scratch.appendingPathComponent("ot-retitle-\(UUID().uuidString.prefix(6)).sh")
        let body = """
            printf '\\033]2;agent working\\007'
            sleep 0.6
            printf '\\033]2;agent port\\007'
            sleep 0.6
            exit 4

            """
        guard (try? body.write(to: script, atomically: true, encoding: .utf8)) != nil else { return check("a script that retitles itself", false) }
        defer { try? FileManager.default.removeItem(at: script) }
        let opened = Set(app.store.tabs.map(\.id))
        app.newTab(in: scratch)
        defer { app.closeTabsWithoutAsking(app.store.tabs.filter { !opened.contains($0.id) }) }
        guard let tab = app.store.selected, !opened.contains(tab.id) else { return check("a tab for the retitling program", false) }
        let pane = tab.terminal
        check("its shell is up", await eventually(15) { pane.shellReported })
        let blocks = app.blocks(of: pane)
        let before = blocks.ledger.blocks.count
        pane.insertText("sh \(script.path)")
        pane.pressReturn()
        check(
            "the program runs as the pane's command", await eventually(5) { blocks.ledger.running?.command.contains("ot-retitle-") == true },
            blocks.ledger.blocks.map(\.command).joined(separator: " | "))
        let ended = await eventually(10) { blocks.ledger.lastFinished?.command.contains("ot-retitle-") == true }
        let commands = blocks.ledger.blocks.map(\.command)
        check("and ends", ended, commands.joined(separator: " | "))
        check(
            "its own titles open no block", !commands.contains("agent working") && !commands.contains("agent port") && commands.count == before + 1,
            commands.joined(separator: " | "))
        check(
            "its exit is its command's", blocks.ledger.lastFinished?.exit == 4 && blocks.ledger.failures.count == 1,
            blocks.ledger.blocks.map { "\($0.command)=\($0.exit ?? -1)" }.joined(separator: " | "))
    }
}
#endif
