import Foundation

/// Kafka's protocol as bytes, both ways — no client library: the client
/// that fits (`swift-kafka-client`) wants macOS 15, the app runs from 13
/// (issue-tracker#134). Requests and answers of the APIs the panel uses,
/// the classic versions and the flexible ones (KIP-482: compact strings,
/// arrays and bytes, tagged fields), the version the broker and this both
/// speak picked from ApiVersions; record batches (magic 2) read and
/// written. Pure. docs/architecture.md, Kafka.
package enum KafkaWire {
    package struct Failure: LocalizedError, Equatable {
        package let message: String
        /// The broker's error code, where one was the answer.
        package var code: Int16? = nil
        package init(_ message: String, code: Int16? = nil) {
            self.message = message
            self.code = code
        }
        package var errorDescription: String? { message }
    }

    /// The APIs, their keys, and the versions this reads: `range`'s lower
    /// end the oldest a Kafka 4 broker still takes where it dropped older
    /// ones (KIP-896), its upper the newest whose fields this knows (Kafka
    /// 4.4's message specs) — short of one that names topics only by id
    /// where the answer would then need them mapped back (OffsetFetch 10).
    package enum API: Int16, CaseIterable, Sendable {
        case produce = 0, fetch = 1, listOffsets = 2, metadata = 3, offsetFetch = 9, findCoordinator = 10
        case describeGroups = 15, listGroups = 16, saslHandshake = 17, apiVersions = 18, saslAuthenticate = 36
        case createTopics = 19, deleteTopics = 20, describeConfigs = 32, incrementalAlterConfigs = 44, offsetCommit = 8

        package var range: ClosedRange<Int16> {
            switch self {
            case .produce: 3...13
            case .fetch: 4...18
            case .listOffsets: 1...11
            case .metadata: 1...13
            case .offsetFetch: 2...9
            case .findCoordinator: 0...6
            case .describeGroups: 0...6
            case .listGroups: 0...5
            case .saslHandshake: 1...1
            // The first thing said, before any version is known: v0, which every broker answers.
            case .apiVersions: 0...0
            case .saslAuthenticate: 0...2
            case .createTopics: 2...7
            case .deleteTopics: 1...6
            case .describeConfigs: 1...4
            case .incrementalAlterConfigs: 0...1
            // 10 names topics by id only.
            case .offsetCommit: 2...9
            }
        }

        /// The first flexible version (tagged fields, compact types); nil: none is.
        package var flexibleFrom: Int16? {
            switch self {
            case .produce: 9
            case .fetch: 12
            case .listOffsets: 6
            case .metadata: 9
            case .offsetFetch: 6
            case .findCoordinator: 3
            case .describeGroups: 5
            case .listGroups: 3
            case .saslHandshake: nil
            case .apiVersions: 3
            case .saslAuthenticate: 2
            case .createTopics: 5
            case .deleteTopics: 4
            case .describeConfigs: 4
            case .incrementalAlterConfigs: 1
            case .offsetCommit: 8
            }
        }

        package func isFlexible(_ version: Int16) -> Bool { flexibleFrom.map { version >= $0 } ?? false }

        package var name: String {
            switch self {
            case .produce: "Produce"
            case .fetch: "Fetch"
            case .listOffsets: "ListOffsets"
            case .metadata: "Metadata"
            case .offsetFetch: "OffsetFetch"
            case .findCoordinator: "FindCoordinator"
            case .describeGroups: "DescribeGroups"
            case .listGroups: "ListGroups"
            case .saslHandshake: "SaslHandshake"
            case .apiVersions: "ApiVersions"
            case .saslAuthenticate: "SaslAuthenticate"
            case .createTopics: "CreateTopics"
            case .deleteTopics: "DeleteTopics"
            case .describeConfigs: "DescribeConfigs"
            case .incrementalAlterConfigs: "IncrementalAlterConfigs"
            case .offsetCommit: "OffsetCommit"
            }
        }
    }

    /// The version to speak: the newest both say — at most `upTo` where
    /// the caller can't fill a newer one's fields — or why there is none.
    package static func version(of api: API, broker: [Int16: ClosedRange<Int16>], upTo: Int16? = nil) throws -> Int16 {
        guard let theirs = broker[api.rawValue] else { throw Failure("The broker doesn't speak \(api.name).") }
        let mine = api.range.lowerBound...min(api.range.upperBound, max(api.range.lowerBound, upTo ?? api.range.upperBound))
        guard theirs.lowerBound <= mine.upperBound, mine.lowerBound <= theirs.upperBound else {
            let when = theirs.lowerBound > mine.upperBound ? "only from version \(theirs.lowerBound)" : "only up to version \(theirs.upperBound)"
            throw Failure("The broker speaks \(api.name) \(when); Overterm speaks \(mine.lowerBound)–\(mine.upperBound).")
        }
        return min(mine.upperBound, theirs.upperBound)
    }

    // MARK: Bytes

    /// A request's body. `flexible`: strings, arrays and bytes compact (their
    /// length + 1 as an unsigned varint, 0 for null), and `tags()` closes
    /// each structure with its tagged fields — none, from here.
    package struct Writer {
        package private(set) var bytes: [UInt8] = []
        package let flexible: Bool
        package init(flexible: Bool = false) { self.flexible = flexible }

        package mutating func int8(_ v: Int8) { bytes.append(UInt8(bitPattern: v)) }
        package mutating func bool(_ v: Bool) { bytes.append(v ? 1 : 0) }
        package mutating func int16(_ v: Int16) { append(UInt16(bitPattern: v)) }
        package mutating func int32(_ v: Int32) { append(UInt32(bitPattern: v)) }
        package mutating func uint32(_ v: UInt32) { append(v) }
        package mutating func int64(_ v: Int64) { append(UInt64(bitPattern: v)) }

        private mutating func append<T: FixedWidthInteger>(_ v: T) {
            withUnsafeBytes(of: v.bigEndian) { bytes.append(contentsOf: $0) }
        }

        /// A compact length: n + 1, null 0.
        private mutating func length(_ count: Int?) {
            uvarint(UInt64(count.map { $0 + 1 } ?? 0))
        }

        package mutating func string(_ s: String?) {
            guard let s else { return flexible ? length(nil) : int16(-1) }
            // A protocol string is at most Int16.max bytes; names are checked long before.
            let utf8 = Array(s.utf8.prefix(Int(Int16.max)))
            if flexible { length(utf8.count) } else { int16(Int16(utf8.count)) }
            bytes += utf8
        }

        package mutating func data(_ b: [UInt8]?) {
            guard let b else { return flexible ? length(nil) : int32(-1) }
            if flexible { length(b.count) } else { int32(Int32(b.count)) }
            bytes += b
        }

        package mutating func array<T>(_ items: [T]?, _ each: (inout Writer, T) -> Void) {
            guard let items else { return flexible ? length(nil) : int32(-1) }
            if flexible { length(items.count) } else { int32(Int32(items.count)) }
            for item in items { each(&self, item) }
        }

        /// A structure's tagged fields: none sent. Nothing on a classic version.
        package mutating func tags() { if flexible { uvarint(0) } }

        /// A UUID's 16 bytes; anything else as the zero UUID (none).
        package mutating func uuid(_ id: [UInt8]?) {
            bytes += id.flatMap { $0.count == 16 ? $0 : nil } ?? [UInt8](repeating: 0, count: 16)
        }

        /// 7 bits a byte, no zig-zag: compact lengths, tag numbers.
        package mutating func uvarint(_ v: UInt64) {
            var u = v
            while u >= 0x80 {
                bytes.append(UInt8(u & 0x7F) | 0x80)
                u >>= 7
            }
            bytes.append(UInt8(u))
        }

        /// Zig-zag, then 7 bits a byte, as protobuf.
        package mutating func varint(_ v: Int64) {
            uvarint(UInt64(bitPattern: (v << 1) ^ (v >> 63)))
        }

        package mutating func varData(_ b: [UInt8]?) {
            guard let b else { return varint(-1) }
            varint(Int64(b.count))
            bytes += b
        }

        package mutating func raw(_ b: [UInt8]) { bytes += b }
    }

    /// An answer's body; `flexible` as `Writer`'s. Every length and count is
    /// checked against what is left before anything is taken or reserved.
    package struct Reader {
        package let bytes: [UInt8]
        package private(set) var at: Int
        private let end: Int
        package let flexible: Bool

        package init(_ bytes: [UInt8], from start: Int = 0, to end: Int? = nil, flexible: Bool = false) {
            self.bytes = bytes
            at = start
            self.end = min(end ?? bytes.count, bytes.count)
            self.flexible = flexible
        }

        package var remaining: Int { end - at }

        package mutating func take(_ count: Int) throws -> ArraySlice<UInt8> {
            guard count >= 0, count <= remaining else { throw Failure("Kafka's answer ended early.") }
            defer { at += count }
            return bytes[at..<at + count]
        }

        private mutating func integer<T: FixedWidthInteger>(_: T.Type) throws -> T {
            var v: T = 0
            for byte in try take(MemoryLayout<T>.size) { v = v << 8 | T(byte) }
            return v
        }

        package mutating func int8() throws -> Int8 { Int8(bitPattern: try integer(UInt8.self)) }
        package mutating func bool() throws -> Bool { try int8() != 0 }
        package mutating func int16() throws -> Int16 { Int16(bitPattern: try integer(UInt16.self)) }
        package mutating func int32() throws -> Int32 { Int32(bitPattern: try integer(UInt32.self)) }
        package mutating func uint32() throws -> UInt32 { try integer(UInt32.self) }
        package mutating func int64() throws -> Int64 { Int64(bitPattern: try integer(UInt64.self)) }

        /// A compact length: nil for null, else n (the varint less one),
        /// never more than is left.
        private mutating func length() throws -> Int? {
            let raw = try uvarint()
            guard raw > 0 else { return nil }
            guard raw - 1 <= UInt64(remaining) else { throw Failure("Kafka's answer ended early.") }
            return Int(raw - 1)
        }

        package mutating func string() throws -> String? {
            let length = flexible ? try length() : Int(try int16())
            guard let length, length >= 0 else { return nil }
            return String(decoding: try take(length), as: UTF8.self)
        }

        package mutating func data() throws -> [UInt8]? {
            let length = flexible ? try length() : Int(try int32())
            guard let length, length >= 0 else { return nil }
            return Array(try take(length))
        }

        package mutating func array<T>(_ each: (inout Reader) throws -> T) throws -> [T] {
            let count = flexible ? try length() ?? 0 : Int(try int32())
            guard count > 0 else { return [] }
            // Each element is at least a byte: a count past what is left is a broken answer.
            guard count <= remaining else { throw Failure("Kafka's answer ended early.") }
            var items: [T] = []
            items.reserveCapacity(count)
            for _ in 0..<count { items.append(try each(&self)) }
            return items
        }

        /// A structure's tagged fields, passed over whatever they say:
        /// each its tag and size, the size checked. Nothing on a classic version.
        package mutating func skipTags() throws {
            guard flexible else { return }
            let count = try uvarint()
            // Each field is at least two bytes (its tag and its size).
            guard count <= UInt64(remaining / 2) else { throw Failure("Kafka's answer has a broken count of tagged fields.") }
            for _ in 0..<count {
                _ = try uvarint()
                let size = try uvarint()
                guard size <= UInt64(remaining) else { throw Failure("Kafka's answer ended early.") }
                _ = try take(Int(size))
            }
        }

        /// A UUID's 16 bytes; nil for the zero UUID (none).
        package mutating func uuid() throws -> [UInt8]? {
            let id = Array(try take(16))
            return id.allSatisfy { $0 == 0 } ? nil : id
        }

        /// 7 bits a byte, at most 64 bits.
        package mutating func uvarint() throws -> UInt64 {
            var u: UInt64 = 0
            var shift: UInt64 = 0
            while true {
                guard shift < 64 else { throw Failure("A varint in Kafka's answer runs past 64 bits.") }
                let byte = try take(1).first!
                u |= UInt64(byte & 0x7F) << shift
                if byte < 0x80 { break }
                shift += 7
            }
            return u
        }

        package mutating func varint() throws -> Int64 {
            let u = try uvarint()
            return Int64(bitPattern: u >> 1) ^ -Int64(bitPattern: u & 1)
        }

        package mutating func varData() throws -> [UInt8]? {
            let length = Int(try varint())
            guard length >= 0 else { return nil }
            return Array(try take(length))
        }
    }

    // MARK: Frames

    package static let clientID = "overterm"

    /// A request as it goes on the wire: its size, the header — v1, or v2
    /// (tagged fields after the client id) for a flexible version — the body.
    package static func request(_ api: API, version: Int16, correlation: Int32, body: [UInt8]) -> [UInt8] {
        var header = Writer()
        header.int16(api.rawValue)
        header.int16(version)
        header.int32(correlation)
        // The client id stays a classic string in header v2 too.
        header.string(clientID)
        if api.isFlexible(version) { header.uvarint(0) }
        var frame = Writer()
        frame.int32(Int32(header.bytes.count + body.count))
        frame.raw(header.bytes)
        frame.raw(body)
        return frame.bytes
    }

    /// One whole answer at the start of `bytes`: its correlation id, its
    /// body and the bytes it took; nil until all of it has come.
    package static func answer(_ bytes: [UInt8]) throws -> (correlation: Int32, body: [UInt8], length: Int)? {
        guard bytes.count >= 4 else { return nil }
        var reader = Reader(bytes)
        let size = Int(try reader.int32())
        guard size >= 4, size <= 256 << 20 else { throw Failure("Kafka's answer said it was \(size) bytes long.") }
        guard bytes.count >= 4 + size else { return nil }
        let correlation = try reader.int32()
        return (correlation, Array(bytes[8..<4 + size]), 4 + size)
    }

    /// An answer's body without the rest of its header: a flexible
    /// version's header (v1) carries tagged fields after the correlation
    /// id — except ApiVersions', always v0 so that any client can read it.
    package static func body(of answer: [UInt8], api: API, version: Int16) throws -> [UInt8] {
        guard api.isFlexible(version), api != .apiVersions else { return answer }
        var r = Reader(answer, flexible: true)
        try r.skipTags()
        return Array(answer[r.at...])
    }

    // MARK: Errors

    /// A Kafka error code in words.
    package static func error(_ code: Int16) -> String {
        let names: [Int16: String] = [
            -1: "an error the broker didn't name", 1: "OFFSET_OUT_OF_RANGE", 2: "CORRUPT_MESSAGE",
            3: "UNKNOWN_TOPIC_OR_PARTITION — no such topic", 5: "LEADER_NOT_AVAILABLE", 6: "NOT_LEADER_OR_FOLLOWER", 7: "REQUEST_TIMED_OUT",
            10: "MESSAGE_TOO_LARGE", 14: "COORDINATOR_LOAD_IN_PROGRESS", 15: "COORDINATOR_NOT_AVAILABLE", 16: "NOT_COORDINATOR",
            17: "INVALID_TOPIC_EXCEPTION", 19: "NOT_ENOUGH_REPLICAS", 29: "TOPIC_AUTHORIZATION_FAILED — this user may not read or write the topic",
            30: "GROUP_AUTHORIZATION_FAILED — this user may not describe the group", 31: "CLUSTER_AUTHORIZATION_FAILED",
            33: "UNSUPPORTED_SASL_MECHANISM", 34: "ILLEGAL_SASL_STATE", 35: "UNSUPPORTED_VERSION", 58: "SASL_AUTHENTICATION_FAILED",
            69: "GROUP_ID_NOT_FOUND", 87: "INVALID_RECORD", 36: "TOPIC_ALREADY_EXISTS — a topic of that name is there",
            37: "INVALID_PARTITIONS", 38: "INVALID_REPLICATION_FACTOR — more replicas than brokers?", 40: "INVALID_CONFIG", 41: "NOT_CONTROLLER",
            42: "INVALID_REQUEST", 44: "POLICY_VIOLATION — the cluster's create-topic policy refused it",
            73: "TOPIC_DELETION_DISABLED — the cluster has delete.topic.enable off", 12: "OFFSET_METADATA_TOO_LARGE", 22: "ILLEGAL_GENERATION", 25: "UNKNOWN_MEMBER_ID",
            27: "REBALANCE_IN_PROGRESS — a consumer is joining the group",
            28: "INVALID_COMMIT_OFFSET_SIZE", 68: "NON_EMPTY_GROUP — a consumer is in the group",
            100: "UNKNOWN_TOPIC_ID — the topic's id changed (deleted and made again?)",
        ]
        return names[code] ?? "error \(code)"
    }

    // MARK: ApiVersions

    package static func apiVersions(_ body: [UInt8]) throws -> [Int16: ClosedRange<Int16>] {
        var r = Reader(body)
        let code = try r.int16()
        let keys = try r.array { r in (try r.int16(), try r.int16(), try r.int16()) }
        guard code == 0 || !keys.isEmpty else { throw Failure("The broker refused ApiVersions: \(error(code)).") }
        var versions: [Int16: ClosedRange<Int16>] = [:]
        for (key, low, high) in keys where low <= high { versions[key] = low...high }
        return versions
    }

    // MARK: Metadata

    package struct Broker: Equatable, Sendable {
        package var id: Int32
        package var host: String
        package var port: Int32
        package var rack: String?
    }

    package struct Partition: Equatable, Sendable {
        package var index: Int32
        package var error: Int16
        package var leader: Int32
        package var replicas: [Int32]
        package var inSync: [Int32]
        package var offline: [Int32] = []
    }

    package struct Topic: Equatable, Sendable {
        package var name: String
        package var error: Int16
        package var isInternal: Bool
        package var partitions: [Partition]
        /// Its id (Metadata 10+), which Fetch 13+ and Produce 13 name it by; nil when unknown.
        package var id: [UInt8]? = nil
    }

    package struct Metadata: Equatable, Sendable {
        package var brokers: [Broker]
        package var clusterID: String?
        package var controller: Int32
        package var topics: [Topic]
    }

    /// Metadata, every topic's or those named; `create` lets a broker that
    /// does (`auto.create.topics.enable`) make a missing one — PUBLISH's,
    /// as producers have it, never a read's.
    package static func metadataRequest(version: Int16, topics: [String]?, create: Bool = false) -> [UInt8] {
        var w = Writer(flexible: API.metadata.isFlexible(version))
        w.array(topics) { w, name in
            if version >= 10 { w.uuid(nil) }
            w.string(name)
            w.tags()
        }
        if version >= 4 { w.bool(create) }
        if (8...10).contains(version) { w.bool(false) }  // the cluster's authorized operations: not asked
        if version >= 8 { w.bool(false) }  // nor each topic's
        w.tags()
        return w.bytes
    }

    package static func metadata(_ body: [UInt8], version: Int16) throws -> Metadata {
        var r = Reader(body, flexible: API.metadata.isFlexible(version))
        if version >= 3 { _ = try r.int32() }
        let brokers = try r.array { r in
            let broker = Broker(id: try r.int32(), host: try r.string() ?? "", port: try r.int32(), rack: version >= 1 ? try r.string() : nil)
            try r.skipTags()
            return broker
        }
        let cluster = version >= 2 ? try r.string() : nil
        let controller = version >= 1 ? try r.int32() : -1
        let topics = try r.array { r -> Topic in
            let error = try r.int16()
            let name = try r.string() ?? ""
            let id = version >= 10 ? try r.uuid() : nil
            let isInternal = version >= 1 ? try r.bool() : false
            let partitions = try r.array { r -> Partition in
                let error = try r.int16()
                let index = try r.int32()
                let leader = try r.int32()
                if version >= 7 { _ = try r.int32() }
                let replicas = try r.array { try $0.int32() }
                let inSync = try r.array { try $0.int32() }
                let offline = version >= 5 ? try r.array { try $0.int32() } : []
                try r.skipTags()
                return Partition(index: index, error: error, leader: leader, replicas: replicas, inSync: inSync, offline: offline)
            }
            if version >= 8 { _ = try r.int32() }
            try r.skipTags()
            return Topic(name: name, error: error, isInternal: isInternal, partitions: partitions.sorted { $0.index < $1.index }, id: id)
        }
        if (8...10).contains(version) { _ = try r.int32() }
        if version >= 13 {
            let code = try r.int16()
            if code != 0 { throw Failure("Metadata refused: \(error(code)).") }
        }
        try r.skipTags()
        return Metadata(brokers: brokers, clusterID: cluster, controller: controller, topics: topics)
    }

    // MARK: ListOffsets

    /// The offset of a partition's next message (`latest`) or its first kept one (`earliest`).
    package static let latest: Int64 = -1
    package static let earliest: Int64 = -2

    package static func listOffsetsRequest(version: Int16, _ asks: [String: [(partition: Int32, timestamp: Int64)]]) -> [UInt8] {
        var w = Writer(flexible: API.listOffsets.isFlexible(version))
        w.int32(-1)
        if version >= 2 { w.int8(0) }
        w.array(asks.keys.sorted()) { w, topic in
            w.string(topic)
            w.array(asks[topic] ?? []) { w, ask in
                w.int32(ask.partition)
                if version >= 4 { w.int32(-1) }
                w.int64(ask.timestamp)
                w.tags()
            }
            w.tags()
        }
        if version >= 10 { w.int32(30_000) }  // a tiered partition's offset may take a moment (KIP-1075)
        w.tags()
        return w.bytes
    }

    /// Each topic's partitions' offsets; a partition that failed, its error.
    package static func listOffsets(_ body: [UInt8], version: Int16) throws -> [String: [Int32: Result<Int64, Failure>]] {
        var r = Reader(body, flexible: API.listOffsets.isFlexible(version))
        if version >= 2 { _ = try r.int32() }
        var out: [String: [Int32: Result<Int64, Failure>]] = [:]
        for (topic, partitions) in try r.array({ r -> (String, [(Int32, Int16, Int64)]) in
            let name = try r.string() ?? ""
            let partitions = try r.array { r -> (Int32, Int16, Int64) in
                let index = try r.int32()
                let error = try r.int16()
                _ = try r.int64()
                let offset = try r.int64()
                if version >= 4 { _ = try r.int32() }
                try r.skipTags()
                return (index, error, offset)
            }
            try r.skipTags()
            return (name, partitions)
        }) {
            for (index, error, offset) in partitions {
                out[topic, default: [:]][index] = error == 0 ? .success(offset) : .failure(Failure(Self.error(error)))
            }
        }
        try r.skipTags()
        return out
    }

    // MARK: Fetch

    /// The newest Fetch a topic without a known id can be asked by: 13 on names it by id.
    package static let lastFetchByName: Int16 = 12

    package static func fetchRequest(
        version: Int16, topic: String, topicID: [UInt8]? = nil, partitions: [(partition: Int32, offset: Int64)], maxBytes: Int32, maxWait: Int32 = 500
    ) -> [UInt8] {
        var w = Writer(flexible: API.fetch.isFlexible(version))
        if version <= 14 { w.int32(-1) }  // replica_id: a consumer, never a follower (15+: ReplicaState, a tagged field, not sent)
        w.int32(maxWait)  // max_wait_ms: a tail's long poll waits longer
        w.int32(1)  // min_bytes
        w.int32(maxBytes)
        w.int8(0)  // read_uncommitted: what is there, as a console consumer sees it
        if version >= 7 {
            w.int32(0)  // no fetch session
            w.int32(-1)
        }
        w.array([topic]) { w, topic in
            if version >= 13 { w.uuid(topicID) } else { w.string(topic) }
            w.array(partitions) { w, p in
                w.int32(p.partition)
                if version >= 9 { w.int32(-1) }
                w.int64(p.offset)
                if version >= 12 { w.int32(-1) }  // last fetched epoch: a consumer's none
                if version >= 5 { w.int64(-1) }
                w.int32(maxBytes)
                w.tags()
            }
            w.tags()
        }
        if version >= 7 { w.array([Int]()) { _, _ in } }
        if version >= 11 { w.string("") }
        w.tags()
        return w.bytes
    }

    package struct FetchedPartition: Equatable, Sendable {
        package var partition: Int32
        package var error: Int16
        package var highWatermark: Int64
        package var records: [UInt8]
    }

    package static func fetch(_ body: [UInt8], version: Int16) throws -> [FetchedPartition] {
        var r = Reader(body, flexible: API.fetch.isFlexible(version))
        _ = try r.int32()
        if version >= 7 {
            let code = try r.int16()
            _ = try r.int32()
            if code != 0 { throw Failure("Fetch refused: \(error(code)).") }
        }
        var out: [FetchedPartition] = []
        for partitions in try r.array({ r -> [FetchedPartition] in
            if version >= 13 { _ = try r.uuid() } else { _ = try r.string() }
            let partitions = try r.array { r -> FetchedPartition in
                let index = try r.int32()
                let error = try r.int16()
                let high = try r.int64()
                _ = try r.int64()
                if version >= 5 { _ = try r.int64() }
                _ = try r.array { r in
                    let aborted = (try r.int64(), try r.int64())
                    try r.skipTags()
                    return aborted
                }
                if version >= 11 { _ = try r.int32() }
                let fetched = FetchedPartition(partition: index, error: error, highWatermark: high, records: try r.data() ?? [])
                try r.skipTags()
                return fetched
            }
            try r.skipTags()
            return partitions
        }) {
            out += partitions
        }
        try r.skipTags()
        return out
    }

    // MARK: Record batches

    package struct Header: Equatable, Sendable {
        package var key: String
        package var value: [UInt8]?
    }

    package struct Message: Equatable, Sendable {
        package var partition: Int32 = 0
        package var offset: Int64
        package var timestamp: Int64
        package var key: [UInt8]?
        package var value: [UInt8]?
        package var headers: [Header] = []
        /// The value's whole size, when `value` keeps only its start.
        package var valueSize = 0

        package init(
            partition: Int32 = 0, offset: Int64, timestamp: Int64, key: [UInt8]?, value: [UInt8]?, headers: [Header] = [], valueSize: Int = 0
        ) {
            self.partition = partition
            self.offset = offset
            self.timestamp = timestamp
            self.key = key
            self.value = value
            self.headers = headers
            self.valueSize = valueSize
        }
    }

    package enum Codec: Int16, Sendable {
        case none = 0, gzip, snappy, lz4, zstd
        package var name: String { ["none", "gzip", "snappy", "lz4", "zstd"][Int(rawValue)] }
    }

    /// What a fetch may decode in all: batches past it wait for the next.
    package static let decodeBudget = 128 << 20
    /// What of a key or a value is kept: the grid shows less.
    package static let kept = 64 << 10

    /// The messages of a fetch's records: every whole batch, a transaction's
    /// markers left out, one cut off at the end (the size asked for) left
    /// for the next fetch — and the offset where the next fetch starts (nil:
    /// no batch was whole). Decoding stops once `wanted` messages from
    /// `from` on are in, or `decodeBudget` bytes were opened. A compressed
    /// batch is opened by `inflate`; a key or value keeps its first `kept`
    /// bytes.
    package static func messages(
        _ records: [UInt8], from: Int64 = 0, wanted: Int = .max, inflate: (Codec, [UInt8]) throws -> [UInt8]
    ) throws -> (messages: [Message], next: Int64?) {
        var messages: [Message] = []
        var next: Int64?
        var decoded = 0
        var at = 0
        while records.count - at >= 12 {
            var head = Reader(records, from: at)
            let baseOffset = try head.int64()
            let length = Int(try head.int32())
            let end = at + 12 + length
            guard length > 0, end <= records.count else { break }
            var r = Reader(records, from: at + 12, to: end)
            _ = try r.int32()
            let magic = try r.int8()
            guard magic == 2 else {
                throw Failure("A batch in the old message format (magic \(magic)) — written before Kafka 0.11 — isn't read here.")
            }
            let crc = try r.uint32()
            let checked = Array(records[(at + 21)..<end])
            guard crc32c(checked) == crc else { throw Failure("A batch at offset \(baseOffset) fails its CRC: the bytes are damaged.") }
            let attributes = try r.int16()
            let lastOffsetDelta = try r.int32()
            let batchNext = baseOffset + Int64(lastOffsetDelta) + 1
            let baseTimestamp = try r.int64()
            let maxTimestamp = try r.int64()
            _ = try r.int64()
            _ = try r.int16()
            _ = try r.int32()
            let count = Int(try r.int32())
            guard count >= 0 else { throw Failure("A batch at offset \(baseOffset) says it holds \(count) records.") }
            // The broker's own time (LogAppendTime): every record's is the batch's.
            let appendTime = attributes & 0x08 != 0
            at = end
            guard decoded < decodeBudget, messages.count < wanted else { break }
            next = batchNext
            // A transaction's commit or abort marker: no message of anyone's.
            if attributes & 0x20 != 0 { continue }
            guard let codec = Codec(rawValue: attributes & 0x07) else { throw Failure("A batch at offset \(baseOffset) is compressed in a way Kafka doesn't name (\(attributes & 0x07)).") }
            let payload = Array(records[r.at..<end])
            let plain = codec == .none ? payload : try inflate(codec, payload)
            decoded += plain.count
            var m = Reader(plain)
            for _ in 0..<count {
                let size = try m.varint()
                guard size >= 0, size <= Int64(m.remaining) else { throw Failure("A record at offset \(baseOffset) runs past its batch.") }
                let start = m.at
                _ = try m.take(Int(size))
                var one = Reader(plain, from: start, to: start + Int(size))
                _ = try one.int8()
                let timestampDelta = try one.varint()
                let offsetDelta = try one.varint()
                let key = try one.varData()
                let value = try one.varData()
                let headerCount = try one.varint()
                guard headerCount >= 0, headerCount <= Int64(one.remaining) else { throw Failure("A record at offset \(baseOffset) has a broken header count.") }
                var headers: [Header] = []
                for _ in 0..<Int(headerCount) {
                    let name = try one.varData().map { String(decoding: $0, as: UTF8.self) } ?? ""
                    headers.append(Header(key: name, value: try one.varData()))
                }
                let offset = baseOffset + offsetDelta
                guard offset >= from else { continue }
                messages.append(
                    Message(
                        offset: offset, timestamp: appendTime ? maxTimestamp : baseTimestamp + timestampDelta, key: key.map { Array($0.prefix(kept)) },
                        value: value.map { Array($0.prefix(kept)) }, headers: headers, valueSize: value?.count ?? 0))
                if messages.count >= wanted {
                    next = offset + 1
                    break
                }
            }
        }
        return (messages, next)
    }

    /// One message as a batch of its own, uncompressed, for Produce.
    package static func batch(key: [UInt8]?, value: [UInt8]?, headers: [Header] = [], timestamp: Int64) -> [UInt8] {
        var record = Writer()
        record.int8(0)
        record.varint(0)  // timestamp delta
        record.varint(0)  // offset delta
        record.varData(key)
        record.varData(value)
        record.varint(Int64(headers.count))
        for header in headers {
            record.varData(Array(header.key.utf8))
            record.varData(header.value)
        }
        var records = Writer()
        records.varint(Int64(record.bytes.count))
        records.raw(record.bytes)
        // What the CRC covers: attributes to the end.
        var checked = Writer()
        checked.int16(0)
        checked.int32(0)  // last offset delta
        checked.int64(timestamp)
        checked.int64(timestamp)
        checked.int64(-1)  // producer id: none
        checked.int16(-1)
        checked.int32(-1)
        checked.int32(1)
        checked.raw(records.bytes)
        var batch = Writer()
        batch.int64(0)
        batch.int32(Int32(4 + 1 + 4 + checked.bytes.count))
        batch.int32(-1)  // partition leader epoch
        batch.int8(2)
        batch.uint32(crc32c(checked.bytes))
        batch.raw(checked.bytes)
        return batch.bytes
    }

    // MARK: Produce

    /// The newest Produce a topic without a known id can be sent by: 13 names it by id.
    package static let lastProduceByName: Int16 = 12

    package static func produceRequest(version: Int16, topic: String, topicID: [UInt8]? = nil, partition: Int32, batch: [UInt8]) -> [UInt8] {
        var w = Writer(flexible: API.produce.isFlexible(version))
        w.string(nil)  // no transaction
        w.int16(-1)  // acks: every in-sync replica
        w.int32(15_000)
        w.array([topic]) { w, topic in
            if version >= 13 { w.uuid(topicID) } else { w.string(topic) }
            w.array([partition]) { w, partition in
                w.int32(partition)
                w.data(batch)
                w.tags()
            }
            w.tags()
        }
        w.tags()
        return w.bytes
    }

    /// The offset the message was written at, or why it wasn't.
    package static func produce(_ body: [UInt8], version: Int16) throws -> Int64 {
        var r = Reader(body, flexible: API.produce.isFlexible(version))
        var result: Result<Int64, Failure> = .failure(Failure("The broker's answer named no partition."))
        _ = try r.array { r in
            if version >= 13 { _ = try r.uuid() } else { _ = try r.string() }
            _ = try r.array { r in
                _ = try r.int32()
                let code = try r.int16()
                let offset = try r.int64()
                _ = try r.int64()
                if version >= 5 { _ = try r.int64() }
                var said: String?
                if version >= 8 {
                    _ = try r.array { r in
                        let one = (try r.int32(), try r.string())
                        try r.skipTags()
                        return one
                    }
                    said = try r.string()
                }
                try r.skipTags()
                result = code == 0 ? .success(offset) : .failure(Failure("The broker refused the message: \(error(code))\(said.map { " — \($0)" } ?? "").", code: code))
            }
            try r.skipTags()
        }
        return try result.get()
    }

    // MARK: Groups

    package static func findCoordinatorRequest(version: Int16, group: String) -> [UInt8] {
        var w = Writer(flexible: API.findCoordinator.isFlexible(version))
        if version >= 4 {
            w.int8(0)  // a group's
            w.array([group]) { w, key in w.string(key) }
        } else {
            w.string(group)
            if version >= 1 { w.int8(0) }
        }
        w.tags()
        return w.bytes
    }

    package static func findCoordinator(_ body: [UInt8], version: Int16) throws -> Broker {
        var r = Reader(body, flexible: API.findCoordinator.isFlexible(version))
        if version >= 1 { _ = try r.int32() }
        if version >= 4 {
            // One key asked: its answer, whichever it is.
            let found = try r.array { r -> (Broker, Int16, String?) in
                _ = try r.string()
                let broker = Broker(id: try r.int32(), host: try r.string() ?? "", port: try r.int32())
                let code = try r.int16()
                let said = try r.string()
                try r.skipTags()
                return (broker, code, said)
            }
            guard let (broker, code, said) = found.first else { throw Failure("The broker named no coordinator for the group.") }
            guard code == 0 else { throw Failure("No coordinator for the group: \(error(code))\(said.map { " — \($0)" } ?? "").") }
            return broker
        }
        let code = try r.int16()
        let said = version >= 1 ? try r.string() : nil
        let broker = Broker(id: try r.int32(), host: try r.string() ?? "", port: try r.int32())
        guard code == 0 else { throw Failure("No coordinator for the group: \(error(code))\(said.map { " — \($0)" } ?? "").") }
        return broker
    }

    package struct GroupListing: Equatable, Sendable {
        package var id: String
        package var protocolType: String
        /// Its state (ListGroups 4+), its type — classic, consumer, share — (5+).
        package var state: String? = nil
        package var type: String? = nil
    }

    package static func listGroupsRequest(version: Int16) -> [UInt8] {
        var w = Writer(flexible: API.listGroups.isFlexible(version))
        if version >= 4 { w.array([String]()) { _, _ in } }  // every state
        if version >= 5 { w.array([String]()) { _, _ in } }  // every type
        w.tags()
        return w.bytes
    }

    package static func listGroups(_ body: [UInt8], version: Int16) throws -> [GroupListing] {
        var r = Reader(body, flexible: API.listGroups.isFlexible(version))
        if version >= 1 { _ = try r.int32() }
        let code = try r.int16()
        guard code == 0 else { throw Failure("ListGroups refused: \(error(code)).") }
        let groups = try r.array { r in
            var group = GroupListing(id: try r.string() ?? "", protocolType: try r.string() ?? "")
            if version >= 4 { group.state = try r.string() }
            if version >= 5 { group.type = try r.string() }
            try r.skipTags()
            return group
        }
        try r.skipTags()
        return groups
    }

    package struct Group: Equatable, Sendable {
        package var id: String
        package var error: Int16
        package var state: String
        package var protocolType: String
        package var assignor: String
        package var members: [(id: String, client: String, host: String)]

        package static func == (a: Group, b: Group) -> Bool {
            a.id == b.id && a.state == b.state && a.members.map(\.id) == b.members.map(\.id)
        }
    }

    package static func describeGroupsRequest(version: Int16, groups: [String]) -> [UInt8] {
        var w = Writer(flexible: API.describeGroups.isFlexible(version))
        w.array(groups) { w, group in w.string(group) }
        if version >= 3 { w.bool(false) }
        w.tags()
        return w.bytes
    }

    package static func describeGroups(_ body: [UInt8], version: Int16) throws -> [Group] {
        var r = Reader(body, flexible: API.describeGroups.isFlexible(version))
        if version >= 1 { _ = try r.int32() }
        let groups = try r.array { r -> Group in
            let code = try r.int16()
            if version >= 6 { _ = try r.string() }
            let id = try r.string() ?? ""
            let state = try r.string() ?? ""
            let type = try r.string() ?? ""
            let assignor = try r.string() ?? ""
            let members = try r.array { r -> (String, String, String) in
                let member = try r.string() ?? ""
                if version >= 4 { _ = try r.string() }
                let client = try r.string() ?? ""
                let host = try r.string() ?? ""
                _ = try r.data()
                _ = try r.data()
                try r.skipTags()
                return (member, client, host)
            }
            if version >= 3 { _ = try r.int32() }
            try r.skipTags()
            return Group(id: id, error: code, state: state, protocolType: type, assignor: assignor, members: members.map { (id: $0.0, client: $0.1, host: $0.2) })
        }
        try r.skipTags()
        return groups
    }

    package static func offsetFetchRequest(version: Int16, group: String) -> [UInt8] {
        var w = Writer(flexible: API.offsetFetch.isFlexible(version))
        if version >= 8 {
            w.array([group]) { w, group in
                w.string(group)
                if version >= 9 {
                    w.string(nil)  // no member: an admin's read
                    w.int32(-1)
                }
                w.array([String]?.none) { _, _ in }  // every topic it has committed for
                w.tags()
            }
        } else {
            w.string(group)
            w.array([String]?.none) { _, _ in }
        }
        if version >= 7 { w.bool(false) }  // committed offsets as they are, pending ones not waited for
        w.tags()
        return w.bytes
    }

    /// A group's committed offsets, by topic and partition.
    package static func offsetFetch(_ body: [UInt8], version: Int16) throws -> [String: [Int32: Int64]] {
        var r = Reader(body, flexible: API.offsetFetch.isFlexible(version))
        if version >= 3 { _ = try r.int32() }
        var out: [String: [Int32: Int64]] = [:]
        func topics(_ r: inout Reader) throws {
            for (topic, partitions) in try r.array({ r -> (String, [(Int32, Int64)]) in
                let name = try r.string() ?? ""
                let partitions = try r.array { r -> (Int32, Int64) in
                    let index = try r.int32()
                    let offset = try r.int64()
                    if version >= 5 { _ = try r.int32() }
                    _ = try r.string()
                    _ = try r.int16()
                    try r.skipTags()
                    return (index, offset)
                }
                try r.skipTags()
                return (name, partitions)
            }) {
                for (index, offset) in partitions where offset >= 0 { out[topic, default: [:]][index] = offset }
            }
        }
        if version >= 8 {
            // One group asked: its answer.
            var refused: Int16 = 0
            _ = try r.array { r in
                _ = try r.string()
                try topics(&r)
                let code = try r.int16()
                if code != 0 { refused = code }
                try r.skipTags()
            }
            if refused != 0 { throw Failure("OffsetFetch refused: \(error(refused)).") }
        } else {
            try topics(&r)
            if version >= 2 {
                let code = try r.int16()
                if code != 0 { throw Failure("OffsetFetch refused: \(error(code)).") }
            }
        }
        try r.skipTags()
        return out
    }

    // MARK: SASL

    package static func saslHandshakeRequest(mechanism: String) -> [UInt8] {
        var w = Writer()
        w.string(mechanism)
        return w.bytes
    }

    package static func saslHandshake(_ body: [UInt8]) throws -> (error: Int16, mechanisms: [String]) {
        var r = Reader(body)
        let code = try r.int16()
        return (code, try r.array { try $0.string() ?? "" })
    }

    package static func saslAuthenticateRequest(_ token: [UInt8], version: Int16 = 0) -> [UInt8] {
        var w = Writer(flexible: API.saslAuthenticate.isFlexible(version))
        w.data(token)
        w.tags()
        return w.bytes
    }

    package static func saslAuthenticate(_ body: [UInt8], version: Int16 = 0) throws -> [UInt8] {
        try saslSession(body, version: version).token
    }

    /// SaslAuthenticate's answer with, from v1, how long the session it
    /// opened lasts (0: as long as the connection) — a broker with
    /// `connections.max.reauth.ms` closes the connection at its end.
    package static func saslSession(_ body: [UInt8], version: Int16 = 0) throws -> (token: [UInt8], lifetimeMs: Int64) {
        var r = Reader(body, flexible: API.saslAuthenticate.isFlexible(version))
        let code = try r.int16()
        let said = try r.string()
        let token = try r.data() ?? []
        guard code == 0 else { throw Failure(said.map { $0.isEmpty ? error(code) : $0 } ?? error(code)) }
        return (token, version >= 1 ? try r.int64() : 0)
    }

    // MARK: Checksums and partitions

    private static let crcTable: [UInt32] = (0..<256).map { i -> UInt32 in
        var c = UInt32(i)
        for _ in 0..<8 { c = c & 1 != 0 ? (c >> 1) ^ 0x82F6_3B78 : c >> 1 }
        return c
    }

    /// CRC-32C (Castagnoli), as record batches carry it.
    package static func crc32c<C: Collection>(_ bytes: C) -> UInt32 where C.Element == UInt8 {
        var c: UInt32 = 0xFFFF_FFFF
        for byte in bytes { c = crcTable[Int((c ^ UInt32(byte)) & 0xFF)] ^ (c >> 8) }
        return c ^ 0xFFFF_FFFF
    }

    /// The Java client's murmur2, so a keyed message lands where the
    /// producers' default partitioner would put it.
    package static func murmur2(_ data: [UInt8]) -> Int32 {
        let m: UInt32 = 0x5BD1_E995
        var h: UInt32 = 0x9747_B28C ^ UInt32(truncatingIfNeeded: data.count)
        var i = 0
        while i + 4 <= data.count {
            var k = UInt32(data[i]) | UInt32(data[i + 1]) << 8 | UInt32(data[i + 2]) << 16 | UInt32(data[i + 3]) << 24
            k = k &* m
            k ^= k >> 24
            k = k &* m
            h = h &* m
            h ^= k
            i += 4
        }
        let rest = data.count - i
        if rest >= 3 { h ^= UInt32(data[i + 2]) << 16 }
        if rest >= 2 { h ^= UInt32(data[i + 1]) << 8 }
        if rest >= 1 {
            h ^= UInt32(data[i])
            h = h &* m
        }
        h ^= h >> 13
        h = h &* m
        h ^= h >> 15
        return Int32(bitPattern: h)
    }

    /// The partition the default partitioner gives a key.
    package static func partition(forKey key: [UInt8], of count: Int) -> Int32 {
        Int32((Int(murmur2(key)) & 0x7FFF_FFFF) % max(count, 1))
    }
}
