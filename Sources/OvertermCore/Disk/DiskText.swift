import Foundation

/// What Tab Info's Disk section says (design 6.3), pure: the header, a
/// class's row, the volume's line, the agents' lines.
package enum DiskText {
    /// "5.2 GB · frees about 4.9 GB · 12,034 files": "frees" only where it
    /// differs from the size by more than 5%; "≥" for a partial read.
    package static func header(total: Int64, frees: Int64?, files: Int, partial: Bool) -> String {
        var words = (partial ? "≥ " : "") + DiskBytes.text(total)
        if !partial, let said = DiskBytes.frees(frees, of: total) { words += " · " + said }
        return words + " · " + files.formatted(.number.locale(Locale(identifier: "en_US"))) + " files"
    }

    /// A class's row, its folders named: ".next, node_modules/.cache".
    package static func folders(_ row: DiskClassReport.Row) -> String {
        row.folders.joined(separator: ", ")
    }

    /// "Macintosh HD: 40 GB available of 994 GB".
    package static func volume(_ space: DiskSpace?, name: String?) -> String? {
        guard let space else { return nil }
        return (name.map { $0 + ": " } ?? "") + space.said
    }
}

/// What the agents hold for a checkout (design 6.3, by agent): Claude's
/// transcripts of it, and the worktrees New Task made from it.
package struct DiskAgentLines: Equatable, Sendable {
    package var worktrees: Int
    package var worktreesSize: DiskTotal?
    package var transcripts: DiskTotal?
    package var transcriptsExist = false

    package init(worktrees: Int, worktreesSize: DiskTotal? = nil, transcripts: DiskTotal? = nil, transcriptsExist: Bool = false) {
        self.worktrees = worktrees
        self.worktreesSize = worktreesSize
        self.transcripts = transcripts
        self.transcriptsExist = transcriptsExist
    }

    package static func transcriptsKey(_ checkout: String) -> String { "claude:" + checkout }
    package static func worktreesKey(_ checkout: String) -> String { "agentWorktrees:" + checkout }

    /// The section's lines; none when the agents hold nothing here.
    package var lines: [String] {
        var out: [String] = []
        if transcriptsExist {
            out.append("Claude's transcripts for this checkout: " + (transcripts.map { Self.size($0) } ?? "measuring…"))
        }
        if worktrees > 0 {
            var line = "Made by an agent: \(worktrees) worktree\(worktrees == 1 ? "" : "s")"
            if let worktreesSize { line += ", " + Self.size(worktreesSize) }
            out.append(line)
        }
        return out
    }

    private static func size(_ total: DiskTotal) -> String { (total.partial || total.unreadable > 0 ? "≥ " : "") + DiskBytes.text(total.bytes) }
}
