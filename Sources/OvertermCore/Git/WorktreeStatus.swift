import Foundation

/// What a worktree's own git says of it (GIT-N6): how far it is from the
/// base, what it hasn't committed, how old its last commit is. Read by
/// `WorktreeModel.readStatuses` only while Overgit's Worktrees shows;
/// parsed and said here, pure.
package struct WorktreeStatus: Equatable, Sendable {
    /// Commits it has that the base hasn't, and the other way round; nil
    /// when there is no base to count against (detached, no base found).
    package var ahead: Int?
    package var behind: Int?
    /// Tracked changes not committed, against HEAD (`git diff --shortstat HEAD`).
    package var files = 0
    package var insertions = 0
    package var deletions = 0
    package var lastCommit: Date?
    /// The base it was counted against (`origin/main`).
    package var base: String?

    package init(
        ahead: Int? = nil, behind: Int? = nil, files: Int = 0, insertions: Int = 0, deletions: Int = 0, lastCommit: Date? = nil, base: String? = nil
    ) {
        self.ahead = ahead
        self.behind = behind
        self.files = files
        self.insertions = insertions
        self.deletions = deletions
        self.lastCommit = lastCommit
        self.base = base
    }

    /// `git rev-list --left-right --count <base>...HEAD`: the base's side
    /// first (behind), then HEAD's (ahead).
    package static func parseLeftRight(_ output: String) -> (behind: Int, ahead: Int)? {
        let parts = output.split(whereSeparator: { $0 == "\t" || $0 == " " || $0 == "\n" }).compactMap { Int($0) }
        guard parts.count == 2 else { return nil }
        return (parts[0], parts[1])
    }

    /// `git diff --shortstat`: " 3 files changed, 10 insertions(+), 2 deletions(-)",
    /// any part left out when it is zero; empty when nothing changed.
    package static func parseShortstat(_ output: String) -> (files: Int, insertions: Int, deletions: Int) {
        var files = 0
        var insertions = 0
        var deletions = 0
        for part in output.split(separator: ",") {
            let words = part.split(separator: " ")
            guard let number = words.first.flatMap({ Int($0) }), words.count > 1 else { continue }
            let kind = words[1]
            if kind.hasPrefix("file") {
                files = number
            } else if kind.hasPrefix("insertion") {
                insertions = number
            } else if kind.hasPrefix("deletion") {
                deletions = number
            }
        }
        return (files, insertions, deletions)
    }

    /// `git log -1 --format=%ct`: the commit time in seconds.
    package static func parseCommitTime(_ output: String) -> Date? {
        TimeInterval(output.trimmingCharacters(in: .whitespacesAndNewlines)).map { Date(timeIntervalSince1970: $0) }
    }

    package var isDirty: Bool { files > 0 }

    /// The row's line: "↑3 ↓5 · +12 −4 · 2h". What is unknown is left out,
    /// never guessed; level with the base and clean, "level with main".
    package func summary(now: Date) -> String {
        var parts: [String] = []
        if let ahead, let behind {
            if ahead == 0 && behind == 0 {
                parts.append("level with \(Self.shortBase(base))")
            } else {
                parts.append([ahead > 0 ? "↑\(ahead)" : nil, behind > 0 ? "↓\(behind)" : nil].compactMap { $0 }.joined(separator: " "))
            }
        }
        if isDirty { parts.append("+\(insertions) −\(deletions)") }
        if let lastCommit { parts.append(Self.age(of: lastCommit, now: now)) }
        return parts.joined(separator: " · ")
    }

    /// The same, said in words for its tooltip.
    package func help(now: Date) -> String {
        var lines: [String] = []
        if let ahead, let behind, let base {
            lines.append("\(ahead) commit\(ahead == 1 ? "" : "s") ahead of \(base), \(behind) behind")
        }
        lines.append(isDirty ? "\(files) file\(files == 1 ? "" : "s") changed, not committed: +\(insertions) −\(deletions)" : "Nothing uncommitted")
        if let lastCommit { lines.append("Last commit \(Self.age(of: lastCommit, now: now)) ago") }
        return lines.joined(separator: "\n")
    }

    package static func shortBase(_ base: String?) -> String {
        guard let base else { return "base" }
        return base.hasPrefix("origin/") ? String(base.dropFirst(7)) : base
    }

    /// "now", "12m", "3h", "5d", "8w": an age at a glance.
    package static func age(of date: Date, now: Date) -> String {
        let seconds = max(0, now.timeIntervalSince(date))
        switch seconds {
        case ..<60: return "now"
        case ..<3600: return "\(Int(seconds / 60))m"
        case ..<86_400: return "\(Int(seconds / 3600))h"
        case ..<(14 * 86_400): return "\(Int(seconds / 86_400))d"
        default: return "\(Int(seconds / (7 * 86_400)))w"
        }
    }
}

/// Why a worktree is listed first (GIT-N6): what needs you, worst first.
package enum WorktreeAttention: Int, Comparable, Sendable {
    /// Its agent asks something.
    case agentWaiting = 0
    /// Its pull request's checks failed.
    case checksFailed = 1
    /// A reviewer asked for changes.
    case changesRequested = 2
    case none = 9

    package static func < (a: WorktreeAttention, b: WorktreeAttention) -> Bool { a.rawValue < b.rawValue }

    package var said: String? {
        switch self {
        case .agentWaiting: "agent waiting"
        case .checksFailed: "checks failed"
        case .changesRequested: "changes requested"
        case .none: nil
        }
    }

    /// The worktrees in the order the section lists them: what needs you
    /// first, worst first; the rest as git lists them (the main one first).
    package static func ordered<Item>(_ items: [Item], attention: (Item) -> WorktreeAttention) -> [Item] {
        items.enumerated().sorted { a, b in
            let (x, y) = (attention(a.element), attention(b.element))
            return x != y ? x < y : a.offset < b.offset
        }.map(\.element)
    }
}
