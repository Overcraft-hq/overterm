import AppKit
import Overterm
import OvertermAgents

/// AGT-N6: Ask Another Agent to Review… — an agent tab's work handed to
/// another agent through the Ask Agent sheet, its whole prompt shown
/// before it is typed: what the agent was asked and said last (its own
/// session file, Claude Code's and Codex's), the branch's commits and its
/// diff since it left its base. Nothing is sent: the text is typed into
/// the reviewer's prompt and the Return is the person's.
extension TerminalWindowController {
    package static let reviewMenuTitle = "Ask Another Agent to Review…"

    /// The tab's context menu item, for a tab with an agent in it.
    package func reviewMenuItem(for tab: Tab) -> NSMenuItem? {
        guard tab.askableAgent != nil else { return nil }
        return ClosureMenuItem(Self.reviewMenuTitle) { [weak self] in self?.askForReview(of: tab) }
    }

    /// Reads `tab`'s work off the main thread, then opens the sheet over
    /// it: to another agent tab — a different agent in the same checkout
    /// first — or a new agent tab there.
    package func askForReview(of tab: Tab) {
        guard let (agent, pane) = tab.askableAgent else { return }
        guard let folder = pane.workingDirectory ?? tab.workingDirectory else {
            return askAgentHint("Nothing to review", "\(tab.title) has no folder to read the work from.")
        }
        let title = tab.title
        Task { [weak self] in
            let read = await Self.reviewWork(agent: agent, title: title, folder: folder)
            guard let self else { return }
            guard let (work, root) = read else {
                return self.askAgentHint("Nothing to review", "\(folder) isn't in a git checkout, so there is no work to show another agent.")
            }
            guard !work.isEmpty else {
                return self.askAgentHint(
                    "Nothing to review", "\(work.branch.map { "\($0) has" } ?? "The checkout has") no commits of its own and nothing uncommitted.")
            }
            self.presentReview(work, root: root, reviewed: tab)
        }
    }

    /// The sheet over `work`, read already.
    package func presentReview(_ work: AgentReviewBrief.Work, root: String, reviewed: Tab) {
        let others = store.tabs.filter { $0.askableAgent != nil && $0.id != reviewed.id }
        let candidates = others.map { other in
            let seen = other.askableAgent
            let folder = seen?.pane.workingDirectory ?? other.workingDirectory
            return (agent: seen?.agent ?? work.agent, sameCheckout: folder.map { Self.isInside($0, root) } ?? false)
        }
        let targets = AgentReviewBrief.reviewerOrder(reviewed: work.agent, candidates: candidates).map { others[$0] }
        presentAskAgent(
            text: AgentReviewBrief.text(work), command: nil, folder: root, targets: targets, message: AgentReviewBrief.message(work),
            subject: AgentReviewBrief.subject(work), parts: AgentReviewBrief.parts(work), diff: false, showsBrief: true)
    }

    nonisolated private static func isInside(_ path: String, _ root: String) -> Bool {
        let path = URL(fileURLWithPath: path).standardizedFileURL.path
        let root = URL(fileURLWithPath: root).standardizedFileURL.path
        return path == root || path.hasPrefix(root + "/")
    }

    /// What `agent` in `folder` has done: the checkout's branch, its
    /// commits and diff since its base (else what isn't committed), and
    /// the agent's last prompt and reply. Nil outside a git checkout.
    package static func reviewWork(agent: Agent, title: String, folder: String) async -> (AgentReviewBrief.Work, String)? {
        let dir = URL(fileURLWithPath: folder)
        func trimmed(_ text: String?) -> String? {
            guard let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
            return text
        }
        guard let top = trimmed(try? await Git.run(["rev-parse", "--show-toplevel"], in: dir)) else { return nil }
        let root = URL(fileURLWithPath: top)
        var work = AgentReviewBrief.Work(agent: agent, tabTitle: title, folder: top)
        let head = trimmed(try? await Git.run(["rev-parse", "--abbrev-ref", "HEAD"], in: root))
        work.branch = head == "HEAD" ? nil : head
        let limit = AskAgentModel.maxDiffBytes
        let against: String
        if let comparison = await DiffModel.branchComparison(in: root) {
            work.base = comparison.base
            against = comparison.mergeBase
            let log = (try? await Git.run(["log", "--no-color", "--format=%s", "\(comparison.mergeBase)..HEAD"], in: root, outputLimit: 64 << 10)) ?? ""
            work.commits = log.split(separator: "\n").map(String.init)
        } else {
            // No base to compare with (the base branch itself, or none):
            // what isn't committed yet. Before the first commit, all of it.
            let hasHead = (try? await Git.run(["rev-parse", "--verify", "-q", "HEAD"], in: root)) != nil
            against = hasHead ? "HEAD" : DiffModel.emptyTree
        }
        work.stat = trimmed(try? await Git.run(["diff", "--no-color", "--stat", "-M", against], in: root, outputLimit: 16 << 10))
        if let diff = try? await Git.run(["diff", "--no-color", "-M", against], in: root, outputLimit: limit), !diff.isEmpty {
            work.diff = diff
            work.diffCut = diff.utf8.count >= limit
        }
        if AgentReviewBrief.readsSession(agent) {
            let said = await Task.detached(priority: .userInitiated) { () -> (String?, String?) in
                switch agent {
                case .claude:
                    let activity = ClaudeUsageReader.latestSession(for: folder).flatMap { ClaudeActivity.read($0) }
                    return (activity?.lastPrompt, activity?.lastReply)
                case .codex:
                    let activity = CodexSessionActivity.latest(for: folder)
                    return (activity?.lastPrompt, activity?.lastReply)
                default: return (nil, nil)
                }
            }.value
            work.prompt = said.0
            work.reply = said.1
        }
        return (work, top)
    }
}
