import Foundation

/// ACT-G2: Clean Up Merged's question names the processes that keep a
/// merged worktree — the read it already makes — and offers, unticked, to
/// stop them and remove it through single removal's stop path (asked again
/// listing each, SIGTERM by identity, removed once every one has ended). A
/// worktree whose listing was cut short, with a process Activity's policy
/// won't stop here, or with uncommitted changes is never offered: it stays.
/// Pure: the window reads, asks and stops.
package enum CleanUpKept {
    /// A merged worktree kept for what runs in it.
    package struct Held: Equatable, Sendable {
        package var name: String
        /// Each process as said (`WorktreeProcess.line`).
        package var lines: [String]
        /// How many of them a Stop may send SIGTERM.
        package var stoppable: Int
        /// Whether the listing was whole.
        package var complete: Bool
        /// Uncommitted changes: removal would refuse, so never offered.
        package var dirty: Bool

        package init(name: String, lines: [String], stoppable: Int, complete: Bool, dirty: Bool) {
            self.name = name
            self.lines = lines
            self.stoppable = stoppable
            self.complete = complete
            self.dirty = dirty
        }

        /// Stop These and Remove is offered: every process listed, each
        /// stoppable, nothing uncommitted.
        package var offered: Bool { complete && !lines.isEmpty && stoppable == lines.count && !dirty }

        /// Kept's reason: "2 processes run in it".
        package var reason: String {
            lines.count == 1 ? "1 process runs in it" : "\(lines.count) processes run in it"
        }

        /// Why it isn't offered, said under its processes; nil when it is.
        package var notOffered: String? {
            if offered { return nil }
            if !complete { return "the listing may be incomplete — it stays" }
            if dirty { return "it has uncommitted changes — it stays" }
            return "not every one can be stopped here — it stays"
        }
    }

    /// The Kept line and its processes beneath it, `limit` at most.
    package static func lines(_ held: Held, limit: Int = 5) -> [String] {
        var lines = ["• \(held.name) — \(held.reason):"] + held.lines.prefix(limit).map { "    \($0)" }
        if held.lines.count > limit { lines.append("    …and \(held.lines.count - limit) more") }
        if let why = held.notOffered { lines.append("    (\(why))") }
        return lines
    }

    /// The checkbox's title for the offered ones.
    package static func boxTitle(_ offered: [Held]) -> String {
        let processes = offered.reduce(0) { $0 + $1.lines.count }
        let count = processes == 1 ? "its process" : "their \(processes) processes"
        let which = offered.count == 1 ? "“\(offered[0].name)”" : "\(offered.count) kept worktrees"
        return "Also stop \(count) and remove \(which)…"
    }
}
