import Foundation

/// Finish Task (AGT-N2): one place to wind a worktree's task down, in the
/// order it is done — review its changes, its pull request, take its
/// compose stack down, close its tabs, remove the worktree. What each step
/// says, and whether it is still to do, from what is read of the worktree.
/// Pure: the steps act through the verbs that already exist, each asking
/// as it always has; nothing here deletes anything.
package enum FinishTask {
    /// What is known of the worktree, read when the pane opens and again
    /// after each step.
    package struct Facts: Equatable {
        package var name: String
        package var path: String
        package var branch: String?
        package var isMain: Bool
        /// What `ahead` was counted against (`origin/main`).
        package var base: String?
        /// Commits the base hasn't; nil when there is no base.
        package var ahead: Int?
        /// Tracked changes not committed.
        package var files: Int
        package var insertions: Int
        package var deletions: Int
        package var pullRequest: PullRequestSummary?
        /// Why it counts as merged ("merged into main"), nil when it doesn't.
        package var merged: String?
        /// The titles of the tabs open in it.
        package var tabs: [String]
        /// How many of those have an agent at work.
        package var working: Int
        /// Its compose stack, as the rail says it ("stack 3/4 up"); nil
        /// without one.
        package var stack: String?
        /// Whether any of the stack's containers is up.
        package var stackUp: Bool

        package init(
            name: String, path: String, branch: String? = nil, isMain: Bool = false, base: String? = nil, ahead: Int? = nil, files: Int = 0,
            insertions: Int = 0, deletions: Int = 0, pullRequest: PullRequestSummary? = nil, merged: String? = nil, tabs: [String] = [],
            working: Int = 0, stack: String? = nil, stackUp: Bool = false
        ) {
            self.name = name
            self.path = path
            self.branch = branch
            self.isMain = isMain
            self.base = base
            self.ahead = ahead
            self.files = files
            self.insertions = insertions
            self.deletions = deletions
            self.pullRequest = pullRequest
            self.merged = merged
            self.tabs = tabs
            self.working = working
            self.stack = stack
            self.stackUp = stackUp
        }

        package var hasWork: Bool { (ahead ?? 0) > 0 || files > 0 }
    }

    package enum Step: String, CaseIterable, Identifiable, Sendable {
        case review, pullRequest, stack, tabs, worktree
        package var id: String { rawValue }
    }

    package enum State: Equatable {
        /// Still to do: its button acts.
        case todo
        /// Done, or nothing to do: the reason said.
        case done
        /// Can't be done yet or here: why.
        case blocked
    }

    package struct Row: Equatable, Identifiable {
        package let step: Step
        package let title: String
        package let detail: String
        package let state: State
        /// The button's words; nil for none.
        package let button: String?
        /// Whether its button destroys something (asked first, always).
        package let destroys: Bool

        package var id: Step { step }
    }

    /// One line under the worktree's name: its branch, how far it is from
    /// its base, what isn't committed.
    package static func headline(_ facts: Facts) -> String {
        var parts: [String] = [facts.branch ?? "detached HEAD"]
        if let ahead = facts.ahead, let base = facts.base {
            parts.append(ahead == 0 ? "nothing ahead of \(base)" : "\(commits(ahead)) ahead of \(base)")
        }
        if facts.files > 0 { parts.append("\(files(facts.files)) not committed (+\(facts.insertions) −\(facts.deletions))") }
        if let merged = facts.merged { parts.append(merged) }
        return parts.joined(separator: " · ")
    }

    /// The steps, in the order they are done.
    package static func rows(_ facts: Facts) -> [Row] {
        Step.allCases.map { row($0, facts) }
    }

    /// The first step still to do: the one the pane points at.
    package static func next(_ facts: Facts) -> Step? {
        rows(facts).first { $0.state == .todo }?.step
    }

    package static func row(_ step: Step, _ facts: Facts) -> Row {
        switch step {
        case .review:
            guard facts.hasWork else {
                return Row(step: step, title: "Review its changes", detail: "Nothing to review: no commits ahead and nothing changed.", state: .done, button: nil, destroys: false)
            }
            var said: [String] = []
            if let ahead = facts.ahead, ahead > 0 { said.append("\(commits(ahead)) since \(facts.base ?? "its base")") }
            if facts.files > 0 { said.append("\(files(facts.files)) not committed") }
            return Row(step: step, title: "Review its changes", detail: said.joined(separator: ", ") + ", in a review tab.", state: .todo, button: "Review", destroys: false)

        case .pullRequest:
            if let pr = facts.pullRequest {
                let state: String =
                    switch pr.state {
                    case .open: "open"
                    case .draft: "a draft"
                    case .merged: "merged"
                    case .closed: "closed"
                    }
                let ci: String =
                    switch pr.checks.overall {
                    case .none: ""
                    case .passing: ", checks passing"
                    case .failing: ", \(pr.checks.failed) check\(pr.checks.failed == 1 ? "" : "s") failing"
                    case .pending: ", checks running"
                    }
                let finished = pr.state == .merged || pr.state == .closed
                return Row(
                    step: step, title: "Pull request #\(pr.number)", detail: "\(pr.title) — \(state)\(ci).", state: finished ? .done : .todo,
                    button: "Show", destroys: false)
            }
            if facts.isMain || facts.branch == nil {
                return Row(
                    step: step, title: "Pull request", detail: facts.isMain ? "The main checkout opens none." : "Detached HEAD: no branch to open one for.",
                    state: .blocked, button: nil, destroys: false)
            }
            if let merged = facts.merged {
                return Row(step: step, title: "Pull request", detail: "None needed: \(merged).", state: .done, button: nil, destroys: false)
            }
            guard (facts.ahead ?? 0) > 0 else {
                return Row(
                    step: step, title: "Pull request", detail: "No commits to open one for" + (facts.files > 0 ? " — commit first." : "."), state: .blocked,
                    button: nil, destroys: false)
            }
            return Row(
                step: step, title: "Pull request", detail: "None yet for \(facts.branch ?? "its branch"): pushed if it isn't, then opened.", state: .todo,
                button: "Create Pull Request…", destroys: false)

        case .stack:
            guard let stack = facts.stack else {
                return Row(step: step, title: "Its compose stack", detail: "None runs from it.", state: .done, button: nil, destroys: false)
            }
            guard facts.stackUp else {
                return Row(step: step, title: "Its compose stack", detail: "Down (\(stack)).", state: .done, button: nil, destroys: false)
            }
            return Row(
                step: step, title: "Its compose stack", detail: "\(stack.prefix(1).uppercased() + stack.dropFirst()): docker compose down, in a tab. Its volumes stay.",
                state: .todo, button: "Take Down…", destroys: true)

        case .tabs:
            guard !facts.tabs.isEmpty else {
                return Row(step: step, title: "Its tabs", detail: "No tab is open in it.", state: .done, button: nil, destroys: false)
            }
            let count = facts.tabs.count
            var detail = count == 1 ? "“\(facts.tabs[0])” is open in it." : "\(count) tabs are open in it."
            if facts.working > 0 { detail += facts.working == 1 ? " Its agent is still working." : " \(facts.working) agents are still working." }
            return Row(step: step, title: "Its tabs", detail: detail, state: .todo, button: count == 1 ? "Close Tab…" : "Close \(count) Tabs…", destroys: true)

        case .worktree:
            if facts.isMain {
                return Row(step: step, title: "The worktree", detail: "The main checkout is never removed here.", state: .blocked, button: nil, destroys: false)
            }
            if !facts.tabs.isEmpty {
                return Row(step: step, title: "The worktree", detail: "Close its tabs first: a shell would be left in a deleted folder.", state: .blocked, button: nil, destroys: false)
            }
            var detail = "Deletes \(facts.path)."
            if facts.files > 0 { detail += " Its \(files(facts.files)) not committed go with it: asked again, with Force." }
            detail += facts.branch.map { " The branch \($0) is kept." } ?? ""
            return Row(step: step, title: "The worktree", detail: detail, state: .todo, button: "Remove Worktree…", destroys: true)
        }
    }

    private static func commits(_ count: Int) -> String { count == 1 ? "1 commit" : "\(count) commits" }
    private static func files(_ count: Int) -> String { count == 1 ? "1 file" : "\(count) files" }
}
