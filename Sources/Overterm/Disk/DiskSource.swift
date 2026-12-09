import Foundation

/// A row a feature gives the Disk page's Tools (docs/design/disk/analysis.md,
/// 6.5 and 7.9): what it is, its size, and the one thing Overterm offers
/// for it — Reveal in Finder, or the tool's own command typed into a new
/// tab and left for the person's Return (D-7). Nothing here removes.
package struct DiskSourceRow: Equatable, Sendable, Identifiable {
    package var id: String
    package var name: String
    /// Nil: not known.
    package var bytes: Int64?
    /// The walk stopped at its bound: at least this much.
    package var partial = false
    /// What it costs, said beside it: "Xcode downloads it again".
    package var note: String
    /// Revealed in Finder; nil: none.
    package var path: String?
    /// Typed into a new tab and left for Return — only what
    /// `DiskSourceCheck.isAllowed` lets through.
    package var command: String?
    /// Why nothing cleans it, when no command does.
    package var why: String
    /// When it was last used, where the tool says.
    package var lastUsed: Date?
    /// Costs more than time: said in stronger words.
    package var strong = false

    package init(
        id: String, name: String, bytes: Int64?, partial: Bool = false, note: String = "", path: String? = nil, command: String? = nil, why: String = "",
        lastUsed: Date? = nil, strong: Bool = false
    ) {
        self.id = id
        self.name = name
        self.bytes = bytes
        self.partial = partial
        self.note = note
        self.path = path
        self.command = command
        self.why = why
        self.lastUsed = lastUsed
        self.strong = strong
    }
}

/// A feature's rows for Tools (7.9): a name, whether it is there at all,
/// and a blocking read — run on Disk's GCD queue while Tools shows, never
/// in a `Task` (CLAUDE.md: a walk never runs in one); its folders sized
/// through `DiskCensus.sized`. Each row it gives is checked
/// (`DiskSourceCheck`) before the page sees it. Features append theirs in
/// their `…Feature.install`.
package struct DiskSource: Sendable {
    package var id: String
    package var name: String
    /// The folders its rows may name: a path outside them is dropped.
    package var roots: @Sendable () -> [String]
    package var isAvailable: @Sendable () -> Bool
    package var read: @Sendable () -> [DiskSourceRow]

    package init(
        id: String, name: String, roots: @escaping @Sendable () -> [String], isAvailable: @escaping @Sendable () -> Bool = { true },
        read: @escaping @Sendable () -> [DiskSourceRow]
    ) {
        self.id = id
        self.name = name
        self.roots = roots
        self.isAvailable = isAvailable
        self.read = read
    }

    /// Every feature's, in the order they installed them.
    package static var all: [DiskSource] {
        FeatureHooks.ensure()
        return storage
    }
    package nonisolated(unsafe) static var storage: [DiskSource] = []

    /// Its rows, read now and checked. Blocking.
    package func checkedRows() -> [DiskSourceRow] {
        guard isAvailable() else { return [] }
        let roots = roots()
        return read().map { DiskSourceCheck.checked($0, roots: roots, source: id) }
    }
}

/// What a source's row may say (6.5: every path and command checked).
/// Pure.
package enum DiskSourceCheck {
    /// The commands a row may type, each exactly: Simulator's two.
    /// Anything else is dropped, and the row says why.
    package static func isAllowed(_ command: String) -> Bool {
        if command == "xcrun simctl delete unavailable" { return true }
        let prefix = "xcrun simctl runtime delete "
        guard command.hasPrefix(prefix) else { return false }
        return isIdentifier(String(command.dropFirst(prefix.count)))
    }

    /// A simulator runtime's identifier as simctl prints it: a UUID.
    package static func isIdentifier(_ text: String) -> Bool {
        UUID(uuidString: text) != nil && text.count == 36
    }

    /// `row` with a path outside `roots` and a command not allowed taken out.
    package static func checked(_ row: DiskSourceRow, roots: [String], source: String) -> DiskSourceRow {
        var row = row
        row.id = source + ":" + row.id
        if let path = row.path {
            let standard = (path as NSString).standardizingPath
            if path.contains("/../") || !roots.contains(where: { DiskPaths.isInside(standard, ($0 as NSString).standardizingPath) }) {
                row.path = nil
            } else {
                row.path = standard
            }
        }
        if let command = row.command, !isAllowed(command) {
            row.command = nil
            row.why = "Nothing to do here: its command isn't one Overterm types"
        }
        return row
    }
}
