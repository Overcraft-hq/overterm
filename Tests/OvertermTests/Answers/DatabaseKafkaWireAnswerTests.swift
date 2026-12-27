import XCTest

@testable import OvertermDatabase

/// Kafka's protocol as bytes, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): every request at every version this speaks, the
/// answers read back — whole and cut short —, record batches, frames,
/// checksums and the partitioner.
final class DatabaseKafkaWireAnswerTests: XCTestCase {
    typealias W = KafkaWire.Writer

    private func hex(_ bytes: [UInt8]) -> String { bytes.map { String(format: "%02x", $0) }.joined() }
    private func orNull(_ value: Any?) -> Any { value ?? NSNull() }
    private func error(_ error: Error) -> [String: Any] {
        let failure = error as? KafkaWire.Failure
        return ["error": failure?.message ?? "\(error)", "code": orNull(failure?.code.map { Int($0) })]
    }

    private static let topicID: [UInt8] = Array(1...16)

    /// A structure's tagged fields: one, two bytes long, so a reader has to pass over it.
    private static func tags(_ w: inout W) {
        guard w.flexible else { return }
        w.uvarint(1)
        w.uvarint(7)
        w.uvarint(2)
        w.raw([0xAB, 0xCD])
    }

    func testVersions() {
        let cases: [(KafkaWire.API, [Int16: ClosedRange<Int16>], Int16?)] = [
            (.metadata, [3: 0...12], nil), (.metadata, [3: 0...20], nil), (.metadata, [3: 0...20], 8), (.metadata, [3: 0...20], -3), (.metadata, [3: 14...20], nil),
            (.fetch, [1: 0...3], nil), (.fetch, [:], nil), (.apiVersions, [18: 0...4], nil), (.saslHandshake, [17: 0...1], nil), (.produce, [0: 3...13], 99),
        ]
        SharedAnswers.check(
            "database", "kafka-wire-versions",
            cases.map { api, broker, upTo in
                let input: [String: Any] = [
                    "api": api.name, "broker": broker.map { [Int($0.key), Int($0.value.lowerBound), Int($0.value.upperBound)] }.sorted { $0[0] < $1[0] },
                    "upTo": orNull(upTo.map { Int($0) }),
                ]
                do {
                    return SharedAnswers.Case(input, ["version": Int(try KafkaWire.version(of: api, broker: broker, upTo: upTo))])
                } catch {
                    return SharedAnswers.Case(input, self.error(error))
                }
            })
        SharedAnswers.check(
            "database", "kafka-wire-apis",
            KafkaWire.API.allCases.map { api in
                SharedAnswers.Case(
                    ["api": api.name],
                    [
                        "key": Int(api.rawValue), "low": Int(api.range.lowerBound), "high": Int(api.range.upperBound),
                        "flexible": orNull(api.flexibleFrom.map { Int($0) }),
                    ])
            })
    }

    func testRequests() {
        var cases: [SharedAnswers.Case] = []
        func add(_ call: String, _ api: KafkaWire.API, _ make: (Int16) -> [UInt8]) {
            for version in api.range {
                cases.append(SharedAnswers.Case(["call": call, "version": Int(version)], hex(make(version))))
            }
        }
        add("metadata-all", .metadata) { KafkaWire.metadataRequest(version: $0, topics: nil) }
        add("metadata-named", .metadata) { KafkaWire.metadataRequest(version: $0, topics: ["a", "b"], create: true) }
        add("listOffsets", .listOffsets) { KafkaWire.listOffsetsRequest(version: $0, ["b": [(0, -1), (1, -2)], "a": [(2, 1_700_000_000_000)]]) }
        add("fetch", .fetch) {
            KafkaWire.fetchRequest(version: $0, topic: "orders", topicID: Self.topicID, partitions: [(0, 5), (3, -1)], maxBytes: 1_048_576, maxWait: 500)
        }
        let batch = KafkaWire.batch(key: Array("k".utf8), value: Array("v".utf8), headers: [.init(key: "h", value: Array("x".utf8)), .init(key: "n", value: nil)], timestamp: 1_700_000_000_000)
        add("produce", .produce) { KafkaWire.produceRequest(version: $0, topic: "t", topicID: Self.topicID, partition: 2, batch: batch) }
        add("findCoordinator", .findCoordinator) { KafkaWire.findCoordinatorRequest(version: $0, group: "g") }
        add("listGroups", .listGroups) { KafkaWire.listGroupsRequest(version: $0) }
        add("describeGroups", .describeGroups) { KafkaWire.describeGroupsRequest(version: $0, groups: ["g1", "g2"]) }
        add("offsetFetch", .offsetFetch) { KafkaWire.offsetFetchRequest(version: $0, group: "g") }
        add("saslHandshake", .saslHandshake) { _ in KafkaWire.saslHandshakeRequest(mechanism: "PLAIN") }
        add("saslAuthenticate", .saslAuthenticate) { KafkaWire.saslAuthenticateRequest([0, 117, 0, 112], version: $0) }
        for api in KafkaWire.API.allCases {
            for version in Set([api.range.lowerBound, api.range.upperBound]).sorted() {
                cases.append(
                    SharedAnswers.Case(["call": "frame-\(api.name)", "version": Int(version)], hex(KafkaWire.request(api, version: version, correlation: 77, body: [1, 2, 3]))))
            }
        }
        cases.append(SharedAnswers.Case(["call": "batch", "version": 0], hex(batch)))
        cases.append(SharedAnswers.Case(["call": "batch-null", "version": 0], hex(KafkaWire.batch(key: nil, value: nil, timestamp: -1))))
        SharedAnswers.check("database", "kafka-wire-requests", cases)
    }

    // MARK: Answers, made here

    private static func metadataAnswer(_ version: Int16) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.metadata.isFlexible(version))
        if version >= 3 { w.int32(0) }
        w.array([(1, "b1", 9092, "r1"), (2, "b2", 9093, nil)] as [(Int32, String, Int32, String?)]) { w, b in
            w.int32(b.0)
            w.string(b.1)
            w.int32(b.2)
            if version >= 1 { w.string(b.3) }
            tags(&w)
        }
        if version >= 2 { w.string("cluster-x") }
        if version >= 1 { w.int32(2) }
        w.array(["orders", "__consumer_offsets"]) { w, name in
            w.int16(name == "orders" ? 0 : 3)
            w.string(name)
            if version >= 10 { w.uuid(name == "orders" ? topicID : nil) }
            if version >= 1 { w.bool(name != "orders") }
            w.array([2, 0, 1] as [Int32]) { w, index in
                w.int16(index == 1 ? 5 : 0)
                w.int32(index)
                w.int32(index + 1)
                if version >= 7 { w.int32(4) }
                w.array([1, 2] as [Int32]) { w, id in w.int32(id) }
                w.array([1] as [Int32]) { w, id in w.int32(id) }
                if version >= 5 { w.array(index == 2 ? [2] as [Int32] : []) { w, id in w.int32(id) } }
                tags(&w)
            }
            if version >= 8 { w.int32(-2_147_483_648) }
            tags(&w)
        }
        if (8...10).contains(version) { w.int32(0) }
        if version >= 13 { w.int16(0) }
        tags(&w)
        return w.bytes
    }

    private static func listOffsetsAnswer(_ version: Int16) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.listOffsets.isFlexible(version))
        if version >= 2 { w.int32(0) }
        w.array(["a", "b"]) { w, name in
            w.string(name)
            w.array([(0, 0, 42), (1, 6, -1)] as [(Int32, Int16, Int64)]) { w, p in
                w.int32(p.0)
                w.int16(p.1)
                w.int64(-1)
                w.int64(p.2)
                if version >= 4 { w.int32(3) }
                tags(&w)
            }
            tags(&w)
        }
        tags(&w)
        return w.bytes
    }

    private static let records: [UInt8] =
        KafkaWire.batch(key: Array("k".utf8), value: Array("v".utf8), timestamp: 1_700_000_000_000)

    private static func fetchAnswer(_ version: Int16, code: Int16 = 0) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.fetch.isFlexible(version))
        w.int32(0)
        if version >= 7 {
            w.int16(code)
            w.int32(0)
        }
        w.array(["orders"]) { w, name in
            if version >= 13 { w.uuid(topicID) } else { w.string(name) }
            w.array([(0, 0, 10), (1, 1, 20)] as [(Int32, Int16, Int64)]) { w, p in
                w.int32(p.0)
                w.int16(p.1)
                w.int64(p.2)
                w.int64(p.2 - 1)
                if version >= 5 { w.int64(0) }
                w.array([(Int64(1), Int64(2))]) { w, aborted in
                    w.int64(aborted.0)
                    w.int64(aborted.1)
                    tags(&w)
                }
                if version >= 11 { w.int32(-1) }
                w.data(p.0 == 0 ? records : nil)
                tags(&w)
            }
            tags(&w)
        }
        tags(&w)
        return w.bytes
    }

    private static func produceAnswer(_ version: Int16, code: Int16, said: String?) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.produce.isFlexible(version))
        w.array(["t"]) { w, name in
            if version >= 13 { w.uuid(topicID) } else { w.string(name) }
            w.array([Int32(2)]) { w, index in
                w.int32(index)
                w.int16(code)
                w.int64(99)
                w.int64(-1)
                if version >= 5 { w.int64(0) }
                if version >= 8 {
                    w.array([(Int32(0), "bad record")]) { w, e in
                        w.int32(e.0)
                        w.string(e.1)
                        tags(&w)
                    }
                    w.string(said)
                }
                tags(&w)
            }
            tags(&w)
        }
        if version >= 1 { w.int32(0) }
        tags(&w)
        return w.bytes
    }

    private static func findCoordinatorAnswer(_ version: Int16, code: Int16) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.findCoordinator.isFlexible(version))
        if version >= 1 { w.int32(0) }
        if version >= 4 {
            w.array(["g"]) { w, key in
                w.string(key)
                w.int32(3)
                w.string("coord")
                w.int32(9094)
                w.int16(code)
                w.string(code == 0 ? nil : "not yet")
                tags(&w)
            }
        } else {
            w.int16(code)
            if version >= 1 { w.string(code == 0 ? nil : "not yet") }
            w.int32(3)
            w.string("coord")
            w.int32(9094)
        }
        tags(&w)
        return w.bytes
    }

    private static func listGroupsAnswer(_ version: Int16, code: Int16) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.listGroups.isFlexible(version))
        if version >= 1 { w.int32(0) }
        w.int16(code)
        w.array(["g1", "g2"]) { w, id in
            w.string(id)
            w.string(id == "g1" ? "consumer" : "")
            if version >= 4 { w.string("Stable") }
            if version >= 5 { w.string("classic") }
            tags(&w)
        }
        tags(&w)
        return w.bytes
    }

    private static func describeGroupsAnswer(_ version: Int16) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.describeGroups.isFlexible(version))
        if version >= 1 { w.int32(0) }
        w.array(["g1"]) { w, id in
            w.int16(0)
            if version >= 6 { w.string(nil) }
            w.string(id)
            w.string("Stable")
            w.string("consumer")
            w.string("range")
            w.array(["m1", "m2"]) { w, member in
                w.string(member)
                if version >= 4 { w.string(nil) }
                w.string("client-" + member)
                w.string("/10.0.0.1")
                w.data([1, 2])
                w.data(nil)
                tags(&w)
            }
            if version >= 3 { w.int32(0) }
            tags(&w)
        }
        tags(&w)
        return w.bytes
    }

    private static func offsetFetchAnswer(_ version: Int16, code: Int16) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.offsetFetch.isFlexible(version))
        if version >= 3 { w.int32(0) }
        func topics(_ w: inout W) {
            w.array(["a", "b"]) { w, name in
                w.string(name)
                w.array([(0, 5), (1, -1)] as [(Int32, Int64)]) { w, p in
                    w.int32(p.0)
                    w.int64(p.1)
                    if version >= 5 { w.int32(-1) }
                    w.string("")
                    w.int16(0)
                    tags(&w)
                }
                tags(&w)
            }
        }
        if version >= 8 {
            w.array(["g"]) { w, group in
                w.string(group)
                topics(&w)
                w.int16(code)
                tags(&w)
            }
        } else {
            topics(&w)
            if version >= 2 { w.int16(code) }
        }
        tags(&w)
        return w.bytes
    }

    private static func saslAnswer(_ version: Int16, code: Int16, said: String?) -> [UInt8] {
        var w = W(flexible: KafkaWire.API.saslAuthenticate.isFlexible(version))
        w.int16(code)
        w.string(said)
        w.data([9, 8])
        if version >= 1 { w.int64(3_600_000) }
        tags(&w)
        return w.bytes
    }

    private func parsed(_ call: String, _ version: Int16, _ bytes: [UInt8]) -> Any {
        do {
            switch call {
            case "apiVersions":
                return ["versions": try KafkaWire.apiVersions(bytes).map { [Int($0.key), Int($0.value.lowerBound), Int($0.value.upperBound)] }.sorted { $0[0] < $1[0] }]
            case "metadata":
                let m = try KafkaWire.metadata(bytes, version: version)
                return [
                    "brokers": m.brokers.map { ["id": Int($0.id), "host": $0.host, "port": Int($0.port), "rack": orNull($0.rack)] },
                    "cluster": orNull(m.clusterID), "controller": Int(m.controller),
                    "topics": m.topics.map { t in
                        [
                            "name": t.name, "error": Int(t.error), "internal": t.isInternal, "id": orNull(t.id.map(hex)),
                            "partitions": t.partitions.map {
                                [
                                    "index": Int($0.index), "error": Int($0.error), "leader": Int($0.leader), "replicas": $0.replicas.map { Int($0) },
                                    "isr": $0.inSync.map { Int($0) }, "offline": $0.offline.map { Int($0) },
                                ]
                            },
                        ] as [String: Any]
                    },
                ]
            case "listOffsets":
                let found = try KafkaWire.listOffsets(bytes, version: version)
                return found.mapValues { partitions in
                    Dictionary(
                        uniqueKeysWithValues: partitions.map { key, value -> (String, Any) in
                            switch value {
                            case .success(let offset): (String(key), ["offset": String(offset)])
                            case .failure(let failure): (String(key), ["error": failure.message])
                            }
                        })
                }
            case "fetch":
                return try KafkaWire.fetch(bytes, version: version).map {
                    ["partition": Int($0.partition), "error": Int($0.error), "high": String($0.highWatermark), "records": hex($0.records)]
                }
            case "produce": return ["offset": String(try KafkaWire.produce(bytes, version: version))]
            case "findCoordinator":
                let b = try KafkaWire.findCoordinator(bytes, version: version)
                return ["id": Int(b.id), "host": b.host, "port": Int(b.port)]
            case "listGroups":
                return try KafkaWire.listGroups(bytes, version: version).map {
                    ["id": $0.id, "protocol": $0.protocolType, "state": orNull($0.state), "type": orNull($0.type)]
                }
            case "describeGroups":
                return try KafkaWire.describeGroups(bytes, version: version).map { g in
                    [
                        "id": g.id, "error": Int(g.error), "state": g.state, "protocol": g.protocolType, "assignor": g.assignor,
                        "members": g.members.map { [$0.id, $0.client, $0.host] },
                    ] as [String: Any]
                }
            case "offsetFetch":
                return try KafkaWire.offsetFetch(bytes, version: version).mapValues { partitions in
                    Dictionary(uniqueKeysWithValues: partitions.map { (String($0.key), String($0.value)) })
                }
            case "saslHandshake":
                let (code, mechanisms) = try KafkaWire.saslHandshake(bytes)
                return ["code": Int(code), "mechanisms": mechanisms]
            case "saslSession":
                let (token, lifetime) = try KafkaWire.saslSession(bytes, version: version)
                return ["token": hex(token), "lifetime": String(lifetime)]
            default: return NSNull()
            }
        } catch {
            return self.error(error)
        }
    }

    func testAnswers() {
        var made: [(String, Int16, [UInt8])] = []
        var apiVersions = W()
        apiVersions.int16(0)
        apiVersions.array([(3, 0, 13), (1, 4, 18), (99, 5, 2)] as [(Int16, Int16, Int16)]) { w, k in
            w.int16(k.0)
            w.int16(k.1)
            w.int16(k.2)
        }
        made.append(("apiVersions", 0, apiVersions.bytes))
        var refused = W()
        refused.int16(35)
        refused.int32(0)
        made.append(("apiVersions", 0, refused.bytes))
        for version in KafkaWire.API.metadata.range { made.append(("metadata", version, Self.metadataAnswer(version))) }
        var metadataRefused = Self.metadataAnswer(13)
        metadataRefused[metadataRefused.count - 4] = 0
        metadataRefused[metadataRefused.count - 3] = 29
        made.append(("metadata", 13, metadataRefused))
        for version in KafkaWire.API.listOffsets.range { made.append(("listOffsets", version, Self.listOffsetsAnswer(version))) }
        for version in KafkaWire.API.fetch.range { made.append(("fetch", version, Self.fetchAnswer(version))) }
        made.append(("fetch", 7, Self.fetchAnswer(7, code: 1)))
        for version in KafkaWire.API.produce.range {
            made.append(("produce", version, Self.produceAnswer(version, code: 0, said: nil)))
            made.append(("produce", version, Self.produceAnswer(version, code: 10, said: version >= 8 ? "too big" : nil)))
        }
        for version in KafkaWire.API.findCoordinator.range {
            made.append(("findCoordinator", version, Self.findCoordinatorAnswer(version, code: 0)))
            made.append(("findCoordinator", version, Self.findCoordinatorAnswer(version, code: 15)))
        }
        for version in KafkaWire.API.listGroups.range {
            made.append(("listGroups", version, Self.listGroupsAnswer(version, code: 0)))
        }
        made.append(("listGroups", 2, Self.listGroupsAnswer(2, code: 31)))
        for version in KafkaWire.API.describeGroups.range { made.append(("describeGroups", version, Self.describeGroupsAnswer(version))) }
        for version in KafkaWire.API.offsetFetch.range {
            made.append(("offsetFetch", version, Self.offsetFetchAnswer(version, code: 0)))
        }
        made.append(("offsetFetch", 8, Self.offsetFetchAnswer(8, code: 30)))
        made.append(("offsetFetch", 4, Self.offsetFetchAnswer(4, code: 16)))
        var handshake = W()
        handshake.int16(33)
        handshake.array(["PLAIN", "SCRAM-SHA-256"]) { w, m in w.string(m) }
        made.append(("saslHandshake", 1, handshake.bytes))
        for version in KafkaWire.API.saslAuthenticate.range {
            made.append(("saslSession", version, Self.saslAnswer(version, code: 0, said: nil)))
            made.append(("saslSession", version, Self.saslAnswer(version, code: 58, said: version == 1 ? "" : "bad password")))
        }
        var cases: [SharedAnswers.Case] = []
        var seen: Set<String> = []
        for (call, version, bytes) in made {
            // Whole, and cut short at a few places.
            for cut in [bytes.count, bytes.count - 1, bytes.count / 2, 3, 0] where cut >= 0 {
                let part = Array(bytes.prefix(cut))
                let key = "\(call) \(version) \(hex(part))"
                guard seen.insert(key).inserted else { continue }
                cases.append(SharedAnswers.Case(["call": call, "version": Int(version), "bytes": hex(part)], parsed(call, version, part)))
            }
        }
        // Broken counts: a huge array, a compact length past the end, a tagged-field count past the end.
        let broken: [(String, Int16, [UInt8])] = [
            ("listGroups", 0, [0, 0, 0x7F, 0xFF, 0xFF, 0xFF]), ("listGroups", 3, [0, 0, 0, 0, 0, 0, 0x7F]), ("listGroups", 3, [0, 0, 0, 0, 0, 0, 1, 0x7F]),
            ("listGroups", 3, [0, 0, 0, 0, 0, 0, 2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]), ("saslHandshake", 1, [0, 0, 0xFF, 0xFF, 0xFF, 0xFF]),
            ("saslSession", 0, [0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]),
        ]
        for (call, version, bytes) in broken {
            cases.append(SharedAnswers.Case(["call": call, "version": Int(version), "bytes": hex(bytes)], parsed(call, version, bytes)))
        }
        SharedAnswers.check("database", "kafka-wire-answers", cases)
    }

    // MARK: Record batches

    private struct Record {
        var timestampDelta: Int64 = 0
        var offsetDelta: Int64
        var key: [UInt8]?
        var value: [UInt8]?
        var headers: [KafkaWire.Header] = []
    }

    private static func batch(
        baseOffset: Int64, attributes: Int16 = 0, baseTimestamp: Int64 = 1_000, maxTimestamp: Int64 = 9_000, records: [Record], magic: Int8 = 2,
        damage: Bool = false, payload: [UInt8]? = nil
    ) -> [UInt8] {
        var body = W()
        for record in records {
            var one = W()
            one.int8(0)
            one.varint(record.timestampDelta)
            one.varint(record.offsetDelta)
            one.varData(record.key)
            one.varData(record.value)
            one.varint(Int64(record.headers.count))
            for header in record.headers {
                one.varData(Array(header.key.utf8))
                one.varData(header.value)
            }
            body.varint(Int64(one.bytes.count))
            body.raw(one.bytes)
        }
        var checked = W()
        checked.int16(attributes)
        checked.int32(Int32(max(0, records.count - 1)))
        checked.int64(baseTimestamp)
        checked.int64(maxTimestamp)
        checked.int64(-1)
        checked.int16(-1)
        checked.int32(-1)
        checked.int32(Int32(records.count))
        checked.raw(payload ?? body.bytes)
        var batch = W()
        batch.int64(baseOffset)
        batch.int32(Int32(4 + 1 + 4 + checked.bytes.count))
        batch.int32(-1)
        batch.int8(magic)
        batch.uint32(KafkaWire.crc32c(checked.bytes) ^ (damage ? 1 : 0))
        batch.raw(checked.bytes)
        return batch.bytes
    }

    func testMessages() {
        let plain = Self.batch(
            baseOffset: 100,
            records: [
                Record(offsetDelta: 0, key: Array("a".utf8), value: Array("one".utf8), headers: [.init(key: "h", value: [1]), .init(key: "z", value: nil)]),
                Record(timestampDelta: 5, offsetDelta: 1, key: nil, value: nil), Record(timestampDelta: 7, offsetDelta: 2, key: [], value: [0xFF, 0xFE]),
            ])
        let appendTime = Self.batch(baseOffset: 103, attributes: 0x08, records: [Record(timestampDelta: 3, offsetDelta: 0, key: nil, value: Array("t".utf8))])
        let control = Self.batch(baseOffset: 104, attributes: 0x20, records: [Record(offsetDelta: 0, key: [0, 0, 0, 0], value: [0, 0, 0, 0, 0, 0])])
        let gzip = Self.batch(baseOffset: 105, attributes: 0x01, records: [], payload: [0x1F, 0x8B, 0x08])
        let zstd = Self.batch(baseOffset: 106, attributes: 0x04, records: [], payload: Array("zstd".utf8))
        let unnamed = Self.batch(baseOffset: 107, attributes: 0x06, records: [Record(offsetDelta: 0, key: nil, value: nil)])
        let old = Self.batch(baseOffset: 0, records: [Record(offsetDelta: 0, key: nil, value: nil)], magic: 1)
        let damaged = Self.batch(baseOffset: 0, records: [Record(offsetDelta: 0, key: nil, value: nil)], damage: true)
        let big = Self.batch(baseOffset: 200, records: [Record(offsetDelta: 0, key: nil, value: [UInt8](repeating: 7, count: (64 << 10) + 5))])
        let produced = KafkaWire.batch(key: Array("k".utf8), value: Array("v".utf8), headers: [.init(key: "h", value: nil)], timestamp: 42)
        let cases: [(String, [UInt8], Int64, Int)] = [
            ("plain", plain, 0, .max), ("plain from 101", plain, 101, .max), ("plain wanted 1", plain, 0, 1), ("plain and append", plain + appendTime, 0, .max),
            ("cut", plain + Array(appendTime.prefix(appendTime.count - 3)), 0, .max), ("control", control + appendTime, 0, .max),
            ("gzip", plain + gzip, 0, .max), ("zstd", zstd, 0, .max), ("unnamed", unnamed, 0, .max), ("old", old, 0, .max), ("damaged", damaged, 0, .max),
            ("big", big, 0, .max), ("produced", produced, 0, .max), ("empty", [], 0, .max), ("short", Array(plain.prefix(11)), 0, .max),
            ("wanted 0", plain, 0, 0), ("two then wanted 2", plain + appendTime, 0, 2),
        ]
        SharedAnswers.check(
            "database", "kafka-wire-messages",
            cases.map { name, records, from, wanted in
                let input: [String: Any] = ["name": name, "records": hex(records), "from": String(from), "wanted": wanted == .max ? -1 : wanted]
                do {
                    let (messages, next) = try KafkaWire.messages(records, from: from, wanted: wanted) { codec, payload in
                        if codec == .zstd { return Array(payload.reversed()) }
                        throw KafkaWire.Failure("No \(codec.name) here (\(payload.count) bytes).")
                    }
                    return SharedAnswers.Case(
                        input,
                        [
                            "next": orNull(next.map { String($0) }),
                            "messages": messages.map {
                                [
                                    "offset": String($0.offset), "timestamp": String($0.timestamp), "key": orNull($0.key.map(hex)),
                                    "value": orNull($0.value.map { hex(Array($0.prefix(8))) + "/\($0.count)" }), "size": $0.valueSize,
                                    "headers": $0.headers.map { [$0.key, orNull($0.value.map(hex))] },
                                ] as [String: Any]
                            },
                        ])
                } catch {
                    return SharedAnswers.Case(input, self.error(error))
                }
            })
    }

    func testFramesErrorsAndHashes() {
        var whole = W()
        whole.int32(9)
        whole.int32(77)
        whole.raw([0, 1, 2, 3, 4])
        let frames: [[UInt8]] = [[], [0, 0, 0], [0, 0, 0, 3, 1, 2, 3], [0, 0, 0, 8, 0, 0, 0, 5, 1, 2], whole.bytes, whole.bytes + [9, 9], [0x7F, 0xFF, 0xFF, 0xFF], [0xFF, 0xFF, 0xFF, 0xFF]]
        SharedAnswers.check(
            "database", "kafka-wire-frames",
            frames.map { bytes in
                do {
                    let found = try KafkaWire.answer(bytes)
                    return SharedAnswers.Case(
                        ["bytes": hex(bytes)], found.map { ["correlation": Int($0.correlation), "body": hex($0.body), "length": $0.length] as Any } ?? NSNull())
                } catch {
                    return SharedAnswers.Case(["bytes": hex(bytes)], self.error(error))
                }
            })
        let bodies: [(KafkaWire.API, Int16, [UInt8])] = [
            (.metadata, 8, [1, 2]), (.metadata, 9, [0, 1, 2]), (.metadata, 9, [1, 5, 2, 9, 9, 7]), (.apiVersions, 3, [0, 1]), (.metadata, 12, [1]), (.fetch, 12, []),
        ]
        SharedAnswers.check(
            "database", "kafka-wire-bodies",
            bodies.map { api, version, bytes in
                let input: [String: Any] = ["api": api.name, "version": Int(version), "bytes": hex(bytes)]
                do {
                    return SharedAnswers.Case(input, hex(try KafkaWire.body(of: bytes, api: api, version: version)))
                } catch {
                    return SharedAnswers.Case(input, self.error(error))
                }
            })
        SharedAnswers.check(
            "database", "kafka-wire-errors", (-2...101).map { SharedAnswers.Case(["code": $0], KafkaWire.error(Int16($0))) })
        let keys: [[UInt8]] = [[], Array("a".utf8), Array("ab".utf8), Array("abc".utf8), Array("abcd".utf8), Array("hello world".utf8), Array(0...255), [0xFF, 0x80, 0x00]]
        SharedAnswers.check(
            "database", "kafka-wire-hashes",
            keys.map { key in
                SharedAnswers.Case(
                    ["key": hex(key)],
                    [
                        "crc32c": String(KafkaWire.crc32c(key)), "murmur2": Int(KafkaWire.murmur2(key)), "of6": Int(KafkaWire.partition(forKey: key, of: 6)),
                        "of0": Int(KafkaWire.partition(forKey: key, of: 0)),
                    ])
            })
    }
}
