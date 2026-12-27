import Foundation

/// What Codex says is left, and what its rollouts say was spent.
///
/// Codex writes both into the same place: `~/.codex/sessions/YYYY/MM/DD/
/// rollout-*.jsonl`, where every turn ends with a `token_count` event
/// carrying the turn's tokens **and** the server's own `rate_limits` —
/// percentages and reset times straight from the service, no API call of
/// ours. The newest rollout holds the newest limits.
///
/// Four traps in those numbers, each of which makes a careless reader wrong
/// by a factor: `total_token_usage` is cumulative for the whole session
/// (one rollout here reaches 73 M over four days), so spend comes from
/// `last_token_usage` per turn; `cached_input_tokens` and
/// `cache_write_input_tokens` are *part of* `input_tokens` (input + output
/// == total), where Claude counts them separately; the same count is
/// written again whenever the limits change, and only the running total
/// beside it tells it from another turn's; and a forked session begins with
/// all its parent's lines, dated to the moment of the fork.
package enum CodexUsageSource {
    package static func isPresent(in directory: URL = AppEnvironment.codexSessionsDirectory) -> Bool {
        FileManager.default.fileExists(atPath: directory.path)
    }

    // MARK: The rollouts

    /// The rollout files, newest first. The tree is a day per directory,
    /// so this is an enumerator rather than a sort of everything.
    package static func rollouts(since: Date? = nil, limit: Int = 400, in directory: URL = AppEnvironment.codexSessionsDirectory) -> [URL] {
        let manager = FileManager.default
        guard
            let walk = manager.enumerator(
                at: directory, includingPropertiesForKeys: [.contentModificationDateKey],
                options: [.skipsHiddenFiles])
        else { return [] }
        var found = [(file: URL, at: Date)]()
        for case let file as URL in walk where file.pathExtension == "jsonl" {
            let at = (try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            if let since, at < since { continue }
            found.append((file, at))
        }
        return found.sorted { $0.at > $1.at }.prefix(limit).map(\.file)
    }

    // MARK: The windows

    private static let tokenCountKey = UsageBytes.key(#""type":"token_count""#)
    private static let rateLimitsKey = UsageBytes.key(#""rate_limits":"#)
    private static let windowKey = UsageBytes.key(#""window_minutes":"#)
    private static let usedPercentKey = UsageBytes.key(#""used_percent":"#)
    private static let resetsKey = UsageBytes.key(#""resets_at":"#)
    private static let planKey = UsageBytes.key(#""plan_type":""#)
    private static let limitIDKey = UsageBytes.key(#""limit_id":""#)
    private static let forkedKey = UsageBytes.key(#""forked_from_id":""#)
    private static let lastUsageKey = UsageBytes.key(#""last_token_usage":{"#)
    private static let totalUsageKey = UsageBytes.key(#""total_token_usage":{"#)
    private static let inputKey = UsageBytes.key(#""input_tokens":"#)
    private static let cachedKey = UsageBytes.key(#""cached_input_tokens":"#)
    private static let cacheWriteKey = UsageBytes.key(#""cache_write_input_tokens":"#)
    private static let outputKey = UsageBytes.key(#""output_tokens":"#)
    private static let reasoningKey = UsageBytes.key(#""reasoning_output_tokens":"#)
    private static let totalKey = UsageBytes.key(#""total_tokens":"#)
    private static let timestampKey = UsageBytes.key(#""timestamp":""#)
    private static let modelKey = UsageBytes.key(#""model":""#)
    private static let turnKey = UsageBytes.key(#""type":"turn_context""#)

    /// The limits the newest `token_count` carries. Which window is which
    /// is read off `window_minutes` — the fields are named "primary" and
    /// "secondary" and they swap: early in a session the primary is the
    /// weekly one. Nil for limits that only one model has: they come in
    /// lines of their own, under another `limit_id` than everybody's.
    package static func limits(in line: UnsafeRawBufferPointer) -> (meters: [UsageMeter], plan: String?)? {
        guard let at = UsageBytes.find(rateLimitsKey, in: line) else { return nil }
        let limits = UnsafeRawBufferPointer(rebasing: line[at...])
        if let id = UsageBytes.string(after: limitIDKey, in: limits), !id.isEmpty, id != "codex" { return nil }
        var meters = [UsageMeter]()
        var from = 0
        // A window is written as its percentage, then its length, then its
        // reset — so each percentage is read with what follows it. Looking
        // around a `window_minutes` instead picks up the *previous*
        // window's percentage.
        while from < limits.count, let found = UsageBytes.find(usedPercentKey, in: UnsafeRawBufferPointer(rebasing: limits[from...])) {
            let start = from + found
            let rest = UnsafeRawBufferPointer(rebasing: limits[start...])
            let percent = Double(UsageBytes.int(after: usedPercentKey, in: rest))
            let minutes = UsageBytes.int(after: windowKey, in: rest)
            let resets = UsageBytes.int(after: resetsKey, in: rest)
            if minutes > 0 {
                meters.append(
                    UsageMeter(
                        name: name(forWindow: minutes), usedPercent: percent,
                        resetsAt: resets > 0 ? Date(timeIntervalSince1970: Double(resets)) : nil,
                        // Anything up to a day is the window you are in.
                        isSession: minutes <= 300))
            }
            from = start + usedPercentKey.count
        }
        return (meters.sorted { $0.name < $1.name }, UsageBytes.string(after: planKey, in: limits))
    }

    package static func name(forWindow minutes: Int) -> String {
        switch minutes {
        case ..<90: "Hourly"
        case ..<1440: "\(minutes / 60)-hour"
        case 1440: "Daily"
        case ..<20160: "Weekly"
        default: "Monthly"
        }
    }

    /// The limits written down last in the newest rollouts — the freshest
    /// thing Codex has said about your quota. Of two sessions at once the
    /// one that wrote last may only have talked: the lines' own times say
    /// which limits are newer.
    package static func newestLimits(in directory: URL = AppEnvironment.codexSessionsDirectory) -> (meters: [UsageMeter], plan: String?, at: Date?)? {
        var newest: (meters: [UsageMeter], plan: String?, at: Date?)?
        for file in rollouts(limit: 8, in: directory) {
            // Nothing in a file is newer than its last writing (an hour for
            // a disk with a clock of its own), and the rest are older still.
            if let at = newest?.at, let written = try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate,
                written.addingTimeInterval(3600) < at
            {
                break
            }
            guard let found = lastLimits(in: file) else { continue }
            if newest == nil || (found.at ?? .distantPast) > (newest?.at ?? .distantPast) { newest = found }
        }
        return newest
    }

    /// How many counts of a rollout are looked at for its limits: they are
    /// in one of the last, or in none (paid by the token).
    private static let limitCounts = 100

    /// Walks back through a rollout to the last `token_count` with limits.
    /// They are not near the end of a long session's file — a rollout here
    /// reaches 65 MB — so the walk grows rather than taking a fixed tail.
    /// What a fork copied is its parent's: old, and dated to the fork.
    private static func lastLimits(in file: URL) -> (meters: [UsageMeter], plan: String?, at: Date?)? {
        let copied = head(of: file).copiedUntil
        var found: (meters: [UsageMeter], plan: String?, at: Date?)?
        var counts = 0
        _ = lastLine(in: file) { line in
            guard UsageBytes.has(tokenCountKey, in: line) else { return false }
            let at = UsageBytes.timestamp(timestampKey, in: line)
            if let at, let copied, at <= copied { return true }
            if let limits = limits(in: line), !limits.meters.isEmpty {
                found = (limits.meters, limits.plan, at)
                return true
            }
            counts += 1
            return counts == limitCounts
        }
        return found
    }

    /// The last line of a rollout `matches` says yes to, walked back from
    /// the end in steps (`UsageTailScanner.step`), as deep as the
    /// scanner's own bound.
    package static func lastLine(in file: URL, where matches: (UnsafeRawBufferPointer) -> Bool) -> Data? {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        var end = (try? handle.seekToEnd()) ?? 0
        var carry = Data()
        while end > 0 {
            let length = UInt64(min(UsageTailScanner.step, Int(end)))
            let start = end - length
            try? handle.seek(toOffset: start)
            var data = autoreleasepool { handle.readData(ofLength: Int(length)) }
            data.append(carry)
            var from = data.startIndex
            if start > 0, let newline = data.firstIndex(of: 0x0A) {
                carry = data[data.startIndex...newline]
                from = data.index(after: newline)
            } else {
                carry = Data()
            }
            let lines = data[from...].split(separator: 0x0A, omittingEmptySubsequences: true)
            for line in lines.reversed() where line.withUnsafeBytes(matches) {
                return Data(line)
            }
            if UInt64(UsageTailScanner.limit) < (try? handle.seekToEnd()).map({ $0 - start }) ?? 0 { break }
            end = start
        }
        return nil
    }

    // MARK: What it cost

    /// One of a line's usage objects — only its own keys: the running total
    /// and the turn's have the same ones.
    private static func object(_ key: [UInt8], in line: UnsafeRawBufferPointer) -> UnsafeRawBufferPointer? {
        guard let at = UsageBytes.find(key, in: line) else { return nil }
        let object = UnsafeRawBufferPointer(rebasing: line[(at + key.count)...])
        return object.firstIndex(of: UInt8(ascii: "}")).map { UnsafeRawBufferPointer(rebasing: object[..<$0]) } ?? object
    }

    /// What was read from a cache and what was written into one are part of
    /// `input_tokens`: both are taken out and charged at their own rates.
    /// `reasoning_output_tokens` is already inside the output.
    private static func tokens(of usage: UnsafeRawBufferPointer) -> UsageTokens {
        let read = UsageBytes.int(after: cachedKey, in: usage)
        let written = UsageBytes.int(after: cacheWriteKey, in: usage)
        return UsageTokens(
            input: max(0, UsageBytes.int(after: inputKey, in: usage) - read - written), output: UsageBytes.int(after: outputKey, in: usage),
            cacheRead: read, cacheWrite5m: written, cacheWrite1h: 0)
    }

    /// The session's totals from a `token_count` line; nil for a line
    /// without them (an event that carried only the limits). Pure.
    package static func totals(in line: UnsafeRawBufferPointer) -> (tokens: UsageTokens, reasoning: Int)? {
        object(totalUsageKey, in: line).map { (tokens(of: $0), UsageBytes.int(after: reasoningKey, in: $0)) }
    }

    /// A turn's own tokens. The running total is its id: another turn always
    /// raises it. What a fork copied (`Head.copiedUntil`) is as old as can
    /// be, so a walk back ends there: before it there is nothing of its own.
    package static func line(_ line: UnsafeRawBufferPointer, model: String?, copiedUntil: Date? = nil) -> UsageLine? {
        guard UsageBytes.has(tokenCountKey, in: line), let at = UsageBytes.timestamp(timestampKey, in: line),
            let usage = object(lastUsageKey, in: line)
        else { return nil }
        let tokens = tokens(of: usage)
        guard tokens.total > 0 else { return nil }
        let id = object(totalUsageKey, in: line).map { total in
            [inputKey, cachedKey, cacheWriteKey, outputKey, reasoningKey, totalKey]
                .map { String(UsageBytes.int(after: $0, in: total)) }.joined(separator: " ")
        }
        let isCopied = copiedUntil.map { at <= $0 } ?? false
        return UsageLine(at: isCopied ? .distantPast : at, model: model, id: id, tokens: tokens)
    }

    /// The model a `turn_context` line names: the one that answers from
    /// there on, until another line names another. A line says at its
    /// beginning what it is, and only that is looked at.
    package static func turnModel(in line: UnsafeRawBufferPointer) -> String? {
        guard UsageBytes.has(turnKey, in: UnsafeRawBufferPointer(rebasing: line.prefix(256))) else { return nil }
        return UsageBytes.string(after: modelKey, in: line).flatMap { $0.isEmpty ? nil : $0 }
    }

    /// Everything a rollout used since `since`, by the hour and the model
    /// that each turn ran.
    package static func slices(of file: URL, head: Head, since: Date, scanner: UsageTailScanner) -> [UsageSlice.Key: UsageTokens] {
        scanner.slices(
            of: file, since: since, model: turnModel, parse: { line($0, model: head.model, copiedUntil: head.copiedUntil) })
    }

    /// What a rollout says of itself at its start.
    package struct Head: Equatable, Sendable {
        /// The first model it names, for what comes before a `turn_context`.
        package var model: String?
        /// For a session forked from another: the lines up to then are its
        /// parent's. They are copied at once, and an answer takes longer;
        /// one that doesn't is lost, a few tokens and not a whole session.
        package var copiedUntil: Date?
    }

    package static func head(of file: URL) -> Head {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return Head() }
        defer { try? handle.close() }
        let head = autoreleasepool { handle.readData(ofLength: 256 << 10) }
        return head.withUnsafeBytes { raw -> Head in
            guard let base = raw.baseAddress else { return Head() }
            let head = UnsafeRawBufferPointer(start: base, count: raw.count)
            // Only the first line is about this session: a fork has its
            // parent's right after it.
            let first = head.firstIndex(of: 0x0A).map { UnsafeRawBufferPointer(rebasing: head[..<$0]) } ?? head
            let isFork = UsageBytes.string(after: forkedKey, in: first).map { !$0.isEmpty } ?? false
            return Head(
                model: UsageBytes.string(after: modelKey, in: head),
                copiedUntil: isFork ? UsageBytes.timestamp(timestampKey, in: first)?.addingTimeInterval(5) : nil)
        }
    }

    package static func spend(since: Date, scanner: UsageTailScanner) -> UsageSpend {
        breakdown(since: since, scanner: scanner).spend
    }

    /// The same, a rollout at a time: its session and the folder it ran in
    /// (AGT-N3).
    package static func breakdown(
        since: Date, scanner: UsageTailScanner, in directory: URL = AppEnvironment.codexSessionsDirectory
    ) -> UsageBreakdown {
        UsageBreakdown(
            entries: rollouts(since: since, in: directory).compactMap { file in
                let slices = slices(of: file, head: head(of: file), since: since, scanner: scanner)
                guard !slices.isEmpty else { return nil }
                return UsageBreakdown.Entry(
                    provider: .codex, session: UsageLogHeads.codexSession(of: file), folder: UsageLogHeads.folder(of: file), slices: slices)
            })
    }

    package static func snapshot(scope: UsageScope, scanner: UsageTailScanner, cost: Bool, now: Date = Date()) -> UsageSnapshot? {
        guard isPresent() else { return nil }
        var snapshot = UsageSnapshot(provider: .codex)
        if let found = newestLimits() {
            snapshot.meters = found.meters
            snapshot.plan = found.plan
            snapshot.metersAsOf = found.at
        }
        if cost {
            snapshot.breakdown = breakdown(since: scope.start(now), scanner: scanner)
            snapshot.spend = snapshot.breakdown.spend
        }
        if snapshot.meters.isEmpty {
            snapshot.note = "No limits in the rollouts yet — Codex writes them as it works."
        }
        return snapshot
    }
}
