import Foundation

/// Try with… (ERA-N9): one task given to two or three agents at once —
/// sibling worktrees and branches from the same base, the same task text,
/// each with its own agent, all in one island — then compared side by
/// side: each one's agent, state, time, changes against the base and
/// cost, its head reviewed or compared with another's, and one kept. Each
/// sibling is a task record of its own (`TaskRecord.comparison` names the
/// comparison they share); keeping one removes nothing by itself — the
/// others are wound down through Close Tabs… and Remove Worktree…, each
/// asking as it always has. Pure: names, rows and words.
package enum AgentComparison {
    package static let minAgents = 2
    package static let maxAgents = 3
    /// The command's name, wherever it is offered.
    package static let commandTitle = "Compare Agents"

    /// Each agent's branch: the one typed with the agent's name after it —
    /// `feat/x-claude`, `feat/x-codex` —, in the order given.
    package static func branches(_ branch: String, agents: [Agent]) -> [(agent: Agent, branch: String)] {
        agents.map { ($0, "\(branch)-\($0.rawValue)") }
    }

    /// The branch typed, from a sibling's: its agent's suffix taken off.
    package static func stem(_ branch: String, agent: Agent?) -> String {
        guard let agent, branch.hasSuffix("-\(agent.rawValue)") else { return branch }
        return String(branch.dropLast(agent.rawValue.count + 1))
    }

    /// Why these agents can't be tried; nil when they can: two or three,
    /// none twice.
    package static func problem(_ agents: [Agent]) -> String? {
        if Set(agents).count != agents.count { return "Each agent only once." }
        if agents.count < minAgents { return "Pick two or three agents to compare." }
        if agents.count > maxAgents { return "Three agents at most." }
        return nil
    }

    /// A sibling's changes since the base, as the changes pane's Branch
    /// counts them: committed, not committed and untracked together.
    package struct Count: Equatable, Sendable {
        package var files: Int
        package var added: Int
        package var removed: Int

        package init(files: Int, added: Int, removed: Int) {
            self.files = files
            self.added = added
            self.removed = removed
        }

        package init(_ files: [ChangedFile]) {
            let sum = DiffModel.totals(files)
            self.init(files: files.count, added: sum.added, removed: sum.removed)
        }
    }

    /// One sibling as the comparison shows it.
    package struct Entry: Identifiable, Equatable, Sendable {
        package var id: String { worktree }
        package var worktree: String
        package var branch: String
        package var base: String
        package var agent: Agent?
        package var session: String?
        package var created: Date
        package var kept: Bool
        /// The tab working in it, the most urgent where several do.
        package var tab: UUID?
        package var tabs: Int
        package var state: TaskBoard.Column
        /// Nil: not read yet, or its base isn't there.
        package var count: Count?
        /// Nil: not read yet.
        package var cost: SessionNote.Cost?
        /// Uncommitted files, as the worktree list read them: what its
        /// removal would take with it.
        package var uncommitted: Int?
    }

    /// The comparison's siblings, in the order they were made: each
    /// record of `comparison`, against the tabs open now, with what was
    /// read of its changes and cost.
    package static func entries(
        comparison: String, records: [TaskRecord], tabs: [TaskBoard.TabFacts], counts: [String: Count] = [:], costs: [String: SessionNote.Cost] = [:],
        uncommitted: [String: Int] = [:]
    ) -> [Entry] {
        let siblings = records.filter { $0.comparison == comparison }.sorted { $0.created < $1.created }
        let rows = TaskBoard.rows(records: siblings, worktrees: [], tabs: tabs)
        return siblings.map { record in
            let row = rows.first { $0.worktree == record.worktree }
            return Entry(
                worktree: record.worktree, branch: record.branch, base: record.base, agent: record.agent, session: record.session, created: record.created,
                kept: record.kept, tab: row?.tab, tabs: row?.tabs ?? 0, state: row?.column ?? .noTab, count: counts[record.worktree],
                cost: costs[record.worktree], uncommitted: uncommitted[record.worktree])
        }
    }

    /// The comparison's name: the branch typed.
    package static func title(_ entries: [Entry]) -> String {
        entries.first.map { stem($0.branch, agent: $0.agent) } ?? "Agents"
    }

    /// The one kept, once one is.
    package static func kept(_ entries: [Entry]) -> Entry? { entries.first(where: \.kept) }

    /// What a sibling is doing, in words.
    package static func stateText(_ entry: Entry) -> String {
        switch entry.state {
        case .needsYou: "Needs you"
        case .working: "Working"
        case .review: "In review"
        case .open: "Idle"
        case .noTab: "No tab"
        case .done: "Done"
        case .archived: "Archived"
        }
    }

    /// How long it has been at it: since it started, to its log's last
    /// line when it is idle and that was read, else to now.
    package static func elapsed(_ entry: Entry, now: Date) -> TimeInterval {
        var end = now
        if entry.state != .working, case .read(_, _, _, _, let last?)? = entry.cost, last > entry.created, last < now { end = last }
        return max(0, end.timeIntervalSince(entry.created))
    }

    package static func duration(_ seconds: TimeInterval) -> String {
        let minutes = Int(seconds / 60)
        if minutes < 1 { return "under a minute" }
        if minutes < 60 { return "\(minutes) min" }
        let hours = minutes / 60
        let rest = minutes % 60
        return rest == 0 ? "\(hours) h" : "\(hours) h \(rest) min"
    }

    /// Its changes since the base: "3 files +40 −12", "no changes", or
    /// why it says nothing.
    package static func countText(_ entry: Entry) -> String {
        guard let count = entry.count else { return "changes not read" }
        if count.files == 0 { return "no changes since \(entry.base.isEmpty ? "its base" : entry.base)" }
        return "\(count.files) file\(count.files == 1 ? "" : "s") +\(count.added) −\(count.removed)"
    }

    /// What it cost, as its own log says: Claude Code's and Codex's are
    /// read, the others' are said not to be.
    package static func costText(_ cost: SessionNote.Cost?) -> String {
        switch cost {
        case nil: return "cost not read yet"
        case .notRead?: return "cost not read"
        case .notFound?: return "no log found"
        case .read(let dollars, let tokens, _, _, _)?:
            let spent = tokens >= 1000 ? "\(tokens / 1000)k tokens" : "\(tokens) tokens"
            guard let dollars else { return spent }
            return String(format: "$%.2f", dollars) + " · " + spent + " (estimate)"
        }
    }

    /// The two heads compared: what `b` has that `a` hasn't, file by file —
    /// `git diff a..b`, the branches' commits only.
    package static func compareSource(_ a: Entry, _ b: Entry) -> ReviewSource {
        .paths(base: a.branch, head: b.branch, paths: ["."])
    }

    /// Keep This One's question: what is kept, and what happens to each
    /// of the others — nothing yet; each is removed only by its own Remove
    /// Worktree…, which asks, its uncommitted files said.
    package static func keepQuestion(_ keep: Entry, among entries: [Entry]) -> (title: String, detail: String) {
        let others = entries.filter { $0.worktree != keep.worktree }
        let name = keep.agent.map { "\($0.name)’s \(keep.branch)" } ?? keep.branch
        var lines = others.map { other -> String in
            var line = "• " + (other.agent.map { "\($0.name): " } ?? "") + other.branch
            if let files = other.uncommitted, files > 0 { line += " — \(files) file\(files == 1 ? "" : "s") not committed" }
            if other.tabs > 0 { line += other.tabs == 1 ? ", a tab open" : ", \(other.tabs) tabs open" }
            return line
        }
        lines.insert("Nothing is removed by this answer. The others are offered for removal next, each asked on its own, as Remove Worktree… asks; their branches are kept:", at: 0)
        return ("Keep \(name)?", lines.joined(separator: "\n"))
    }

    /// What is left to do for a sibling not kept, once one is: close its
    /// tabs, then remove its worktree.
    package enum WindDown: Equatable, Sendable {
        case closeTabs(Int)
        case remove(uncommitted: Int?)
    }

    package static func windDown(_ entry: Entry) -> WindDown {
        entry.tabs > 0 ? .closeTabs(entry.tabs) : .remove(uncommitted: entry.uncommitted)
    }

    /// A sibling's wind-down step in words.
    package static func windDownText(_ step: WindDown) -> String {
        switch step {
        case .closeTabs(let count): count == 1 ? "Close its tab first: a shell would be left in a deleted folder." : "Close its \(count) tabs first."
        case .remove(let files?) where files > 0: "\(files) file\(files == 1 ? "" : "s") not committed go with it — asked again, with Force. Its branch is kept."
        case .remove: "Its branch is kept."
        }
    }
}
