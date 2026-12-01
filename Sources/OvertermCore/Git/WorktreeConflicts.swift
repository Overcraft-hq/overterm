import Foundation

/// Would two branches conflict if merged (GIT-N7)? Asked of
/// `git merge-tree --write-tree` — a merge made in git's object store,
/// never in a checkout — by `WorktreeModel.readStatuses`, only while
/// Overgit's Worktrees shows. Parsed and said here, pure.
package enum WorktreeConflicts {
    /// `merge-tree --write-tree` came with git 2.38.
    package static let minimumGit = (major: 2, minor: 38)

    /// The command: names only, NUL-separated, no messages.
    package static func arguments(_ ours: String, _ theirs: String) -> [String] {
        ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", ours, theirs]
    }

    /// `git version`'s "git version 2.39.3 (Apple Git-146)" → (2, 39).
    package static func version(_ output: String) -> (major: Int, minor: Int)? {
        guard let word = output.split(whereSeparator: \.isWhitespace).first(where: { $0.first?.isNumber == true }) else { return nil }
        let parts = word.split(separator: ".").map { Int($0) }
        guard parts.count >= 2, let major = parts[0], let minor = parts[1] else { return nil }
        return (major, minor)
    }

    /// Whether that git can say; nil when its version couldn't be read.
    package static func supported(_ output: String) -> Bool? {
        version(output).map { ($0.major, $0.minor) >= (minimumGit.major, minimumGit.minor) }
    }

    /// What the row says when it can't: git too old.
    package static func unsupported(version output: String) -> String {
        let said = version(output).map { "\($0.major).\($0.minor)" } ?? "unknown"
        return "Conflict check needs git \(minimumGit.major).\(minimumGit.minor) or later (this is \(said))"
    }

    /// Its answer (`-z --name-only --no-messages`): the merged tree's id,
    /// then each conflicted file once. Exit 0 or 1 alike — git exits 1 for
    /// an argument it can't merge too, with nothing on stdout — so the
    /// tree's id decides: no id, no answer (nil), never "clean".
    package static func parse(_ output: String) -> [String]? {
        var fields = output.split(separator: "\0", omittingEmptySubsequences: true).map(String.init)
        guard let first = fields.first?.trimmingCharacters(in: .whitespacesAndNewlines),
            first.count >= 40, first.allSatisfy(\.isHexDigit)
        else { return nil }
        fields.removeFirst()
        var seen = Set<String>()
        return fields.map { $0.trimmingCharacters(in: .newlines) }.filter { !$0.isEmpty && seen.insert($0).inserted }
    }

    /// The branches checked against each other, every pair once, in order,
    /// `limit` at most: a dozen worktrees are 66 pairs, so only the first
    /// ones are paired.
    package static func pairs(_ branches: [String], limit: Int) -> [(String, String)] {
        var result: [(String, String)] = []
        for i in branches.indices {
            for j in branches.indices where j > i {
                guard result.count < limit else { return result }
                result.append((branches[i], branches[j]))
            }
        }
        return result
    }

    /// A cache key: the two tips, in either order — a pair's answer stands
    /// until either branch moves.
    package static func key(_ a: String, _ b: String) -> String { a < b ? "\(a) \(b)" : "\(b) \(a)" }
}

/// One branch a worktree's would conflict with, and in which files.
package struct WorktreeConflict: Equatable, Sendable {
    /// The other side: the base (`main`) or another worktree's branch.
    package var other: String
    package var files: [String]
    package var isBase: Bool

    package init(other: String, files: [String], isBase: Bool) {
        self.other = other
        self.files = files
        self.isBase = isBase
    }

    /// "conflicts with main in auth.swift", "… in auth.swift +2",
    /// "… with main, feat/login": the base first.
    package static func summary(_ conflicts: [WorktreeConflict]) -> String? {
        let ordered = conflicts.sorted { $0.isBase && !$1.isBase }
        guard let first = ordered.first else { return nil }
        let others = ordered.map { $0.isBase ? WorktreeStatus.shortBase($0.other) : $0.other }
        if ordered.count == 1 {
            let name = first.files.first.map { ($0 as NSString).lastPathComponent }
            let more = first.files.count > 1 ? " +\(first.files.count - 1)" : ""
            return "conflicts with \(others[0])" + (name.map { " in \($0)\(more)" } ?? "")
        }
        return "conflicts with " + others.joined(separator: ", ")
    }

    /// The same in full for its tooltip, and what it can't see.
    package static func help(_ conflicts: [WorktreeConflict]) -> String {
        let ordered = conflicts.sorted { $0.isBase && !$1.isBase }
        var lines = ordered.map { conflict in
            let shown = conflict.files.prefix(8).joined(separator: ", ")
            let more = conflict.files.count > 8 ? " and \(conflict.files.count - 8) more" : ""
            return "Merging with \(conflict.other) would conflict in \(shown)\(more)"
        }
        lines.append(uncommittedNote)
        return lines.joined(separator: "\n")
    }

    /// What a trial merge can't see.
    package static let uncommittedNote = "Committed work only: uncommitted changes aren't compared."
}
