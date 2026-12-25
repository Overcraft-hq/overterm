import Foundation

/// The vertical tab list (the Tabs panel in the sidebar, an option off by
/// default — `general.verticalTabs`): the window's tabs down a column, by
/// island as the strip has them, each with what the strip has no room
/// for — its agent's state, its checkout's branch, the branch's pull
/// request, what it listens on and what it last asked.
///
/// Nothing here is read for the list: a row is made from what the window
/// already holds — the tab's activity and ports (the census's light tick),
/// `WorktreeModel`'s worktrees and pull requests. Pure, so the rules can be
/// tested without a terminal.
package enum TabList {
    /// One tab as plain values: what its row is made from.
    package struct Facts: Equatable {
        package var id: UUID
        package var title: String
        /// The agent running in it, as the census saw it, else the one it
        /// was opened for.
        package var agent: Agent?
        package var activity: TabActivity
        /// Its agent has gone quiet (`AgentQuiet`).
        package var quiet = false
        /// The line its agent last set through the bridge (`set_status`).
        package var agentStatus: String?
        /// The root of its checkout, as the sidebar follows it.
        package var checkout: String?
        /// The branch its checkout's HEAD names, when the window's
        /// worktrees don't have the checkout (another repository's).
        package var headBranch: String?
        /// Every port it listens on: its processes', its checkout's
        /// containers', its forwards'.
        package var ports: [Int] = []
        package var isSelected = false
        package var isPinned = false
        package var isMuted = false

        package init(id: UUID = UUID(), title: String, activity: TabActivity = TabActivity()) {
            self.id = id
            self.title = title
            self.activity = activity
        }
    }

    /// What a row shows, in words.
    package struct Row: Equatable, Identifiable {
        package let id: UUID
        package let title: String
        /// "Claude · Working", "Waiting for you", "Idle".
        package let state: String
        package let mark: TabActivity.Mark
        package let isWorking: Bool
        package let branch: String?
        /// "#42 open", "#42 draft · checks failing", "#42 merged".
        package let pullRequest: String?
        package let pullRequestState: PullRequestSummary.State?
        /// ":3000 :5173 +2".
        package let ports: String?
        /// What it last asked or said: the mark's note, else its agent's line.
        package let notice: String?
        package let isSelected: Bool
        package let isMuted: Bool

        /// Everything the row says, in the order it is drawn: what a
        /// screen reader reads, and what the scenario checks.
        package var spoken: String {
            [title, isMuted ? "muted" : nil, state, branch.map { "on \($0)" }, pullRequest.map { "pull request \($0)" }, ports.map { "listening on \($0)" }, notice]
                .compactMap { $0 }.joined(separator: ", ")
        }
    }

    /// An island, or the loose tabs between two, in the strip's order.
    package struct Section: Equatable, Identifiable {
        /// The group's id, or the first loose tab's.
        package let id: UUID
        /// The island's id; nil for loose tabs.
        package let group: UUID?
        /// The island's name; nil for loose tabs.
        package let title: String?
        package let color: TabColor?
        package var tabs: [UUID]
    }

    /// A strip entry as plain values: a tab and the island it is in.
    package struct Placed: Equatable {
        package var tab: UUID
        package var group: (id: UUID, name: String, color: TabColor)?

        package init(tab: UUID, group: (id: UUID, name: String, color: TabColor)? = nil) {
            self.tab = tab
            self.group = group
        }

        package static func == (a: Placed, b: Placed) -> Bool {
            a.tab == b.tab && a.group?.id == b.group?.id && a.group?.name == b.group?.name && a.group?.color == b.group?.color
        }
    }

    /// The tabs in sections: each island its own, loose tabs next to each
    /// other one untitled section — the strip read top to bottom.
    package static func sections(_ placed: [Placed]) -> [Section] {
        var sections: [Section] = []
        for item in placed {
            if let last = sections.last, last.group == item.group?.id {
                sections[sections.count - 1].tabs.append(item.tab)
            } else {
                sections.append(
                    Section(id: item.group?.id ?? item.tab, group: item.group?.id, title: item.group?.name, color: item.group?.color, tabs: [item.tab]))
            }
        }
        return sections
    }

    /// A tab's row. `worktrees`, `pullRequests`: the window's
    /// (`WorktreeModel`); a pull request is looked up only for a branch one
    /// of those worktrees has — another repository's branch of the same
    /// name is another pull request.
    package static func row(_ facts: Facts, worktrees: [Worktree], pullRequests: [String: PullRequestSummary]) -> Row {
        let worktree = facts.checkout.flatMap { worktree(containing: $0, in: worktrees) }
        let branch = worktree.map(\.branch) ?? facts.headBranch
        let pull = worktree?.branch.flatMap { pullRequests[$0] }
        return Row(
            id: facts.id, title: facts.title, state: state(facts), mark: facts.activity.mark, isWorking: facts.activity.isWorking,
            branch: branch, pullRequest: pull.map(pullRequestLine), pullRequestState: pull?.state, ports: portsLine(facts.ports),
            notice: notice(facts), isSelected: facts.isSelected, isMuted: facts.isMuted)
    }

    /// "Claude · Working": the agent's name before the state, when it has one.
    package static func state(_ facts: Facts) -> String {
        var words = StatusWords.state(facts.activity)
        if facts.activity.mark == .none {
            if facts.quiet { words = "Quiet" } else if let percent = facts.activity.percent { words += " \(percent)%" }
        }
        guard let agent = facts.agent else { return words }
        return "\(agent.name) · \(words)"
    }

    /// The worktree `path` is in: the deepest whose folder holds it, so a
    /// worktree kept inside the main checkout (`.worktrees/x`) is its own.
    package static func worktree(containing path: String, in worktrees: [Worktree]) -> Worktree? {
        let target = URL(fileURLWithPath: path).standardizedFileURL.path
        var best: Worktree?
        for worktree in worktrees where !worktree.isBare {
            let root = worktree.path.standardizedFileURL.path
            guard target == root || target.hasPrefix(root.hasSuffix("/") ? root : root + "/") else { continue }
            if (best?.path.standardizedFileURL.path.count ?? -1) < root.count { best = worktree }
        }
        return best
    }

    /// "#42 open", "#42 draft · checks failing", "#42 merged".
    package static func pullRequestLine(_ pull: PullRequestSummary) -> String {
        let state =
            switch pull.state {
            case .open: "open"
            case .draft: "draft"
            case .merged: "merged"
            case .closed: "closed"
            }
        var line = "#\(pull.number) \(state)"
        if pull.state == .open || pull.state == .draft {
            if pull.checks.overall == .failing {
                line += " · checks failing"
            } else if pull.reviewDecision == .changesRequested {
                line += " · changes requested"
            }
        }
        return line
    }

    /// The ports, each once, lowest first: the first `limit`, then how
    /// many more. Nil when it listens on nothing.
    package static func portsLine(_ ports: [Int], limit: Int = 3) -> String? {
        let unique = Array(Set(ports)).sorted()
        guard !unique.isEmpty else { return nil }
        let shown = unique.prefix(max(limit, 1)).map { ":\($0)" }.joined(separator: " ")
        let more = unique.count - min(unique.count, max(limit, 1))
        return more > 0 ? "\(shown) +\(more)" : shown
    }

    /// What it last asked (the mark's note: the agent's notification, a
    /// failure's reason), else its agent's own line; one line, cut.
    package static func notice(_ facts: Facts, limit: Int = 120) -> String? {
        let raw = (facts.activity.mark != .none ? facts.activity.note : nil) ?? facts.agentStatus
        guard let raw else { return nil }
        let line = raw.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            .joined(separator: " ")
        guard !line.isEmpty else { return nil }
        return line.count > limit ? String(line.prefix(limit - 1)) + "…" : line
    }
}
