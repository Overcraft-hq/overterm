import Foundation

/// AGT-N6: one agent's work handed to another for a review, without a
/// copy and paste — what it was asked, what it said last, the branch's
/// commits and its diff against where it left its base (what is not
/// committed yet included). Read from the files the agent already writes
/// and from git; the sheet shows each part as a chip that can be switched
/// off, and everything goes through `AgentText`'s gate as any Ask Agent
/// prompt does. Pure.
package enum AgentReviewBrief {
    /// What was read about the work under review.
    package struct Work: Equatable, Sendable {
        package var agent: Agent
        package var tabTitle: String
        package var folder: String
        /// The branch checked out; nil when HEAD is detached or unread.
        package var branch: String?
        /// What the diff is against: "origin/main"; nil for the
        /// uncommitted changes alone (no base to compare with).
        package var base: String?
        /// The branch's commit subjects since `base`, newest first.
        package var commits: [String]
        /// `git diff --stat`'s lines.
        package var stat: String?
        /// The diff itself, possibly cut (`diffCut`).
        package var diff: String?
        package var diffCut: Bool
        /// What the agent was last asked, and what it said last — from its
        /// session file (Claude Code's, Codex's); nil for the others.
        package var prompt: String?
        package var reply: String?

        package init(
            agent: Agent, tabTitle: String, folder: String, branch: String? = nil, base: String? = nil, commits: [String] = [],
            stat: String? = nil, diff: String? = nil, diffCut: Bool = false, prompt: String? = nil, reply: String? = nil
        ) {
            self.agent = agent
            self.tabTitle = tabTitle
            self.folder = folder
            self.branch = branch
            self.base = base
            self.commits = commits
            self.stat = stat
            self.diff = diff
            self.diffCut = diffCut
            self.prompt = prompt
            self.reply = reply
        }

        /// Whether there is anything to review at all.
        package var isEmpty: Bool { (diff ?? "").isEmpty && commits.isEmpty }
    }

    /// The longest prompt or reply handed on: the end of a long reply is
    /// what it concluded, its start what it was asked.
    package static let maxQuote = 4000
    /// The most commit subjects listed.
    package static let maxCommits = 30

    /// Whether `agent`'s session is read here for what it was asked and
    /// said (D-24: Claude Code's and Codex's).
    package static func readsSession(_ agent: Agent) -> Bool { agent == .claude || agent == .codex }

    /// The chip's name for the work.
    package static func subject(_ work: Work) -> String {
        "\(work.agent.productName)'s work in “\(work.tabTitle)”"
    }

    /// The question already typed in the sheet.
    package static func message(_ work: Work) -> String {
        "Review the work below, done by another agent (\(work.agent.productName)) in \(work.folder). "
            + "Say what is wrong or risky, what is missing, and what you would do differently — with the file and line where you can. "
            + "Don't change any files: this is a review."
    }

    /// The fixed part: where the work is, its commits and the files it
    /// touched.
    package static func text(_ work: Work) -> String {
        var lines: [String] = []
        let branch = work.branch.map { "branch \($0)" } ?? "the checkout"
        if let base = work.base {
            let count = work.commits.count
            let commits = count == 0 ? "no commits yet" : count == 1 ? "1 commit" : "\(count) commits"
            lines.append("Work on \(branch) since it left \(base) (\(commits), and what is not committed yet):")
        } else {
            lines.append("What is not committed yet on \(branch):")
        }
        for subject in work.commits.prefix(maxCommits) { lines.append("- \(subject)") }
        if work.commits.count > maxCommits { lines.append("- … \(work.commits.count - maxCommits) older ones") }
        if let stat = work.stat?.trimmingCharacters(in: .whitespacesAndNewlines), !stat.isEmpty {
            lines.append("")
            lines.append(stat)
        }
        if !readsSession(work.agent) {
            lines.append("")
            lines.append("\(work.agent.productName)'s conversation isn't read here: only the commits and the diff go with this.")
        }
        return lines.joined(separator: "\n")
    }

    /// The chips that go with it: what the agent was asked, what it said,
    /// the diff. Each only when there is something in it.
    package static func parts(_ work: Work) -> [AskAgentModel.Part] {
        var parts: [AskAgentModel.Part] = []
        if let prompt = clean(work.prompt) {
            parts.append(AskAgentModel.Part(title: "What it was asked", text: "What \(work.agent.productName) was asked:\n\(quote(prompt, end: false))"))
        }
        if let reply = clean(work.reply) {
            parts.append(AskAgentModel.Part(title: "What it said last", text: "What \(work.agent.productName) said last:\n\(quote(reply, end: true))"))
        }
        if let diff = work.diff, !diff.isEmpty {
            let against = work.base.map { "against where it left \($0)" } ?? "against HEAD"
            var text = "The diff (\(against)):\n" + EditorAskSelection.fenced(diff, info: "diff")
            if work.diffCut { text += "\n… the rest of the diff left out." }
            parts.append(AskAgentModel.Part(title: "The diff", text: text))
        }
        return parts
    }

    private static func clean(_ text: String?) -> String? {
        guard let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
        return text
    }

    /// At most `maxQuote` characters: the start of what was asked, the end
    /// of what was said.
    package static func quote(_ text: String, end: Bool) -> String {
        guard text.count > maxQuote else { return text }
        return end ? "…" + String(text.suffix(maxQuote)) : String(text.prefix(maxQuote)) + "…"
    }

    /// Where `reviewed`'s reviewers come from: the other agent tabs, a
    /// different agent in the same checkout first, then the same agent
    /// there, then the rest — each group in the strip's order.
    package static func reviewerOrder(reviewed: Agent, candidates: [(agent: Agent, sameCheckout: Bool)]) -> [Int] {
        func rank(_ candidate: (agent: Agent, sameCheckout: Bool)) -> Int {
            (candidate.sameCheckout ? 0 : 2) + (candidate.agent != reviewed ? 0 : 1)
        }
        return candidates.indices.sorted { a, b in
            let (ra, rb) = (rank(candidates[a]), rank(candidates[b]))
            return ra != rb ? ra < rb : a < b
        }
    }
}
