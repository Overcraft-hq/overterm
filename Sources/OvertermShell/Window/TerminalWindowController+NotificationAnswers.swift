import AppKit

/// AGT-U9's second half, D-12 (b): a waiting agent answered from its
/// macOS notification — its own choices as buttons, a reply in words, Open
/// — without bringing Overterm forward. Only on this Mac; no server.
///
/// Nothing new decides what may be typed: the buttons are the Inbox's
/// card's (`refreshInbox`, `InboxModel.repliable`), and a press goes
/// through the Inbox's own path — `answer` (Terraform read again, the
/// screen read again, the same question and choice) and `replyFromInbox`
/// (control characters dropped, a pane where an agent was seen). An
/// answer that no longer stands is not typed: the tab opens instead.
extension TerminalWindowController {
    /// What `tab`'s notification answers with now, or nil: as the Inbox's
    /// card for it reads — its choices, or a reply where it takes one —
    /// only with an agent seen in the pane that asks, never at a
    /// Terraform ask or an MCP write's.
    package func notificationAnswers(for tab: Tab) -> NotificationAnswers? {
        guard Settings.shared.notificationAnswers, tab.activity.mark == .waiting else { return nil }
        refreshInbox()
        guard let entry = inbox.entries.first(where: { $0.id == tab.id }) else { return nil }
        return NotificationAnswers.make(
            enabled: true, waiting: entry.mark == .waiting, agent: entry.askingAgent,
            terraformAsking: entry.terraform != nil || terraformAsking(tab), mcpAsked: entry.approval != nil, prompt: entry.prompt,
            repliable: InboxModel.repliable(entry))
    }

    /// The notification's words for `answers`: the question and the lines
    /// above it, scrubbed as ⌘L's selection is and its token shapes masked
    /// (`paneTextLeaving`) — they
    /// show on the lock screen and stay in Notification Center.
    package func notificationBody(for tab: Tab, _ answers: NotificationAnswers) -> String {
        let note = tab.activity.note ?? "\(answers.agent.name) is waiting for you"
        guard let prompt = answers.prompt else { return note }
        let pane = tab.askingTerminal
        let scrub = { (text: String) in self.paneTextLeaving(text, of: pane, in: tab) }
        let preview = prompt.shownPreview.isEmpty ? [] : scrub(prompt.shownPreview.joined(separator: "\n")).components(separatedBy: "\n")
        return NotificationAnswers.body(question: scrub(prompt.shownQuestion), preview: preview, beginsAbove: prompt.beginsAbove, note: note)
    }

    /// A press on a tab's notification: Open (or the notification itself)
    /// brings the tab up; a choice or a reply is typed when it still
    /// stands, else the tab is brought up so the person sees why not.
    /// Handled by the window holding the tab, whichever window is asked.
    package func handleNotification(_ response: NotificationAnswers.Response, tabID: UUID) {
        let holder = holder(of: tabID)
        guard holder === self else { return holder.handleNotification(response, tabID: tabID) }
        switch response {
        case .none: return
        case .open: reveal(tabID: tabID)
        case .choice, .reply:
            if !answerFromNotification(response, tab: tabID, asked: AttentionNotifier.asked[tabID]) { reveal(tabID: tabID) }
        }
    }

    /// A choice or a reply from the notification, typed through the
    /// Inbox's path. `asked`: the question the notification's buttons were
    /// made for. Returns whether anything was typed.
    @discardableResult
    package func answerFromNotification(_ response: NotificationAnswers.Response, tab id: UUID, asked: AgentPrompt?) -> Bool {
        guard Settings.shared.notificationAnswers, let tab = store.tabs.first(where: { $0.id == id }),
            InboxModel.askingAgent(of: tab) != nil, !terraformAsking(tab)
        else { return false }
        let typed: Bool
        switch response {
        case .choice(let key):
            guard let asked, let choice = asked.choices.first(where: { $0.key == key }) else { return false }
            typed = answer(choice, in: id, asked: asked)
        case .reply(let text):
            typed = replyFromInbox(text, in: id)
        case .open, .none:
            return false
        }
        // A question answers once: a second press finds nothing kept.
        if typed { AttentionNotifier.asked[id] = nil }
        return typed
    }
}
