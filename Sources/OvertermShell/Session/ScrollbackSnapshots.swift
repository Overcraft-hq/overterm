import Foundation

/// The autosave's copies of shell panes' text, so a crash (or the machine
/// going down) brings back the last one instead of nothing (TERM-G5).
///
/// A pane's text is read on the main thread, so a round reads only a few:
/// round-robin, the panes read longest ago first. A pane whose text hasn't
/// changed since it was last read isn't written again. Each pane keeps one
/// file, written over in place; a pane gone — or no longer kept (an agent
/// started in it, Terraform printed a secret) — has its file deleted at
/// once. Which panes are kept is the window's `scrollbackPanes`, the same
/// rule as the save at quit. Pure: the reading and writing are handed in.
package struct ScrollbackSnapshots {
    /// How often a round runs.
    package static let interval: TimeInterval = 30
    /// The most panes one round reads.
    package static let perRound = 4

    package struct Entry: Equatable {
        /// The file in `Scrollback.directory`; nil while nothing worth keeping was read.
        package var file: String?
        /// The last text read, as a digest: unchanged text isn't written again.
        package var digest: Int
        /// When it was last read (and so known current).
        package var readAt: Date
    }

    package private(set) var entries: [ObjectIdentifier: Entry] = [:]

    package init() {}

    /// The panes this round reads: up to `limit` of `kept`, never read
    /// first, then the ones read longest ago (in `kept`'s order on a tie).
    package func due<Pane: AnyObject>(_ kept: [Pane], limit: Int = perRound) -> [Pane] {
        let order = kept.enumerated().sorted { a, b in
            let x = entries[ObjectIdentifier(a.element)]?.readAt ?? .distantPast
            let y = entries[ObjectIdentifier(b.element)]?.readAt ?? .distantPast
            return x == y ? a.offset < b.offset : x < y
        }
        return order.prefix(max(limit, 0)).map(\.element)
    }

    /// A pane's text, just read: written when it changed (`write` gets the
    /// text and the pane's file so far, and answers the file's name — nil
    /// when nothing was worth keeping). Whether anything was written.
    @discardableResult
    package mutating func record(_ pane: ObjectIdentifier, text: String, at now: Date, write: (String, String?) -> String?) -> Bool {
        let digest = text.hashValue
        if var entry = entries[pane], entry.digest == digest {
            entry.readAt = now
            entries[pane] = entry
            return false
        }
        let previous = entries[pane]?.file
        let file = write(text, previous)
        if file == nil, let previous { Scrollback.remove(named: previous) }
        entries[pane] = Entry(file: file, digest: digest, readAt: now)
        return true
    }

    /// Drops every pane not in `kept`; the files to delete (their copies).
    package mutating func keep(only kept: Set<ObjectIdentifier>) -> [String] {
        let gone = entries.keys.filter { !kept.contains($0) }
        var files: [String] = []
        for id in gone {
            if let file = entries[id]?.file { files.append(file) }
            entries[id] = nil
        }
        return files
    }

    /// Each kept pane's file, for the session to point at.
    package var files: [ObjectIdentifier: String] { entries.compactMapValues(\.file) }

    /// How old the copies the session points at may be: the oldest read
    /// among them — every one is at least that recent. Nil with no copy.
    package var savedAt: Date? { entries.values.filter { $0.file != nil }.map(\.readAt).min() }
}
