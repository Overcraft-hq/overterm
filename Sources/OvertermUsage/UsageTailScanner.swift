import Foundation

/// Tokens cut by the hour they were spent in and the model that spent
/// them: an hour falls on one side of "today" wherever you are, and the
/// model is what gives tokens a price.
package struct UsageSlice: Equatable, Sendable {
    package struct Key: Hashable, Sendable {
        package let hour: Date
        package let charge: UsageCharge
        package var model: String { charge.model }

        package init(hour: Date, model: String, isLong: Bool = false) {
            self.hour = hour
            charge = UsageCharge(model: model, isLong: isLong)
        }
    }

    package let hour: Date
    package let model: String
    package var tokens: UsageTokens
}

/// What tokens are priced by. Whether their request was a long one is told
/// a reply at a time: once they are added up nobody can say.
package struct UsageCharge: Hashable, Sendable {
    /// Empty when the log never named a model.
    package let model: String
    package var isLong = false

    package init(model: String, isLong: Bool = false) {
        self.model = model
        self.isLong = isLong
    }
}

/// Reads the end of a log, backwards, until it is older than you asked for.
///
/// The usage pane adds up a day or a month of agent logs, and those logs are
/// enormous: 643 MB of Claude transcripts here, 471 MB of it written today,
/// and 217 MB of Codex rollouts. Reading them forwards — even incrementally,
/// as `ClaudeUsageReader` does for one session — means reading all of it the
/// first time the pane opens.
///
/// Backwards, a day costs about 0.1 MB per transcript. It works because the
/// lines that carry usage are written in order within a file (24,603
/// assistant lines across the six newest transcripts here, not one of them
/// out of order), so the first one older than the window is the end of the
/// read. Other lines — attachments, queued operations — are *not* ordered,
/// by up to five hours, so only the lines that carry usage may stop it.
///
/// What a scan found is kept against the file's size and modification date,
/// so a log nobody has written to since is never read twice.
package final class UsageTailScanner: @unchecked Sendable {
    package init() {}

    /// What one file's tail added up to, and what it was when we read it.
    private struct Scanned {
        let size: UInt64
        let modified: Date
        let since: Date
        let slices: [UsageSlice.Key: UsageTokens]
        /// Where the read stopped at the end: after the last whole line. A
        /// file that grew is read from here on, not again from the end.
        let covered: UInt64
        /// The newest replies' ids: a reply is written once per content
        /// block, and its blocks can fall either side of `covered`.
        let recentIDs: [String]
    }

    private let lock = NSLock()
    private var scanned = RecentlyUsed<URL, Scanned>(capacity: 240)
    package var tracked: Int { lock.withLock { scanned.count } }

    /// Bytes per step of the walk back. A day of one transcript fits in the
    /// first of these; the loop takes another when it hasn't reached far
    /// enough back yet.
    package static let step = 256 << 10
    /// Where a walk gives up, so a pathological file can't hold the pane
    /// forever. It was 64 MB — "two months of the busiest transcript" —
    /// until one transcript passed 2 GB and a month left most of it
    /// uncounted. A file is read this deep once; after that only what it
    /// grew by (`covered`).
    package static let limit: UInt64 = 16 << 30
    /// How many of the newest replies' ids a file keeps between reads.
    package static let recentIDCount = 256

    /// Adds up `file`'s tokens from `since` onwards, by the hour and the
    /// model they were spent on. Blocking; call off the main thread.
    package func slices(of file: URL, since: Date, parse: (UnsafeRawBufferPointer) -> UsageLine?) -> [UsageSlice.Key: UsageTokens] {
        // From the file system each time: a URL keeps the resource values
        // it read once, and a transcript grows under it.
        let attributes = try? FileManager.default.attributesOfItem(atPath: file.path)
        let size = (attributes?[.size] as? NSNumber)?.uint64Value ?? 0
        let modified = attributes?[.modificationDate] as? Date ?? .distantPast
        let known = lock.withLock { scanned[file] }
        if let known, known.since <= since, known.size == size, known.modified == modified {
            // Read already, and it reached further back than this window
            // wants: keep only the hours asked for.
            return known.slices.filter { $0.key.hour >= Self.hour(of: since) }
        }
        guard size > 0, let handle = try? FileHandle(forReadingFrom: file) else { return [:] }
        defer { try? handle.close() }

        // Grown since it was read, from a window at least as long: only
        // the new lines, added to what it had. (Truncated or rewritten, or
        // read for a shorter window: read again.)
        let grown = known.flatMap { $0.since <= since && size > $0.covered ? $0 : nil }
        var tally = Tally(totals: grown?.slices ?? [:], seen: Set(grown?.recentIDs ?? []))
        let covered = Self.walk(handle, size: size, floor: grown?.covered ?? 0, since: since, into: &tally, parse: parse)
        tally.count()
        let totals = tally.totals
        let recent = Array((tally.newest + (grown?.recentIDs ?? [])).prefix(Self.recentIDCount))

        lock.withLock {
            // Grown, it still reaches as far back as the first read did.
            let reach = grown.map { min($0.since, since) } ?? since
            scanned[file] = Scanned(size: size, modified: modified, since: reach, slices: totals, covered: covered, recentIDs: recent)
        }
        return grown == nil ? totals : totals.filter { $0.key.hour >= Self.hour(of: since) }
    }

    /// What a walk back has added up so far.
    private struct Tally {
        var totals: [UsageSlice.Key: UsageTokens]
        var seen: Set<String>
        var newest: [String] = []
        /// The line read last, not counted yet. When the one before it is
        /// the same reply, it is as old as that: Codex says a session's last
        /// count again when its limits change, on another day too.
        private var waiting: UsageLine?

        init(totals: [UsageSlice.Key: UsageTokens], seen: Set<String>) {
            self.totals = totals
            self.seen = seen
        }

        /// Takes the next line on the way back. False once it is older than
        /// `since`: everything before it in the file is older still.
        mutating func take(_ line: UsageLine, since: Date) -> Bool {
            if line.id != nil, line.id == waiting?.id {
                waiting?.at = line.at
            } else {
                count()
                waiting = line
            }
            guard line.at < since else { return true }
            // Its id is kept: it may be said again before the next read.
            _ = isNew(line)
            waiting = nil
            return false
        }

        /// Counts the line that waits.
        mutating func count() {
            guard let line = waiting else { return }
            waiting = nil
            guard isNew(line) else { return }
            let model = line.model ?? ""
            let key = UsageSlice.Key(
                hour: UsageTailScanner.hour(of: line.at), model: model, isLong: ModelPricing.isLong(line.tokens, model: model))
            totals[key] = (totals[key] ?? UsageTokens()) + line.tokens
        }

        /// A reply is written once per content block, with the same usage
        /// each time; and a tail can be read twice across two steps. Both
        /// are the same guard.
        private mutating func isNew(_ line: UsageLine) -> Bool {
            guard let id = line.id else { return true }
            guard seen.insert(id).inserted else { return false }
            if newest.count < UsageTailScanner.recentIDCount { newest.append(id) }
            return true
        }
    }

    /// Reads `handle` backwards from its last whole line down to `floor` (a
    /// line start), until a reply older than `since`. Returns where the
    /// last whole line ends — what a later read starts from.
    private static func walk(
        _ handle: FileHandle, size: UInt64, floor: UInt64, since: Date, into tally: inout Tally,
        parse: (UnsafeRawBufferPointer) -> UsageLine?
    ) -> UInt64 {
        // A line still being written isn't read: it is read whole next time.
        var covered = size
        if size > floor {
            let tail = min(UInt64(step), size - floor)
            try? handle.seek(toOffset: size - tail)
            let last = handle.readData(ofLength: Int(tail))
            if last.last != 0x0A {
                covered = last.lastIndex(of: 0x0A).map { size - tail + UInt64($0 - last.startIndex) + 1 } ?? floor
            }
        }
        var end = covered
        var carry = Data()
        var reachedBack = false
        while end > floor, covered - end < limit, !reachedBack {
            let length = min(UInt64(step), end - floor)
            let start = end - length
            try? handle.seek(toOffset: start)
            var data = autoreleasepool { handle.readData(ofLength: Int(length)) }
            data.append(carry)
            // The first line of a chunk is half a line unless the chunk
            // starts at the floor; it is carried into the next step.
            var from = data.startIndex
            if start > floor {
                guard let newline = data.firstIndex(of: 0x0A) else {
                    carry = data
                    end = start
                    continue
                }
                carry = data[data.startIndex...newline]
                from = data.index(after: newline)
            } else {
                carry = Data()
            }
            reachedBack = consume(data[from...], since: since, into: &tally, parse: parse)
            end = start
        }
        return covered
    }

    /// Walks a chunk's whole lines backwards. Returns true once a line that
    /// carries usage is older than `since` — everything before it in the
    /// file is older still.
    private static func consume(
        _ data: Data, since: Date, into tally: inout Tally, parse: (UnsafeRawBufferPointer) -> UsageLine?
    ) -> Bool {
        var reached = false
        data.withUnsafeBytes { (raw: UnsafeRawBufferPointer) in
            guard let base = raw.baseAddress else { return }
            var lines = [(offset: Int, count: Int)]()
            var start = 0
            while start < raw.count {
                let rest = base + start
                let length = memchr(rest, 0x0A, raw.count - start).map { UnsafeRawPointer($0) - rest } ?? (raw.count - start)
                if length > 0 { lines.append((start, length)) }
                start += length + 1
            }
            for line in lines.reversed() {
                guard let found = parse(UnsafeRawBufferPointer(start: base + line.offset, count: line.count)) else { continue }
                guard tally.take(found, since: since) else {
                    reached = true
                    return
                }
            }
        }
        return reached
    }

    /// The hour an instant falls in — the grain everything is bucketed at.
    package static func hour(of date: Date) -> Date {
        Date(timeIntervalSince1970: (date.timeIntervalSince1970 / 3600).rounded(.down) * 3600)
    }
}

/// One line of a log that carries usage, whoever wrote it.
package struct UsageLine {
    /// When it was written.
    package var at: Date
    /// What to charge it to, as the log names it; nil when it doesn't.
    package var model: String?
    /// The reply's id, where the log repeats a reply (both agents do).
    package var id: String?
    package var tokens: UsageTokens
}
