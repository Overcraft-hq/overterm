import Combine
import Foundation

/// The notes vault's branch notes as the rest of the app sees them
/// (NOTE-N1): which branches have one, and each one's open tasks — taken
/// from the index the Notes feature already holds (the shell hands it over
/// at every load), never a read of its own. A branch's note is
/// `Branches/<repo>/<branch>.md` (`BranchNote.path`), `<repo>` the main
/// checkout's folder name. Opening and reading one go through the
/// feature's hooks, so every read and write stays `NoteFiles`'.
@MainActor
package final class BranchNotes: ObservableObject {
    package static let shared = BranchNotes()

    /// Each branch note's vault-relative path, with its open tasks' text.
    @Published package private(set) var notes: [String: [String]] = [:]
    /// Each known checkout's repository name (its main checkout's folder),
    /// by standardized path — from the windows' worktree lists.
    @Published package private(set) var repos: [String: String] = [:]

    /// Each known checkout's main checkout, by the same key: two
    /// repositories may have one name.
    package private(set) var mains: [String: String] = [:]

    /// The note at a vault-relative path, opened in the editor.
    package var open: ((String) -> Void)?
    /// A note's text, read through `NoteFiles` off the main thread.
    package var read: ((String) async -> String?)?

    package init() {}

    /// The index's branch notes, as the feature read them.
    package func update(_ notes: [String: [String]]) {
        if notes != self.notes { self.notes = notes }
    }

    /// A window's worktrees, each named by its main checkout's folder.
    package func noteRepository(_ worktrees: [Worktree]) {
        guard let main = worktrees.first(where: \.isMain) else { return }
        let name = Self.repoName(main: main.path)
        var repos = self.repos
        for worktree in worktrees { repos[TaskRecord.key(worktree.path)] = name }
        for worktree in worktrees { mains[TaskRecord.key(worktree.path)] = TaskRecord.key(main.path) }
        if repos != self.repos { self.repos = repos }
    }

    /// `Branches/<repo>/<branch>.md`, a branch's slashes as dashes. Pure.
    package nonisolated static func path(repo: String, branch: String) -> String {
        func clean(_ name: String) -> String {
            name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-").trimmingCharacters(in: .whitespaces)
        }
        return "Branches/\(clean(repo))/\(clean(branch)).md"
    }

    /// The repository's name in a branch note's path: its main checkout's folder.
    package nonisolated static func repoName(main: URL) -> String { main.standardizedFileURL.lastPathComponent }

    /// The repository a checkout (or a folder in one) belongs to, as the
    /// windows' worktree lists say.
    package func repo(of checkout: URL) -> String? {
        TaskRecord.worktree(containing: TaskRecord.key(checkout), among: Array(repos.keys)).flatMap { repos[$0] }
    }

    /// The note's path, when the branch has one in the loaded index.
    package func note(repo: String?, branch: String?) -> String? {
        guard let repo, let branch, !branch.isEmpty, branch != "HEAD" else { return nil }
        let path = Self.path(repo: repo, branch: branch)
        return notes[path] != nil ? path : nil
    }

    package func note(checkout: URL?, branch: String?) -> String? {
        note(repo: checkout.flatMap { repo(of: $0) }, branch: branch)
    }

    package func openTasks(_ path: String?) -> [String] { path.flatMap { notes[$0] } ?? [] }
}

/// What a branch note offers as an agent's first prompt (NOTE-N1): its
/// "Brief" section when it has one, else the note without its frontmatter
/// and its title heading. Pure.
package enum BranchNoteBrief {
    package static let limit = 8_000

    package static func brief(from text: String) -> String {
        let lines = body(text).components(separatedBy: "\n")
        var level = 0
        var section: [String]?
        var collecting: [String] = []
        var inFence = false
        for line in lines {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") { inFence.toggle() }
            if !inFence, let heading = heading(trimmed) {
                if level > 0, heading.level <= level {
                    section = collecting
                    break
                }
                if level == 0, heading.text.lowercased() == "brief" {
                    level = heading.level
                    continue
                }
            }
            if level > 0 { collecting.append(line) }
        }
        if section == nil, level > 0 { section = collecting }
        var chosen = section ?? lines
        if section == nil,
            let first = chosen.firstIndex(where: { !$0.trimmingCharacters(in: .whitespaces).isEmpty }),
            chosen[first].trimmingCharacters(in: .whitespaces).hasPrefix("# ")
        {
            // No Brief: the note, its title left out.
            chosen.remove(at: first)
        }
        let trimmed = chosen.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.count > limit ? String(trimmed.prefix(limit)) : trimmed
    }

    /// The text after a leading `---` frontmatter block.
    package static func body(_ text: String) -> String {
        let lines = text.components(separatedBy: "\n")
        guard lines.first?.trimmingCharacters(in: .whitespaces) == "---",
            let end = lines.dropFirst().firstIndex(where: { $0.trimmingCharacters(in: .whitespaces) == "---" })
        else { return text }
        return lines[(end + 1)...].joined(separator: "\n")
    }

    private static func heading(_ line: String) -> (level: Int, text: String)? {
        let hashes = line.prefix { $0 == "#" }.count
        guard (1...6).contains(hashes), line.dropFirst(hashes).first == " " else { return nil }
        return (hashes, line.dropFirst(hashes + 1).trimmingCharacters(in: .whitespaces))
    }
}

/// How a branch note's mark is said, wherever it is drawn (NOTE-N1). Pure.
package enum BranchNoteMark {
    /// "1 open task", "3 open tasks".
    package static func count(_ open: Int) -> String { open == 1 ? "1 open task" : "\(open) open tasks" }

    package static func help(open: Int) -> String {
        switch open {
        case 0: "Branch note — open it"
        case 1: "Branch note — 1 open task"
        default: "Branch note — \(open) open tasks"
        }
    }
}
