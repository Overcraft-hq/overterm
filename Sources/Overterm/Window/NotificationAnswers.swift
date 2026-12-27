import Foundation

/// What a waiting agent's notification answers with (AGT-U9's second
/// half, D-12 (b)): the agent's own choices as the notification's buttons
/// where `AgentPrompt` read them, else a reply in words where the Inbox
/// takes one (AGT-N4), and Open. No server: only this Mac's notification.
///
/// Offered only where the Inbox's card would offer the same answer — a
/// pane where an agent was seen, never a Terraform ask, never an MCP
/// write's — and answered through the Inbox's own path, which reads the
/// screen again first (`TerminalWindowController.answer`,
/// `replyFromInbox`). Pure: the notifier makes the categories from it.
package struct NotificationAnswers: Equatable {
    /// One of the notification's buttons.
    package struct Button: Equatable {
        package let identifier: String
        package let title: String
        /// The choice that says no: drawn as macOS draws a destructive one.
        package let destructive: Bool
    }

    /// The question the choices answer, read off the screen; nil for a reply.
    package let prompt: AgentPrompt?
    /// The choices' buttons, in the agent's order, then Open.
    package let buttons: [Button]
    /// A reply in words is offered (no choices read).
    package let reply: Bool
    /// The agent it answers, for the reply's placeholder.
    package let agent: Agent

    /// At most this many of the agent's choices become buttons; a question
    /// with more is answered in the tab.
    package static let maxChoices = 4
    /// A button's title is cut to this many characters.
    package static let titleLimit = 48

    package static let openIdentifier = "overterm.open"
    package static let replyIdentifier = "overterm.reply"
    package static let choicePrefix = "overterm.choice."

    /// The answers a tab's notification offers, or nil for none (its
    /// notification is then Open alone, as it always was):
    /// - `enabled`: Settings ▸ Notifications' switch;
    /// - `agent`: the agent seen in the pane that asks — none, no answer
    ///   (a choice or a reply typed into a plain shell would run);
    /// - `terraformAsking`: a Terraform write is never answered by Overterm;
    /// - `mcpAsked`: an MCP write is answered by its own card;
    /// - `prompt`: the question the Inbox's card reads (`askedChoices`);
    /// - `repliable`: whether the Inbox's card takes a reply in words.
    package static func make(
        enabled: Bool, waiting: Bool, agent: Agent?, terraformAsking: Bool, mcpAsked: Bool, prompt: AgentPrompt?, repliable: Bool
    ) -> NotificationAnswers? {
        guard enabled, waiting, let agent, !terraformAsking, !mcpAsked else { return nil }
        let open = Button(identifier: openIdentifier, title: "Open", destructive: false)
        if let prompt {
            guard !prompt.choices.isEmpty, prompt.choices.count <= maxChoices else { return nil }
            let deny = prompt.deny
            let choices = prompt.choices.map { choice in
                Button(identifier: choicePrefix + choice.key, title: title(choice), destructive: choice == deny)
            }
            return NotificationAnswers(prompt: prompt, buttons: choices + [open], reply: false, agent: agent)
        }
        guard repliable else { return nil }
        return NotificationAnswers(prompt: nil, buttons: [open], reply: true, agent: agent)
    }

    /// "1. Yes", cut to `titleLimit`.
    package static func title(_ choice: AgentPrompt.Choice) -> String {
        let label = choice.shown.trimmingCharacters(in: .whitespaces)
        let whole = "\(choice.key). \(label)"
        return whole.count <= titleLimit ? whole : String(whole.prefix(titleLimit - 1)) + "…"
    }

    /// The reply field's placeholder.
    package var replyPlaceholder: String { "Reply to \(agent.name)" }

    /// The notification's category: the same buttons, the same category,
    /// so the few a session asks are registered once each.
    package var categoryIdentifier: String {
        let parts = buttons.map { "\($0.identifier)=\($0.title)\($0.destructive ? "!" : "")" } + [reply ? "reply" : ""]
        return "overterm.answers." + Self.digest(parts.joined(separator: "\u{1F}"))
    }

    /// What the notification says under its title: the first lines of what
    /// is asked about (the command, the edit) — already scrubbed by the
    /// caller —, how many more there are, and the question, at most `limit`
    /// characters; else `note`.
    package static func body(question: String?, preview: [String], beginsAbove: Bool = false, note: String, limit: Int = 300) -> String {
        guard let question, !question.isEmpty else { return note }
        let lines = preview.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let shown = lines.count > 4 ? 3 : lines.count
        let rest = AgentPrompt.rest(more: lines.count - shown, beginsAbove: beginsAbove)
        let end = ([rest].compactMap { $0 } + [question]).joined(separator: "\n")
        guard end.count < limit else { return end.count == limit ? end : String(end.prefix(limit - 1)) + "…" }
        let start = lines.prefix(shown).joined(separator: "\n")
        // What doesn't fit is cut at the lines' end, and says that it is.
        let room = limit - end.count - 1
        return start.isEmpty || room < 2 ? end : (start.count <= room ? start : String(start.prefix(room - 1)) + "…") + "\n" + end
    }

    /// What a press on the notification asks for.
    package enum Response: Equatable, Sendable {
        /// The notification itself, or Open: its tab.
        case open
        /// One of the agent's choices, by the key it types.
        case choice(String)
        /// A reply in words.
        case reply(String)
        /// Closed, or a button this version doesn't know: nothing.
        case none
    }

    /// The response from the action's identifier and, for a reply, the
    /// text typed. `defaultIdentifier`/`dismissIdentifier`: the system's
    /// (passed in so this stays free of UserNotifications).
    package static func response(action: String, text: String?, defaultIdentifier: String, dismissIdentifier: String) -> Response {
        switch action {
        case defaultIdentifier, openIdentifier: return .open
        case dismissIdentifier: return .none
        case replyIdentifier: return .reply(text ?? "")
        case _ where action.hasPrefix(choicePrefix):
            let key = String(action.dropFirst(choicePrefix.count))
            return key.isEmpty ? .none : .choice(key)
        default: return .none
        }
    }

    /// A short stable digest (FNV-1a), for the category's identifier.
    private static func digest(_ text: String) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x100_0000_01b3
        }
        return String(hash, radix: 16)
    }
}
