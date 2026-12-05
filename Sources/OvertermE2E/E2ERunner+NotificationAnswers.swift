#if E2E
import AppKit

/// A waiting agent answered from its notification (AGT-U9's second half,
/// D-12 (b); Overcraft-hq/issue-tracker#64, #72): the agent's own choices
/// as buttons, a reply where the Inbox takes one, typed through the Inbox's
/// path — never into a plain shell, never once the question has changed.
/// No notification is posted: the model's methods are what a press calls.
extension E2ERunner {
    func notificationAnswerChecks(agent: Tab, shell: Tab, promptFile: URL) async {
        // The question on the agent's screen again, the tab waiting.
        agent.terminal.insertText("clear; cat \(promptFile.path)")
        agent.terminal.pressReturn()
        _ = await eventually(10) { (agent.terminal.visibleText ?? "").contains("3. No, and tell") }
        agent.activity.seen()
        agent.activity.handle(.notification(title: "Claude", body: "needs your permission"), visible: false)
        guard let answers = app.notificationAnswers(for: agent), let asked = answers.prompt else {
            return check("the notification offers the agent's choices", false)
        }
        check(
            "the notification offers the agent's choices, then Open",
            answers.buttons.count == 4 && answers.buttons.map(\.title).prefix(2) == ["1. Yes", "2. Yes, and don't ask again this session"]
                && answers.buttons[2].title.hasPrefix("3. No, and tell Claude") && answers.buttons[3].title == "Open"
                && answers.buttons.map(\.destructive) == [false, false, true, false],
            answers.buttons.map(\.title).joined(separator: " | "))
        check("no reply field beside choices", !answers.reply)
        let body = app.notificationBody(for: agent, answers)
        check("it says the question and what it is about", body.contains("Do you want to make this edit?") && body.contains("verifySignature"), body)

        // A plain shell's bell: nothing to answer from its notification.
        shell.activity.handle(.bell, visible: false)
        check("a plain shell's notification answers nothing", app.notificationAnswers(for: shell) == nil)
        check("and a press types nothing there", !app.answerFromNotification(.choice("1"), tab: shell.id, asked: asked))
        shell.activity.seen()

        // A press for a question no longer asked types nothing.
        guard
            let other = AgentPrompt.question(
                in: ((try? String(contentsOf: promptFile, encoding: .utf8)) ?? "").replacingOccurrences(of: "make this edit", with: "delete this file"))
        else { return check("another question is read", false) }
        check("a press for another question types nothing", !app.answerFromNotification(.choice("1"), tab: agent.id, asked: other))
        check("a choice the question doesn't offer types nothing", !app.answerFromNotification(.choice("7"), tab: agent.id, asked: asked))

        // The button: typed into the agent's pane, as the Inbox's is.
        check("a button answers the agent", app.answerFromNotification(.choice("1"), tab: agent.id, asked: asked))
        check(
            "typed into the pane that asks",
            await eventually(8) {
                let text = agent.terminal.visibleText ?? ""
                return text.contains("command not found: 1") || text.contains("no such entry in dir stack")
            },
            String((agent.terminal.visibleText ?? "").suffix(60)).debugDescription)

        // No question read: a reply in words, where the Inbox takes one.
        agent.terminal.insertText("clear")
        agent.terminal.pressReturn()
        _ = await eventually(5) { !(agent.terminal.visibleText ?? "").contains("3. No, and tell") }
        agent.activity.seen()
        agent.activity.handle(.notification(title: "Claude", body: "is waiting for your input"), visible: false)
        let reply = app.notificationAnswers(for: agent)
        check("no choices read: a reply field and Open", reply?.reply == true && reply?.buttons.map(\.title) == ["Open"], String(describing: reply))
        check("the reply is typed", app.answerFromNotification(.reply("printf 'u9-%s\\n' replied"), tab: agent.id, asked: nil))
        check(
            "into the agent's pane, then Return",
            await eventually(8) { (agent.terminal.visibleText ?? "").contains("u9-replied") },
            String((agent.terminal.visibleText ?? "").suffix(120)).debugDescription)

        // The setting off: nothing offered, nothing typed.
        agent.activity.seen()
        agent.activity.handle(.notification(title: "Claude", body: "is waiting for your input"), visible: false)
        Settings.shared.set("notifications.answers", .bool(false))
        check("the setting off: Open alone", app.notificationAnswers(for: agent) == nil)
        check("and a press types nothing", !app.answerFromNotification(.reply("printf 'u9-%s\\n' off"), tab: agent.id, asked: nil))
        Settings.shared.set("notifications.answers", .bool(true))
        agent.activity.seen()
    }
}
#endif
