import Foundation

/// The way back from the last thing Overgit did to HEAD or a branch
/// (GIT-N8): a pull, merge, rebase, cherry-pick, revert, reset or history
/// edit moved the branch — Undo puts it back where it was; a branch
/// deleted is made again at its commit; a stash dropped is stored again.
/// One at a time, the newest; in memory only. Pure.
package struct OvergitUndo: Equatable {
    package enum Kind: Equatable {
        /// `branch` (nil: detached) moved from `from` to `to`.
        case moved(branch: String?, from: String, to: String)
        /// A branch deleted at `sha`.
        case deletedBranch(name: String, sha: String)
        /// A stash dropped: its commit and message.
        case droppedStash(sha: String, message: String)
    }

    package let kind: Kind
    /// What was done, as the overview's row says it: "Undo Reset".
    package let what: String

    package init(_ kind: Kind, what: String) {
        self.kind = kind
        self.what = what
    }

    /// The overview's row.
    package var title: String { "Undo \(what)" }

    /// Whether it can still be undone as it stands: the branch where the
    /// command left it — another move since would be thrown away.
    package func stillApplies(branch: String?, head: String?) -> Bool {
        switch kind {
        case .moved(let moved, _, let to): moved == branch && head == to
        case .deletedBranch, .droppedStash: true
        }
    }

    /// The git command that undoes it. A move is `reset --keep`: changes in
    /// the files are kept, and git refuses rather than lose one.
    package var arguments: [String] {
        switch kind {
        case .moved(_, let from, _): ["reset", "--keep", from]
        case .deletedBranch(let name, let sha): ["branch", name, sha]
        case .droppedStash(let sha, let message): ["stash", "store", "-m", message, sha]
        }
    }

    /// What the question says before a move is undone over uncommitted changes.
    package func question(branch: String?) -> (title: String, detail: String) {
        let name = branch ?? "HEAD"
        guard case .moved(_, let from, _) = kind else { return (title, "") }
        return (
            "\(title) on \(name)?",
            "\(name) goes back to \(String(from.prefix(7))), where it was before. Uncommitted changes are kept; git refuses if one of them would be lost.\n\nEquals: git \(arguments.joined(separator: " "))"
        )
    }

    /// The one-line name of a command that moves HEAD, nil for one that doesn't.
    package static func what(_ command: OvergitCommand) -> String? {
        switch command {
        case .pull: "Pull"
        case .merge(let ref): "Merge of \(ref)"
        case .rebase(let onto): "Rebase onto \(onto)"
        case .cherryPick(let commit): "Cherry-Pick of \(commit.shortSHA)"
        case .revert(let commit): "Revert of \(commit.shortSHA)"
        case .reset(let commit, _): "Reset to \(commit.shortSHA)"
        case .resetHere(let sha): "Reset to \(String(sha.prefix(7)))"
        case .editHistory(let commit, _): "Edit of \(commit.shortSHA)"
        case .continueOperation: "Continue"
        default: nil
        }
    }

    /// The SHA HEAD names, and the branch it is on: what a move is measured by.
    package static let headArguments = ["rev-parse", "--verify", "-q", "HEAD"]
}

/// One line of HEAD's reflog: where HEAD was, and what moved it there.
package struct ReflogEntry: Identifiable, Equatable {
    package let sha: String
    package let shortSHA: String
    /// `HEAD@{3}`.
    package let selector: String
    /// git's own words: `reset: moving to HEAD~1`, `commit: Fix the thing`.
    package let subject: String
    package let relative: String

    package var id: String { selector }

    package static func arguments(limit: Int = 50) -> [String] {
        ["reflog", "show", "-n", "\(limit)", "--format=%H%x00%h%x00%gd%x00%gs%x00%cr", "HEAD", "--"]
    }

    package static func parse(_ output: String) -> [ReflogEntry] {
        output.split(separator: "\n").compactMap { line in
            let fields = line.split(separator: "\0", omittingEmptySubsequences: false).map(String.init)
            guard fields.count >= 5, fields[0].count >= 7 else { return nil }
            return ReflogEntry(sha: fields[0], shortSHA: fields[1], selector: fields[2], subject: fields[3], relative: fields[4])
        }
    }
}
