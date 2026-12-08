import Foundation

/// A busy log's errors held still (DOCK-N7): the newest error-level lines,
/// by source and time, for the Errors strip; and a pin — a line and the
/// lines around it, kept as they were while the log goes on scrolling
/// past. Whoever's log it is: Docker's merged project logs, a pod's. Pure.
package enum LogErrors {
    /// What the strip lists at most, newest first.
    package static let limit = 20
    /// The lines either side of an error a pin keeps.
    package static let around = 5
    /// Pins held at once; a new one drops the oldest.
    package static let maxPins = 3

    package struct Entry: Equatable, Sendable {
        /// Its place in the feed's lines when read.
        package var index: Int
        package var line: LogLine

        /// `api · 10:42:01`: its source, then its time of day as written.
        package var label: String {
            [line.source, line.timestamp.flatMap(LogErrors.timeOfDay)].compactMap { $0 }.joined(separator: " · ")
        }
    }

    /// The newest `limit` lines at error level or worse, newest first —
    /// read from the end, so a full feed costs only as far back as they go.
    package static func recent(_ lines: [LogLine], limit: Int = limit) -> [Entry] {
        var found: [Entry] = []
        for index in lines.indices.reversed() {
            guard let level = lines[index].level, level >= .error else { continue }
            found.append(Entry(index: index, line: lines[index]))
            if found.count == limit { break }
        }
        return found
    }

    /// `2026-10-27T10:42:01.123Z` → `10:42:01`; nil for what isn't one.
    package static func timeOfDay(_ stamp: String) -> String? {
        guard let t = stamp.firstIndex(of: "T") else { return nil }
        let rest = stamp[stamp.index(after: t)...]
        guard rest.count >= 8 else { return nil }
        let time = rest.prefix(8)
        return time.allSatisfy({ $0.isNumber || $0 == ":" }) ? String(time) : nil
    }

    /// A line held in place, with the lines around it as they were.
    package struct Pin: Equatable, Identifiable, Sendable {
        package var id: UUID
        package var title: String
        /// The lines, as plain text; `marked` is the one pinned.
        package var lines: [String]
        package var marked: Int?

        package init(id: UUID = UUID(), title: String, lines: [String], marked: Int?) {
            self.id = id
            self.title = title
            self.lines = lines
            self.marked = marked
        }
    }

    /// An error of the strip pinned: it, and `around` lines either side of
    /// it from the same source when the feed is merged — a busy neighbour
    /// would fill them otherwise. Nil when it is no longer in `lines`.
    package static func pin(_ entry: Entry, in lines: [LogLine], around: Int = around) -> Pin? {
        // The feed may have moved since the strip was read: found again.
        let index: Int
        if entry.index < lines.count, lines[entry.index] == entry.line {
            index = entry.index
        } else if let found = lines.lastIndex(of: entry.line) {
            index = found
        } else {
            return nil
        }
        let source = entry.line.source
        func same(_ at: Int) -> Bool { source == nil || lines[at].source == source }
        var before: [Int] = []
        var cursor = index - 1
        while cursor >= 0, before.count < around {
            if same(cursor) { before.insert(cursor, at: 0) }
            cursor -= 1
        }
        var after: [Int] = []
        cursor = index + 1
        while cursor < lines.count, after.count < around {
            if same(cursor) { after.append(cursor) }
            cursor += 1
        }
        let picked = before + [index] + after
        return Pin(title: "Pinned: " + (entry.label.isEmpty ? "an error" : entry.label), lines: picked.map { lines[$0].plain }, marked: before.count)
    }

    /// Lines picked in the log, pinned as they are.
    package static func pin(text: String) -> Pin? {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        guard lines.contains(where: { !$0.trimmingCharacters(in: .whitespaces).isEmpty }) else { return nil }
        return Pin(title: lines.count == 1 ? "Pinned line" : "Pinned \(lines.count) lines", lines: lines, marked: lines.count == 1 ? 0 : nil)
    }

    /// `pins` with `pin` added last, the oldest dropped past `maxPins`.
    package static func adding(_ pin: Pin, to pins: [Pin]) -> [Pin] {
        Array((pins + [pin]).suffix(maxPins))
    }
}
