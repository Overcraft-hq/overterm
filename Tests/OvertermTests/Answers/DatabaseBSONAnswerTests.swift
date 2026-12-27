import XCTest

@testable import OvertermCore

/// BSON as MongoDB's wire carries it, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a document's bytes, each value as mongosh says it,
/// decimal128, ObjectIds, and bytes that aren't BSON.
final class DatabaseBSONAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    static let values: [(String, BSONValue)] = [
        ("double", .double(1.5)), ("whole", .double(3)), ("tiny", .double(1e-7)), ("huge", .double(1e20)), ("nan", .double(.nan)), ("inf", .double(-.infinity)),
        ("string", .string("it's \"q\" \\ \n\t\u{1} é😀")), ("empty-doc", .document(BSONDocument())),
        ("doc", .document(["b": .int32(1), "a": .array([.null, .bool(true)])])), ("array", .array([.int64(-5), .string("x")])),
        ("binary", .binary(subtype: 0, Data([0, 1, 255]))), ("uuid", .binary(subtype: 4, Data((0..<16).map { UInt8($0 * 17) }))),
        ("uuid-short", .binary(subtype: 4, Data([1, 2]))), ("undefined", .undefined), ("objectId", .objectId(ObjectID(hex: "507f1f77bcf86cd799439011")!)),
        ("false", .bool(false)), ("date", .date(1_700_000_000_123)), ("old-date", .date(-86_400_001)), ("null", .null), ("regex", .regex(pattern: "a/b.*", options: "xmi")),
        ("code", .javascript("function() { return 1 }")), ("symbol", .symbol("sym")), ("int", .int32(-42)), ("timestamp", .timestamp(0x0000_0010_0000_0003)),
        ("long", .int64(Int64.max)), ("decimal", .decimal128(Decimal128("1.50")!)), ("min", .minKey), ("max", .maxKey), ("key-nul", .string("x")),
    ]

    func testValues() {
        SharedAnswers.check(
            "database", "bson-values",
            Self.values.map { name, value in
                let key = name == "key-nul" ? "a\0b" : name
                let bytes = BSONDocument([(key, value)]).encoded()
                let back = try? BSONDocument.decode(bytes)
                let answer: [String: Any] = [
                    "bytes": Array(bytes).map(Int.init), "shell": value.shell, "cell": orNull(value.cell), "type": value.typeName,
                    "int": value.int.map { $0 as Any } ?? NSNull(), "bool": value.bool.map { $0 as Any } ?? NSNull(),
                    "back": back.map { $0.fields.map { [$0.key, $0.value.shell] } } ?? NSNull(),
                ]
                return SharedAnswers.Case(["value": name], answer)
            })
    }

    func testDecimals() {
        let texts = [
            "1.50", "-0.001", "1E+3", "1e-3", "NaN", "-Infinity", "inf", "+7", "0", "000123.4500", "1.", ".5", "1.2.3", "12x", "1e", "", "  42  ",
            String(repeating: "9", count: 34), String(repeating: "9", count: 35), "1E6112", "1E-6177", "1E-6176", "123456789012345678901234567890.5", "١",
            "0.0000001", "1234567E-2", "1E+2", "-0",
        ]
        SharedAnswers.check(
            "database", "bson-decimals",
            texts.map { text in
                let parsed = Decimal128(text)
                return SharedAnswers.Case(
                    ["text": text], parsed.map { ["high": String($0.high), "low": String($0.low), "text": $0.text] as Any } ?? NSNull())
            })
        let raw: [(UInt64, UInt64)] = [(0x7C00_0000_0000_0000, 0), (0x7800_0000_0000_0000, 0), (0x6000_0000_0000_0000, 0), (0x3040_0000_0000_0000, 1), (0x3036_0000_0000_0000, 150)]
        SharedAnswers.check(
            "database", "bson-decimal-text",
            raw.map { SharedAnswers.Case(["high": String($0.0), "low": String($0.1)], Decimal128(high: $0.0, low: $0.1).text) })
        let hexes = ["507f1f77bcf86cd799439011", "507F1F77BCF86CD799439011", "507f1f77bcf86cd79943901", "zz7f1f77bcf86cd799439011", "+07f1f77bcf86cd799439011", ""]
        SharedAnswers.check(
            "database", "bson-object-ids", hexes.map { SharedAnswers.Case(["hex": $0], orNull(ObjectID(hex: $0)?.hex)) })
    }

    func testBytesThatArentBSON() {
        let documents: [[UInt8]] = [
            [5, 0, 0, 0, 0], [4, 0, 0, 0, 0], [6, 0, 0, 0, 0], [12, 0, 0, 0, 0x10, 0x61, 0, 1, 0, 0, 0, 0], [12, 0, 0, 0, 0x42, 0x61, 0, 1, 0, 0, 0, 0],
            [13, 0, 0, 0, 0x02, 0x61, 0, 0, 0, 0, 0, 0, 0], [8, 0, 0, 0, 0x0A, 0x61, 0, 0],
            [26, 0, 0, 0, 0x0C, 0x70, 0, 2, 0, 0, 0, 0x6E, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0],
            [17, 0, 0, 0, 0x05, 0x62, 0, 6, 0, 0, 0, 2, 2, 0, 0, 0, 0x41, 0x42, 0], [9, 0, 0, 0, 0x08, 0x62, 0, 2, 0], [],
        ]
        SharedAnswers.check(
            "database", "bson-decode",
            documents.map { bytes in
                let answer: Any
                do {
                    answer = ["fields": try BSONDocument.decode(Data(bytes)).fields.map { [$0.key, $0.value.shell] }]
                } catch {
                    answer = ["error": "\(error)"]
                }
                return SharedAnswers.Case(["bytes": bytes.map(Int.init)], answer)
            })
    }
}
