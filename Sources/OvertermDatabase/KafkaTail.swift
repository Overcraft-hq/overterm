import Foundation

/// TAIL's pure parts (KAFKA-7): where it starts, how a record reads as a
/// log line, where it goes on from. A topic followed as no consumer group —
/// fetched by offset from each partition's leader, nothing committed, so
/// nobody's position moves. docs/architecture.md, Kafka.
package enum KafkaTail {
    /// Where TAIL starts reading each partition.
    package enum Start: Equatable, Sendable {
        /// What comes from now on: each partition's end.
        case latest
        case beginning
        /// One partition's offset (TAIL needs its PARTITION for one).
        case offset(Int64)
        /// The first record at or after this time, in milliseconds since 1970
        /// (ListOffsets by timestamp).
        case time(Int64)
        /// That many seconds before the tail starts.
        case ago(Int64)

        /// What FROM says, as the console spells it; nil for the default.
        package var spelled: String? {
            switch self {
            case .latest: return nil
            case .beginning: return "BEGINNING"
            case .offset(let offset): return "\(offset)"
            case .time(let ms): return KafkaTail.stamp(ms)
            case .ago(let seconds):
                for (unit, size) in [("d", Int64(86400)), ("h", 3600), ("m", 60)] where seconds % size == 0 { return "-\(seconds / size)\(unit)" }
                return "-\(seconds)s"
            }
        }

        /// Said in the tab's header.
        package var said: String {
            switch self {
            case .latest: "from now on"
            case .beginning: "from the beginning"
            case .offset(let offset): "from offset \(offset)"
            case .time(let ms): "from \(KafkaTail.stamp(ms) ?? "\(ms)")"
            case .ago(let seconds):
                seconds % 86400 == 0
                    ? "from \(seconds / 86400) day\(seconds == 86400 ? "" : "s") ago"
                    : seconds % 3600 == 0
                        ? "from \(seconds / 3600) hour\(seconds == 3600 ? "" : "s") ago"
                        : seconds % 60 == 0 ? "from \(seconds / 60) minute\(seconds == 60 ? "" : "s") ago" : "from \(seconds) seconds ago"
            }
        }

        /// `ago` made a time, at `now`.
        package func resolved(now: Date) -> Start {
            guard case .ago(let seconds) = self else { return self }
            return .time(Int64(now.timeIntervalSince1970 * 1000) - seconds * 1000)
        }
    }

    /// FROM's word: BEGINNING (or LATEST), an offset, a time — ISO 8601,
    /// `2026-12-05`, `2026-12-05T10:00`, `2026-12-05 10:00:00`, in
    /// `timeZone` unless it says its own (`Z`, `+03:00`) — or how long ago
    /// (`-30s`, `-15m`, `-2h`, `-1d`, a year at most). Nil: none of those.
    package static func start(_ word: String, timeZone: TimeZone = .current) -> Start? {
        let text = word.trimmingCharacters(in: .whitespaces)
        switch text.uppercased() {
        case "BEGINNING", "EARLIEST": return .beginning
        case "LATEST", "END", "NOW": return .latest
        default: break
        }
        if let offset = Int64(text), offset >= 0 { return .offset(offset) }
        if let ago = text.wholeMatch(of: /-(\d{1,9})([smhd])/), let n = Int64(ago.1) {
            let unit: Int64 = ["s": 1, "m": 60, "h": 3600, "d": 86400][String(ago.2)] ?? 1
            let seconds = n * unit
            guard seconds > 0, seconds <= 366 * 86400 else { return nil }
            return .ago(seconds)
        }
        return time(text, timeZone: timeZone).map(Start.time)
    }

    /// An ISO 8601 time (or a date) in milliseconds since 1970. Pure.
    package static func time(_ text: String, timeZone: TimeZone) -> Int64? {
        let pattern = /(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,9}))?)?)?(Z|[+-]\d{2}:?\d{2})?/
        guard let match = text.wholeMatch(of: pattern) else { return nil }
        var components = DateComponents()
        components.year = Int(match.1)
        components.month = Int(match.2)
        components.day = Int(match.3)
        components.hour = match.4.flatMap { Int($0) } ?? 0
        components.minute = match.5.flatMap { Int($0) } ?? 0
        components.second = match.6.flatMap { Int($0) } ?? 0
        var zone = timeZone
        if let said = match.8 {
            if said == "Z" {
                zone = TimeZone(secondsFromGMT: 0)!
            } else {
                let digits = said.dropFirst().filter(\.isNumber)
                guard let hours = Int(digits.prefix(2)), let minutes = Int(digits.suffix(2)), hours < 24, minutes < 60,
                    let made = TimeZone(secondsFromGMT: (said.first == "-" ? -1 : 1) * (hours * 3600 + minutes * 60))
                else { return nil }
                zone = made
            }
        }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        components.timeZone = zone
        // A day that isn't (2026-02-30) is refused, not rolled over.
        guard let date = calendar.date(from: components),
            calendar.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
                == DateComponents(year: components.year, month: components.month, day: components.day, hour: components.hour, minute: components.minute, second: components.second)
        else { return nil }
        let fraction = match.7.map { Int64(String($0.prefix(3)).padding(toLength: 3, withPad: "0", startingAt: 0)) ?? 0 } ?? 0
        return Int64(date.timeIntervalSince1970) * 1000 + fraction
    }

    // MARK: Where it reads

    /// Each partition's first offset to read: its end (`latest`), its first
    /// kept (`beginning`), the offset given — within what the partition
    /// keeps — or the first at the time asked (ListOffsets' answer; -1, no
    /// record that late: its end). A partition whose offsets weren't read is
    /// left out. Pure.
    package static func positions(
        _ start: Start, partitions: [Int32], earliest: [Int32: Int64], latest: [Int32: Int64], atTime: [Int32: Int64] = [:]
    ) -> [Int32: Int64] {
        var out: [Int32: Int64] = [:]
        for p in partitions {
            guard let first = earliest[p], let end = latest[p] else { continue }
            switch start {
            case .latest: out[p] = end
            case .beginning: out[p] = first
            case .offset(let offset): out[p] = max(first, min(offset, end))
            case .time, .ago:
                let found = atTime[p] ?? -1
                out[p] = found < 0 ? end : max(first, min(found, end))
            }
        }
        return out
    }

    /// Shown again after it was hidden: a partition further behind than the
    /// tab would keep moves up to its last `keep` records — the ones it
    /// skips counted and said — rather than reading every record since.
    /// A dropped connection never goes through this: it goes on where it
    /// was. Pure.
    package static func caughtUp(_ positions: [Int32: Int64], latest: [Int32: Int64], keep: Int64) -> (positions: [Int32: Int64], skipped: Int64) {
        var out = positions
        var skipped: Int64 = 0
        for (p, at) in positions {
            guard let end = latest[p], end - at > keep else { continue }
            out[p] = end - keep
            skipped += end - keep - at
        }
        return (out, skipped)
    }

    /// What each partition keeps when caught up: the feed's lines shared,
    /// never fewer than each source keeps.
    package static func keep(partitions: Int) -> Int64 { Int64(max(LogFeed.keepEach, LogFeed.keep / max(partitions, 1))) }

    /// An offset the partition no longer has (OFFSET_OUT_OF_RANGE — deleted
    /// by retention while it was read, or the partition was made again):
    /// before its first kept, from there; else its end. Pure.
    package static func outOfRange(_ at: Int64, earliest: Int64, latest: Int64) -> Int64 { at < earliest ? earliest : latest }

    // MARK: Lines

    /// A record as the tab shows it: PEEK's key and value as text (a
    /// registry's JSON, UTF-8, else hex and its size).
    package struct Record: Equatable, Sendable {
        package var partition: Int32
        package var offset: Int64
        package var timestamp: Int64
        package var key: String?
        package var value: String?
        package var headers: String?
        /// How the registry read it, when it did.
        package var schema: String?

        package init(partition: Int32, offset: Int64, timestamp: Int64, key: String?, value: String?, headers: String? = nil, schema: String? = nil) {
            self.partition = partition
            self.offset = offset
            self.timestamp = timestamp
            self.key = key
            self.value = value
            self.headers = headers
            self.schema = schema
        }
    }

    /// A record as a log line: its time, its value as the message (a
    /// tombstone said), its offset, key, headers and schema as fields the
    /// filter searches too; its partition as the line's source when more
    /// than one is followed — the pane's picker then shows one. A line a
    /// record: a value's line breaks shown as ⏎. Pure.
    package static func line(_ record: Record, many: Bool) -> LogLine {
        let message = record.value.map(oneLine) ?? "null (a tombstone)"
        var fields: [(String, String)] = [("offset", "\(record.offset)")]
        if let key = record.key { fields.append(("key", oneLine(key))) }
        if let headers = record.headers { fields.append(("headers", oneLine(headers))) }
        if let schema = record.schema { fields.append(("schema", schema)) }
        return LogLine(
            timestamp: stamp(record.timestamp), level: LogLine.inlineLevel(message), message: message, fields: fields,
            source: many ? source(record.partition) : nil)
    }

    /// One round's records as lines, in time order (then partition, then
    /// offset): the feed merges them among the rest by time. Pure.
    package static func lines(_ records: [Record], many: Bool) -> [LogLine] {
        records.sorted { ($0.timestamp, $0.partition, $0.offset) < ($1.timestamp, $1.partition, $1.offset) }.map { line($0, many: many) }
    }

    /// A partition as the picker names it.
    package static func source(_ partition: Int32) -> String { "p\(partition)" }

    private static func oneLine(_ text: String) -> String {
        guard text.contains(where: \.isNewline) else { return text }
        return text.replacingOccurrences(of: "\r\n", with: "⏎").replacingOccurrences(of: "\n", with: "⏎").replacingOccurrences(of: "\r", with: "⏎")
    }

    /// A record's time as a log line's — RFC 3339 in UTC, to the
    /// millisecond, which sorts as text. Nil before 1970 (-1: none). Pure.
    package static func stamp(_ milliseconds: Int64) -> String? {
        guard milliseconds >= 0 else { return nil }
        var seconds = time_t(milliseconds / 1000)
        var parts = tm()
        gmtime_r(&seconds, &parts)
        return String(
            format: "%04d-%02d-%02dT%02d:%02d:%02d.%03dZ", Int(parts.tm_year) + 1900, Int(parts.tm_mon) + 1, Int(parts.tm_mday), Int(parts.tm_hour),
            Int(parts.tm_min), Int(parts.tm_sec), Int(milliseconds % 1000))
    }

    // MARK: Following again

    /// Whether a tail that failed is followed again: not when the topic is
    /// gone, a partition named isn't there, or the broker refused the
    /// user — those stay so; anything else (a dropped connection, a leader
    /// moving, a timeout) is tried again from where it was. Pure.
    package static func retries(after message: String) -> Bool {
        let final = ["No topic", "has partitions", "Authentication failed", "AUTHORIZATION_FAILED", "SASL_AUTHENTICATION_FAILED", "old message format"]
        return !final.contains { message.contains($0) }
    }

    /// The header's sentence: the topic, which partitions, from where.
    package static func said(topic: String, partitions: Int, partition: Int32?, start: Start) -> String {
        let which = partition.map { "partition \($0)" } ?? (partitions == 1 ? "its one partition" : "all \(partitions) partitions")
        return "“\(topic)”, \(which), \(start.said) — read as no consumer group: nobody's offset moves."
    }

    /// What one round of fetches brought: the records, each partition's
    /// next offset, those it no longer had, whether a leader moved (Metadata
    /// asked again), and fetch sizes grown for a big batch.
    package struct Round: Sendable {
        package var records: [Record] = []
        package var next: [Int32: Int64]
        package var outOfRange: [Int32] = []
        package var moved = false
        package var sizes: [Int32: Int32]

        package init(next: [Int32: Int64], sizes: [Int32: Int32]) {
            self.next = next
            self.sizes = sizes
        }
    }

    // MARK: Bounds

    /// Records kept from a partition in one fetch.
    package static let perPartition = 500
    /// A partition's fetch size, grown for a record bigger than it up to `largestFetch`.
    package static let fetchBytes: Int32 = 1 << 20
    package static let largestFetch: Int32 = 16 << 20
    /// How long a leader may hold a fetch while there is nothing new.
    package static let wait: Int32 = 1000
}
