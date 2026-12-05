import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase

/// KAFKA-4: Confluent-framed values read through a Schema Registry — Avro's
/// binary encoding and Protobuf's wire format against the registry's schema
/// text, bounded since a topic's bytes are anybody's; the registry's REST
/// API against `FakeSchemaRegistry`, always; a real broker and registry
/// (`Scripts/database-test-servers.sh kafka`) when OVERTERM_DB_TESTS=1.
final class KafkaSchemaTests: XCTestCase {
    // MARK: Writing values by hand, as the serializers do

    private func avroLong(_ n: Int64) -> [UInt8] {
        var v = UInt64(bitPattern: (n << 1) ^ (n >> 63))
        var out: [UInt8] = []
        repeat {
            var b = UInt8(v & 0x7F)
            v >>= 7
            if v != 0 { b |= 0x80 }
            out.append(b)
        } while v != 0
        return out
    }

    private func avroString(_ s: String) -> [UInt8] { avroLong(Int64(s.utf8.count)) + Array(s.utf8) }

    private func varint(_ n: UInt64) -> [UInt8] {
        var v = n
        var out: [UInt8] = []
        repeat {
            var b = UInt8(v & 0x7F)
            v >>= 7
            if v != 0 { b |= 0x80 }
            out.append(b)
        } while v != 0
        return out
    }

    private func tag(_ number: Int, _ wire: UInt64) -> [UInt8] { varint(UInt64(number) << 3 | wire) }
    private func lengthDelimited(_ number: Int, _ bytes: [UInt8]) -> [UInt8] { tag(number, 2) + varint(UInt64(bytes.count)) + bytes }

    private func framed(_ id: Int32, _ payload: [UInt8]) -> [UInt8] {
        let u = UInt32(bitPattern: id)
        return [0, UInt8(u >> 24), UInt8(u >> 16 & 0xFF), UInt8(u >> 8 & 0xFF), UInt8(u & 0xFF)] + payload
    }

    // MARK: Avro

    static let order = """
        {"type": "record", "name": "Order", "namespace": "shop", "fields": [
          {"name": "id", "type": "long"},
          {"name": "customer", "type": "string"},
          {"name": "tags", "type": {"type": "array", "items": "string"}},
          {"name": "status", "type": {"type": "enum", "name": "Status", "symbols": ["NEW", "PAID", "SHIPPED"]}},
          {"name": "note", "type": ["null", "string"], "default": null},
          {"name": "price", "type": {"type": "bytes", "logicalType": "decimal", "precision": 10, "scale": 2}},
          {"name": "placed", "type": {"type": "long", "logicalType": "timestamp-millis"}},
          {"name": "counts", "type": {"type": "map", "values": "int"}},
          {"name": "paid", "type": "boolean"},
          {"name": "weight", "type": "double"},
          {"name": "address", "type": {"type": "record", "name": "Address", "fields": [{"name": "city", "type": "string"}]}},
          {"name": "previous", "type": ["null", "Address"]}
        ]}
        """

    func testAvroRecord() throws {
        let schema = try KafkaAvro.parse(Self.order)
        var bytes = avroLong(42) + avroString("ada")
        bytes += avroLong(2) + avroString("a") + avroString("b") + avroLong(0)  // tags
        bytes += avroLong(1)  // PAID
        bytes += avroLong(1) + avroString("leave at door")  // note: the string branch
        bytes += avroLong(2) + [0x04, 0xD2]  // 1234 → 12.34
        bytes += avroLong(1_700_000_000_000)
        bytes += avroLong(-1) + avroLong(4) + avroString("x") + avroLong(7) + avroLong(0)  // a block with its size
        bytes += [1]
        bytes += Array(withUnsafeBytes(of: (2.5).bitPattern.littleEndian) { Array($0) })
        bytes += avroString("Paris")
        bytes += avroLong(0)  // previous: null
        let json = try KafkaAvro.decode(bytes[...], schema).text
        XCTAssertEqual(
            json,
            #"{"id":42,"customer":"ada","tags":["a","b"],"status":"PAID","note":"leave at door","price":12.34,"placed":"2023-11-14T22:13:20.000Z","counts":{"x":7},"paid":true,"weight":2.5,"address":{"city":"Paris"},"previous":null}"#
        )
        // A negative decimal, and one under its scale.
        XCTAssertEqual(KafkaAvro.decimal([0xFF, 0x85], scale: 2), "-1.23")
        XCTAssertEqual(KafkaAvro.decimal([0x05], scale: 3), "0.005")
    }

    func testAvroRefusesWhatIsntItsWriters() throws {
        let schema = try KafkaAvro.parse(#"{"type": "record", "name": "R", "fields": [{"name": "n", "type": "int"}]}"#)
        XCTAssertThrowsError(try KafkaAvro.decode(avroLong(1)[...] + [9], schema)) { error in
            XCTAssertTrue((error as? KafkaDecodeFailure)?.message.contains("left after") == true, "\(error)")
        }
        XCTAssertThrowsError(try KafkaAvro.decode([0x80][...], schema), "a varint cut short")
        XCTAssertThrowsError(try KafkaAvro.decode(avroLong(Int64(Int32.max) + 1)[...], schema), "an int out of range")
        // A block claiming a billion nulls: refused before any is made.
        let nulls = try KafkaAvro.parse(#"{"type": "array", "items": "null"}"#)
        XCTAssertThrowsError(try KafkaAvro.decode((avroLong(1_000_000_000) + avroLong(0))[...], nulls))
        // Blocks of nulls that add up past the cap.
        var many: [UInt8] = []
        for _ in 0..<20 { many += avroLong(10_000) }
        XCTAssertThrowsError(try KafkaAvro.decode((many + avroLong(0))[...], nulls))
        // A recursive list as deep as its bytes allow: stopped at the depth bound, never the stack.
        let list = try KafkaAvro.parse(#"{"type": "record", "name": "Node", "fields": [{"name": "next", "type": ["null", "Node"]}]}"#)
        let deep = [UInt8](repeating: 2, count: 5000) + [0]
        XCTAssertThrowsError(try KafkaAvro.decode(deep[...], list)) { error in
            XCTAssertTrue((error as? KafkaDecodeFailure)?.message.contains("deep") == true, "\(error)")
        }
        XCTAssertNoThrow(try KafkaAvro.decode(([2, 2, 0] as [UInt8])[...], list))
        // A schema naming a type it doesn't define, or not JSON.
        XCTAssertThrowsError(try KafkaAvro.parse(#"{"type": "record", "name": "R", "fields": [{"name": "x", "type": "Missing"}]}"#))
        XCTAssertThrowsError(try KafkaAvro.parse("syntax = \"proto3\";"))
    }

    func testAvroReferences() throws {
        let address = #"{"type": "record", "name": "Address", "namespace": "shop", "fields": [{"name": "city", "type": "string"}]}"#
        let customer = #"{"type": "record", "name": "Customer", "namespace": "shop", "fields": [{"name": "home", "type": "shop.Address"}]}"#
        let schema = try KafkaAvro.parse(customer, references: [address])
        XCTAssertEqual(try KafkaAvro.decode(avroString("Oslo")[...], schema).text, #"{"home":{"city":"Oslo"}}"#)
    }

    // MARK: Protobuf

    static let proto = """
        syntax = "proto3";
        package shop.v1;
        import "google/protobuf/timestamp.proto";
        option java_package = "com.example.shop";

        // An order, as the checkout writes it.
        message Order {
          int64 id = 1;
          string customer = 2 [deprecated = true];
          repeated int32 quantities = 3;
          Status status = 4;
          map<string, int32> counts = 5;
          Line line = 6;
          oneof payment {
            string card = 7;
            bytes token = 8;
          }
          sint32 delta = 9;
          double weight = 10;
          reserved 11, 12;
          message Line { string sku = 1; repeated string notes = 2; }
          enum Status { NEW = 0; PAID = 1; }
        }
        message Refund { int64 order = 1; }
        service Shop { rpc Place (Order) returns (Order); }
        """

    func testProtobufMessage() throws {
        let pool = try KafkaProtobuf.parse(Self.proto)
        XCTAssertEqual(pool.topLevel, [".shop.v1.Order", ".shop.v1.Refund"])
        var bytes = tag(1, 0) + varint(42)
        bytes += lengthDelimited(2, Array("ada".utf8))
        bytes += lengthDelimited(3, varint(1) + varint(2) + varint(300))  // packed
        bytes += tag(4, 0) + varint(1)
        bytes += lengthDelimited(5, lengthDelimited(1, Array("x".utf8)) + tag(2, 0) + varint(7))
        bytes += lengthDelimited(6, lengthDelimited(1, Array("SKU-1".utf8)) + lengthDelimited(2, Array("gift".utf8)))
        bytes += lengthDelimited(7, Array("visa".utf8))
        bytes += tag(9, 0) + varint(3)  // sint32 -2
        bytes += tag(10, 1) + Array(withUnsafeBytes(of: (1.5).bitPattern.littleEndian) { Array($0) })
        bytes += tag(99, 0) + varint(5)  // a field this schema doesn't know
        // Message indexes: a lone 0 is the first message.
        let first = try KafkaProtobuf.messageName(([0] + bytes)[...], in: pool)
        XCTAssertEqual(first.name, ".shop.v1.Order")
        let json = try KafkaProtobuf.decode(([0] + bytes)[first.start...], message: first.name, pool: pool).text
        XCTAssertEqual(
            json,
            #"{"id":42,"customer":"ada","quantities":[1,2,300],"status":"PAID","counts":{"x":7},"line":{"sku":"SKU-1","notes":["gift"]},"card":"visa","delta":-2,"weight":1.5,"99":5}"#
        )
        // [1] (count 1, index 1 — zigzag 2 and 2): the second top-level message.
        let refund = try KafkaProtobuf.messageName(([2, 2] + tag(1, 0) + varint(7))[...], in: pool)
        XCTAssertEqual(refund.name, ".shop.v1.Refund")
        // [0, 0]: Order's first nested message, Line.
        XCTAssertEqual(try KafkaProtobuf.messageName(([4, 0, 0] as [UInt8])[...], in: pool).name, ".shop.v1.Order.Line")
        XCTAssertThrowsError(try KafkaProtobuf.messageName(([2, 10] as [UInt8])[...], in: pool), "no message 5")
    }

    func testProtobufByFieldNumbers() throws {
        let nested = lengthDelimited(1, Array("inner".utf8)) + tag(2, 0) + varint(9)
        let bytes =
            tag(1, 0) + varint(150) + lengthDelimited(2, Array("hello".utf8)) + lengthDelimited(3, nested) + tag(4, 0) + varint(1)
            + tag(4, 0) + varint(2)
        XCTAssertEqual(try KafkaProtobuf.decodeByNumbers(bytes[...]).text, #"{"1":150,"2":"hello","3":{"1":"inner","2":9},"4":[1,2]}"#)
        // A schema that can't be read: the value by number, said so.
        let decoded = KafkaSchemaValue.decode(([0] + bytes)[...], id: 9, schema: .unread(type: "PROTOBUF", why: "the .proto ends early"))
        XCTAssertEqual(decoded.json, #"{"1":150,"2":"hello","3":{"1":"inner","2":9},"4":[1,2]}"#)
        XCTAssertEqual(decoded.said, "Protobuf #9 by field number")
        XCTAssertTrue(decoded.problem?.contains("by field number") == true)
        // Bytes that aren't protobuf at all: shown as they are.
        let junk = KafkaSchemaValue.decode(([0, 0x07, 0x01] as [UInt8])[...], id: 9, schema: .unread(type: "PROTOBUF", why: "x"))
        XCTAssertNil(junk.json)
        XCTAssertTrue(junk.said.contains("not decoded"), junk.said)
    }

    func testProtobufBounds() throws {
        // A message nested in itself as deep as the bytes go.
        let pool = try KafkaProtobuf.parse("message N { N next = 1; }")
        var bytes: [UInt8] = []
        for _ in 0..<200 { bytes = lengthDelimited(1, bytes) }
        XCTAssertThrowsError(try KafkaProtobuf.decode(bytes[...], message: ".N", pool: pool)) { error in
            XCTAssertTrue((error as? KafkaDecodeFailure)?.message.contains("deep") == true, "\(error)")
        }
        // By number: nested as far as the bound, the rest shown as bytes — never the stack.
        let started = Date()
        XCTAssertNotNil(try? KafkaProtobuf.decodeByNumbers(bytes[...]).text)
        XCTAssertLessThan(Date().timeIntervalSince(started), 1)
        // A length past the end, a wire type that isn't one.
        XCTAssertThrowsError(try KafkaProtobuf.decodeByNumbers((tag(1, 2) + varint(100))[...]))
        XCTAssertThrowsError(try KafkaProtobuf.decodeByNumbers(tag(1, 7)[...]))
        // A .proto that isn't one.
        XCTAssertThrowsError(try KafkaProtobuf.parse("message { = ; }"))
    }

    // MARK: The frame and the registry

    func testFrame() {
        XCTAssertNil(KafkaSchemaValue.frame(Array("{\"id\": 1}".utf8)), "text isn't framed")
        XCTAssertNil(KafkaSchemaValue.frame([0, 0, 0, 0]), "too short")
        XCTAssertNil(KafkaSchemaValue.frame([0, 0, 0, 0, 0, 1]), "id 0 isn't a schema")
        let frame = KafkaSchemaValue.frame(framed(258, [7, 8]))
        XCTAssertEqual(frame?.id, 258)
        XCTAssertEqual(frame.map { Array($0.payload) }, [7, 8])
    }

    func testRegistryAddress() {
        XCTAssertNil(KafkaSchemaRegistry.url(""))
        XCTAssertEqual(KafkaSchemaRegistry.url("https://registry.example.com:8081/")?.absoluteString, "https://registry.example.com:8081")
        XCTAssertNil(KafkaSchemaRegistry.url("registry:8081"))
        XCTAssertNil(KafkaSchemaRegistry.url("https://key:secret@registry.example.com"))
        XCTAssertNil(KafkaSchemaRegistry.problem(""))
        XCTAssertTrue(KafkaSchemaRegistry.problem("https://key:secret@registry.example.com")?.contains("own fields") == true)
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.host = "127.0.0.1"
        connection.schemaRegistry = "ftp://registry"
        XCTAssertNotNil(connection.problem)
        connection.schemaRegistry = "http://127.0.0.1:8081"
        XCTAssertNil(connection.problem)
    }

    @MainActor
    func testRegistrySecretStaysInTheKeychain() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-registry-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let secrets = MemoryDatabaseSecrets()
        let store = DatabaseStore(file: folder.appendingPathComponent("connections.json"), secrets: secrets)
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.schemaRegistry = "https://registry.example.com"
        connection.registryUser = "API-KEY"
        try store.save(connection, secrets: [.registry: "s3cr3t-registry"])
        let file = try String(contentsOf: store.file, encoding: .utf8)
        XCTAssertTrue(file.contains("registry.example.com") && file.contains("API-KEY"))
        XCTAssertFalse(file.contains("s3cr3t-registry"), "the registry's password is never written to disk")
        XCTAssertEqual(secrets.value(.registry, for: connection.id), "s3cr3t-registry")
        XCTAssertEqual(DatabaseSession.otherSecrets(connection, secrets)[.registry], "s3cr3t-registry")
        let reread = DatabaseStore(file: store.file, secrets: secrets)
        XCTAssertEqual(reread.connections.first?.schemaRegistry, "https://registry.example.com")
        try store.delete(connection)
        XCTAssertNil(secrets.value(.registry, for: connection.id), "deleted with its connection")
    }

    func testRegistryFetchesByIDAndKeeps() async throws {
        let registry = FakeSchemaRegistry()
        try registry.start()
        defer { registry.stop() }
        registry.user = "key"
        registry.password = "secret"
        let address = #"{"type": "record", "name": "Address", "namespace": "shop", "fields": [{"name": "city", "type": "string"}]}"#
        registry.add(10, .init(text: address), subject: "shop.Address", version: 1)
        registry.add(
            11,
            .init(
                text: #"{"type": "record", "name": "Customer", "namespace": "shop", "fields": [{"name": "home", "type": "shop.Address"}]}"#,
                references: [("shop.Address", "shop.Address", 1)]))
        registry.add(12, .init(type: "PROTOBUF", text: Self.proto))
        registry.add(13, .init(type: "JSON", text: #"{"type": "object"}"#))
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.schemaRegistry = registry.url
        connection.registryUser = "key"

        let refused = try XCTUnwrap(KafkaSchemaRegistry(connection, password: "wrong"))
        do {
            _ = try await refused.schema(11)
            XCTFail("a wrong password was taken")
        } catch {
            XCTAssertTrue("\(error)".contains("refused"), "\(error)")
        }

        let client = try XCTUnwrap(KafkaSchemaRegistry(connection, password: "secret"))
        guard case .avro(let avro) = try await client.schema(11) else { return XCTFail("schema 11 is Avro") }
        XCTAssertEqual(try KafkaAvro.decode(avroString("Oslo")[...], avro).text, #"{"home":{"city":"Oslo"}}"#)
        let asked = registry.seen.count
        _ = try await client.schema(11)
        XCTAssertEqual(registry.seen.count, asked, "kept for the connection, not fetched again")
        XCTAssertTrue(registry.seen.contains { $0.path == "/subjects/shop.Address/versions/1" }, "\(registry.seen.map(\.path))")
        guard case .protobuf(let pool) = try await client.schema(12) else { return XCTFail("schema 12 is Protobuf") }
        let order = KafkaSchemaValue.decode(([0] + tag(1, 0) + varint(5))[...], id: 12, schema: .protobuf(pool))
        XCTAssertEqual(order.json, #"{"id":5}"#)
        XCTAssertEqual(order.said, "Protobuf #12 shop.v1.Order")
        let jsonSchema = KafkaSchemaValue.decode(Array(#"{"a":1}"#.utf8)[...], id: 13, schema: try await client.schema(13))
        XCTAssertEqual(jsonSchema.json, #"{"a":1}"#)
        let subjects = try await client.subjects()
        XCTAssertEqual(subjects, 1)
        do {
            _ = try await client.schema(99)
            XCTFail("no schema 99")
        } catch {
            XCTAssertTrue("\(error)".contains("no such schema"), "\(error)")
        }
        // A failure is remembered a minute: not asked again at once.
        let before = registry.seen.count
        _ = try? await client.schema(99)
        XCTAssertEqual(registry.seen.count, before)
    }

    func testPeekShowsDecodedValuesThroughTheDriver() async throws {
        // The driver's rows from framed values, without a broker: the same
        // path PEEK takes after its fetch.
        let registry = FakeSchemaRegistry()
        try registry.start()
        defer { registry.stop() }
        registry.add(3, .init(text: #"{"type": "record", "name": "R", "fields": [{"name": "n", "type": "int"}]}"#))
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.schemaRegistry = registry.url
        let driver = KafkaDriver(connection, password: nil)
        let messages = [
            KafkaWire.Message(offset: 0, timestamp: 0, key: Array("k".utf8), value: framed(3, avroLong(21)), valueSize: 6),
            KafkaWire.Message(offset: 1, timestamp: 0, key: nil, value: Array("plain".utf8), valueSize: 5),
            KafkaWire.Message(offset: 2, timestamp: 0, key: nil, value: framed(4, [1]), valueSize: 6),
        ]
        let result = await driver.rows(for: messages)
        XCTAssertEqual(result.columns.last, "schema")
        XCTAssertEqual(result.rows[0][4], #"{"n":21}"#)
        XCTAssertEqual(result.rows[0][6], "Avro #3")
        XCTAssertEqual(result.rows[1][4], "plain")
        XCTAssertNil(result.rows[1][6])
        XCTAssertTrue(result.rows[2][4]?.hasPrefix("0x0000000004") == true, "undecodable: the bytes as before — \(result.rows[2][4] ?? "nil")")
        XCTAssertTrue(result.rows[2][6]?.contains("not decoded") == true)
        XCTAssertTrue(result.message?.contains("Schema 4") == true, result.message ?? "nil")
        // Without a registry: the columns as before.
        let plain = await KafkaDriver(DatabaseConnection(name: "Kafka", kind: .kafka), password: nil).rows(for: messages)
        XCTAssertEqual(plain.columns, ["partition", "offset", "timestamp", "key", "value", "headers"])
    }

    // MARK: Against a broker and its registry

    private var servers: Bool { ProcessInfo.processInfo.environment["OVERTERM_DB_TESTS"] == "1" }

    /// The script's registry beside its broker: values Confluent's own
    /// console producers wrote (`ot.avro`, `ot.proto`), and one registered
    /// and written here.
    func testABrokerAndItsRegistry() async throws {
        try XCTSkipUnless(servers, "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.host = "127.0.0.1"
        connection.port = 59092
        connection.sslMode = .disable
        connection.schemaRegistry = "http://127.0.0.1:58081"
        let driver = KafkaDriver(connection, password: nil)
        try await driver.connect()
        defer { Task { await driver.close() } }

        let avro = try await driver.execute("PEEK ot.avro 10 FROM BEGINNING", limit: 10)
        XCTAssertEqual(avro.columns.last, "schema")
        XCTAssertEqual(Set(avro.rows.compactMap { $0[4] }), [#"{"id":1,"name":"one"}"#, #"{"id":2,"name":"two"}"#], "\(avro.rows)")
        XCTAssertTrue(avro.rows.allSatisfy { $0[6]?.hasPrefix("Avro #") == true }, "\(avro.rows)")
        let proto = try await driver.execute("PEEK ot.proto 10 FROM BEGINNING", limit: 10)
        XCTAssertEqual(Set(proto.rows.compactMap { $0[4] }), [#"{"id":1,"name":"one"}"#, #"{"id":2,"name":"two"}"#], "\(proto.rows)")
        XCTAssertTrue(proto.rows.allSatisfy { $0[6]?.hasPrefix("Protobuf #") == true }, "\(proto.rows)")

        // Registered here, written here: a nested record with a union.
        let topic = "ot.schema.\(UUID().uuidString.prefix(8).lowercased())"
        let schema = #"{"type":"record","name":"Ping","fields":[{"name":"n","type":"long"},{"name":"tag","type":["null","string"]}]}"#
        var request = URLRequest(url: URL(string: "http://127.0.0.1:58081/subjects/\(topic)-value/versions")!)
        request.httpMethod = "POST"
        request.setValue("application/vnd.schemaregistry.v1+json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["schema": schema])
        let (data, _) = try await URLSession.shared.data(for: request)
        let id = try XCTUnwrap((try JSONSerialization.jsonObject(with: data) as? [String: Any])?["id"] as? Int)
        _ = try await driver.produce(topic, partition: 0, key: nil, value: framed(Int32(id), avroLong(7) + avroLong(1) + avroString("hi")))
        let mine = try await driver.execute("PEEK \(topic) 1", limit: 1)
        XCTAssertEqual(mine.rows.first?[4], #"{"n":7,"tag":"hi"}"#)
        XCTAssertEqual(mine.rows.first?[6], "Avro #\(id)")
    }
}
