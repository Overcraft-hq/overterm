import Foundation

/// An earlier commit of the current branch edited without a terminal
/// (GIT-G13): its message reworded, squashed or fixed up into an older one,
/// or dropped. Done by `git rebase -i` over a todo written here, handed to
/// git as its sequence editor — never an editor someone has to close.
///
/// Pure: what to ask git, the todo, and which commits the branch is.
package enum OvergitHistoryEdit: Equatable {
    /// A new message, asked for.
    case reword
    /// Into its parent, both messages kept, the parent's first.
    case squashIntoParent
    /// Into `into` (an older commit of the branch), that commit's message kept.
    case fixup(into: String)
    /// Out of the branch.
    case drop

    /// The menu's words.
    package func title(_ commit: Commit) -> String {
        switch self {
        case .reword: "Reword \(commit.shortSHA)"
        case .squashIntoParent: "Squash \(commit.shortSHA) into its parent"
        case .fixup(let into): "Fix up \(commit.shortSHA) into \(String(into.prefix(7)))"
        case .drop: "Drop \(commit.shortSHA)"
        }
    }

    /// The oldest commit the edit changes: the rebase starts at its parent.
    package func oldest(_ commit: Commit) -> String? {
        switch self {
        case .reword, .drop: commit.sha
        case .squashIntoParent: commit.parents.first
        case .fixup(let into): into
        }
    }

    /// The commits from `base` (excluded; nil: from the root) to HEAD, oldest
    /// first, each with its parents — a merge among them is refused.
    package static func rangeArguments(base: String?) -> [String] {
        ["rev-list", "--reverse", "--topo-order", "--parents", base.map { "\($0)..HEAD" } ?? "HEAD"]
    }

    /// Those of them no remote branch has.
    package static func unpushedArguments(base: String?) -> [String] {
        ["rev-list", "--count", "HEAD"] + (base.map { ["^\($0)"] } ?? []) + ["--not", "--remotes"]
    }

    /// A commit's parent, or nothing for a root commit (exit 0 either way).
    package static func parentArguments(_ sha: String) -> [String] { ["rev-list", "--parents", "-n", "1", sha] }

    /// A commit's whole message.
    package static func messageArguments(_ sha: String) -> [String] { ["log", "-1", "--format=%B", sha] }

    /// rev-list's `sha parent…` lines → the shas, or nil when one is a merge:
    /// a todo of picks would flatten it.
    package static func linear(_ output: String) -> [String]? {
        var shas: [String] = []
        for line in output.split(separator: "\n") {
            let words = line.split(separator: " ")
            guard let sha = words.first else { continue }
            guard words.count <= 2 else { return nil }
            shas.append(String(sha))
        }
        return shas
    }

    /// The rebase, from `base` or the root; `--autostash` so changes in the
    /// files neither stop it nor are lost.
    package static func rebaseArguments(base: String?) -> [String] {
        ["rebase", "--interactive", "--autostash", "--no-autosquash"] + (base.map { [$0] } ?? ["--root"])
    }

    /// The environment the rebase runs with: the todo copied over git's own,
    /// and no editor for anything else.
    package static func environment(todo: URL) -> [String: String] {
        ["GIT_SEQUENCE_EDITOR": "cp \(shellQuoted(todo.path))", "GIT_EDITOR": "true"]
    }

    /// The amend a reword or squash runs right after its commit, the message from `file`.
    package static func amendCommand(message file: URL) -> String {
        "git commit --amend --allow-empty --cleanup=strip -F \(shellQuoted(file.path))"
    }

    /// The todo: `commits` oldest first (from `linear`); nil when `commit`
    /// (or the commit to fix up into) isn't among them, or the edit can't be done there.
    package func todo(commit: String, commits: [String], amend: String?) -> String? {
        guard let index = commits.firstIndex(of: commit) else { return nil }
        var lines = commits.map { "pick \($0)" }
        switch self {
        case .reword:
            guard let amend else { return nil }
            lines.insert("exec \(amend)", at: index + 1)
        case .drop:
            lines[index] = "drop \(commit)"
        case .squashIntoParent:
            guard index > 0, let amend else { return nil }
            lines[index] = "fixup \(commit)"
            lines.insert("exec \(amend)", at: index + 1)
        case .fixup(let into):
            guard let target = commits.firstIndex(of: into), target < index else { return nil }
            lines.remove(at: index)
            lines.insert("fixup \(commit)", at: target + 1)
        }
        return lines.joined(separator: "\n") + "\n"
    }

    /// A squash's message: the parent's, then the commit's.
    package static func squashedMessage(parent: String, commit: String) -> String {
        [parent, commit].map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }.joined(separator: "\n\n") + "\n"
    }

    /// The current branch's commits among those loaded, newest first: from
    /// HEAD's row along first parents. Empty when HEAD isn't loaded.
    package static func branchLine(_ commits: [Commit]) -> [Commit] {
        guard var current = commits.first(where: { $0.refs.contains(where: \.isHead) }) else { return [] }
        let bySHA = Dictionary(commits.map { ($0.sha, $0) }, uniquingKeysWith: { first, _ in first })
        var line = [current]
        while line.count < commits.count, let parent = current.parents.first, let next = bySHA[parent] {
            line.append(next)
            current = next
        }
        return line
    }

    /// What it always asks first: the commits made again after it, and how
    /// many of those a remote already has.
    package func question(_ commit: Commit, branch: String, rewritten: Int, pushed: Int) -> (title: String, detail: String) {
        let what: String
        switch self {
        case .reword: what = "Reword \(commit.shortSHA) on \(branch)?"
        case .squashIntoParent: what = "Squash \(commit.shortSHA) into its parent on \(branch)?"
        case .fixup(let into): what = "Fix up \(commit.shortSHA) into \(String(into.prefix(7))) on \(branch)?"
        case .drop: what = "Drop \(commit.shortSHA) from \(branch)?"
        }
        var detail: String
        switch self {
        case .reword: detail = "Only its message changes."
        case .squashIntoParent: detail = "The two become one commit with both messages."
        case .fixup: detail = "Its changes join that commit, which keeps its own message."
        case .drop: detail = "Its changes leave the branch (“\(commit.subject)”)."
        }
        let commits = rewritten == 1 ? "1 commit is" : "\(rewritten) commits are"
        detail += " \(commits) made again as new ones; changes in the files are put aside and back."
        if pushed > 0 {
            let them = pushed == 1 ? "1 of them is" : "\(pushed) of them are"
            detail += "\n\n\(them) already on a remote: pushing after needs --force, and anyone who has them is left with the old ones."
        }
        return (what, detail)
    }

    private static func shellQuoted(_ text: String) -> String { "'" + text.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'" }
}
