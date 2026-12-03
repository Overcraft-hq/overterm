#if E2E
import AppKit

/// A question with no choices read, answered from the Inbox in words
/// (AGT-N4, Overcraft-hq/issue-tracker#109): the line typed into the pane
/// that asks, then Return; never into a plain shell's.
extension E2ERunner {
    func inboxReplyChecks(agent: Tab, shell: Tab) async {
        // A screen with no question on it, the agent waiting for input.
        agent.terminal.insertText("clear")
        agent.terminal.pressReturn()
        _ = await eventually(5) { !(agent.terminal.visibleText ?? "").contains("3. No, and tell") }
        agent.activity.seen()
        agent.activity.handle(.notification(title: "Claude", body: "is waiting for your input"), visible: false)
        app.refreshInbox()
        guard let entry = app.inbox.entries.first(where: { $0.id == agent.id }) else { return check("the agent's entry is listed", false) }
        check("a question with no choices takes a reply", InboxModel.repliable(entry), "\(entry.prompt == nil) \(String(describing: entry.askingAgent))")
        check("the agent named is the tab's", entry.askingAgent == .claude, String(describing: entry.askingAgent))

        // A plain shell's bell: no reply — it would run as a command.
        shell.activity.handle(.bell, visible: false)
        app.refreshInbox()
        check("a plain shell waiting takes no reply", app.inbox.entries.first { $0.id == shell.id }.map { !InboxModel.repliable($0) } ?? false)
        check("and nothing is typed there", !app.replyFromInbox("printf 'n4-%s\\n' shell", in: shell.id))
        shell.activity.seen()

        // The reply, typed into the agent's pane with Return.
        check("the reply is typed", app.replyFromInbox("printf 'n4-%s\\n' replied\n", in: agent.id))
        check(
            "into the pane that asks, then Return",
            await eventually(8) { (agent.terminal.visibleText ?? "").contains("n4-replied") },
            String((agent.terminal.visibleText ?? "").suffix(120)).debugDescription)
        check("an empty reply sends nothing", !app.replyFromInbox("  \n ", in: agent.id))
    }
}
#endif
