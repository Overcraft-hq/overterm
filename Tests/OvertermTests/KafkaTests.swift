import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker

/// Kafka: the protocol's bytes, the codecs against their own tools' output
/// (gzip, lz4 with linked blocks, zstd — Fixtures/kafka-codec.*), the
/// console's language, always; against a broker when OVERTERM_DB_TESTS=1
/// and `Scripts/database-test-servers.sh kafka` has one on :59092 (plain)
/// and :59093 (SASL: PLAIN, SCRAM-SHA-256/512 as `ot`/`otpass`).
final class KafkaTests: XCTestCase {
    private static let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Fixtures")

    private func fixture(_ name: String) throws -> [UInt8] {
        Array(try Data(contentsOf: Self.fixtures.appendingPathComponent(name)))
    }

    // MARK: The protocol

    func testBytes() throws {
        // CRC-32C's check value.
        XCTAssertEqual(KafkaWire.crc32c(Array("123456789".utf8)), 0xE306_9283)
        var writer = KafkaWire.Writer()
        let numbers: [Int64] = [0, -1, 1, 63, -64, 300, -300, .max, .min]
        for n in numbers { writer.varint(n) }
        var reader = KafkaWire.Reader(writer.bytes)
        for n in numbers { XCTAssertEqual(try reader.varint(), n) }
        // The Java client's murmur2: Kafka's own UtilsTest.testMurmur2 cases.
        let murmur: [(String, Int32)] = [
            ("21", -973_932_308), ("foobar", -790_332_482), ("a-little-bit-long-string", -985_981_536),
            ("a-little-bit-longer-string", -1_486_304_829), ("lkjh234lh9fiuh90y23oiuhsafujhadof229phr9h19h89h8", -58_897_971), ("abc", 479_470_107),
        ]
        for (text, hash) in murmur { XCTAssertEqual(KafkaWire.murmur2(Array(text.utf8)), hash, text) }
        XCTAssertEqual(KafkaWire.partition(forKey: Array("foo".utf8), of: 3), 2)
    }

    func testABatchRoundTrips() throws {
        let batch = KafkaWire.batch(
            key: Array("k".utf8), value: Array("hello".utf8), headers: [.init(key: "trace", value: Array("abc".utf8))], timestamp: 1_700_000_000_000)
        let read = try KafkaWire.messages(batch, inflate: KafkaCompression.inflate)
        XCTAssertEqual(read.messages.count, 1)
        XCTAssertEqual(read.messages.first?.value, Array("hello".utf8))
        XCTAssertEqual(read.messages.first?.key, Array("k".utf8))
        XCTAssertEqual(read.messages.first?.headers, [.init(key: "trace", value: Array("abc".utf8))])
        XCTAssertEqual(read.messages.first?.timestamp, 1_700_000_000_000)
        XCTAssertEqual(read.next, 1)
        // A batch cut at the end of a fetch: nothing whole, left for the next.
        XCTAssertNil(try KafkaWire.messages(Array(batch.dropLast(3)), inflate: KafkaCompression.inflate).next)
        // Damaged bytes fail the CRC.
        var damaged = batch
        damaged[damaged.count - 2] ^= 0xFF
        XCTAssertThrowsError(try KafkaWire.messages(damaged, inflate: KafkaCompression.inflate))
    }

    /// A batch changed in place, its CRC made right again — what a broker
    /// that lies would send.
    private func altered(_ batch: [UInt8], _ change: (inout [UInt8]) -> Void) -> [UInt8] {
        var bytes = batch
        change(&bytes)
        let crc = KafkaWire.crc32c(bytes[21...])
        for k in 0..<4 { bytes[17 + k] = UInt8(truncatingIfNeeded: crc >> (24 - 8 * k)) }
        return bytes
    }

    func testABrokerThatLiesCrashesNothing() throws {
        let batch = KafkaWire.batch(key: nil, value: Array("v".utf8), timestamp: 1_000)
        // A negative record count.
        let negative = altered(batch) { for k in 57..<61 { $0[k] = 0xFF } }
        XCTAssertThrowsError(try KafkaWire.messages(negative, inflate: KafkaCompression.inflate))
        // A record that says it is longer than its batch (a varint near Int64.max).
        let long = altered(batch) { bytes in
            bytes.replaceSubrange(61..<62, with: [0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01])
            bytes[11] += 9  // the batch's length, so only the record lies
        }
        XCTAssertThrowsError(try KafkaWire.messages(long, inflate: KafkaCompression.inflate))
        // A string longer than Int16 is cut, not a trap.
        var writer = KafkaWire.Writer()
        writer.string(String(repeating: "a", count: 40_000))
        XCTAssertEqual(writer.bytes.count, 2 + Int(Int16.max))
        XCTAssertThrowsError(try KafkaText.parse("PEEK " + String(repeating: "t", count: 250)))
    }

    func testLogAppendTime() throws {
        let batch = KafkaWire.batch(key: nil, value: Array("v".utf8), timestamp: 1_000)
        // The broker's time: attribute 0x08, every record's timestamp the batch's max.
        let appended = altered(batch) { bytes in
            bytes[22] |= 0x08
            for k in 0..<8 { bytes[35 + k] = UInt8(truncatingIfNeeded: Int64(5_000) >> (56 - 8 * k)) }
        }
        XCTAssertEqual(try KafkaWire.messages(appended, inflate: KafkaCompression.inflate).messages.first?.timestamp, 5_000)
    }

    func testVersions() throws {
        XCTAssertEqual(try KafkaWire.version(of: .fetch, broker: [1: 4...17]), 17, "the newest both speak, flexible too")
        XCTAssertEqual(try KafkaWire.version(of: .fetch, broker: [1: 4...17], upTo: KafkaWire.lastFetchByName), 12, "a topic without an id: by name")
        XCTAssertEqual(try KafkaWire.version(of: .fetch, broker: [1: 4...11]), 11, "an older broker: the classic versions still")
        XCTAssertEqual(try KafkaWire.version(of: .metadata, broker: [3: 0...5]), 5)
        XCTAssertEqual(try KafkaWire.version(of: .metadata, broker: [3: 0...20]), 13, "a newer broker: the newest this knows")
        XCTAssertThrowsError(try KafkaWire.version(of: .fetch, broker: [1: 19...20])) { error in
            XCTAssertTrue(error.localizedDescription.contains("only from version 19"), error.localizedDescription)
        }
        XCTAssertThrowsError(try KafkaWire.version(of: .produce, broker: [:]))
        XCTAssertEqual(KafkaWire.API.fetch.flexibleFrom, 12)
        XCTAssertFalse(KafkaWire.API.saslHandshake.isFlexible(1))
    }

    // MARK: Flexible versions

    func testCompactTypes() throws {
        var w = KafkaWire.Writer(flexible: true)
        w.string("abc")
        w.string(nil)
        w.data([1, 2])
        w.data(nil)
        w.array([7, 8] as [Int32]) { w, n in w.int32(n) }
        w.array([Int32]?.none) { _, _ in }
        w.tags()
        w.uuid(nil)
        // Lengths + 1 as unsigned varints, null 0; an empty tag section 0.
        XCTAssertEqual(Array(w.bytes.prefix(15)), [4, 97, 98, 99, 0, 3, 1, 2, 0, 3, 0, 0, 0, 7, 0])
        var r = KafkaWire.Reader(w.bytes, flexible: true)
        XCTAssertEqual(try r.string(), "abc")
        XCTAssertNil(try r.string())
        XCTAssertEqual(try r.data(), [1, 2])
        XCTAssertNil(try r.data())
        XCTAssertEqual(try r.array { try $0.int32() }, [7, 8])
        XCTAssertEqual(try r.array { try $0.int32() }, [])
        try r.skipTags()
        XCTAssertNil(try r.uuid(), "the zero UUID: none")
        XCTAssertEqual(r.remaining, 0)
        // A long string's length takes two varint bytes.
        var long = KafkaWire.Writer(flexible: true)
        long.string(String(repeating: "x", count: 200))
        XCTAssertEqual(Array(long.bytes.prefix(2)), [0xC9, 0x01])
        var unsigned = KafkaWire.Writer()
        unsigned.uvarint(300)
        var back = KafkaWire.Reader(unsigned.bytes)
        XCTAssertEqual(try back.uvarint(), 300)
    }

    func testTaggedFieldsArePassedOver() throws {
        // Two tagged fields this doesn't know, then an int32.
        var r = KafkaWire.Reader([2, 0, 3, 9, 9, 9, 5, 1, 0xAA, 0, 0, 0, 42], flexible: true)
        try r.skipTags()
        XCTAssertEqual(try r.int32(), 42)
        // A tagged field longer than what is left, a count past the bytes, a compact length that lies: refused.
        var short = KafkaWire.Reader([1, 0, 9, 1], flexible: true)
        XCTAssertThrowsError(try short.skipTags())
        var many = KafkaWire.Reader([0xFF, 0xFF, 0xFF, 0x7F], flexible: true)
        XCTAssertThrowsError(try many.skipTags())
        var lying = KafkaWire.Reader([0xFF, 0xFF, 0x03, 0x61], flexible: true)
        XCTAssertThrowsError(try lying.string())
        var huge = KafkaWire.Reader([0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0x00], flexible: true)
        XCTAssertThrowsError(try huge.array { try $0.int8() })
        // A classic reader never reads tags.
        var classic = KafkaWire.Reader([0, 0, 0, 1])
        try classic.skipTags()
        XCTAssertEqual(try classic.int32(), 1)
    }

    func testHeaders() throws {
        // Header v2 for a flexible version: the client id a classic string, then tagged fields.
        let flexible = KafkaWire.request(.metadata, version: 12, correlation: 7, body: [])
        let classic = KafkaWire.request(.metadata, version: 8, correlation: 7, body: [])
        XCTAssertEqual(flexible.count, classic.count + 1)
        XCTAssertEqual(Array(flexible[12..<14]), [0, 8], "the client id's length, as an int16")
        XCTAssertEqual(flexible.last, 0)
        // An answer's header v1: tagged fields after the correlation id; ApiVersions' always v0.
        XCTAssertEqual(try KafkaWire.body(of: [1, 0, 1, 5, 0, 0], api: .metadata, version: 12), [0, 0])
        XCTAssertEqual(try KafkaWire.body(of: [0, 0], api: .apiVersions, version: 3), [0, 0])
        XCTAssertEqual(try KafkaWire.body(of: [1, 0], api: .metadata, version: 8), [1, 0])
    }

    /// Metadata 12 as a broker writes it, unknown tags inside, read back.
    func testFlexibleMetadata() throws {
        let id: [UInt8] = Array(1...16)
        var w = KafkaWire.Writer(flexible: true)
        w.int32(0)
        w.array([1] as [Int32]) { w, broker in
            w.int32(broker)
            w.string("kafka-1")
            w.int32(9092)
            w.string(nil)
            w.raw([1, 4, 2, 0xAB, 0xCD])  // a tagged field of a newer broker's
        }
        w.string("cluster")
        w.int32(1)
        w.array(["orders"]) { w, name in
            w.int16(0)
            w.string(name)
            w.uuid(id)
            w.bool(false)
            w.array([0, 1] as [Int32]) { w, index in
                w.int16(0)
                w.int32(index)
                w.int32(1)
                w.int32(0)
                w.array([1] as [Int32]) { w, n in w.int32(n) }
                w.array([1] as [Int32]) { w, n in w.int32(n) }
                w.array([Int32]()) { w, n in w.int32(n) }
                w.tags()
            }
            w.int32(-2_147_483_648)
            w.tags()
        }
        w.tags()
        let read = try KafkaWire.metadata(w.bytes, version: 12)
        XCTAssertEqual(read.brokers, [.init(id: 1, host: "kafka-1", port: 9092, rack: nil)])
        XCTAssertEqual(read.clusterID, "cluster")
        XCTAssertEqual(read.topics.first?.name, "orders")
        XCTAssertEqual(read.topics.first?.id, id)
        XCTAssertEqual(read.topics.first?.partitions.map(\.index), [0, 1])
        // Metadata 13's top-level error code.
        var refused = KafkaWire.Writer(flexible: true)
        refused.int32(0)
        refused.array([Int32]()) { _, _ in }
        refused.string(nil)
        refused.int32(-1)
        refused.array([String]()) { _, _ in }
        refused.int16(31)
        refused.tags()
        XCTAssertThrowsError(try KafkaWire.metadata(refused.bytes, version: 13)) { error in
            XCTAssertTrue(error.localizedDescription.contains("CLUSTER_AUTHORIZATION_FAILED"), error.localizedDescription)
        }
        // Its request: every topic is a null compact array; 11 on asks one authorized-operations flag, not two.
        XCTAssertEqual(KafkaWire.metadataRequest(version: 12, topics: nil), [0, 0, 0, 0])
        XCTAssertEqual(KafkaWire.metadataRequest(version: 10, topics: nil), [0, 0, 0, 0, 0])
        XCTAssertEqual(KafkaWire.metadataRequest(version: 8, topics: nil), [255, 255, 255, 255, 0, 0, 0])
    }

    /// Fetch by topic id (13+) and by name (12), the records a compact nullable byte string.
    func testFlexibleFetch() throws {
        let id: [UInt8] = Array(1...16)
        let byID = KafkaWire.fetchRequest(version: 17, topic: "orders", topicID: id, partitions: [(0, 5)], maxBytes: 1024)
        XCTAssertTrue(byID.starts(with: [0, 0, 1, 0xF4]), "15 on: no replica id, max_wait first")
        XCTAssertNotNil(byID.firstRange(of: id), "the topic named by its id")
        XCTAssertNil(byID.firstRange(of: Array("orders".utf8)))
        let byName = KafkaWire.fetchRequest(version: 12, topic: "orders", partitions: [(0, 5)], maxBytes: 1024)
        XCTAssertNotNil(byName.firstRange(of: [7] + Array("orders".utf8)), "a compact string: its length + 1")
        let batch = KafkaWire.batch(key: nil, value: Array("v".utf8), timestamp: 1_000)
        for version: Int16 in [12, 17] {
            var w = KafkaWire.Writer(flexible: true)
            w.int32(0)
            w.int16(0)
            w.int32(0)
            w.array([0]) { w, _ in
                if version >= 13 { w.uuid(id) } else { w.string("orders") }
                w.array([0] as [Int32]) { w, index in
                    w.int32(index)
                    w.int16(0)
                    w.int64(1)
                    w.int64(1)
                    w.int64(0)
                    w.array([Int]?.none) { _, _ in }
                    w.int32(-1)
                    w.data(batch)
                    w.raw([1, 1, 12] + [UInt8](repeating: 0, count: 12))  // CurrentLeader, a tagged struct
                }
                w.tags()
            }
            w.tags()
            let read = try KafkaWire.fetch(w.bytes, version: version)
            XCTAssertEqual(read.first?.records, batch, "\(version)")
            XCTAssertEqual(try KafkaWire.messages(read.first?.records ?? [], inflate: KafkaCompression.inflate).messages.first?.value, Array("v".utf8))
        }
    }

    func testFlexibleGroups() throws {
        // FindCoordinator 4+: the keys a batch, the answer a list of coordinators.
        XCTAssertEqual(KafkaWire.findCoordinatorRequest(version: 6, group: "g"), [0, 2, 2, 0x67, 0])
        var w = KafkaWire.Writer(flexible: true)
        w.int32(0)
        w.array(["g"]) { w, key in
            w.string(key)
            w.int32(3)
            w.string("kafka-3")
            w.int32(9092)
            w.int16(0)
            w.string(nil)
            w.tags()
        }
        w.tags()
        XCTAssertEqual(try KafkaWire.findCoordinator(w.bytes, version: 6), .init(id: 3, host: "kafka-3", port: 9092, rack: nil))
        // ListGroups 5: state and type.
        var groups = KafkaWire.Writer(flexible: true)
        groups.int32(0)
        groups.int16(0)
        groups.array(["billing"]) { w, id in
            w.string(id)
            w.string("consumer")
            w.string("Empty")
            w.string("classic")
            w.tags()
        }
        groups.tags()
        XCTAssertEqual(try KafkaWire.listGroups(groups.bytes, version: 5), [.init(id: "billing", protocolType: "consumer", state: "Empty", type: "classic")])
        // OffsetFetch 8+: groups batched, each its own error.
        var offsets = KafkaWire.Writer(flexible: true)
        offsets.int32(0)
        offsets.array(["billing"]) { w, group in
            w.string(group)
            w.array(["orders"]) { w, topic in
                w.string(topic)
                w.array([0, 1] as [Int32]) { w, index in
                    w.int32(index)
                    w.int64(index == 0 ? 42 : -1)
                    w.int32(-1)
                    w.string("")
                    w.int16(0)
                    w.tags()
                }
                w.tags()
            }
            w.int16(0)
            w.tags()
        }
        offsets.tags()
        XCTAssertEqual(try KafkaWire.offsetFetch(offsets.bytes, version: 9), ["orders": [0: 42]], "an offset never committed left out")
        XCTAssertEqual(KafkaWire.offsetFetchRequest(version: 9, group: "g"), [2, 2, 0x67, 0, 255, 255, 255, 255, 0, 0, 0, 0])
    }

    func testCodecs() throws {
        let plain = try fixture("kafka-codec.txt")
        XCTAssertEqual(try KafkaCompression.inflate(.gzip, fixture("kafka-codec.txt.gz")), plain)
        XCTAssertEqual(try KafkaCompression.inflate(.lz4, fixture("kafka-codec.txt.lz4")), plain, "64 KB linked blocks with checksums (lz4 -B4 -BD -BX)")
        XCTAssertTrue(KafkaCompression.readsZstd, "zstd from DuckDB's library")
        XCTAssertEqual(try KafkaCompression.inflate(.zstd, fixture("kafka-codec.txt.zst")), plain)
        // Snappy: a literal, then a copy of it; raw, and in xerial's framing.
        let raw: [UInt8] = [12, 3 << 2, 0x61, 0x62, 0x63, 0x64, ((8 - 4) << 2) | 1, 4]
        XCTAssertEqual(try KafkaCompression.inflate(.snappy, raw), Array("abcdabcdabcd".utf8))
        let framed: [UInt8] = [0x82, 0x53, 0x4E, 0x41, 0x50, 0x50, 0x59, 0x00, 0, 0, 0, 1, 0, 0, 0, 1] + [0, 0, 0, UInt8(raw.count)] + raw + [0, 0, 0, UInt8(raw.count)] + raw
        XCTAssertEqual(try KafkaCompression.inflate(.snappy, framed), Array(String(repeating: "abcd", count: 6).utf8))
        XCTAssertThrowsError(try KafkaCompression.inflate(.gzip, [1, 2, 3]))
    }

    // MARK: The console

    func testCommands() throws {
        XCTAssertEqual(try KafkaText.parse("TOPICS"), .topics)
        XCTAssertEqual(try KafkaText.parse("peek orders"), .peek(topic: "orders", count: 10, partition: nil, from: .newest))
        XCTAssertEqual(try KafkaText.parse("PEEK orders 5 PARTITION 1 FROM 42"), .peek(topic: "orders", count: 5, partition: 1, from: .offset(42)))
        XCTAssertEqual(try KafkaText.parse("PEEK \"my topic\" FROM BEGINNING"), .peek(topic: "my topic", count: 10, partition: nil, from: .beginning))
        XCTAssertThrowsError(try KafkaText.parse("PEEK orders FROM 42"), "an offset needs its partition")
        XCTAssertEqual(
            try KafkaText.parse(#"PUBLISH orders KEY "a b" {"id": 1}"#), .publish(topic: "orders", partition: nil, key: "a b", value: #"{"id": 1}"#))
        XCTAssertEqual(try KafkaText.parse("PUBLISH orders PARTITION 2 hello\nworld"), .publish(topic: "orders", partition: 2, key: nil, value: "hello\nworld"))
        XCTAssertThrowsError(try KafkaText.parse("PUBLISH orders"))
        XCTAssertEqual(try KafkaText.parse("LAG billing"), .lag("billing"))
        let text = "TOPICS\n\n# a comment\nPUBLISH t {\n  \"a\": 1\n}\nLAG g"
        XCTAssertEqual(KafkaText.statements(in: text).map { (text as NSString).substring(with: $0) }, ["TOPICS", "PUBLISH t {\n  \"a\": 1\n}", "LAG g"])
        XCTAssertTrue(DatabaseKind.kafka.agentReads("PEEK orders 5"))
        XCTAssertFalse(DatabaseKind.kafka.agentReads("PUBLISH orders x"), "a write: asked, or refused")
        XCTAssertFalse(DatabaseKind.kafka.onlyReads("PUBLISH orders x"))
        XCTAssertEqual(KafkaText.browse(CatalogTable(schema: "topics", name: "my orders"), limit: 100), #"PEEK "my orders" 100"#)
        XCTAssertEqual(KafkaText.browse(CatalogTable(schema: "groups", name: "billing"), limit: 100), "LAG billing")
        XCTAssertEqual(KafkaText.text(Array("héllo".utf8)), "héllo")
        XCTAssertEqual(KafkaText.text([0, 1, 255]), "0x0001ff (3 bytes)")
        XCTAssertEqual(KafkaText.text(Array("abc".utf8), size: 70_000), "abc… (70000 bytes)", "only its start kept")
    }

    // MARK: Topic management

    @MainActor func testTopicCommands() throws {
        XCTAssertEqual(try KafkaText.parse("CONFIGS orders"), .configs("orders"))
        XCTAssertEqual(
            try KafkaText.parse("create topic orders PARTITIONS 6 REPLICATION 3 CONFIG retention.ms=86400000 CONFIG cleanup.policy=compact"),
            .createTopic(.init(name: "orders", partitions: 6, replication: 3, configs: [("retention.ms", "86400000"), ("cleanup.policy", "compact")])))
        XCTAssertEqual(try KafkaText.parse("CREATE TOPIC orders"), .createTopic(.init(name: "orders")), "the broker's defaults")
        XCTAssertThrowsError(try KafkaText.parse("CREATE TOPIC \"my orders\""), "a space isn't in a topic's name")
        XCTAssertThrowsError(try KafkaText.parse("CREATE TOPIC orders PARTITIONS 0"))
        XCTAssertThrowsError(try KafkaText.parse("CREATE TABLE orders"), "only topics")
        XCTAssertEqual(
            try KafkaText.parse("ALTER TOPIC orders SET retention.ms=3600000 max.message.bytes=2097152 RESET cleanup.policy"),
            .alterTopic("orders", [.set("retention.ms", "3600000"), .set("max.message.bytes", "2097152"), .reset("cleanup.policy")]))
        XCTAssertThrowsError(try KafkaText.parse("ALTER TOPIC orders"))
        XCTAssertThrowsError(try KafkaText.parse("ALTER TOPIC orders SET retention.ms"), "SET takes a value")
        XCTAssertThrowsError(try KafkaText.parse("ALTER TOPIC orders RESET retention.ms=1"), "RESET takes none")
        XCTAssertThrowsError(try KafkaText.parse("ALTER TOPIC orders SET a=1 RESET a"), "once a statement")
        XCTAssertEqual(try KafkaText.parse("DELETE TOPIC orders"), .deleteTopic("orders"))
        XCTAssertThrowsError(try KafkaText.parse("DELETE TOPIC orders now"))
        // Writes: refused read-only, asked of an agent; a delete is confirmed by its name typed.
        for write in ["CREATE TOPIC t", "ALTER TOPIC t SET a=1", "DELETE TOPIC t"] {
            XCTAssertFalse(DatabaseKind.kafka.onlyReads(write), write)
            XCTAssertFalse(DatabaseKind.kafka.agentReads(write), write)
        }
        XCTAssertTrue(DatabaseKind.kafka.agentReads("CONFIGS t"))
        XCTAssertEqual(DatabaseKind.kafka.typedName(of: "DELETE TOPIC orders"), "orders")
        XCTAssertNil(DatabaseKind.kafka.typedName(of: "ALTER TOPIC orders SET a=1"))
        XCTAssertNil(DatabaseKind.postgres.typedName(of: "DROP TABLE t"), "SQL keeps its own question")
        XCTAssertNotNil(DatabaseKind.kafka.danger(of: "DELETE TOPIC orders"))
        XCTAssertEqual(DatabaseKind.kafka.verb(of: "DELETE TOPIC orders"), "DELETE TOPIC")
        // A topic's statement a line of each that parses back.
        let commands: [KafkaText.Command] = [
            .configs("my.topic"), .deleteTopic("orders"), .createTopic(.init(name: "orders", partitions: 3, configs: [("retention.ms", "1000")])),
            .alterTopic("orders", [.set("retention.ms", "1000"), .reset("cleanup.policy")]),
            .peek(topic: "orders", count: 5, partition: 1, from: .offset(4)), .publish(topic: "orders", partition: 2, key: "a b", value: "{\"x\": 1}"),
        ]
        for command in commands { XCTAssertEqual(try KafkaText.parse(KafkaText.statement(command)), command, KafkaText.statement(command)) }
        // The console's question: the name typed, every class of connection.
        var connection = DatabaseConnection(name: "prod-kafka", kind: .kafka)
        connection.host = "kafka:9092"
        let asked = SQLConsole.namedQuestion("DELETE TOPIC orders", name: "orders", why: DatabaseKind.kafka.danger(of: "DELETE TOPIC orders"), on: connection)
        XCTAssertEqual(asked.typedName, "orders")
        XCTAssertTrue(asked.destroys)
        XCTAssertTrue(asked.detail.contains("every message"), asked.detail)
    }

    func testTopicAdminBytes() throws {
        // CreateTopics 7: compact, the broker's defaults as -1, no assignment.
        let create = KafkaWire.createTopicsRequest(version: 7, .init(name: "t", configs: [("retention.ms", "1")]))
        XCTAssertEqual(Array(create.prefix(13)), [2, 2, 0x74, 255, 255, 255, 255, 255, 255, 1, 2, 13] + Array("r".utf8))
        // Before 4, -1 isn't taken: 1 and 1.
        let old = KafkaWire.createTopicsRequest(version: 3, .init(name: "t"))
        XCTAssertEqual(Array(old[7..<13]), [0, 0, 0, 1, 0, 1])
        var w = KafkaWire.Writer(flexible: true)
        w.int32(0)
        w.array(["t"]) { w, name in
            w.string(name)
            w.uuid(Array(1...16))
            w.int16(36)
            w.string("Topic 't' already exists.")
            w.int32(-1)
            w.int16(-1)
            w.array([Int]?.none) { _, _ in }
            w.tags()
        }
        w.tags()
        XCTAssertThrowsError(try KafkaWire.createTopics(w.bytes, version: 7)) { error in
            XCTAssertTrue(error.localizedDescription.contains("TOPIC_ALREADY_EXISTS"), error.localizedDescription)
        }
        // DeleteTopics 6 by name, its id zero.
        XCTAssertEqual(KafkaWire.deleteTopicsRequest(version: 6, name: "t"), [2, 2, 0x74] + [UInt8](repeating: 0, count: 16) + [0, 0, 0, 0x75, 0x30, 0])
        // DescribeConfigs 4: a sensitive value never kept.
        var d = KafkaWire.Writer(flexible: true)
        d.int32(0)
        d.array(["t"]) { w, name in
            w.int16(0)
            w.string(nil)
            w.int8(2)
            w.string(name)
            w.array([("retention.ms", "1000", Int8(1), false), ("sasl.jaas.config", "secret", Int8(5), true)]) { w, config in
                w.string(config.0)
                w.string(config.1)
                w.bool(false)
                w.int8(config.2)
                w.bool(config.3)
                w.array([Int]()) { _, _ in }
                w.int8(0)
                w.string(nil)
                w.tags()
            }
            w.tags()
        }
        d.tags()
        let configs = try KafkaWire.describeConfigs(d.bytes, version: 4)
        XCTAssertEqual(configs.map(\.name), ["retention.ms", "sasl.jaas.config"])
        XCTAssertEqual(configs.first?.value, "1000")
        XCTAssertTrue(configs.first?.isOwn == true)
        XCTAssertNil(configs.last?.value, "sensitive: never kept")
        // IncrementalAlterConfigs 1: SET 0 with its value, DELETE 1 with none.
        let alter = KafkaWire.incrementalAlterConfigsRequest(version: 1, topic: "t", [.set("a", "1"), .reset("b")])
        XCTAssertEqual(alter, [2, 2, 2, 0x74, 3, 2, 0x61, 0, 2, 0x31, 0, 2, 0x62, 1, 0, 0, 0, 0, 0])
    }

    @MainActor func testOffsetResetCommands() throws {
        XCTAssertEqual(try KafkaText.parse("RESET OFFSETS billing TO EARLIEST"), .resetOffsets(group: "billing", topic: nil, to: .earliest, execute: false))
        XCTAssertEqual(
            try KafkaText.parse("reset offsets \"my group\" TOPIC orders TO OFFSET 42 EXECUTE"),
            .resetOffsets(group: "my group", topic: "orders", to: .offset(42), execute: true))
        XCTAssertEqual(try KafkaText.parse("RESET OFFSETS g TO TIMESTAMP 1764579600000"), .resetOffsets(group: "g", topic: nil, to: .timestamp(1_764_579_600_000), execute: false))
        XCTAssertEqual(try KafkaText.parse("RESET OFFSETS g TO TIMESTAMP 2025-12-01T09:00:00Z"), .resetOffsets(group: "g", topic: nil, to: .timestamp(1_764_579_600_000), execute: false))
        XCTAssertEqual(KafkaText.milliseconds("2025-12-01T12:00:00+03:00"), 1_764_579_600_000, "its zone")
        XCTAssertEqual(KafkaText.milliseconds("2025-12-01T09:00:00.250Z"), 1_764_579_600_250)
        XCTAssertEqual(KafkaText.milliseconds("2025-12-01"), 1_764_547_200_000, "a day: its midnight UTC")
        XCTAssertNil(KafkaText.milliseconds("yesterday"))
        for wrong in [
            "RESET OFFSETS g", "RESET OFFSETS g TO", "RESET OFFSETS g TO SOMEWHERE", "RESET OFFSETS g TO OFFSET -1", "RESET OFFSETS g TO EARLIEST NOW",
            "RESET OFFSETS TO EARLIEST", "RESET g TO EARLIEST", "RESET OFFSETS g TO TIMESTAMP soon",
        ] {
            XCTAssertThrowsError(try KafkaText.parse(wrong), wrong)
        }
        // Without EXECUTE it only reads; with it, a write — refused read-only, asked of an agent, its preview run first.
        XCTAssertTrue(DatabaseKind.kafka.onlyReads("RESET OFFSETS g TO LATEST"))
        XCTAssertTrue(DatabaseKind.kafka.agentReads("RESET OFFSETS g TO LATEST"))
        XCTAssertFalse(DatabaseKind.kafka.onlyReads("RESET OFFSETS g TO LATEST EXECUTE"))
        XCTAssertFalse(DatabaseKind.kafka.agentReads("RESET OFFSETS g TO LATEST EXECUTE"))
        XCTAssertEqual(DatabaseKind.kafka.preview(of: "RESET OFFSETS g TOPIC t TO OFFSET 3 EXECUTE"), "RESET OFFSETS g TOPIC t TO OFFSET 3")
        XCTAssertNil(DatabaseKind.kafka.preview(of: "RESET OFFSETS g TO LATEST"), "a preview isn't asked about")
        XCTAssertNil(DatabaseKind.kafka.preview(of: "PUBLISH t x"))
        XCTAssertNil(DatabaseKind.postgres.preview(of: "DELETE FROM t"))
        XCTAssertEqual(DatabaseKind.kafka.verb(of: "RESET OFFSETS g TO LATEST EXECUTE"), "RESET OFFSETS")
        XCTAssertEqual(DatabaseKind.kafka.subject(of: "RESET OFFSETS g TO LATEST"), "g")
        for command: KafkaText.Command in [
            .resetOffsets(group: "a b", topic: "orders", to: .timestamp(5), execute: true), .resetOffsets(group: "g", topic: nil, to: .latest, execute: false),
        ] {
            XCTAssertEqual(try KafkaText.parse(KafkaText.statement(command)), command, KafkaText.statement(command))
        }
        // RESET begins a statement only before OFFSETS: ALTER TOPIC's RESET may go on a line of its own.
        let text = "ALTER TOPIC t SET a=1\nRESET b\nRESET OFFSETS g TO LATEST"
        XCTAssertEqual(KafkaText.statements(in: text).map { (text as NSString).substring(with: $0) }, ["ALTER TOPIC t SET a=1\nRESET b", "RESET OFFSETS g TO LATEST"])
        // The question: each partition's old → new.
        var preview = QueryResult()
        preview.columns = ["topic", "partition", "current", "new", "change"]
        preview.rows = [["orders", "0", "40", "0", "-40"], ["orders", "1", nil, "0", nil]]
        XCTAssertEqual(DatabaseKind.kafka.previewText(preview), "orders[0]: 40 → 0\norders[1]: none committed → 0")
        let asked = SQLConsole.previewQuestion("RESET OFFSETS g TO EARLIEST EXECUTE", preview: preview, on: DatabaseConnection(name: "k", kind: .kafka))
        XCTAssertTrue(asked.detail.contains("orders[0]: 40 → 0"), asked.detail)
        XCTAssertTrue(asked.destroys)
    }

    func testOffsetCommitAndPlan() throws {
        // OffsetCommit 9: compact, generation -1, no member, no instance, no retention.
        XCTAssertEqual(
            KafkaWire.offsetCommitRequest(version: 9, group: "g", ["t": [0: 5]]),
            [2, 0x67, 255, 255, 255, 255, 1, 0, 2, 2, 0x74, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 255, 255, 255, 255, 1, 0, 0, 0])
        // 2: classic, the broker's retention.
        XCTAssertEqual(
            KafkaWire.offsetCommitRequest(version: 2, group: "g", ["t": [0: 5]]),
            [0, 1, 0x67, 255, 255, 255, 255, 0, 0] + [UInt8](repeating: 255, count: 8) + [0, 0, 0, 1, 0, 1, 0x74, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0])
        let refused: [UInt8] = [0, 0, 0, 0, 2, 2, 0x74, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 68, 0, 0, 0]
        let answer = try KafkaWire.offsetCommit(refused, version: 9)
        XCTAssertEqual(answer.map(\.partition), [1])
        XCTAssertEqual(answer.first?.error, 68)
        XCTAssertThrowsError(try KafkaWire.offsetCommit(Array(refused.dropLast(4)), version: 9), "cut short")

        // The plan: earliest, latest, a time (none after it: the end), an offset kept within bounds.
        let partitions: [String: [Int32]] = ["t": [0, 1]]
        let current: [String: [Int32: Int64]] = ["t": [0: 7]]
        let earliest: [String: [Int32: Int64]] = ["t": [0: 2, 1: 0]]
        let latest: [String: [Int32: Int64]] = ["t": [0: 10, 1: 4]]
        func plan(_ to: KafkaWire.ResetTarget, found: [String: [Int32: Int64]] = [:]) -> [Int64] {
            KafkaWire.resetPlan(partitions: partitions, current: current, earliest: earliest, latest: latest, found: found, to: to).map(\.new)
        }
        XCTAssertEqual(plan(.earliest), [2, 0])
        XCTAssertEqual(plan(.latest), [10, 4])
        XCTAssertEqual(plan(.timestamp(1), found: ["t": [0: 6, 1: -1]]), [6, 4])
        XCTAssertEqual(plan(.offset(3)), [3, 3])
        XCTAssertEqual(plan(.offset(0)), [2, 0], "below the earliest: the earliest")
        XCTAssertEqual(plan(.offset(99)), [10, 4], "past the end: the end")
        XCTAssertEqual(
            KafkaWire.resetPlan(partitions: partitions, current: current, earliest: earliest, latest: latest, to: .earliest).map(\.current), [7, nil])
        XCTAssertEqual(
            KafkaWire.resetPlan(partitions: partitions, current: [:], earliest: ["t": [0: 0]], latest: ["t": [0: 1]], to: .earliest).count, 1,
            "a partition whose bounds weren't read is left out")
        // Only an empty group.
        XCTAssertNil(KafkaWire.resetRefusal(group: "g", state: "Empty", members: 0))
        XCTAssertEqual(
            KafkaWire.resetRefusal(group: "g", state: "Stable", members: 2), "“g” is Stable, 2 members — its offsets are reset only while it is empty. Stop its consumers, then reset.")
        XCTAssertNotNil(KafkaWire.resetRefusal(group: "g", state: "PreparingRebalance", members: 0))
        XCTAssertNotNil(KafkaWire.resetRefusal(group: "g", state: nil, members: 0), "a state not read: refused")
    }

    func testConnection() {
        XCTAssertEqual(DatabaseKind.kafka.defaultPort, 9092)
        XCTAssertEqual(DatabaseKind.kafka.features, [.monitoring])
        var connection = DatabaseConnection(name: "k", kind: .kafka)
        connection.host = "a:9093, b"
        XCTAssertEqual(KafkaDriver.seeds(connection).map { "\($0.host):\($0.port)" }, ["a:9093", "b:9092"])
        connection.sshEnabled = true
        connection.sshHost = "bastion"
        XCTAssertEqual(connection.problem, "Through a tunnel, one broker: its address — a cluster's other brokers can't be reached that way.")
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "apache/kafka:4.1.0")?.0, .kafka)
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "confluentinc/cp-kafka:7.6.0")?.0, .kafka)
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "redpandadata/redpanda:v24.1.1")?.0, .kafka)
        XCTAssertNil(DockerDatabaseGuess.kind(of: "provectuslabs/kafka-ui"))
        // Connect is a kind of its own (KAFKA-6), never a broker.
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "confluentinc/cp-kafka-connect")?.0, .kafkaConnect)
        XCTAssertNil(DockerDatabaseGuess.kind(of: "confluentinc/cp-schema-registry"))
    }

    // MARK: Against a broker

    private var servers: Bool { ProcessInfo.processInfo.environment["OVERTERM_DB_TESTS"] == "1" }

    private func connection(port: Int = 59092, mechanism: String = "", readOnly: Bool = false) -> DatabaseConnection {
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.host = "127.0.0.1"
        connection.port = port
        connection.sslMode = .disable
        connection.authSource = mechanism
        connection.user = mechanism.isEmpty ? "" : "ot"
        connection.readOnly = readOnly
        return connection
    }

    func testABroker() async throws {
        try XCTSkipUnless(servers, "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        let topic = "ot.orders.\(UUID().uuidString.prefix(8))"
        let driver = KafkaDriver(connection(), password: nil)
        try await driver.connect()
        // A topic is made by its first message where the broker creates them (the script's does).
        for i in 0..<6 { _ = try await driver.execute("PUBLISH \(topic) KEY order-\(i) {\"id\": \(i)}", limit: 1) }
        let published = try await driver.execute("PUBLISH \(topic) PARTITION 0 plain", limit: 1)
        XCTAssertEqual(published.affected, 1)
        let newest = try await driver.execute("PEEK \(topic) 3", limit: 100)
        XCTAssertEqual(newest.columns, ["partition", "offset", "timestamp", "key", "value", "headers"])
        XCTAssertEqual(newest.rows.count, 3)
        let all = try await driver.execute("PEEK \(topic) 100 FROM BEGINNING", limit: 1000)
        XCTAssertEqual(all.rows.count, 7)
        XCTAssertEqual(Set(all.rows.compactMap { $0[4] }), Set((0..<6).map { "{\"id\": \($0)}" } + ["plain"]))
        let described = try await driver.execute("DESCRIBE \(topic)", limit: 100)
        XCTAssertEqual(described.rows.compactMap { $0[6].flatMap(Int.init) }.reduce(0, +), 7)
        let topics = try await driver.execute("TOPICS", limit: 1000)
        XCTAssertTrue(topics.rows.contains { $0[0] == topic && $0[3] == "7" }, "\(topics.rows)")
        let tables = try await driver.tables(in: KafkaText.topicsSchema)
        XCTAssertTrue(tables.contains { $0.name == topic })
        do {
            _ = try await driver.execute("PEEK nope.\(UUID().uuidString)", limit: 1)
            XCTFail("no such topic")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("No topic"), error.localizedDescription)
        }
        // Each codec, as Kafka's own producer wrote it (the script's topics).
        for codec in ["gzip", "snappy", "lz4", "zstd"] {
            let read = try await driver.execute("PEEK ot.codec.\(codec) 10 FROM BEGINNING", limit: 10)
            XCTAssertEqual(Set(read.rows.compactMap { $0[4] }), ["one", "two", "three"], codec)
        }
        let overview = try await driver.overview()
        XCTAssertTrue(overview.facts.contains { $0.title == "Brokers" && $0.value == "1" }, "\(overview.facts)")
        await driver.close()

        let reader = KafkaDriver(connection(readOnly: true), password: nil)
        do {
            _ = try await reader.execute("PUBLISH \(topic) x", limit: 1)
            XCTFail("a read-only connection published")
        } catch {
            XCTAssertEqual(error as? DatabaseError, .readOnly("PUBLISH"))
        }
    }

    /// The same reads and writes in the flexible versions a Kafka 4 broker
    /// speaks, and in the classic ones an older broker would leave.
    func testFlexibleAndClassic() async throws {
        try XCTSkipUnless(servers, "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        let classic: [KafkaWire.API: Int16] = [
            .produce: 8, .fetch: 11, .listOffsets: 5, .metadata: 8, .offsetFetch: 5, .findCoordinator: 2, .describeGroups: 4, .listGroups: 2, .saslAuthenticate: 1,
        ]
        for (ceilings, flexible) in [([KafkaWire.API: Int16](), true), (classic, false)] {
            let topic = "ot.flex.\(UUID().uuidString.prefix(8))"
            let driver = KafkaDriver(connection(), password: nil, ceilings: ceilings)
            try await driver.connect()
            for api in [KafkaWire.API.produce, .fetch, .listOffsets, .metadata, .offsetFetch, .findCoordinator, .describeGroups, .listGroups] {
                let version = await driver.spoken(api)
                XCTAssertEqual(version.map { api.isFlexible($0) }, flexible, "\(api.name) \(String(describing: version))")
            }
            _ = try await driver.execute("PUBLISH \(topic) KEY k1 one", limit: 1)
            _ = try await driver.execute("PUBLISH \(topic) KEY k2 two", limit: 1)
            let read = try await driver.execute("PEEK \(topic) 10 FROM BEGINNING", limit: 10)
            XCTAssertEqual(Set(read.rows.compactMap { $0[4] }), ["one", "two"], "flexible: \(flexible)")
            let described = try await driver.execute("DESCRIBE \(topic)", limit: 100)
            XCTAssertEqual(described.rows.compactMap { $0[6].flatMap(Int.init) }.reduce(0, +), 2)
            // The groups: ListGroups, then each one's coordinator, state and offsets.
            let groups = try await driver.execute("GROUPS", limit: 1000)
            for row in groups.rows.prefix(3) {
                guard let group = row[0] else { continue }
                do {
                    let lag = try await driver.execute("LAG \(KafkaText.quoted(group))", limit: 100)
                    XCTAssertEqual(lag.columns, ["topic", "partition", "committed", "end", "lag"])
                    XCTAssertFalse(lag.rows.isEmpty, group)
                } catch {
                    XCTAssertTrue(error.localizedDescription.contains("committed no offsets"), "\(group): \(error.localizedDescription)")
                }
            }
            await driver.close()
        }
        // SASL in both: SaslAuthenticate 2 is flexible.
        for ceilings in [[:], [KafkaWire.API.saslAuthenticate: Int16(1)]] {
            let driver = KafkaDriver(connection(port: 59093, mechanism: "SCRAM-SHA-512"), password: "otpass", ceilings: ceilings)
            try await driver.connect()
            _ = try await driver.execute("TOPICS", limit: 10)
            await driver.close()
        }
    }

    /// A topic made, its configs read and changed, deleted — and refused
    /// on a read-only connection.
    func testTopicManagement() async throws {
        try XCTSkipUnless(servers, "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        let topic = "ot.admin.\(UUID().uuidString.prefix(8))"
        let driver = KafkaDriver(connection(), password: nil)
        try await driver.connect()
        let made = try await driver.execute("CREATE TOPIC \(topic) PARTITIONS 2 REPLICATION 1 CONFIG retention.ms=86400000", limit: 1)
        XCTAssertEqual(made.message, "Created topic \(topic): 2 partitions, replication 1.")
        do {
            _ = try await driver.execute("CREATE TOPIC \(topic)", limit: 1)
            XCTFail("made twice")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("TOPIC_ALREADY_EXISTS"), error.localizedDescription)
        }
        let described = try await driver.execute("DESCRIBE \(topic)", limit: 100)
        XCTAssertEqual(described.rows.count, 2)
        var configs = try await driver.execute("CONFIGS \(topic)", limit: 1000)
        XCTAssertEqual(configs.columns, ["config", "value", "source", "read-only"])
        XCTAssertEqual(configs.rows.first, ["retention.ms", "86400000", "set on the topic", "false"], "set on the topic: first")
        _ = try await driver.execute("ALTER TOPIC \(topic) SET retention.ms=3600000 cleanup.policy=compact", limit: 1)
        configs = try await driver.execute("CONFIGS \(topic)", limit: 1000)
        XCTAssertTrue(configs.rows.contains { $0[0] == "retention.ms" && $0[1] == "3600000" }, "\(configs.rows.prefix(3))")
        XCTAssertTrue(configs.rows.contains { $0[0] == "cleanup.policy" && $0[1] == "compact" && $0[2] == "set on the topic" })
        _ = try await driver.execute("ALTER TOPIC \(topic) RESET cleanup.policy", limit: 1)
        configs = try await driver.execute("CONFIGS \(topic)", limit: 1000)
        XCTAssertTrue(configs.rows.contains { $0[0] == "cleanup.policy" && $0[1] == "delete" && $0[2] != "set on the topic" }, "back to what it inherits")
        do {
            _ = try await driver.execute("ALTER TOPIC \(topic) SET no.such.config=1", limit: 1)
            XCTFail("an unknown config was set")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("weren't changed"), error.localizedDescription)
        }
        let reader = KafkaDriver(connection(readOnly: true), password: nil)
        for write in ["CREATE TOPIC \(topic).x", "ALTER TOPIC \(topic) SET retention.ms=1", "DELETE TOPIC \(topic)"] {
            do {
                _ = try await reader.execute(write, limit: 1)
                XCTFail("a read-only connection ran \(write)")
            } catch {
                XCTAssertEqual(error as? DatabaseError, .readOnly(KafkaText.verb(of: write)))
            }
        }
        _ = try await driver.execute("DELETE TOPIC \(topic)", limit: 1)
        var gone = false
        for _ in 0..<20 where !gone {
            gone = try await !driver.tables(in: KafkaText.topicsSchema).contains { $0.name == topic }
            if !gone { try await Task.sleep(nanoseconds: 200_000_000) }
        }
        XCTAssertTrue(gone, "deleted")
        do {
            _ = try await driver.execute("DELETE TOPIC \(topic)", limit: 1)
            XCTFail("deleted twice")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("No topic"), error.localizedDescription)
        }
        await driver.close()
    }

    /// A group's offsets: what would move, then moved — only while it is
    /// empty, refused on a read-only connection; PEEK moves none of them.
    func testOffsetReset() async throws {
        try XCTSkipUnless(servers, "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        let topic = "ot.reset.\(UUID().uuidString.prefix(8))"
        let group = "ot.reset.group.\(UUID().uuidString.prefix(8))"
        let driver = KafkaDriver(connection(), password: nil)
        try await driver.connect()
        _ = try await driver.execute("CREATE TOPIC \(topic) PARTITIONS 2", limit: 1)
        for i in 0..<6 { _ = try await driver.execute("PUBLISH \(topic) PARTITION \(i % 2) m\(i)", limit: 1) }
        do {
            _ = try await driver.execute("RESET OFFSETS \(group) TO EARLIEST", limit: 100)
            XCTFail("a group nobody made")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("No consumer group"), error.localizedDescription)
        }
        var committed: [Int32: Int64]?
        // An admin's commit makes the group, empty, at 1 on partition 0.
        let refused = try await driver.commitOffsets(group, [topic: [0: 1]])
        XCTAssertTrue(refused.isEmpty, "\(refused)")
        do {
            _ = try await driver.execute("RESET OFFSETS \(KafkaText.quoted(group)) TO EARLIEST", limit: 100)
        } catch {
            XCTFail(error.localizedDescription)
        }
        // What would move, nothing moved.
        var preview = try await driver.execute("RESET OFFSETS \(group) TO LATEST", limit: 100)
        XCTAssertEqual(preview.columns, ["topic", "partition", "current", "new", "change"])
        XCTAssertEqual(preview.rows, [[topic, "0", "1", "3", "+2"], [topic, "1", nil, "3", nil]], "every partition of the topics it committed for")
        committed = try await driver.committed(group)[topic]
        XCTAssertEqual(committed, [0: 1], "a preview moves nothing")
        preview = try await driver.execute("RESET OFFSETS \(group) TOPIC \(topic) TO OFFSET 2", limit: 100)
        XCTAssertEqual(preview.rows, [[topic, "0", "1", "2", "+1"], [topic, "1", nil, "2", nil]], "the topic's every partition")
        // Read-only: the preview reads, EXECUTE is refused.
        let reader = KafkaDriver(connection(readOnly: true), password: nil)
        _ = try await reader.execute("RESET OFFSETS \(group) TO LATEST", limit: 100)
        do {
            _ = try await reader.execute("RESET OFFSETS \(group) TO LATEST EXECUTE", limit: 100)
            XCTFail("a read-only connection reset offsets")
        } catch {
            XCTAssertEqual(error as? DatabaseError, .readOnly("RESET OFFSETS"))
        }
        await reader.close()
        // Executed: committed where the preview said.
        let moved = try await driver.execute("RESET OFFSETS \(group) TOPIC \(topic) TO LATEST EXECUTE", limit: 100)
        XCTAssertEqual(moved.affected, 2)
        XCTAssertTrue(moved.message?.hasPrefix("Reset “\(group)”: 2 partitions moved to the latest") == true, "\(String(describing: moved.message))")
        committed = try await driver.committed(group)[topic]
        XCTAssertEqual(committed, [0: 3, 1: 3])
        _ = try await driver.execute("RESET OFFSETS \(group) TO EARLIEST EXECUTE", limit: 100)
        committed = try await driver.committed(group)[topic]
        XCTAssertEqual(committed, [0: 0, 1: 0])
        let lag = try await driver.execute("LAG \(group)", limit: 100)
        XCTAssertEqual(lag.rows.compactMap { $0[4] }, ["3", "3"])
        // A time after every message: the end.
        _ = try await driver.execute("RESET OFFSETS \(group) TO TIMESTAMP \(Int64(Date().timeIntervalSince1970 * 1000) + 3_600_000) EXECUTE", limit: 100)
        committed = try await driver.committed(group)[topic]
        XCTAssertEqual(committed, [0: 3, 1: 3])
        // PEEK reads as no group: the offsets stay.
        _ = try await driver.execute("PEEK \(topic) 10 FROM BEGINNING", limit: 10)
        committed = try await driver.committed(group)[topic]
        XCTAssertEqual(committed, [0: 3, 1: 3])
        _ = try await driver.execute("DELETE TOPIC \(topic)", limit: 1)
        await driver.close()
    }

    func testSignIn() async throws {
        try XCTSkipUnless(servers, "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        // The password mechanisms; OAUTHBEARER and GSSAPI are KafkaAuthTests'.
        for mechanism in ["PLAIN", "SCRAM-SHA-256", "SCRAM-SHA-512"] {
            let driver = KafkaDriver(connection(port: 59093, mechanism: mechanism), password: "otpass")
            try await driver.connect()
            _ = try await driver.execute("TOPICS", limit: 10)
            await driver.close()
            do {
                try await KafkaDriver(connection(port: 59093, mechanism: mechanism), password: "wrong").connect()
                XCTFail("\(mechanism) signed in with a wrong password")
            } catch {
                XCTAssertTrue(error.localizedDescription.hasPrefix("Authentication failed"), "\(mechanism): \(error.localizedDescription)")
            }
        }
    }
}
