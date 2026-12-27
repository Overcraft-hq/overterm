import Foundation

/// Every tab at a glance, agents first: whether it works, waits for you,
/// finished or failed; where (checkout, branch, its PR); and, for Claude
/// and Codex, what you last asked and what it last said or is doing right
/// now, from the files each writes. Any other agent's card shows the last
/// lines on its pane's screen, and says its session isn't read (AGT-U4).
/// Refreshed every 2 s while shown — and only then: nothing here is read
/// while the overview is hidden.
@MainActor
package final class AgentOverviewModel: ObservableObject {
    package init() {}

    package struct Card: Identifiable, Equatable {
        package let id: Tab.ID
        package let title: String
        package let color: TabColor?
        /// The agent the tab was opened for, or one found running in it.
        package let agent: Agent?
        /// An agent process is alive in one of its panes.
        package let agentRunning: Bool
        package let activity: TabActivity
        /// Where the agent works, else the focused pane's directory.
        package let directory: String?
        package let branch: String?
        package let claude: ClaudeActivity?
        /// A Codex session's, from its rollout (`CodexSessionActivity`).
        package var codex: CodexSessionActivity? = nil
        package let panes: Int
        /// The pane its agent was found in, by `processTag`.
        package var agentPane: String? = nil
        /// The last lines its agent's pane shows, where its session isn't
        /// read (`readsScreen`): scrubbed as ⌘L's selection is.
        package var screen: [String] = []
        /// The agent's process, as the census found it running: where
        /// Show in Activity selects (6.12).
        package var agentProcess: ActivityProcessID? = nil
        /// Its agent's CPU, footprint and servers, from the census's
        /// snapshot the card was made from (6.2, 6.12).
        package var usage: AgentUsage? = nil
        /// What its agents' ended runs left running (6.9): "left 2 behind".
        package var left = 0
        /// The question a waiting agent asks, with its choices, as the
        /// Inbox reads it (`InboxModel.choices`: a choice marked, AGT-G1):
        /// the card's answer buttons (AGT-U3). Nil for anything else.
        package var prompt: AgentPrompt? = nil
        /// What its task's record says it was opened for (ERA-N1).
        package var task: String? = nil
        /// The line its agent set through the bridge (`set_status`,
        /// ERA-N8): its own words, drawn as such.
        package var status: AgentStatusLine? = nil
    }

    /// What an agent spends, it and everything under it (its tools, its
    /// MCP servers, the dev servers it started), from one census — no scan
    /// of the overview's own (docs/design/activity/analysis.md, 6.12).
    package struct AgentUsage: Equatable, Sendable {
        /// 100 is one core; nil before a second sample gives a rate (7.5).
        package var cpu: Double?
        /// Activity Monitor's Memory, summed.
        package var footprint: UInt64
        /// What it listens on: pills with Open.
        package var servers: [ListeningPort]
        /// Its subtree's CPU over the last 15 minutes, from Activity's ring
        /// (ACT-G3): nil until the ring has a strip for it; a cell nothing
        /// sampled nil, drawn as a gap.
        package var strip: [Double?]? = nil
        /// Its subtree's footprint over the same cells (ACT-G3).
        package var memoryStrip: [Double?]? = nil
    }

    @Published package private(set) var cards: [Card] = []

    /// Cards, one a tab, or the task board, one row a worktree (ERA-N1).
    package enum Mode: Equatable, Sendable { case agents, tasks }
    @Published package var mode: Mode = .agents
    /// The board's rows (`TaskBoard.rows`), by column; set by the window
    /// as the cards are read.
    @Published package var board: [TaskBoard.Row] = [] {
        didSet {
            if highlightedTask == nil || !board.contains(where: { $0.id == highlightedTask }) { highlightedTask = board.first?.id }
        }
    }
    /// The board row the keys are on, by its worktree.
    @Published package var highlightedTask: String?

    /// The board's rows without a tab that have a record: the tasks whose
    /// tab was closed, listed under the cards too.
    package var tasksWithoutTab: [TaskBoard.Row] { board.filter { $0.tab == nil && $0.record != nil && $0.column != .archived } }

    /// The board's highlight moved `offset` rows on, in the board's order.
    package func moveTask(_ offset: Int) {
        let at = board.firstIndex { $0.id == highlightedTask }
        guard let next = AgentOverviewKeys.moved(from: at, by: offset, count: board.count) else { return }
        highlightedTask = board[next].id
    }
    /// The card the keys are on (AGT-U3): ← → ↑ ↓ and h j k l move it,
    /// ↩ goes to its tab. Kept across refreshes while its card is there.
    @Published package var highlighted: Tab.ID?

    /// The highlight `offset` cards on (a row is `columns` of them), in
    /// bounds; none yet, the first.
    package func move(_ offset: Int) {
        let at = cards.firstIndex { $0.id == highlighted }
        guard let next = AgentOverviewKeys.moved(from: at, by: offset, count: cards.count) else { return }
        highlighted = cards[next].id
    }

    /// As the overview opens: the highlight goes to the first card — the
    /// most urgent — once the cards are read again.
    package func highlightFirst() { highlighted = nil }
    /// A refresh still reading: the next poll skips rather than piling up
    /// (and landing out of order) behind a slow one.
    package private(set) var isRefreshing = false

    package struct Snapshot: Sendable {
        package let id: Tab.ID
        package let title: String
        package let color: TabColor?
        package let agent: Agent?
        package let activity: TabActivity
        package let directory: String?
        /// Its panes' tags, in the tab's order.
        package let tags: [String]
        package let panes: Int
        /// Each pane's Claude conversation, by its tag, as the census last
        /// read it (`Tab.paneResumes`): which transcript the card reads.
        package var sessions: [String: String] = [:]
    }

    /// Every card again: each tab's agent a lookup in the app's census
    /// (docs/design/activity/analysis.md, 7.8) — the light tick this
    /// window already has while it shows, one tick for every tab when it
    /// is older —, where each refresh walked every pane of every tab with a
    /// scan of its own (2.4 item 2: tabs × panes × 7 ms every 2 s). The
    /// lookup, the transcripts and the branches are read off the main
    /// thread, on a GCD thread.
    /// `screen`: a pane's text as the card may show it — the window's
    /// scrubs it as ⌘L's selection is (a pod's, a pinned tab's, a pane
    /// that printed Terraform's secrets).
    /// `choices`: a waiting tab's question as the Inbox would offer it.
    package func refresh(
        _ tabs: [Tab], census: ActivitySampler = .app, tasks: [Tab.ID: String] = [:], screen: @MainActor (Tab, TerminalView) -> String? = { _, pane in pane.visibleText },
        choices: @MainActor (Tab) -> AgentPrompt? = { _ in nil }
    ) async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }
        let snapshots = tabs.map { tab in
            Snapshot(
                id: tab.id, title: tab.title, color: tab.color, agent: tab.agent, activity: tab.activity,
                directory: tab.agentDirectory ?? tab.workingDirectory, tags: tab.terminals.map(\.processTag), panes: tab.terminals.count,
                sessions: Self.sessions(of: tab))
        }
        // A pane not paired yet is paired from the lookup's snapshot and
        // read again (`PaneAgent.pairing`).
        let cards = await PaneAgent.pairing(census: census) {
            let (agents, snapshot) = PaneAgent.lookupAndSnapshot(snapshots.map { ($0.id, $0.tags) }, census: census, folders: true)
            let transcripts = ClaudeTranscriptPairing.pair(snapshots.compactMap { Self.claude(of: $0, agent: agents[$0.id]) })
            return (snapshots.map { Self.card(for: $0, agent: agents[$0.id], snapshot: snapshot, transcripts: transcripts) }, snapshot)
        }
        // What its agents' runs left that still runs (6.9).
        let ledger = LeftBehindLedger.shared
        let latest = ActivityMonitor.shared.snapshot
        self.cards = Self.ordered(
            cards.map { card in
                var card = card
                card.left = ledger.leftCount(of: card.id, in: latest)
                card.task = tasks[card.id]
                if card.readsScreen, let tab = tabs.first(where: { $0.id == card.id }) {
                    // Its agent's pane, else (an agent tab whose agent has
                    // exited) the pane in front.
                    let pane = card.agentPane.flatMap { tag in tab.terminals.first { $0.processTag == tag } } ?? tab.terminal
                    card.screen = screen(tab, pane).map { AgentScreenLines.last($0) } ?? []
                }
                if card.activity.mark == .waiting, let tab = tabs.first(where: { $0.id == card.id }) { card.prompt = choices(tab) }
                card.status = tabs.first { $0.id == card.id }?.agentStatus
                return card
            })
        if highlighted == nil || !self.cards.contains(where: { $0.id == highlighted }) { highlighted = self.cards.first?.id }
    }

    /// Each pane's Claude conversation, by its tag (`Tab.paneResumes`).
    package static func sessions(of tab: Tab) -> [String: String] {
        var sessions: [String: String] = [:]
        for pane in tab.terminals {
            guard let resume = tab.resume(of: pane), resume.agent == .claude, let session = resume.session else { continue }
            sessions[pane.processTag] = session
        }
        return sessions
    }

    /// A tab's Claude as `ClaudeTranscriptPairing` pairs it: where it
    /// works and, when known, its conversation — its pane's, else the one
    /// its `--resume` named; a Claude tab whose Claude isn't running, its
    /// first pane's. Nil for any other agent. Pure.
    package nonisolated static func claude(of snapshot: Snapshot, agent running: PaneAgent?) -> ClaudeTranscriptPairing.Claude? {
        guard (running?.kind ?? snapshot.agent) == .claude, let folder = running?.folder ?? snapshot.directory else { return nil }
        let session: String?
        if let running {
            session = running.pane.flatMap { snapshot.sessions[$0] } ?? running.resumes
        } else {
            session = snapshot.tags.first { snapshot.sessions[$0] != nil }.flatMap { snapshot.sessions[$0] }
        }
        return ClaudeTranscriptPairing.Claude(tab: snapshot.id, folder: folder, session: session)
    }

    /// A tab's card, with the agent the census found running in it — and,
    /// from `census`, what that agent spends. `transcripts`: each tab's
    /// Claude transcript as `ClaudeTranscriptPairing` paired them across
    /// the tabs; nil, this tab's paired alone.
    package nonisolated static func card(
        for snapshot: Snapshot, agent running: PaneAgent?, snapshot census: ActivitySnapshot? = nil, transcripts: [Tab.ID: URL]? = nil
    ) -> Card {
        let agent = running?.kind ?? snapshot.agent
        let directory = running?.folder ?? snapshot.directory
        let transcript =
            transcripts.map { $0[snapshot.id] }
            ?? claude(of: snapshot, agent: running).flatMap { ClaudeTranscriptPairing.pair([$0])[snapshot.id] }
        let claude = agent == .claude ? transcript.flatMap { ClaudeActivity.read($0) } : nil
        let codex = agent == .codex ? directory.flatMap { CodexSessionActivity.latest(for: $0) }.flatMap { $0.isEmpty ? nil : $0 } : nil
        return Card(
            id: snapshot.id, title: snapshot.title, color: snapshot.color, agent: agent, agentRunning: running != nil,
            activity: snapshot.activity, directory: directory, branch: claude?.branch ?? directory.flatMap { Self.branch(in: $0) },
            claude: claude, codex: codex, panes: snapshot.panes, agentPane: running?.pane, agentProcess: running?.identity,
            usage: running.flatMap { running in census.flatMap { usage(of: running.identity, in: $0) } })
    }

    /// `agent`'s usage in `snapshot`: it and its descendants (at most
    /// 2,000), their rates summed where read, their footprints, their
    /// listening ports. Nil when the snapshot has no such process. Pure.
    package nonisolated static func usage(of agent: ActivityProcessID, in snapshot: ActivitySnapshot) -> AgentUsage? {
        guard snapshot.table.process(agent) != nil else { return nil }
        let members = [agent] + snapshot.table.descendants(of: agent, limit: 2_000).map(\.identity)
        var cpu: Double?
        var footprint: UInt64 = 0
        for member in members {
            guard let facts = snapshot.facts[member] else { continue }
            if let rate = facts.rates?.cpuPercent { cpu = (cpu ?? 0) + rate }
            footprint += facts.usage?.footprint ?? 0
        }
        return AgentUsage(
            cpu: cpu, footprint: footprint, servers: ListeningPorts.of(members, in: snapshot),
            strip: snapshot.history.cpuStrip(.agent(agent), now: snapshot.historyNow),
            memoryStrip: snapshot.history.memoryStrip(.agent(agent), now: snapshot.historyNow))
    }

    package nonisolated static func agent(of node: ProcessNode) -> Agent? {
        Agent.of(name: node.name, argv: node.argvAgent, command: node.maskedCommand)
    }

    /// The checked-out branch, read from .git/HEAD (no git process per card
    /// every 2 s). A linked worktree's .git is a file pointing at its gitdir.
    ///
    /// The walk up is bounded, as CLAUDE.md asks of every one (docs/design/
    /// activity/analysis.md, 2.4 item 11): it stops at the top
    /// (`pathComponents.count <= 1`) and after `limit` steps. It compared
    /// with "/", and `/`'s parent is `/..`, so a folder with a `..` in it
    /// never got there — one such walk took 51 GB and the machine down.
    /// The path is standardized first, its `..`s gone.
    package nonisolated static func branch(in directory: String, limit: Int = 64) -> String? {
        var url = URL(fileURLWithPath: directory).standardizedFileURL
        for _ in 0..<max(limit, 0) where url.pathComponents.count > 1 {
            let git = url.appendingPathComponent(".git")
            var isDirectory: ObjCBool = false
            if FileManager.default.fileExists(atPath: git.path, isDirectory: &isDirectory) {
                var gitDir = git
                if !isDirectory.boolValue, let pointer = try? String(contentsOf: git, encoding: .utf8),
                    let path = pointer.split(separator: ":", maxSplits: 1).last?.trimmingCharacters(in: .whitespacesAndNewlines)
                {
                    gitDir = URL(fileURLWithPath: path, relativeTo: url)
                }
                let head = (try? String(contentsOf: gitDir.appendingPathComponent("HEAD"), encoding: .utf8)) ?? ""
                let prefix = "ref: refs/heads/"
                return head.hasPrefix(prefix) ? head.dropFirst(prefix.count).trimmingCharacters(in: .whitespacesAndNewlines) : nil
            }
            url = url.deletingLastPathComponent().standardizedFileURL
        }
        return nil
    }

    /// The header's line: what waits on you in the Inbox's words
    /// (`AttentionSummary`, AGT-U5), then what is working, how many agents
    /// and tabs — "1 waiting · 2 working · 3 agents · 5 tabs". Pure.
    package nonisolated static func summary(of cards: [Card]) -> String {
        summary(
            attention: AttentionSummary(marks: cards.map(\.activity.mark)), working: cards.count { $0.activity.isWorking },
            agents: cards.count { $0.agent != nil }, tabs: cards.count)
    }

    package nonisolated static func summary(attention: AttentionSummary, working: Int, agents: Int, tabs: Int) -> String {
        var parts = attention.parts
        if working > 0 { parts.append("\(working) working") }
        parts.append(agents == 1 ? "1 agent" : "\(agents) agents")
        parts.append(tabs == 1 ? "1 tab" : "\(tabs) tabs")
        return parts.joined(separator: " · ")
    }

    /// A card as one spoken summary (AGT-U11): VoiceOver reads the card as
    /// one element — its tab, the agent and its state in words (never a
    /// colour), what it asks, how long it has waited, where, what it is
    /// doing, its usage — and its buttons are the element's named actions.
    /// `pullRequest`: the branch's pull request's number, if any. Pure.
    package nonisolated static func spokenSummary(of card: Card, pullRequest: Int? = nil, now: Date = Date()) -> String {
        var parts: [String] = []
        let state = StatusWords.state(card.activity)
        if let agent = card.agent {
            let running = card.agentRunning || card.activity.mark != .none || card.activity.isWorking
            parts.append("\(card.title), \(agent.name), " + (running ? state.lowercased() : "not running"))
        } else {
            parts.append("\(card.title), shell, " + (card.activity.mark == .none && card.activity.isWorking ? "a command is running" : state.lowercased()))
        }
        if let task = card.task { parts.append("Task: \(oneLine(task))") }
        if let note = card.activity.note, card.activity.mark == .waiting || card.activity.mark == .failed { parts.append(oneLine(note)) }
        if card.activity.mark == .waiting, let since = card.activity.waitingSince { parts.append(TabActivity.waited(since: since, now: now)) }
        if let prompt = card.prompt {
            let about = prompt.shown(4)
            let lines = about.lines.filter { !$0.isEmpty }.joined(separator: " / ") + (AgentPrompt.rest(more: about.more, beginsAbove: prompt.beginsAbove).map { " \($0)" } ?? "")
            parts.append(
                "It asks: \(oneLine(prompt.shownQuestion))" + (lines.isEmpty ? "" : ", about \(oneLine(lines, limit: 400))") + "; answers "
                    + prompt.choices.map(\.shown).joined(separator: ", "))
        }
        if let status = card.status { parts.append(status.shown(now: now)) }
        var place: [String] = []
        if let directory = card.directory { place.append("in \((directory as NSString).lastPathComponent)") }
        if let branch = card.branch { place.append("on \(branch)") }
        if let pullRequest { place.append("pull request \(pullRequest)") }
        if card.panes > 1 { place.append("\(card.panes) panes") }
        if !place.isEmpty { parts.append(place.joined(separator: " ")) }
        if let claude = card.claude {
            if let title = claude.title { parts.append(oneLine(title)) }
            if let prompt = claude.lastPrompt { parts.append("You asked: \(oneLine(prompt))") }
            if let tool = claude.currentTool { parts.append("Now: \(oneLine(tool))") } else if let reply = claude.lastReply { parts.append("It said: \(oneLine(reply))") }
        } else if let codex = card.codex {
            if let prompt = codex.lastPrompt { parts.append("You asked: \(oneLine(prompt))") }
            if let tool = codex.currentTool { parts.append("Now: \(oneLine(tool))") } else if let reply = codex.lastReply { parts.append("It said: \(oneLine(reply))") }
        } else if card.readsScreen {
            if let note = card.sessionNote { parts.append(note) }
            let lines = card.screen.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            if !lines.isEmpty { parts.append("Its screen: " + oneLine(lines.joined(separator: " / "), limit: 400)) }
        }
        if let usage = card.usage {
            var said = "CPU \(InfoText.cpu(usage.cpu)), memory \(InfoText.memory(usage.footprint))"
            if !usage.servers.isEmpty { said += ", listening on " + usage.servers.map { "port \($0.port)" }.joined(separator: ", ") }
            parts.append(said)
        }
        if card.left > 0 { parts.append("left \(card.left) behind") }
        return parts.joined(separator: ". ")
    }

    /// A long text said on one line, shortened: a card's summary is a gist.
    private nonisolated static func oneLine(_ text: String, limit: Int = 160) -> String {
        let line = text.replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "**", with: "").replacingOccurrences(of: "`", with: "", options: .literal)
            .trimmingCharacters(in: .whitespaces)
        return line.count > limit ? String(line.prefix(limit)) + "…" : line
    }

    /// Waiting for you first, then failed, working, done; tabs without an
    /// agent last. The tab order otherwise.
    package nonisolated static func ordered(_ cards: [Card]) -> [Card] {
        func rank(_ card: Card) -> Int {
            if card.activity.mark == .waiting { return 0 }
            if card.activity.mark == .failed { return 1 }
            if card.activity.isWorking { return 2 }
            if card.activity.mark == .done { return 3 }
            return card.agent != nil ? 4 : 5
        }
        // Among the waiting, the one that has waited longest first (AGT-U7).
        func since(_ card: Card) -> Date { card.activity.mark == .waiting ? card.activity.waitingSince ?? .distantFuture : .distantFuture }
        return cards.enumerated().sorted {
            (rank($0.element), since($0.element), $0.offset) < (rank($1.element), since($1.element), $1.offset)
        }.map(\.element)
    }
}

extension AgentOverviewModel.Card {
    /// Whether its card shows the last lines of its agent's screen: an
    /// agent whose session Overterm doesn't read (opencode, pi, Gemini
    /// CLI), or a Codex whose rollout wasn't found (D-24 (b)).
    package var readsScreen: Bool {
        guard let agent else { return false }
        switch agent {
        case .claude: return false
        case .codex: return codex == nil
        case .opencode, .pi, .gemini: return true
        }
    }

    /// The sentence a card says when what it shows isn't its session:
    /// plainly, rather than empty space. Nil for Claude, and Codex read.
    package var sessionNote: String? {
        guard readsScreen, let agent else { return nil }
        let what =
            agent == .codex
            ? "No Codex session found for this folder"
            : "\(agent.name)'s session isn't read here"
        return screen.isEmpty ? "\(what), and its screen shows nothing yet" : "\(what): the last lines on its screen"
    }
}
