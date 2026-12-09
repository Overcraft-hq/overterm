import Foundation

/// Archive Task and Restore (#61): a task's worktree removed with its git
/// state kept — its branch, never deleted, and what wasn't committed
/// committed to it only when the person ticks that — and its record kept
/// as archived, with the task's text, agent and conversation; Restore puts
/// a worktree back on that branch, at its old place or a free one, runs
/// the repository's setup as New Task does, and opens its tab again. Never
/// a stash: the stash is the repository's, shared by every worktree.
/// Pure.
package enum TaskArchive {
    /// What Archive Task reads of the worktree before it asks.
    package struct Facts: Equatable, Sendable {
        package var name: String
        package var branch: String?
        package var isMain: Bool
        /// `git status --porcelain`'s lines: tracked changes and untracked
        /// files, not ignored ones.
        package var uncommitted: Int
        /// The repository's archive command, if it has one.
        package var archiveCommand: String?
        /// What removing its worktree gives back (design 6.3); nil: not read.
        package var frees: String?

        package init(name: String, branch: String?, isMain: Bool = false, uncommitted: Int = 0, archiveCommand: String? = nil, frees: String? = nil) {
            self.frees = frees
            self.name = name
            self.branch = branch
            self.isMain = isMain
            self.uncommitted = uncommitted
            self.archiveCommand = archiveCommand
        }
    }

    /// Why it can't be archived as asked, or nil. `commit`: the sheet's
    /// box, ticked.
    package static func refusal(_ facts: Facts, commit: Bool) -> String? {
        if facts.isMain { return "The main checkout is never archived: it isn't a task's worktree." }
        guard facts.branch != nil else { return "“\(facts.name)” is on a detached HEAD: there is no branch to keep its work on." }
        if facts.uncommitted > 0, !commit {
            return
                "“\(facts.name)” has \(files(facts.uncommitted)) not committed. Commit them first, or tick “Commit them to \(facts.branch ?? "its branch")” — they would be lost with the worktree."
        }
        return nil
    }

    /// The question's words.
    package static func question(_ facts: Facts) -> (title: String, detail: String) {
        var detail = "Removes its worktree. Its branch \(facts.branch ?? "") is kept, and the task stays on the board as archived, to restore later."
        if let frees = facts.frees { detail += " " + frees }
        if let command = facts.archiveCommand { detail += " First “\(command)” runs in a tab of it." }
        if facts.uncommitted > 0 {
            detail += " It has \(files(facts.uncommitted)) not committed: tick the box to commit them to the branch, or cancel and commit them yourself."
        }
        return ("Archive “\(facts.name)”?", detail)
    }

    /// The box's words, nil when there is nothing to commit.
    package static func commitBox(_ facts: Facts) -> String? {
        guard facts.uncommitted > 0, let branch = facts.branch else { return nil }
        return "Commit its \(files(facts.uncommitted)) to \(branch) first"
    }

    /// The commit's message when the box is ticked.
    package static func commitMessage(_ record: TaskRecord?) -> String {
        let title = record?.title ?? ""
        return title.isEmpty ? "Work in progress, archived by Overterm" : "Work in progress: \(title)\n\nArchived by Overterm; restore the task to go on."
    }

    /// Where Restore puts the worktree: its old place when nothing is
    /// there, else the first of `<old>-2`, `<old>-3`… that is free.
    package static func restorePath(original: String, exists: (String) -> Bool) -> String {
        guard exists(original) else { return original }
        for n in 2...99 where !exists("\(original)-\(n)") { return "\(original)-\(n)" }
        return "\(original)-\(UUID().uuidString.prefix(8))"
    }

    private static func files(_ count: Int) -> String { count == 1 ? "1 file" : "\(count) files" }
}
