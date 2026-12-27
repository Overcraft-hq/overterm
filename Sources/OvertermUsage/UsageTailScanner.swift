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
        /// The model said last, where replies don't name theirs: what is
        /// written next is its, until another is said.
        let model: String?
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

    /// The model a file that was read says last (`slices`' `model`).
    package func model(of file: URL) -> String? { lock.withLock { scanned[file]?.model } }

    /// Adds up `file`'s tokens from `since` onwards, by the hour and the
    /// model they were spent on. Where a log names the model once for the
    /// replies after it, `model` reads such a line; a reply's own is then
    /// used only when none is said before it. Blocking; call off the main
    /// thread.
    package func slices(
        of file: URL, since: Date, model: ((UnsafeRawBufferPointer) -> String?)? = nil, parse: (UnsafeRawBufferPointer) -> UsageLine?
    ) -> [UsageSlice.Key: UsageTokens] {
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
        var tally = Tally(totals: grown?.slices ?? [:], seen: Set(grown?.recentIDs ?? []), isNamedApart: model != nil)
        let covered = Self.walk(
            handle, size: size, floor: grown?.covered ?? 0, known: grown?.model, since: since, into: &tally, model: model, parse: parse)
        tally.finish()
        let totals = tally.totals
        let recent = Array((tally.newest + (grown?.recentIDs ?? [])).prefix(Self.recentIDCount))

        lock.withLock {
            // Grown, it still reaches as far back as the first read did.
            let reach = grown.map { min($0.since, since) } ?? since
            scanned[file] = Scanned(
                size: size, modified: modified, since: reach, slices: totals, covered: covered, recentIDs: recent, model: tally.model ?? grown?.model)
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
        /// Whether the log names a model apart, before the replies that are
        /// its: on the way back they come first and wait for it (`unnamed`).
        private let isNamedApart: Bool
        private var isWaitingNamed = false
        private var unnamed: [UsageLine] = []
        /// The model said last in what was read.
        private(set) var model: String?
        /// Nothing further back is counted; it may still name a model.
        private(set) var isOver = false
        var isDone: Bool { isOver && unnamed.isEmpty }

        init(totals: [UsageSlice.Key: UsageTokens], seen: Set<String>, isNamedApart: Bool) {
            self.totals = totals
            self.seen = seen
            self.isNamedApart = isNamedApart
        }

        /// Takes the next line on the way back. It is over once that is older
        /// than `since`: everything before it in the file is older still.
        mutating func take(_ line: UsageLine, since: Date) {
            if line.id != nil, line.id == waiting?.id {
                waiting?.at = line.at
                // Said first under another model, it was that one's.
                waiting?.model = line.model
                isWaitingNamed = false
            } else {
                count()
                waiting = line
            }
            guard line.at < since else { return }
            // Its id is kept: it may be said again before the next read.
            _ = isNew(line)
            waiting = nil
            isOver = true
        }

        /// The replies met so far that wait for a model are `name`'s.
        mutating func take(model name: String) {
            model = model ?? name
            for var line in unnamed {
                line.model = name
                add(line)
            }
            unnamed = []
            guard waiting != nil, !isWaitingNamed else { return }
            waiting?.model = name
            isWaitingNamed = true
        }

        /// What is further back was counted before, when `known` was the
        /// model said last.
        mutating func reachFloor(known: String?) {
            count()
            isOver = true
            if let known { take(model: known) }
        }

        /// Counts what still waits, under the model it names itself.
        mutating func finish() {
            count()
            unnamed.forEach { add($0) }
            unnamed = []
        }

        /// Counts the line that waits.
        private mutating func count() {
            guard let line = waiting else { return }
            let isNamed = isWaitingNamed || !isNamedApart
            waiting = nil
            isWaitingNamed = false
            guard isNew(line) else { return }
            if isNamed { add(line) } else { unnamed.append(line) }
        }

        private mutating func add(_ line: UsageLine) {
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
    /// line start), until a reply older than `since`, and further only for
    /// the model of what it read. `known` is the one said last before
    /// `floor`. Returns where the last whole line ends — what a later read
    /// starts from.
    private static func walk(
        _ handle: FileHandle, size: UInt64, floor: UInt64, known: String?, since: Date, into tally: inout Tally,
        model: ((UnsafeRawBufferPointer) -> String?)?, parse: (UnsafeRawBufferPointer) -> UsageLine?
    ) -> UInt64 {
        var floor = floor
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
        while covered - end < limit, !tally.isDone {
            if end <= floor {
                guard floor > 0 else { break }
                tally.reachFloor(known: known)
                floor = 0
                continue
            }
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
            consume(data[from...], since: since, into: &tally, model: model, parse: parse)
            end = start
        }
        return covered
    }

    /// Walks a chunk's whole lines backwards, until the tally is done.
    private static func consume(
        _ data: Data, since: Date, into tally: inout Tally, model: ((UnsafeRawBufferPointer) -> String?)?,
        parse: (UnsafeRawBufferPointer) -> UsageLine?
    ) {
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
            for place in lines.reversed() {
                let line = UnsafeRawBufferPointer(start: base + place.offset, count: place.count)
                if let name = model?(line) {
                    tally.take(model: name)
                } else if !tally.isOver, let found = parse(line) {
                    tally.take(found, since: since)
                }
                if tally.isDone { return }
            }
        }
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
