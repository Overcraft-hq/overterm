import Foundation

/// Kafka's console: a small language of Overterm's, a command a line (a
/// PUBLISH's value may go on over the lines below it); a blank line or a
/// `#` comment ends one. Names with spaces go in double quotes. Pure.
///
///     TOPICS                                      every topic: partitions, replicas, messages
///     DESCRIBE <topic>                            its partitions: leader, replicas, offsets
///     PEEK <topic> [n] [PARTITION p] [FROM BEGINNING | FROM <offset>]
///     TAIL <topic> [PARTITION p] [FROM BEGINNING | FROM <offset> | FROM <time> | FROM -15m]
///     PUBLISH <topic> [PARTITION p] [KEY <key>] <value>
///     GROUPS                                      consumer groups: state, members
///     LAG <group>                                 its committed offsets, the ends, the lag
///     CONFIGS <topic>                             its configs: value, where it comes from
///     CREATE TOPIC <name> [PARTITIONS n] [REPLICATION r] [CONFIG k=v]…
///     ALTER TOPIC <name> SET k=v… | RESET k…    a config set on the topic, or back to what it inherits
///     DELETE TOPIC <name>                         the topic and every message in it
///     RESET OFFSETS <group> [TOPIC t] TO EARLIEST | LATEST | TIMESTAMP <ms or ISO 8601> | OFFSET <n> [EXECUTE]
///                                                 what moves where; EXECUTE moves it — the group empty, asked first
///
/// PEEK reads as no consumer group: nobody's committed offset moves, and
/// the topic's consumers never see it happened. The newest n messages
/// unless FROM says where. TAIL follows a topic's new records live, in the
/// console's tab, as PEEK reads them (`KafkaTopicTail`).
package enum KafkaText: KindConsoleText {
    package enum Start: Equatable, Sendable {
        case newest
        case beginning
        case offset(Int64)
    }

    package enum Command: Equatable, Sendable {
        case topics
        case describe(String)
        case peek(topic: String, count: Int, partition: Int32?, from: Start)
        /// Its new records followed in the console's tab, as no group.
        case tail(topic: String, partition: Int32?, from: KafkaTail.Start)
        case publish(topic: String, partition: Int32?, key: String?, value: String)
        case groups
        case lag(String)
        case configs(String)
        case createTopic(KafkaWire.NewTopic)
        case alterTopic(String, [KafkaWire.ConfigChange])
        case deleteTopic(String)
        /// A group's offsets moved — all its topics', or one's; without
        /// `execute` only what would move, read and shown.
        case resetOffsets(group: String, topic: String?, to: KafkaWire.ResetTarget, execute: Bool)

        /// It changes the cluster: refused on a read-only connection, asked of an agent.
        package var writes: Bool {
            switch self {
            case .publish, .createTopic, .alterTopic, .deleteTopic: true
            case .resetOffsets(_, _, _, let execute): execute
            default: false
            }
        }

        /// Its verb as the console spells it.
        package var verb: String {
            switch self {
            case .topics: "TOPICS"
            case .describe: "DESCRIBE"
            case .peek: "PEEK"
            case .tail: "TAIL"
            case .publish: "PUBLISH"
            case .groups: "GROUPS"
            case .lag: "LAG"
            case .configs: "CONFIGS"
            case .createTopic: "CREATE TOPIC"
            case .alterTopic: "ALTER TOPIC"
            case .deleteTopic: "DELETE TOPIC"
            case .resetOffsets: "RESET OFFSETS"
            }
        }
    }

    package static let terminator = ""
    package static let completesSQL = false
    package static let defaultPeek = 10
    package static let maxPeek = 1000

    package static let commands: Set<String> = ["TOPICS", "DESCRIBE", "PEEK", "TAIL", "PUBLISH", "GROUPS", "LAG", "CONFIGS", "CREATE", "ALTER", "DELETE", "RESET"]

    package static let help = """
        # Kafka — a command a line; # starts a comment. Names with spaces in "double quotes".
        #   TOPICS                                   every topic: partitions, replicas, messages
        #   DESCRIBE <topic>                         its partitions: leader, replicas, in sync, offsets
        #   PEEK <topic> [n] [PARTITION p] [FROM BEGINNING | FROM <offset>]
        #                                            the newest n messages (10) — read as no group: nobody's offset moves
        #   TAIL <topic> [PARTITION p] [FROM BEGINNING | FROM <offset> | FROM 2026-12-05T10:00 | FROM -15m]
        #                                            its new messages as they come, followed in the tab — as no group too
        #   PUBLISH <topic> [PARTITION p] [KEY <key>] <value>
        #                                            the value is the rest, as written; a key picks the partition as producers do
        #   GROUPS                                   consumer groups: state, members
        #   LAG <group>                              each partition's committed offset, end and lag
        #   CONFIGS <topic>                          its configs, each with where its value comes from
        #   CREATE TOPIC <name> [PARTITIONS n] [REPLICATION r] [CONFIG retention.ms=86400000]…
        #   ALTER TOPIC <name> SET retention.ms=3600000 | RESET retention.ms
        #   DELETE TOPIC <name>                      the topic and its messages — its name typed to confirm
        #   RESET OFFSETS <group> [TOPIC t] TO EARLIEST | LATEST | TIMESTAMP 2026-12-01T09:00:00Z | OFFSET 42
        #                                            what would move where; add EXECUTE to move it — only while
        #                                            the group is empty, its old → new shown and asked first

        """

    // MARK: Statements

    package static func statements(in text: String) -> [NSRange] {
        let ns = text as NSString
        var ranges: [NSRange] = []
        var current: NSRange?
        func end() {
            if let range = current, range.length > 0 { ranges.append(range) }
            current = nil
        }
        var at = 0
        while at < ns.length {
            let lineRange = ns.lineRange(for: NSRange(location: at, length: 0))
            at = NSMaxRange(lineRange)
            let line = ns.substring(with: lineRange).trimmingCharacters(in: .whitespacesAndNewlines)
            guard !line.isEmpty else {
                end()
                continue
            }
            if line.hasPrefix("#") {
                end()
                continue
            }
            let start = lineRange.location + (ns.substring(with: lineRange).prefix { $0.isWhitespace }.utf16.count)
            let length = line.utf16.count
            if startsCommand(line) {
                end()
                current = NSRange(location: start, length: length)
            } else if let started = current {
                current = NSRange(location: started.location, length: start + length - started.location)
            } else {
                current = NSRange(location: start, length: length)
            }
        }
        end()
        return ranges
    }

    /// A line that begins a statement: a command's word — RESET only
    /// before OFFSETS, since ALTER TOPIC's RESET may go on a line of its own.
    private static func startsCommand(_ line: String) -> Bool {
        let words = line.split(whereSeparator: \.isWhitespace).prefix(2).map { $0.uppercased() }
        guard let first = words.first, commands.contains(first) else { return false }
        return first != "RESET" || words.dropFirst().first == "OFFSETS"
    }

    // MARK: Parsing

    package struct Problem: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    /// Kafka's own limit on a topic's name.
    package static let longestName = 249

    package static func parse(_ statement: String) throws -> Command {
        let command = try parseCommand(statement)
        let name: String? =
            switch command {
            case .describe(let n), .lag(let n), .peek(let n, _, _, _), .tail(let n, _, _), .publish(let n, _, _, _), .configs(let n), .alterTopic(let n, _), .deleteTopic(let n): n
            case .createTopic(let topic): topic.name
            case .resetOffsets(let group, _, _, _): group
            default: nil
            }
        if let name, name.utf8.count > longestName { throw Problem(message: "A name is at most \(longestName) characters in Kafka.") }
        return command
    }

    private static func parseCommand(_ statement: String) throws -> Command {
        var rest = Substring(statement.trimmingCharacters(in: .whitespacesAndNewlines))
        guard let first = word(&rest) else { throw Problem(message: "No command.") }
        func done(_ what: String) throws {
            guard rest.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw Problem(message: what) }
        }
        switch first.uppercased() {
        case "TOPICS":
            try done("TOPICS takes nothing more.")
            return .topics
        case "GROUPS":
            try done("GROUPS takes nothing more.")
            return .groups
        case "DESCRIBE":
            guard let topic = try token(&rest) else { throw Problem(message: "DESCRIBE takes a topic: DESCRIBE orders") }
            try done("DESCRIBE takes a topic, nothing more.")
            return .describe(topic)
        case "LAG":
            guard let group = try token(&rest) else { throw Problem(message: "LAG takes a consumer group: LAG billing") }
            try done("LAG takes a group, nothing more.")
            return .lag(group)
        case "PEEK":
            guard let topic = try token(&rest) else { throw Problem(message: "PEEK takes a topic: PEEK orders 10") }
            var count = defaultPeek
            var partition: Int32?
            var from = Start.newest
            while let next = word(&rest) {
                switch next.uppercased() {
                case "PARTITION":
                    guard let p = word(&rest).flatMap({ Int32($0) }), p >= 0 else { throw Problem(message: "PARTITION takes a number: PARTITION 0") }
                    partition = p
                case "FROM":
                    guard let where_ = word(&rest) else { throw Problem(message: "FROM takes BEGINNING or an offset.") }
                    if where_.uppercased() == "BEGINNING" {
                        from = .beginning
                    } else if let offset = Int64(where_), offset >= 0 {
                        from = .offset(offset)
                    } else {
                        throw Problem(message: "FROM takes BEGINNING or an offset, not \(where_).")
                    }
                default:
                    guard let n = Int(next), n > 0 else { throw Problem(message: "PEEK's count is a number above 0, not \(next).") }
                    count = min(n, maxPeek)
                }
            }
            if case .offset = from, partition == nil { throw Problem(message: "FROM an offset needs its PARTITION: PEEK orders PARTITION 0 FROM 42") }
            return .peek(topic: topic, count: count, partition: partition, from: from)
        case "TAIL":
            guard let topic = try token(&rest) else { throw Problem(message: "TAIL takes a topic: TAIL orders") }
            var partition: Int32?
            var from = KafkaTail.Start.latest
            while let next = word(&rest) {
                switch next.uppercased() {
                case "PARTITION":
                    guard let p = word(&rest).flatMap({ Int32($0) }), p >= 0 else { throw Problem(message: "PARTITION takes a number: PARTITION 0") }
                    partition = p
                case "FROM":
                    // A time with a space in it goes in quotes: FROM "2026-12-05 10:00".
                    guard let where_ = try token(&rest), let start = KafkaTail.start(where_) else {
                        throw Problem(message: "FROM takes BEGINNING, an offset, a time (2026-12-05T10:00, local unless it says its zone) or how long ago (-15m, -2h, -1d).")
                    }
                    from = start
                default:
                    throw Problem(message: "TAIL takes PARTITION and FROM, not \(next).")
                }
            }
            if case .offset = from, partition == nil { throw Problem(message: "FROM an offset needs its PARTITION: TAIL orders PARTITION 0 FROM 42") }
            return .tail(topic: topic, partition: partition, from: from)
        case "PUBLISH":
            guard let topic = try token(&rest) else { throw Problem(message: "PUBLISH takes a topic and the value: PUBLISH orders {\"id\": 1}") }
            var partition: Int32?
            var key: String?
            // Options first, then the value: whatever is left, as written.
            while true {
                var probe = rest
                guard let next = word(&probe) else { break }
                if next.uppercased() == "PARTITION" {
                    guard let p = word(&probe).flatMap({ Int32($0) }), p >= 0 else { throw Problem(message: "PARTITION takes a number: PARTITION 0") }
                    partition = p
                    rest = probe
                } else if next.uppercased() == "KEY" {
                    rest = probe
                    guard let k = try token(&rest) else { throw Problem(message: "KEY takes the message's key: KEY order-1") }
                    key = k
                } else {
                    break
                }
            }
            let value = String(rest.drop { $0 == " " || $0 == "\t" }).trimmingCharacters(in: .newlines)
            guard !value.isEmpty else { throw Problem(message: "PUBLISH needs the value after the topic.") }
            return .publish(topic: topic, partition: partition, key: key, value: value)
        case "CONFIGS":
            guard let topic = try token(&rest) else { throw Problem(message: "CONFIGS takes a topic: CONFIGS orders") }
            try done("CONFIGS takes a topic, nothing more.")
            return .configs(topic)
        case "CREATE":
            try topicWord(&rest, "CREATE TOPIC orders PARTITIONS 3")
            guard let name = try token(&rest) else { throw Problem(message: "CREATE TOPIC takes a name: CREATE TOPIC orders PARTITIONS 3") }
            guard name.range(of: #"^[A-Za-z0-9._-]+$"#, options: .regularExpression) != nil, name != ".", name != ".." else {
                throw Problem(message: "A topic's name is letters, digits, “.”, “_” and “-” in Kafka.")
            }
            var topic = KafkaWire.NewTopic(name: name)
            while let next = word(&rest) {
                switch next.uppercased() {
                case "PARTITIONS":
                    guard let n = word(&rest).flatMap({ Int32($0) }), n > 0 else { throw Problem(message: "PARTITIONS takes a number above 0: PARTITIONS 3") }
                    topic.partitions = n
                case "REPLICATION":
                    guard let n = word(&rest).flatMap({ Int16($0) }), n > 0 else { throw Problem(message: "REPLICATION takes a number above 0: REPLICATION 3") }
                    topic.replication = n
                case "CONFIG":
                    guard let pair = try token(&rest).flatMap(setting) else { throw Problem(message: "CONFIG takes name=value: CONFIG retention.ms=86400000") }
                    topic.configs.append(pair)
                default:
                    throw Problem(message: "CREATE TOPIC takes PARTITIONS, REPLICATION and CONFIG, not \(next).")
                }
            }
            return .createTopic(topic)
        case "ALTER":
            try topicWord(&rest, "ALTER TOPIC orders SET retention.ms=3600000")
            guard let name = try token(&rest) else { throw Problem(message: "ALTER TOPIC takes a name: ALTER TOPIC orders SET retention.ms=3600000") }
            var changes: [KafkaWire.ConfigChange] = []
            var mode: String?
            while let next = try token(&rest) {
                if ["SET", "RESET"].contains(next.uppercased()) {
                    mode = next.uppercased()
                    continue
                }
                switch mode {
                case "SET":
                    guard let (key, value) = setting(next) else { throw Problem(message: "SET takes name=value: SET retention.ms=3600000") }
                    changes.append(.set(key, value))
                case "RESET":
                    guard !next.contains("=") else { throw Problem(message: "RESET takes a config's name, no value: RESET retention.ms") }
                    changes.append(.reset(next))
                default:
                    throw Problem(message: "ALTER TOPIC \(name) takes SET name=value or RESET name.")
                }
            }
            guard !changes.isEmpty else { throw Problem(message: "ALTER TOPIC takes SET name=value or RESET name: ALTER TOPIC orders SET retention.ms=3600000") }
            guard Set(changes.map(\.name)).count == changes.count else { throw Problem(message: "A config is changed once a statement.") }
            return .alterTopic(name, changes)
        case "DELETE":
            try topicWord(&rest, "DELETE TOPIC orders")
            guard let name = try token(&rest) else { throw Problem(message: "DELETE TOPIC takes a name: DELETE TOPIC orders") }
            try done("DELETE TOPIC takes a topic, nothing more.")
            return .deleteTopic(name)
        case "RESET":
            let example = "RESET OFFSETS billing TO EARLIEST"
            guard word(&rest)?.uppercased() == "OFFSETS" else { throw Problem(message: "Only a group's offsets are reset: \(example)") }
            guard let group = try token(&rest), group.uppercased() != "TO" else { throw Problem(message: "RESET OFFSETS takes a consumer group: \(example)") }
            var topic: String?
            var next = word(&rest)?.uppercased()
            if next == "TOPIC" {
                guard let name = try token(&rest) else { throw Problem(message: "TOPIC takes a topic: RESET OFFSETS billing TOPIC orders TO LATEST") }
                topic = name
                next = word(&rest)?.uppercased()
            }
            guard next == "TO", let target = word(&rest) else {
                throw Problem(message: "RESET OFFSETS says where to: TO EARLIEST, LATEST, TIMESTAMP <time> or OFFSET <n>.")
            }
            let to: KafkaWire.ResetTarget
            switch target.uppercased() {
            case "EARLIEST": to = .earliest
            case "LATEST": to = .latest
            case "TIMESTAMP":
                guard let text = word(&rest), let ms = milliseconds(text) else {
                    throw Problem(message: "TIMESTAMP takes milliseconds since 1970 or an ISO 8601 time: TIMESTAMP 2026-12-01T09:00:00Z")
                }
                to = .timestamp(ms)
            case "OFFSET":
                guard let n = word(&rest).flatMap({ Int64($0) }), n >= 0 else { throw Problem(message: "OFFSET takes a number, 0 or more: OFFSET 42") }
                to = .offset(n)
            default:
                throw Problem(message: "RESET OFFSETS goes TO EARLIEST, LATEST, TIMESTAMP <time> or OFFSET <n>, not \(target).")
            }
            var execute = false
            if let last = word(&rest) {
                guard last.uppercased() == "EXECUTE" else { throw Problem(message: "RESET OFFSETS ends with EXECUTE, or nothing for what would move.") }
                execute = true
            }
            try done("RESET OFFSETS ends with EXECUTE, nothing more.")
            return .resetOffsets(group: group, topic: topic, to: to, execute: execute)
        default:
            throw Problem(message: "\(first) isn't a Kafka command here: TOPICS, DESCRIBE, PEEK, TAIL, PUBLISH, GROUPS, LAG, CONFIGS, CREATE, ALTER, DELETE, RESET.")
        }
    }

    /// A time as milliseconds since 1970: the number itself, an ISO 8601
    /// time (its zone, else UTC), or a day — its midnight UTC.
    package static func milliseconds(_ text: String) -> Int64? {
        if let ms = Int64(text) { return ms >= 0 ? ms : nil }
        let formatter = ISO8601DateFormatter()
        for options: ISO8601DateFormatter.Options in [
            [.withInternetDateTime, .withFractionalSeconds], [.withInternetDateTime], [.withFullDate, .withTime, .withColonSeparatorInTime], [.withFullDate],
        ] {
            formatter.formatOptions = options
            formatter.timeZone = TimeZone(identifier: "UTC")
            if let date = formatter.date(from: text) { return Int64((date.timeIntervalSince1970 * 1000).rounded()) }
        }
        return nil
    }

    /// CREATE, ALTER and DELETE take TOPIC next.
    private static func topicWord(_ rest: inout Substring, _ example: String) throws {
        guard word(&rest)?.uppercased() == "TOPIC" else { throw Problem(message: "Only topics here: \(example)") }
    }

    /// `name=value`, the name not empty.
    private static func setting(_ text: String) -> (String, String)? {
        guard let equals = text.firstIndex(of: "="), equals != text.startIndex else { return nil }
        return (String(text[..<equals]), String(text[text.index(after: equals)...]))
    }

    /// The next word, spaces skipped.
    private static func word(_ rest: inout Substring) -> String? {
        rest = rest.drop { $0.isWhitespace }
        guard !rest.isEmpty else { return nil }
        let word = rest.prefix { !$0.isWhitespace }
        rest = rest.dropFirst(word.count)
        return String(word)
    }

    /// A name: a word, or `"…"` with `\"` inside.
    private static func token(_ rest: inout Substring) throws -> String? {
        rest = rest.drop { $0.isWhitespace }
        guard rest.first == "\"" else { return word(&rest) }
        var out = ""
        var i = rest.index(after: rest.startIndex)
        while i < rest.endIndex {
            let c = rest[i]
            if c == "\\", rest.index(after: i) < rest.endIndex {
                out.append(rest[rest.index(after: i)])
                i = rest.index(i, offsetBy: 2)
                continue
            }
            if c == "\"" {
                rest = rest[rest.index(after: i)...]
                return out
            }
            out.append(c)
            i = rest.index(after: i)
        }
        throw Problem(message: "A quoted name isn't closed.")
    }

    // MARK: What a statement does

    package static func verb(of statement: String) -> String {
        if let command = try? parse(statement) { return command.verb }
        return statement.trimmingCharacters(in: .whitespacesAndNewlines).prefix { !$0.isWhitespace }.uppercased()
    }

    /// Everything reads but PUBLISH and the topic's CREATE, ALTER and DELETE.
    package static func onlyReads(_ statement: String) -> Bool {
        guard let command = try? parse(statement) else { return false }
        return !command.writes
    }

    package static func agentReads(_ statement: String) -> Bool { onlyReads(statement) }

    /// What a reset's EXECUTE is asked with: the same reset without it,
    /// which only reads — its old → new shown in the question.
    package static func preview(of statement: String) -> String? {
        guard case .resetOffsets(let group, let topic, let to, true)? = try? parse(statement) else { return nil }
        return self.statement(.resetOffsets(group: group, topic: topic, to: to, execute: false))
    }

    /// A reset's preview as the question shows it: a line a partition,
    /// old → new, the first 50 and how many more.
    package static func previewText(_ result: QueryResult) -> String {
        guard let topic = result.columns.firstIndex(of: "topic"), let partition = result.columns.firstIndex(of: "partition"),
            let current = result.columns.firstIndex(of: "current"), let new = result.columns.firstIndex(of: "new")
        else { return result.message ?? "" }
        let lines = result.rows.prefix(50).map { row in
            "\(row[topic] ?? "")[\(row[partition] ?? "")]: \(row[current] ?? "none committed") → \(row[new] ?? "")"
        }
        let more = result.rows.count > 50 ? ["… and \(result.rows.count - 50) partitions more"] : []
        return (lines + more).joined(separator: "\n")
    }

    package static func previewNote(of statement: String) -> String? {
        preview(of: statement) == nil ? nil : "Read again when it runs, and refused if a consumer has joined since."
    }

    package static func danger(of statement: String) -> String? {
        guard case .deleteTopic(let name)? = try? parse(statement) else { return nil }
        return "DELETE TOPIC deletes “\(name)” and every message in it — they can't be had back, and its consumers' offsets go with it."
    }

    /// A topic's delete is confirmed by typing its name — in the console, the tree's menu and an agent's ask alike.
    package static func typedName(of statement: String) -> String? {
        guard case .deleteTopic(let name)? = try? parse(statement) else { return nil }
        return name
    }

    package static func subject(of statement: String) -> String? {
        switch try? parse(statement) {
        case .describe(let topic)?, .peek(let topic, _, _, _)?, .tail(let topic, _, _)?, .publish(let topic, _, _, _)?, .configs(let topic)?, .alterTopic(let topic, _)?, .deleteTopic(let topic)?:
            topic
        case .createTopic(let topic)?: topic.name
        case .lag(let group)?, .resetOffsets(let group, _, _, _)?: group
        default: nil
        }
    }

    /// What the panel's "Select Top" runs: a topic's newest messages, a group's lag.
    package static func browse(_ table: CatalogTable, limit: Int) -> String {
        table.schema == groupsSchema ? "LAG \(quoted(table.name))" : "PEEK \(quoted(table.name)) \(min(limit, maxPeek))"
    }

    /// A command as the console spells it — what the tree's menu writes
    /// into the console and runs there, asked as typed ones are.
    package static func statement(_ command: Command) -> String {
        switch command {
        case .configs(let topic): "CONFIGS \(quoted(topic))"
        case .deleteTopic(let topic): "DELETE TOPIC \(quoted(topic))"
        case .createTopic(let topic):
            (["CREATE TOPIC \(quoted(topic.name))"] + (topic.partitions > 0 ? ["PARTITIONS \(topic.partitions)"] : [])
                + (topic.replication > 0 ? ["REPLICATION \(topic.replication)"] : []) + topic.configs.map { "CONFIG \(quoted("\($0)=\($1)"))" })
                .joined(separator: " ")
        case .alterTopic(let topic, let changes):
            "ALTER TOPIC \(quoted(topic)) "
                + changes.map { change in
                    switch change {
                    case .set(let key, let value): "SET \(quoted("\(key)=\(value)"))"
                    case .reset(let key): "RESET \(quoted(key))"
                    }
                }.joined(separator: " ")
        case .lag(let group): "LAG \(quoted(group))"
        case .resetOffsets(let group, let topic, let to, let execute):
            (["RESET OFFSETS \(quoted(group))"] + (topic.map { ["TOPIC \(quoted($0))"] } ?? [])
                + {
                    switch to {
                    case .earliest: ["TO EARLIEST"]
                    case .latest: ["TO LATEST"]
                    case .timestamp(let ms): ["TO TIMESTAMP \(ms)"]
                    case .offset(let n): ["TO OFFSET \(n)"]
                    }
                }() + (execute ? ["EXECUTE"] : [])).joined(separator: " ")
        case .describe(let topic): "DESCRIBE \(quoted(topic))"
        case .topics: "TOPICS"
        case .groups: "GROUPS"
        case .peek(let topic, let count, let partition, let from):
            (["PEEK \(quoted(topic)) \(count)"] + (partition.map { ["PARTITION \($0)"] } ?? [])
                + {
                    switch from {
                    case .newest: [String]()
                    case .beginning: ["FROM BEGINNING"]
                    case .offset(let offset): ["FROM \(offset)"]
                    }
                }()).joined(separator: " ")
        case .tail(let topic, let partition, let from):
            (["TAIL \(quoted(topic))"] + (partition.map { ["PARTITION \($0)"] } ?? []) + (from.spelled.map { ["FROM \(quoted($0))"] } ?? []))
                .joined(separator: " ")
        case .publish(let topic, let partition, let key, let value):
            (["PUBLISH \(quoted(topic))"] + (partition.map { ["PARTITION \($0)"] } ?? []) + (key.map { ["KEY \(quoted($0))"] } ?? []) + [value])
                .joined(separator: " ")
        }
    }

    /// Create Topic…'s question.
    package static let createPromptDetail =
        "Its name: letters, digits, “.”, “_” and “-”. The broker's default partitions and replication — CREATE TOPIC in the console sets them and its configs."

    /// The tree's two: topics, and consumer groups.
    package static let topicsSchema = "topics"
    package static let groupsSchema = "groups"

    package static func quoted(_ name: String) -> String {
        name.unicodeScalars.contains(where: { $0.properties.isWhitespace || $0 == "\"" }) || name.isEmpty
            ? "\"" + name.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal) + "\"" : name
    }

    // MARK: Values

    /// A key's or value's bytes as the grid shows them: UTF-8 text as it
    /// is (cut at `cut`), anything else as hex and its size. `size`, the
    /// whole value's when only its start was kept.
    package static func text(_ bytes: [UInt8]?, size: Int? = nil, cut: Int = 50_000) -> String? {
        guard let bytes else { return nil }
        let total = max(size ?? 0, bytes.count)
        // A start cut in the middle of a character still reads as text.
        var kept = bytes
        var string = String(bytes: kept, encoding: .utf8)
        if string == nil, total > bytes.count {
            for drop in 1...3 where string == nil && kept.count > drop {
                string = String(bytes: kept.dropLast(drop), encoding: .utf8)
                if string != nil { kept = Array(kept.dropLast(drop)) }
            }
        }
        if let string, !string.unicodeScalars.contains(where: { $0.value < 0x20 && !"\n\r\t".unicodeScalars.contains($0) }) {
            return string.count > cut || total > kept.count ? String(string.prefix(cut)) + "… (\(total) bytes)" : string
        }
        let shown = bytes.prefix(32).map { String(format: "%02x", $0) }.joined()
        return "0x\(shown)\(total > 32 ? "…" : "") (\(total) bytes)"
    }
}
