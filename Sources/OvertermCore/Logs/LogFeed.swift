import Combine
import Foundation

/// Log lines as a Logs tab shows them — one source's (a container's), or
/// several merged by time (a compose project's services). Each line has an
/// id for as long as it is kept: the text view draws only what came and
/// takes out only what went; `revision` bumped, it draws it all. Filled by
/// `LogFollower`s, whose lines go in together a few times a second.
@MainActor
package final class LogFeed: ObservableObject {
    package init() {}

    @Published package private(set) var lines: [LogLine] = []
    /// Each line's id, in `lines`' order: set before `lines` says it changed.
    package private(set) var ids: [Int] = []
    @Published package private(set) var revision = 0
    /// Bumped when older lines went in before the rest (`prepend`): the
    /// text view keeps the line read where it was.
    @Published package private(set) var prepended = 0
    /// Something is followed now (a stream is open).
    @Published package var following = false
    /// What follows the same log in a terminal tab, if anything does.
    package var terminalCommand: String?

    package nonisolated static let keep = 5000
    /// What each source keeps past `keep`, whatever the others write.
    package nonisolated static let keepEach = 1000
    /// The most text kept, in bytes: 5,000 lines of a service that logs
    /// its requests' bodies are hundreds of megabytes.
    package nonisolated static let keepBytes = 16 << 20
    /// How often what the followers bring goes in: a busy pod writes
    /// hundreds of pieces a second, and each drawn by itself kept the main
    /// thread busy while the next ones piled up behind it.
    package nonisolated static let pace: Duration = .milliseconds(80)

    private var nextID = 0
    /// `lines`' text, in bytes.
    private var bytes = 0
    private var pending: [(lines: [LogLine], merging: Bool)] = []
    private var flushing: Task<Void, Never>?
    private var flushed: ContinuousClock.Instant?

    /// A follower's lines: in at once after a quiet moment, else with the
    /// others' at the next `pace`.
    package func take(_ added: [LogLine], merging: Bool) {
        guard !added.isEmpty else { return }
        pending.append((added, merging))
        guard flushing == nil else { return }
        let since = flushed.map { ContinuousClock.now - $0 } ?? Self.pace
        guard since < Self.pace else { return flush() }
        flushing = Task { [weak self] in
            try? await Task.sleep(for: Self.pace - since)
            guard !Task.isCancelled else { return }
            self?.flush()
        }
    }

    /// What was taken and isn't in yet, in now.
    package func flush() {
        flushing?.cancel()
        flushing = nil
        guard !pending.isEmpty else { return }
        flushed = .now
        let taken = pending
        pending = []
        if taken.contains(where: \.merging) {
            merge(taken.dropFirst().reduce(taken[0].lines) { Self.merged($0, $1.lines) })
        } else {
            append(taken.flatMap(\.lines))
        }
    }

    /// Lines in the order they came: after the ones there.
    package func append(_ added: [LogLine]) {
        guard !added.isEmpty else { return }
        put(lines + added, ids + newIDs(added.count), adding: added)
    }

    private func newIDs(_ count: Int) -> [Int] {
        defer { nextID += count }
        return Array(nextID..<(nextID + count))
    }

    /// The lines and their ids, what is past the caps out of both.
    private func put(_ all: [LogLine], _ allIDs: [Int], adding added: [LogLine]) {
        bytes += added.reduce(0) { $0 + $1.bytes }
        var (all, allIDs) = (all, allIDs)
        if let kept = Self.kept(all) {
            for index in all.indices where !kept[index] { bytes -= all[index].bytes }
            allIDs = allIDs.indices.filter { kept[$0] }.map { allIDs[$0] }
            all = all.indices.filter { kept[$0] }.map { all[$0] }
        }
        var over = 0
        while bytes > Self.keepBytes, over < all.count - 1 {
            bytes -= all[over].bytes
            over += 1
        }
        if over > 0 {
            all.removeFirst(over)
            allIDs.removeFirst(over)
        }
        ids = allIDs
        lines = all
    }

    /// The last `keep` lines, and each source's last `keepEach` before
    /// them: in a merged feed a service that logs every request doesn't
    /// push out a quiet one's lines, which its picker shows alone. Nil when
    /// none go. Pure.
    package nonisolated static func trimmed(_ lines: [LogLine], keep: Int = keep, keepEach: Int = keepEach) -> [LogLine]? {
        kept(lines, keep: keep, keepEach: keepEach).map { kept in lines.indices.filter { kept[$0] }.map { lines[$0] } }
    }

    /// Which of them `trimmed` keeps. Nil when all are.
    private nonisolated static func kept(_ lines: [LogLine], keep: Int = keep, keepEach: Int = keepEach) -> [Bool]? {
        guard lines.count > keep else { return nil }
        var each: [String: Int] = [:]
        var kept = [Bool](repeating: false, count: lines.count)
        var count = 0
        for index in lines.indices.reversed() {
            let source = lines[index].source ?? ""
            let mine = each[source, default: 0]
            guard count < keep || mine < keepEach else { continue }
            kept[index] = true
            count += 1
            each[source] = mine + 1
        }
        return count < lines.count ? kept : nil
    }

    /// Lines from one of several streams, in time order among the rest: at
    /// the end when they are the newest (the usual case), else among the
    /// last ones — only the lines newer than them are looked at.
    package func merge(_ added: [LogLine]) {
        guard !added.isEmpty else { return }
        let first = added.first?.timestamp.map(Self.sortable) ?? ""
        var from = lines.count
        while from > 0, Self.sortable(lines[from - 1].timestamp ?? "") > first { from -= 1 }
        guard from < lines.count else { return append(added) }
        let fresh = newIDs(added.count)
        let order = Self.order(Array(lines[from...]), added)
        let tail = lines.count - from
        put(
            lines[..<from] + order.map { $0 < tail ? lines[from + $0] : added[$0 - tail] },
            ids[..<from] + order.map { $0 < tail ? ids[from + $0] : fresh[$0 - tail] }, adding: added)
    }

    /// Older lines, before the ones there — asked for again with a larger
    /// tail (a pod's log has no offset). Only as many as `keep` has room
    /// for, the newest of them.
    package func prepend(_ older: [LogLine]) {
        flush()
        let room = Self.keep - lines.count
        guard !older.isEmpty, room > 0 else { return }
        let older = Array(older.suffix(room))
        revision += 1
        prepended += 1
        put(older + lines, newIDs(older.count) + ids, adding: older)
    }

    /// Older lines of several sources, each older than its own source's
    /// first line but perhaps newer than another's (a quiet service's first
    /// line is hours before a chatty one's): merged in by time, in time
    /// order themselves. Only as many as `keep` has room for, the newest of
    /// them; the text view keeps the line read, as for `prepend`.
    package func insertOlder(_ older: [LogLine]) {
        flush()
        let room = Self.keep - lines.count
        guard !older.isEmpty, room > 0 else { return }
        let older = Array(older.suffix(room))
        let (fresh, order) = (newIDs(older.count), Self.order(older, lines))
        revision += 1
        prepended += 1
        put(
            order.map { $0 < older.count ? older[$0] : lines[$0 - older.count] }, order.map { $0 < older.count ? fresh[$0] : ids[$0 - older.count] },
            adding: older)
    }

    package func clear() {
        flushing?.cancel()
        flushing = nil
        pending = []
        bytes = 0
        ids = []
        lines = []
        revision += 1
    }

    /// Both in time order, stable for equal times. Pure.
    package nonisolated static func merged(_ a: [LogLine], _ b: [LogLine]) -> [LogLine] {
        order(a, b).map { $0 < a.count ? a[$0] : b[$0 - a.count] }
    }

    /// `merged`'s order: `a`'s indices, then `b`'s after `a.count`.
    private nonisolated static func order(_ a: [LogLine], _ b: [LogLine]) -> [Int] {
        let (first, second) = (a.map { sortable($0.timestamp ?? "") }, b.map { sortable($0.timestamp ?? "") })
        var out: [Int] = []
        out.reserveCapacity(a.count + b.count)
        var i = 0
        var j = 0
        while i < a.count || j < b.count {
            if j >= b.count || (i < a.count && first[i] <= second[j]) {
                out.append(i)
                i += 1
            } else {
                out.append(a.count + j)
                j += 1
            }
        }
        return out
    }

    /// A timestamp that sorts as text: Docker (and Go's RFC 3339 nano)
    /// trims a fraction's trailing zeros (`.12Z` is later than `.115Z`), so
    /// it is padded to nine digits.
    package nonisolated static func sortable(_ stamp: String) -> String {
        // The fraction starts after `THH:mm:ss`; a whole second has none.
        guard let t = stamp.firstIndex(of: "T"), let end = stamp.index(t, offsetBy: 9, limitedBy: stamp.endIndex) else { return stamp }
        var rest = stamp[end...]
        var digits = ""
        if rest.first == "." {
            rest = rest.dropFirst()
            digits = String(rest.prefix { $0.isNumber })
            rest = rest.dropFirst(digits.count)
        }
        return String(stamp[..<end]) + "." + digits.padding(toLength: 9, withPad: "0", startingAt: 0) + rest
    }

    /// `2026-10-27T10:00:00.123456789Z` → its Unix second.
    package nonisolated static func seconds(_ stamp: String) -> Int? {
        let whole = stamp.replacingOccurrences(of: #"\.\d+"#, with: "", options: .regularExpression)
        return ISO8601DateFormatter().date(from: whole).map { Int($0.timeIntervalSince1970) }
    }
}
