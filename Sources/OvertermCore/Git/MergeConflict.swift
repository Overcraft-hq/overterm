import Foundation

/// One conflicted path of a merge, rebase, cherry-pick or revert that
/// stopped (GIT-U5): what each side did to it, by status's XY, and which
/// side's version is there to take. Pure.
package struct MergeConflict: Equatable, Sendable {
    /// Status's two letters: X is ours (HEAD), Y theirs.
    package let code: String

    package init?(code: String?) {
        guard let code, code.count == 2 else { return nil }
        self.code = code
    }

    package init?(_ file: ChangedFile) { self.init(code: file.unmerged) }

    /// Ours has no version of it: we deleted it (`DU`), or both did (`DD`),
    /// or only they added it (`UA`).
    package var oursMissing: Bool { ["DU", "DD", "UA"].contains(code) }
    /// Theirs has none: they deleted it (`UD`, `DD`), or only we added it (`AU`).
    package var theirsMissing: Bool { ["UD", "DD", "AU"].contains(code) }
    /// Both sides have a version: the file carries conflict markers.
    package var hasMarkers: Bool { code == "UU" || code == "AA" }

    /// What happened to it, as a row says it.
    package var summary: String {
        switch code {
        case "UU": "both changed"
        case "AA": "both added"
        case "DD": "both deleted"
        case "AU": "added here"
        case "UA": "added by them"
        case "DU": "deleted here"
        case "UD": "deleted by them"
        default: "in conflict"
        }
    }

    /// Taking one side: its version checked out and staged, or — the side
    /// has none — the path removed. Each a `git` command of its own.
    package func arguments(taking side: Side, path: String) -> [[String]] {
        let missing = side == .ours ? oursMissing : theirsMissing
        if missing { return [["rm", "--quiet", "--", path]] }
        return [["checkout", side == .ours ? "--ours" : "--theirs", "--", path], ["add", "--", path]]
    }

    package enum Side: Sendable { case ours, theirs }

    /// The menu's item for taking `side`: its version, or — it has none —
    /// the file removed as that side did.
    package static func takeTitle(_ side: Side, _ conflict: MergeConflict?, _ titles: (ours: String, theirs: String)) -> String {
        let missing = side == .ours ? conflict?.oursMissing == true : conflict?.theirsMissing == true
        let title = side == .ours ? titles.ours : titles.theirs
        guard missing else { return title + "…" }
        return title.replacingOccurrences(of: " Version", with: " Deletion") + "…"
    }
}

/// Conflict markers in a file's text: how many conflicts are left and the
/// line of the first — where the editor opens it. Pure.
package enum ConflictMarkers {
    /// Larger files are left uncounted (the row says nothing of markers).
    package static let maxBytes = 4 << 20

    package struct Count: Equatable, Sendable {
        package let conflicts: Int
        /// 1-based; nil when there are none.
        package let firstLine: Int?
    }

    /// A conflict opens with `<<<<<<<` at the start of a line (seven, then a
    /// space or the line's end) and closes with `>>>>>>>`; an opening is
    /// counted only when its close follows.
    package static func count(in text: String) -> Count {
        var conflicts = 0
        var first: Int?
        var open: Int?
        var number = 0
        text.enumerateLines { line, _ in
            number += 1
            if marker(line, "<") {
                open = number
            } else if marker(line, ">"), let start = open {
                conflicts += 1
                if first == nil { first = start }
                open = nil
            }
        }
        return Count(conflicts: conflicts, firstLine: first)
    }

    private static func marker(_ line: String, _ character: Character) -> Bool {
        guard line.count >= 7, line.prefix(7).allSatisfy({ $0 == character }) else { return false }
        let rest = line.dropFirst(7)
        return rest.isEmpty || rest.first == " "
    }
}

/// Which paths stopped the operation, read off what git wrote: the
/// `# Conflicts:` list of `MERGE_MSG` (a merge's, a cherry-pick's, a
/// revert's, a rebase's own message). With the conflicted paths seen while
/// it waits, it says "N of M resolved". Pure.
package enum MergeConflictList {
    package static func parse(mergeMessage text: String) -> [String] {
        var paths: [String] = []
        var inList = false
        for raw in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = String(raw)
            if line.trimmingCharacters(in: .whitespaces) == "# Conflicts:" {
                inList = true
                continue
            }
            guard inList else { continue }
            guard line.hasPrefix("#\t") else {
                if line == "#" && paths.isEmpty { continue }
                break
            }
            let path = String(line.dropFirst(2))
            if !path.isEmpty { paths.append(path) }
        }
        return paths
    }
}

/// The Conflicts group's state (GIT-U5): the operation, what is still in
/// conflict, and of every path that was, how many are resolved — staged,
/// or taken from a side. Pure.
package struct ConflictProgress: Equatable {
    package let operation: GitInProgress?
    /// Still conflicted, as status lists them.
    package let unresolved: [ChangedFile]
    /// Every path that was in conflict, resolved or not, sorted.
    package let all: [String]
    /// Markers left in each unresolved file that has both sides.
    package let markers: [String: ConflictMarkers.Count]

    package init(operation: GitInProgress?, unresolved: [ChangedFile], known: Set<String>, markers: [String: ConflictMarkers.Count] = [:]) {
        self.operation = operation
        self.unresolved = unresolved
        self.all = known.union(unresolved.map(\.path)).sorted { $0.localizedStandardCompare($1) == .orderedAscending }
        self.markers = markers
    }

    package var resolvedCount: Int { all.count - unresolved.count }
    package var resolved: [String] {
        let open = Set(unresolved.map(\.path))
        return all.filter { !open.contains($0) }
    }
    package var isEmpty: Bool { all.isEmpty }

    /// "2 of 5 resolved".
    package var counter: String { "\(resolvedCount) of \(all.count) resolved" }

    /// What a row says beside its name.
    package func detail(of file: ChangedFile) -> String {
        let kind = MergeConflict(file)?.summary ?? "in conflict"
        guard let count = markers[file.path] else { return kind }
        switch count.conflicts {
        case 0: return "\(kind) · no markers left"
        case 1: return "\(kind) · 1 conflict"
        default: return "\(kind) · \(count.conflicts) conflicts"
        }
    }
}

/// What the checkout's agent is told to resolve them (GIT-U5): the
/// operation, each file and what each side did to it, and that the
/// continue is the person's. Pure; typed in, never sent.
package enum ConflictBrief {
    package static func text(_ progress: ConflictProgress, branch: String?) -> String {
        let operation = progress.operation.map { "The \($0.command)" } ?? "A merge"
        let on = branch.map { " on \($0)" } ?? ""
        var lines = ["\(operation)\(on) stopped on conflicts. Resolve them in these files:"]
        for file in progress.unresolved {
            lines.append("- \(file.path) (\(progress.detail(of: file)))")
        }
        lines.append(
            "Keep what both sides meant, remove every conflict marker, then `git add` each file. Don't commit and don't run `git \(progress.operation?.command ?? "merge") --continue` or `--abort` — I'll continue it once I've looked."
        )
        return lines.joined(separator: "\n")
    }
}

extension GitInProgress {
    /// The two sides as Take's menu names them. In a merge, a cherry-pick
    /// or a revert "ours" is the checkout's branch; in a rebase it is the
    /// branch being rebased onto, and "theirs" the commit replayed on it.
    package func sideTitles(branch: String?) -> (ours: String, theirs: String) {
        switch self {
        case .merge: ("Keep \(branch ?? "HEAD")’s Version", "Take the Merged Branch’s Version")
        case .rebase: ("Take the Upstream’s Version", "Keep Your Commit’s Version")
        case .cherryPick: ("Keep \(branch ?? "HEAD")’s Version", "Take the Picked Commit’s Version")
        case .revert: ("Keep \(branch ?? "HEAD")’s Version", "Take the Revert’s Version")
        }
    }
}
