import Foundation

/// Everything waiting on you, in one list.
///
/// A mark on a tab says *that* tab wants you, and the strip's chip says
/// how many — but answering still means going to each one and reading it.
/// The inbox puts the question itself in front of you: what the agent is
/// asking, the diff or command it is asking about, and its own choices as
/// buttons.
///
/// It only ever offers choices it read off that pane's screen
/// (`AgentPrompt`), so a question it does not understand gets "Open tab"
/// and nothing else. Typing a number at an agent that was asking something
/// different is the one mistake this must not make.
@MainActor
package final class InboxModel: ObservableObject {
    package struct Entry: Identifiable, Equatable {
        package let id: Tab.ID
        package let title: String
        package let group: TabGroup?
        package let mark: TabActivity.Mark
        package let note: String?
        /// Nil when nothing readable is on screen — then the entry is a
        /// line with "Open tab", not a card.
        package let prompt: AgentPrompt?
        /// How long it has been waiting.
        package let since: Date?
        /// A cluster's failure marked it (KubeAttention): Ask Why is offered.
        package var asksWhy = false
        /// A pane of it asks for a Terraform write (TerraformPrompt, 3.3):
        /// the card says what and where, and offers no answer — the
        /// person answers in the tab.
        package var terraform: TerraformAsk? = nil
        /// An agent run left processes running (6.9, D-17): Show opens
        /// Activity's Left Behind.
        package var leftBehind = false
        /// A command failed for want of space (disk 6.9): Show in Disk
        /// opens the Disk page with what could go.
        package var disk = false
        /// Its branch's CI failed (GIT-G5): Show Log and Ask an Agent to Fix It,
        /// kept until CI is green again, looked at or not.
        package var ci: CIFailure? = nil
        /// An agent's MCP call asks for a write (D-6, MCPApprovals): the
        /// card shows it whole, with Allow and Don't — the name typed first
        /// where the write asks for it.
        package var approval: MCPApprovals.Request? = nil
        /// Its mark goes on its own once what raised it has — a cluster's,
        /// Terraform's, the screen check's, Left Behind's, CI's, an MCP
        /// write's —, so the list never lets go of it by hand (AGT-U6).
        package var goesOnItsOwn = false
        /// The agent running in the pane that asks, when there is one: a
        /// question with no choices read is answered in words typed there
        /// (AGT-N4) — never into a pane where no agent was seen.
        package var askingAgent: Agent? = nil
        /// What the asking pane's agent's own hooks say it asks to run
        /// (ERA-G2, `AgentHooks`): the tool and what it acts on, masked —
        /// data, not read off the screen. The answers are still the
        /// screen's (`prompt`).
        package var hookTool: AgentHooks.Tool? = nil
        /// The asking pane shows a dialog whose choices weren't read
        /// (`AgentPrompt.showsDialog`): answered in its tab, never in words.
        package var dialog = false

        /// What the card is called: the tab, and what it is asking for.
        package var headline: String {
            if let approval { return "\(title) — \(approval.summary)" }
            if let terraform { return "\(title) \(terraform.summary)" }
            guard let prompt else { return [title, note].compactMap { $0 }.joined(separator: " — ") }
            return "\(title) \(prompt.summary)"
        }

        package static func == (a: Entry, b: Entry) -> Bool {
            a.id == b.id && a.mark == b.mark && a.note == b.note && a.prompt == b.prompt && a.asksWhy == b.asksWhy && a.terraform == b.terraform
                && a.leftBehind == b.leftBehind && a.disk == b.disk && a.ci == b.ci && a.approval == b.approval && a.goesOnItsOwn == b.goesOnItsOwn
                && a.askingAgent == b.askingAgent && a.since == b.since && a.hookTool == b.hookTool && a.dialog == b.dialog
        }
    }

    @Published package private(set) var entries: [Entry] = []
    /// Where J and K are.
    @Published package var highlighted: Tab.ID?

    package var isEmpty: Bool { entries.isEmpty }

    /// "2 waiting · 1 finished" — what the menu bar's tooltip says, in
    /// the words the strip's chip and the Agents overview use (AGT-U5).
    package var summary: String { attention.text }

    /// The entries' marks counted (AGT-U5).
    package var attention: AttentionSummary { AttentionSummary(marks: entries.map(\.mark)) }

    /// Rebuilt from the tabs that want something — and those a Terraform
    /// ask marked, whatever their mark says now. `screen` reads a pane's
    /// visible text — passed in so the model stays testable.
    /// `approval`: the agent's MCP write a tab's panes ask (MCPApprovals).
    package func refresh(
        tabs: [Tab], group: (Tab) -> TabGroup?, screen: (Tab) -> String?, approval: (Tab) -> MCPApprovals.Request? = { _ in nil },
        hook: (Tab) -> AgentHookPane? = { _ in nil }, now: Date = Date()
    ) {
        let asked = Dictionary(uniqueKeysWithValues: tabs.compactMap { tab in approval(tab).map { (tab.id, $0) } })
        let wanting = tabs.filter { $0.activity.needsAttention || $0.terraformAsk != nil || $0.ciFailure != nil || asked[$0.id] != nil }
        let built = Self.ordered(wanting).map { tab in
            // CI's card says CI's words unless another mark is up over it.
            let ciSays = tab.ciFailure != nil && (tab.activity.fromCI || tab.activity.mark == .none)
            // Read once a refresh, and only for a card that asks.
            var text: String?
            let prompt = Self.choices(
                for: tab, asked: asked[tab.id] != nil,
                screen: {
                    text = screen(tab)
                    return text
                })
            return Entry(
                id: tab.id, title: tab.title, group: group(tab), mark: ciSays ? .failed : tab.activity.mark,
                note: ciSays ? tab.ciFailure?.note : tab.activity.note,
                // Only a blocked agent is being asked anything; a finished
                // one has a prompt on screen that is nobody's question. A
                // Terraform write's is never offered as choices (3.3), and
                // only a question with a choice marked is (AGT-G1): an
                // answer ending in a numbered list gets Open Tab alone.
                // An MCP write's card answers that, never the screen's choices.
                prompt: prompt,
                // Since it began to wait, not since the list was read (AGT-U7).
                since: tab.activity.mark == .waiting ? tab.activity.waitingSince ?? now : nil, asksWhy: !tab.kubeAlerts.isEmpty, terraform: tab.terraformAsk,
                leftBehind: tab.activity.fromLeftBehind, disk: tab.activity.fromDisk, ci: tab.ciFailure, approval: asked[tab.id],
                goesOnItsOwn: Self.goesOnItsOwn(tab.activity), askingAgent: Self.askingAgent(of: tab),
                hookTool: Self.hookTool(for: tab, hook: hook(tab), asked: asked[tab.id] != nil),
                dialog: prompt == nil && text.map { AgentPrompt.showsDialog(in: $0) } == true)
        }
        if built != entries { entries = built }
        if highlighted == nil || !built.contains(where: { $0.id == highlighted }) { highlighted = built.first?.id }
    }

    /// The question a tab's card offers answers to, read off `screen`: only
    /// a blocked agent's, never a Terraform write's (3.3) nor one an MCP
    /// write asks (its card answers that), and only with a choice marked
    /// (AGT-G1). Tab Peek's waiting cards ask the same (PEEK-U1).
    package static func choices(for tab: Tab, asked: Bool, screen: () -> String?) -> AgentPrompt? {
        guard tab.activity.mark == .waiting, tab.terraformAsk == nil, !asked, let text = screen() else { return nil }
        return TerraformPrompt.parse(text) == nil ? AgentPrompt.question(in: text) : nil
    }

    /// The tool a waiting tab's asking pane's hooks say it asks about —
    /// none for a Terraform ask or an MCP write, whose cards say theirs (ERA-G2). Pure.
    package static func hookTool(for tab: Tab, hook: AgentHookPane?, asked: Bool) -> AgentHooks.Tool? {
        guard tab.activity.mark == .waiting, tab.terraformAsk == nil, !asked, let hook, hook.phase == .asking else { return nil }
        return hook.tool
    }

    /// Blocked first — the longest waiting first —, then failed, then
    /// finished, tab order inside each —
    /// the order you want to deal with them in, which is the same rank the
    /// agent overview uses.
    package static func ordered(_ tabs: [Tab]) -> [Tab] {
        func rank(_ tab: Tab) -> Int {
            switch tab.activity.mark {
            case _ where tab.activity.fromMCP: 0
            case .waiting: 0
            case .failed: 1
            case .done: 2
            case .none: tab.ciFailure != nil ? 1 : 3
            }
        }
        // Among the waiting, the one that has waited longest first (AGT-U7).
        func since(_ tab: Tab) -> Date { tab.activity.mark == .waiting ? tab.activity.waitingSince ?? .distantFuture : .distantFuture }
        return tabs.enumerated().sorted {
            (rank($0.element), since($0.element), $0.offset) < (rank($1.element), since($1.element), $1.offset)
        }.map(\.element)
    }

    /// "waiting 4 min": how long an entry has waited, from `since` (AGT-U7). Pure.
    package nonisolated static func waited(since: Date, now: Date = Date()) -> String {
        TabActivity.waited(since: since, now: now)
    }

    /// Whether a tab's mark goes on its own once what raised it has: a
    /// cluster's, Terraform's, the screen check's, Left Behind's, CI's, an
    /// agent's MCP write's (AGT-U6). Pure.
    package nonisolated static func goesOnItsOwn(_ activity: TabActivity) -> Bool {
        activity.fromCluster || activity.fromTerraform || activity.fromScreen || activity.fromLeftBehind || activity.fromCI || activity.fromMCP
            || activity.fromHook
    }

    /// Whether an entry can be let go of from the list (AGT-U6): a tab
    /// that finished or failed — not one that waits for an answer, nor a
    /// card that goes on its own (CI's until it is green, Terraform's ask,
    /// an agent's write asked, a cluster's, Left Behind's).
    package nonisolated static func dismissable(_ entry: Entry) -> Bool {
        (entry.mark == .done || entry.mark == .failed) && entry.ci == nil && entry.terraform == nil && entry.approval == nil && !entry.asksWhy
            && !entry.leftBehind && !entry.goesOnItsOwn
    }

    /// The agent in the pane that asks (`Tab.askingTerminal`): the one the
    /// census saw there, else the tab's own when that pane is the one it
    /// was started in. Nil for a plain shell — a reply typed there would
    /// run as a command (AGT-N4).
    package static func askingAgent(of tab: Tab) -> Agent? {
        let pane = tab.askingTerminal
        if let seen = tab.resume(of: pane) { return seen.agent }
        return pane === tab.terminals.first ? tab.agent : nil
    }

    /// Whether a card takes a reply in words (AGT-N4): an agent waiting
    /// with a question that has no choices — pi's, one asked in prose —,
    /// never Terraform's ask, an MCP write's or CI's, nor a dialog whose
    /// choices weren't read (opencode's): it drops the words, and the
    /// Return after them takes the choice it has marked.
    package nonisolated static func repliable(_ entry: Entry) -> Bool {
        entry.mark == .waiting && entry.prompt == nil && entry.terraform == nil && entry.approval == nil && entry.ci == nil
            && entry.askingAgent != nil && !entry.dialog
    }

    /// Whether `line`, typed into an agent, is on its screen now and wasn't
    /// `before`: its last characters, whatever the box wraps, or the note a
    /// long paste is folded into (`[Pasted text #1]`). Only then does a
    /// Return send it — anywhere else it would answer something. Pure.
    package nonisolated static func arrived(_ line: String, before: String, now: String) -> Bool {
        func squeezed(_ text: String) -> String {
            String(String.UnicodeScalarView(text.unicodeScalars.filter { !$0.properties.isWhitespace && !"│┃║".unicodeScalars.contains($0) }))
        }
        func count(_ part: String, in text: String) -> Int { text.components(separatedBy: part).count - 1 }
        let before = squeezed(before)
        let now = squeezed(now)
        let end = String(squeezed(line).suffix(24))
        guard !end.isEmpty else { return false }
        return count(end, in: now) > count(end, in: before) || count("[Pasted", in: now) > count("[Pasted", in: before)
    }

    /// What a reply types: one line, its ends trimmed, no control
    /// character (an Escape or a Return inside would be keys, not words),
    /// at most `limit` characters; nil when nothing is left (AGT-N4). Pure.
    package nonisolated static func reply(_ text: String, limit: Int = 2000) -> String? {
        let words = text.unicodeScalars.map { scalar -> String in
            if scalar == "\n" || scalar == "\r" || scalar == "\t" { return " " }
            return CharacterSet.controlCharacters.contains(scalar) ? "" : String(scalar)
        }.joined()
        let line = words.trimmingCharacters(in: .whitespaces)
        return line.isEmpty ? nil : String(line.prefix(limit))
    }

    /// The entries "Clear Finished" lets go of: every one Dismiss could (AGT-U6).
    package var finished: [Tab.ID] { entries.filter(Self.dismissable).map(\.id) }

    /// The highlighted entry's choice for an Inbox key (AGT-U1): Return
    /// the default, A the "don't ask again" one, ⌫ the Deny — each only
    /// where its card shows that button, never a guess at a position.
    package func choice(for key: InboxKey) -> (Tab.ID, AgentPrompt.Choice)? {
        guard let id = highlighted, let prompt = entries.first(where: { $0.id == id })?.prompt else { return nil }
        let choice: AgentPrompt.Choice?
        switch key {
        case .answer: choice = prompt.default
        case .always: choice = prompt.always.flatMap { $0 == prompt.default ? nil : $0 }
        case .deny: choice = prompt.deny.flatMap { $0 == prompt.default ? nil : $0 }
        }
        return choice.map { (id, $0) }
    }

    /// Which of a card's answers a key gives.
    package enum InboxKey { case answer, always, deny }

    /// Whether anything but `answered` still waits for an answer: after an
    /// answer from the Inbox the keyboard goes back to the terminal unless
    /// another question is there to answer next (AGT-U2).
    package func othersWait(besides answered: Tab.ID) -> Bool {
        entries.contains { $0.id != answered && $0.mark == .waiting }
    }

    /// The Inbox's keys, as its header lists them (AGT-U1, AGT-U2):
    /// `focus` the key that gives it the keyboard, `close` the one that
    /// closes it — each left out while unbound. Pure.
    package nonisolated static func keyLegend(focus: String?, close: String?) -> [String] {
        let keys = "J / K move · ↩ answer · A always · ⌫ deny · X dismiss"
        let reach = [focus.map { "\($0) gives the Inbox the keyboard" }, close.map { "\($0) closes" }].compactMap { $0 }
        return reach.isEmpty ? [keys] : [keys, reach.joined(separator: " · ")]
    }

    /// J / K, wrapping.
    package func move(_ offset: Int) {
        guard !entries.isEmpty else { return }
        let at = entries.firstIndex { $0.id == highlighted } ?? 0
        let n = entries.count
        highlighted = entries[((at + offset) % n + n) % n].id
    }
}
