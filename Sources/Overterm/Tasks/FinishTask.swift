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
        /// The repository's archive command and how far it got; nil when
        /// the repository has none (#61).
        package var archive: ArchiveScript?
        /// What removing it gives back, from the census's reading (design
        /// 6.3): "Frees about 3.9 GB; 3.2 GB of it build output."; nil
        /// while not read.
        package var frees: String?

        package init(
            name: String, path: String, branch: String? = nil, isMain: Bool = false, base: String? = nil, ahead: Int? = nil, files: Int = 0,
            insertions: Int = 0, deletions: Int = 0, pullRequest: PullRequestSummary? = nil, merged: String? = nil, tabs: [String] = [],
            working: Int = 0, stack: String? = nil, stackUp: Bool = false, archive: ArchiveScript? = nil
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
            self.archive = archive
        }

        package var hasWork: Bool { (ahead ?? 0) > 0 || files > 0 }
    }

    /// The repository's archive command, typed in a tab of the worktree
    /// before it is removed: run, skipped, or failed and gone on from.
    package struct ArchiveScript: Equatable, Sendable {
        package var command: String
        package var state: ArchiveState

        package init(command: String, state: ArchiveState = .notRun) {
            self.command = command
            self.state = state
        }
    }

    package enum ArchiveState: Equatable, Sendable {
        case notRun
        /// Typed in its tab; its end not heard yet.
        case running
        /// Its exit code, nil when the shell didn't say one.
        case finished(exit: Int?)
        /// Its tab closed before it ended.
        case stopped
        case skipped
        /// It failed, and the person went on anyway.
        case wentOn

        /// Whether removing the worktree may go ahead.
        package var allowsRemoval: Bool {
            switch self {
            case .finished(let exit): exit == nil || exit == 0
            case .skipped, .wentOn: true
            case .notRun, .running, .stopped: false
            }
        }

        /// It ended badly: a non-zero exit, or its tab closed first.
        package var failed: Bool {
            switch self {
            case .finished(let exit): exit.map { $0 != 0 } ?? false
            case .stopped: true
            default: false
            }
        }
    }

    package enum Step: String, CaseIterable, Identifiable, Sendable {
        case review, pullRequest, stack, archive, tabs, worktree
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
        /// A second button's words — Skip, Go On Anyway; nil for none.
        package var secondary: String? = nil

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
    /// The archive step only where the repository has an archive command.
    package static func rows(_ facts: Facts) -> [Row] {
        Step.allCases.filter { $0 != .archive || facts.archive != nil }.map { row($0, facts) }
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

        case .archive:
            return archiveRow(facts)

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
            if let archive = facts.archive, !archive.state.allowsRemoval {
                let why =
                    archive.state.failed
                    ? "Its archive command failed: run it again, or go on anyway." : "Run its archive command first, or skip it."
                return Row(step: step, title: "The worktree", detail: why, state: .blocked, button: nil, destroys: false)
            }
            var detail = "Deletes \(facts.path)." + (facts.frees.map { " " + $0 } ?? "")
            if facts.files > 0 { detail += " Its \(files(facts.files)) not committed go with it: asked again, with Force." }
            detail += facts.branch.map { " The branch \($0) is kept." } ?? ""
            return Row(step: step, title: "The worktree", detail: detail, state: .todo, button: "Remove Worktree…", destroys: true)
        }
    }

    /// The archive step's row: what it types, and where it got.
    private static func archiveRow(_ facts: Facts) -> Row {
        let title = "Its archive command"
        guard let archive = facts.archive else {
            return Row(step: .archive, title: title, detail: "None is set for this repository.", state: .done, button: nil, destroys: false)
        }
        let command = "“\(archive.command)”"
        switch archive.state {
        case .notRun:
            return Row(
                step: .archive, title: title, detail: "\(command), typed in a new tab in the worktree before it is removed. Its output stays in that tab.",
                state: .todo, button: "Run", destroys: false, secondary: "Skip")
        case .running:
            return Row(
                step: .archive, title: title, detail: "\(command) is running in its tab.", state: .todo, button: nil, destroys: false, secondary: "Skip")
        case .finished(let exit) where exit == nil || exit == 0:
            let said = exit == nil ? "Finished" : "Finished (exit 0)"
            return Row(step: .archive, title: title, detail: "\(said): its output is in its tab.", state: .done, button: nil, destroys: false)
        case .finished(let exit):
            return Row(
                step: .archive, title: title, detail: "\(command) failed (exit \(exit ?? 0)): its output is in its tab. The worktree stays until you run it again or go on.",
                state: .todo, button: "Run Again", destroys: false, secondary: "Go On Anyway")
        case .stopped:
            return Row(
                step: .archive, title: title, detail: "Its tab closed before \(command) ended. The worktree stays until you run it again or go on.",
                state: .todo, button: "Run Again", destroys: false, secondary: "Go On Anyway")
        case .skipped:
            return Row(step: .archive, title: title, detail: "Skipped.", state: .done, button: nil, destroys: false)
        case .wentOn:
            return Row(step: .archive, title: title, detail: "It failed; you went on anyway.", state: .done, button: nil, destroys: false)
        }
    }

    private static func commits(_ count: Int) -> String { count == 1 ? "1 commit" : "\(count) commits" }
    private static func files(_ count: Int) -> String { count == 1 ? "1 file" : "\(count) files" }
}
