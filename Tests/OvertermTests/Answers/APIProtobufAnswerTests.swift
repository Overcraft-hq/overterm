import XCTest

@testable import OvertermCore

/// Protocol Buffers without generated code (`Protobuf`): descriptors read,
/// a message as JSON to bytes and back, a skeleton to fill in — for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md). A message's fields
/// are written in its JSON object's order, which a Swift dictionary doesn't
/// keep: bytes are recorded only where every object has one key, and the
/// bytes read back otherwise.
final class APIProtobufAnswerTests: XCTestCase {
    typealias W = Protobuf.Writer

    static func hex(_ data: Data) -> String { data.map { String(format: "%02x", $0) }.joined() }

    static func bytes(_ hex: String) -> Data {
        var data = Data()
        var index = hex.startIndex
        while index < hex.endIndex {
            let next = hex.index(index, offsetBy: 2)
            data.append(UInt8(hex[index..<next], radix: 16)!)
            index = next
        }
        return data
    }

    static func message(_ build: (inout W) -> Void) -> Data {
        var writer = W()
        build(&writer)
        return writer.data
    }

    static func varintField(_ writer: inout W, _ number: Int, _ value: UInt64) {
        writer.tag(number, .varint)
        writer.varint(value)
    }

    /// FieldDescriptorProto: name, number, label (3 repeated), type, type_name, oneof_index, json_name, proto3_optional.
    static func field(
        _ name: String, _ number: Int, _ type: Int, repeated: Bool = false, typeName: String = "", oneof: Int? = nil, json: String? = nil,
        optional: Bool = false
    ) -> Data {
        message { w in
            w.field(1, string: name)
            varintField(&w, 3, UInt64(number))
            varintField(&w, 4, repeated ? 3 : 1)
            varintField(&w, 5, UInt64(type))
            if !typeName.isEmpty { w.field(6, string: typeName) }
            if let oneof { varintField(&w, 9, UInt64(oneof)) }
            if let json { w.field(10, string: json) }
            if optional { varintField(&w, 17, 1) }
        }
    }

    static func descriptor(_ name: String, fields: [Data], nested: [Data] = [], enums: [Data] = [], oneofs: [String] = [], mapEntry: Bool = false)
        -> Data
    {
        message { w in
            w.field(1, string: name)
            for f in fields { w.field(2, bytes: f) }
            for n in nested { w.field(3, bytes: n) }
            for e in enums { w.field(4, bytes: e) }
            if mapEntry { w.field(7, bytes: message { varintField(&$0, 7, 1) }) }
            for o in oneofs { w.field(8, bytes: message { $0.field(1, string: o) }) }
        }
    }

    static func enumeration(_ name: String, _ values: [(String, Int64)]) -> Data {
        message { w in
            w.field(1, string: name)
            for (valueName, number) in values {
                w.field(
                    2,
                    bytes: message {
                        $0.field(1, string: valueName)
                        varintField(&$0, 2, UInt64(bitPattern: number))
                    })
            }
        }
    }

    static func method(_ name: String, _ input: String, _ output: String, client: Bool, server: Bool) -> Data {
        message { w in
            w.field(1, string: name)
            w.field(2, string: input)
            w.field(3, string: output)
            if client { varintField(&w, 5, 1) }
            if server { varintField(&w, 6, 1) }
            varintField(&w, 99, 7)
        }
    }

    static let shop: Data = message { w in
        w.field(1, string: "shop.proto")
        w.field(2, string: "shop")
        w.field(3, string: "google/protobuf/timestamp.proto")
        let item = descriptor(
            "Item",
            fields: [
                field("item_id", 1, 9), field("price", 2, 1), field("ratio", 3, 2), field("count", 4, 5), field("big", 5, 3), field("ubig", 6, 4),
                field("small", 7, 13), field("fixed", 8, 7), field("sfixed", 9, 15), field("sbig", 10, 16), field("zig", 11, 17), field("zag", 12, 18),
                field("flag", 13, 8), field("data", 14, 12), field("kind", 15, 14, typeName: ".shop.Kind"), field("tags", 16, 9, repeated: true),
                field("scores", 17, 5, repeated: true), field("labels", 18, 11, repeated: true, typeName: ".shop.Item.LabelsEntry"),
                field("child", 19, 11, typeName: ".shop.Item.Child"), field("note", 20, 9, oneof: 0), field("code", 21, 5, oneof: 0),
                field("maybe", 22, 5, oneof: 1, optional: true), field("when", 23, 11, typeName: ".google.protobuf.Timestamp"),
                field("custom_json", 24, 9, json: "custom"), field("u64s", 25, 6, repeated: true), field("children", 26, 11, repeated: true, typeName: ".shop.Item.Child"),
                field("wrapped", 27, 11, typeName: ".google.protobuf.Int32Value"), field("weird", 28, 10),
            ],
            nested: [
                descriptor("LabelsEntry", fields: [field("key", 1, 9), field("value", 2, 5)], mapEntry: true),
                descriptor("Child", fields: [field("name", 1, 9), field("deep", 2, 11, typeName: ".shop.Item.Child"), field("level", 3, 14, typeName: ".shop.Item.Level")]),
            ],
            enums: [enumeration("Level", [("LOW", 0), ("HIGH", 1)])], oneofs: ["choice", "_maybe"])
        w.field(4, bytes: item)
        w.field(4, bytes: descriptor("Empty", fields: []))
        w.field(
            4,
            bytes: descriptor(
                "Flags", fields: [field("on", 1, 8, repeated: true), field("by_id", 2, 11, repeated: true, typeName: ".shop.Flags.ByIdEntry")],
                nested: [descriptor("ByIdEntry", fields: [field("key", 1, 3), field("value", 2, 8)], mapEntry: true)]))
        w.field(5, bytes: enumeration("Kind", [("KIND_UNSET", 0), ("BOOK", 1), ("NEGATIVE", -1)]))
        w.field(
            6,
            bytes: message { s in
                s.field(1, string: "Store")
                s.field(2, bytes: method("Get", ".shop.Item", ".shop.Item", client: false, server: false))
                s.field(2, bytes: method("Upload", ".shop.Item", ".shop.Empty", client: true, server: false))
                s.field(2, bytes: method("Watch", ".shop.Empty", ".shop.Item", client: false, server: true))
                s.field(2, bytes: method("Chat", ".shop.Item", ".shop.Item", client: true, server: true))
            })
        varintField(&w, 12, 3)
    }

    static let bare: Data = message { w in
        w.field(1, string: "bare.proto")
        w.field(4, bytes: descriptor("Thing", fields: [field("a_b_c", 1, 9), field("_x", 2, 9), field("x__y_", 3, 9)]))
        w.field(
            6,
            bytes: message {
                $0.field(1, string: "Svc"); $0.field(2, bytes: method("Do", ".Thing", ".Thing", client: false, server: false))
            })
    }

    static let set: Data = message { w in
        w.field(1, bytes: shop)
        w.field(1, bytes: bare)
        w.field(1, bytes: shop)
        varintField(&w, 2, 1)
    }

    static let sets: [String] = [
        hex(set), hex(shop.prefix(5)), "0a", "ff", "0b", "0a05", "0a0412020a00", "08ffffffffffffffffff7f", "", hex(message { $0.field(1, bytes: message { $0.tag(4, .startGroup) }) }),
    ]

    static func plain(_ value: JSONValue) -> Any {
        switch value {
        case .null: NSNull()
        case .bool(let flag): flag
        case .int(let n): n
        case .double(let n): ["double": "\(n)"]
        case .string(let text): text
        case .array(let items): items.map(plain)
        case .object(let object): object.mapValues(plain)
        }
    }

    static func model(_ files: [Protobuf.File]) -> Any {
        files.map { file -> [String: Any] in
            [
                "name": file.name, "package": file.package, "dependencies": file.dependencies,
                "messages": file.messages.map { message -> [String: Any] in
                    [
                        "fullName": message.fullName, "isMapEntry": message.isMapEntry, "oneofs": message.oneofs,
                        "fields": message.fields.map { f -> [String: Any] in
                            [
                                "name": f.name, "jsonName": f.jsonName, "number": f.number, "repeated": f.repeated, "type": f.type, "typeName": f.typeName,
                                "oneofIndex": f.oneofIndex ?? NSNull(), "proto3Optional": f.proto3Optional, "isMessage": f.isMessage, "isEnum": f.isEnum,
                                "isPackable": f.isPackable,
                            ]
                        },
                    ]
                },
                "enums": file.enums.map { ["fullName": $0.fullName, "values": $0.values.map { [$0.name, $0.number] as [Any] }] as [String: Any] },
                "services": file.services.map { service -> [String: Any] in
                    [
                        "fullName": service.fullName,
                        "methods": service.methods.map {
                            ["name": $0.name, "input": $0.input, "output": $0.output, "kind": $0.kind] as [String: Any]
                        },
                    ]
                },
            ]
        }
    }

    static var registry: Protobuf.Registry { Protobuf.Registry(try! Protobuf.fileSet(set)) }

    func testDescriptorsRead() {
        SharedAnswers.check(
            "api", "protobuf-descriptors",
            Self.sets.map { text in
                do {
                    let files = try Protobuf.fileSet(Self.bytes(text))
                    let registry = Protobuf.Registry(files)
                    return SharedAnswers.Case(
                        ["hex": text],
                        [
                            "files": Self.model(files), "registryFiles": registry.files, "paths": registry.paths,
                            "messages": registry.messages.keys.sorted(), "enums": registry.enums.keys.sorted(),
                            "methodChat": registry.method(path: "/shop.Store/Chat").map { [$0.0.fullName, $0.1.kind] } ?? NSNull(),
                            "methodBad": registry.method(path: "shop.Store/Nope").map { [$0.0.fullName, $0.1.kind] } ?? NSNull(),
                            "methodThree": registry.method(path: "/a/b/c").map { [$0.0.fullName, $0.1.kind] } ?? NSNull(),
                        ])
                } catch {
                    return SharedAnswers.Case(["hex": text], ["error": error.localizedDescription])
                }
            })
    }

    static let encodings: [(String, String)] = [
        (".shop.Item", #"{"itemId": "a-1"}"#), (".shop.Item", #"{"item_id": "snake"}"#), (".shop.Item", #"{"price": 1.5}"#), (".shop.Item", #"{"price": "NaN"}"#),
        (".shop.Item", #"{"price": "-Infinity"}"#), (".shop.Item", #"{"ratio": 0.1}"#), (".shop.Item", #"{"count": -5}"#), (".shop.Item", #"{"count": "12"}"#),
        (".shop.Item", #"{"count": 2.0}"#), (".shop.Item", #"{"count": 2.5}"#), (".shop.Item", #"{"big": "-9223372036854775808"}"#),
        (".shop.Item", #"{"ubig": "18446744073709551615"}"#), (".shop.Item", #"{"ubig": -1}"#), (".shop.Item", #"{"small": 4294967295}"#),
        (".shop.Item", #"{"fixed": 7}"#), (".shop.Item", #"{"sfixed": -7}"#), (".shop.Item", #"{"sbig": "-2"}"#), (".shop.Item", #"{"zig": -3}"#),
        (".shop.Item", #"{"zag": "-4"}"#), (".shop.Item", #"{"flag": true}"#), (".shop.Item", #"{"flag": 1}"#), (".shop.Item", #"{"data": "aGVsbG8="}"#),
        (".shop.Item", #"{"data": "_-8"}"#), (".shop.Item", #"{"data": "%%"}"#), (".shop.Item", #"{"kind": "BOOK"}"#), (".shop.Item", #"{"kind": "NEGATIVE"}"#),
        (".shop.Item", #"{"kind": 7}"#), (".shop.Item", #"{"kind": "NOPE"}"#), (".shop.Item", #"{"tags": ["a", "b"]}"#), (".shop.Item", #"{"tags": "a"}"#),
        (".shop.Item", #"{"scores": [1, -2, 300]}"#), (".shop.Item", #"{"labels": {"x": 1}}"#), (".shop.Item", #"{"labels": [1]}"#),
        (".shop.Item", #"{"child": {"deep": {"name": "inner"}}}"#), (".shop.Item", #"{"child": {"level": "HIGH"}}"#), (".shop.Item", #"{"note": "n"}"#),
        (".shop.Item", #"{"maybe": 0}"#), (".shop.Item", #"{"when": "2026-01-02T03:04:05Z"}"#), (".shop.Item", #"{"when": "2026-01-02T03:04:05.250Z"}"#),
        (".shop.Item", #"{"when": "1969-12-31T23:59:59.5Z"}"#), (".shop.Item", #"{"when": "yesterday"}"#), (".shop.Item", #"{"custom": "c"}"#),
        (".shop.Item", #"{"customJson": "c"}"#), (".shop.Item", #"{"custom_json": "c"}"#), (".shop.Item", #"{"u64s": ["1", 2]}"#),
        (".shop.Item", #"{"children": [{"name": "a"}, {"name": "b"}]}"#), (".shop.Item", #"{"wrapped": 5}"#), (".shop.Item", #"{"weird": 1}"#),
        (".shop.Item", #"{"nope": 1}"#), (".shop.Item", #"{"itemId": null}"#), (".shop.Item", #""text""#), (".shop.Item", #"[1, 2]"#),
        (".shop.Item", #"{"itemId": 5}"#), (".shop.Item", #"{"count": "x"}"#), (".shop.Item", #"{"count": [1]}"#), (".shop.Item", #"{"flag": "yes"}"#),
        (".shop.Missing", #"{}"#), (".shop.Empty", #"{}"#), (".shop.Item", #"{"count": 1e19}"#),
        (".shop.Item", #"{"itemId": "a", "count": 3, "tags": ["x"], "child": {"name": "c", "level": "LOW"}, "labels": {"b": 2, "a": 1}}"#),
        (".shop.Flags", #"{"on": [true, false], "byId": {"5": true, "true": false}}"#),
        (".google.protobuf.Duration", #""1.5s""#), (".google.protobuf.Duration", #""-2s""#), (".google.protobuf.Duration", #""0.000000001s""#),
        (".google.protobuf.Duration", #""5""#), (".google.protobuf.Empty", #"{"a": 1}"#), (".google.protobuf.Struct", #"{"z": null, "a": [1, "s", true, {"k": 2.5}]}"#),
        (".google.protobuf.Struct", #"[1]"#), (".google.protobuf.Value", #"7"#), (".google.protobuf.ListValue", #"[{"a": "b"}, []]"#),
        (".google.protobuf.ListValue", #"{}"#), (".google.protobuf.StringValue", #""w""#), (".google.protobuf.BoolValue", #"true"#),
        (".google.protobuf.BytesValue", #""AAE=""#), (".google.protobuf.UInt64Value", #""42""#), (".google.protobuf.DoubleValue", #"0.25"#),
        (".google.protobuf.Timestamp", #""2026-06-01T12:00:00+02:00""#),
    ]

    /// Whether every object in the value has at most one key: then its bytes don't depend on a dictionary's order.
    static func ordered(_ value: JSONValue) -> Bool {
        switch value {
        case .object(let object): object.count <= 1 && object.values.allSatisfy(ordered)
        case .array(let items): items.allSatisfy(ordered)
        default: true
        }
    }

    func testMessagesWrittenAndReadBack() throws {
        let registry = Self.registry
        SharedAnswers.check(
            "api", "protobuf-encode",
            try Self.encodings.map { type, text in
                let json = try JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))
                do {
                    let data = try Protobuf.encode(json, as: type, registry: registry)
                    let back: Any
                    do { back = Self.plain(try Protobuf.decode(data, as: type, registry: registry)) } catch { back = ["error": error.localizedDescription] }
                    return SharedAnswers.Case(["type": type, "json": text], ["bytes": Self.ordered(json) ? Self.hex(data) as Any : NSNull(), "back": back])
                } catch {
                    return SharedAnswers.Case(["type": type, "json": text], ["error": error.localizedDescription])
                }
            })
    }

    static let decodings: [(String, String)] = [
        (".shop.Item", ""), (".shop.Item", "0a03616263"), (".shop.Item", "0a03616263a00601"), (".shop.Item", "f80601"), (".shop.Item", "8a010c0a017812011a"),
        (".shop.Item", "8a0103010203"), (".shop.Item", "88010188010288010380"), (".shop.Item", "780178ff01"), (".shop.Item", "78ffffffffffffffffff01"),
        (".shop.Item", "11000000000000f83f"), (".shop.Item", "11000000000000f07f"), (".shop.Item", "11000000000000f8ff"), (".shop.Item", "1d0000c03f"),
        (".shop.Item", "28ffffffffffffffffff01"), (".shop.Item", "30ffffffffffffffffff01"), (".shop.Item", "38ffffffff0f"), (".shop.Item", "45ffffffff"),
        (".shop.Item", "4dfeffffff"), (".shop.Item", "51feffffffffffffff"), (".shop.Item", "5805"), (".shop.Item", "6009"), (".shop.Item", "6802"),
        (".shop.Item", "720368690a"), (".shop.Item", "7802"), (".shop.Item", "7863"), (".shop.Item", "92010a0a01611201620a0162"), (".shop.Item", "92010612047803"),
        (".shop.Item", "9a01020801"), (".shop.Item", "ba01080800100118"), (".shop.Item", "ba0106089cb5d8c106"), (".shop.Item", "ba010c08cff4b6cd0610809bee02"),
        (".shop.Item", "ba01020802"), (".shop.Item", "ca0110010000000000000002000000000000"), (".shop.Item", "d201020801"), (".shop.Item", "da01020805"),
        (".shop.Item", "e00101"), (".shop.Item", "0a"), (".shop.Item", "0a05ab"), (".shop.Item", "0b"), (".shop.Item", "11ff"), (".shop.Item", "1dff"),
        (".shop.Item", "80"), (".shop.Item", "0f"), (".shop.Item", "9a0103080110"), (".shop.Flags", "0a0301000192010608051201019201060801120100"),
        (".shop.Flags", "12040805"), (".shop.Missing", "08"), (".google.protobuf.Duration", "0801100a"), (".google.protobuf.Duration", "08ffffffffffffffffff0110f4ffffff0f"),
        (".google.protobuf.Duration", ""), (".google.protobuf.Duration", "1080dac409"), (".google.protobuf.Timestamp", "08cff4b6cd06"),
        (".google.protobuf.Timestamp", "08cff4b6cd061080e497d012"), (".google.protobuf.Timestamp", ""), (".google.protobuf.Timestamp", "08ffffffffffffffffff01"),
        (".google.protobuf.Empty", "0801"), (".google.protobuf.Struct", "0a090a01611204100118"), (".google.protobuf.Value", "1a0278791a017a"),
        (".google.protobuf.Value", "11000000000000f03f"), (".google.protobuf.Value", "2a0a0a080a01781203200101"), (".google.protobuf.ListValue", "0a0220010a020800"),
        (".google.protobuf.Int64Value", ""), (".google.protobuf.Int64Value", "0807"), (".google.protobuf.BoolValue", ""), (".google.protobuf.StringValue", "0a0161"),
        (".google.protobuf.BytesValue", ""), (".google.protobuf.UInt32Value", "08ffffffff0f"), (".google.protobuf.FloatValue", "0d00004040"),
    ]

    func testBytesReadAsJSON() {
        let registry = Self.registry
        SharedAnswers.check(
            "api", "protobuf-decode",
            Self.decodings.map { type, text in
                do {
                    return SharedAnswers.Case(["type": type, "hex": text], Self.plain(try Protobuf.decode(Self.bytes(text), as: type, registry: registry)))
                } catch {
                    return SharedAnswers.Case(["type": type, "hex": text], ["error": error.localizedDescription])
                }
            })
    }

    /// A Timestamp's skeleton is now: said as "<now>" once it is one.
    static func withoutNow(_ value: JSONValue) -> JSONValue {
        switch value {
        case .object(let object): .object(object.mapValues(withoutNow))
        case .string(let text) where Protobuf.timestamp(text) != nil: .string("<now>")
        default: value
        }
    }

    func testSkeletonsAndSmallPieces() {
        let registry = Self.registry
        var cases: [SharedAnswers.Case] = [
            ".shop.Item", ".shop.Item.Child", ".shop.Empty", ".shop.Flags", ".shop.Missing", ".google.protobuf.Duration", ".google.protobuf.Struct",
            ".google.protobuf.BoolValue", ".google.protobuf.StringValue", ".google.protobuf.BytesValue", ".google.protobuf.Int64Value", ".Thing",
        ].map { SharedAnswers.Case(["skeleton": $0], Self.plain(Self.withoutNow(Protobuf.skeleton($0, registry: registry)))) }
        for value: Int64 in [0, -1, 1, -2, 2, Int64.max, Int64.min] {
            cases.append(SharedAnswers.Case(["zigzag": String(value)], String(Protobuf.zigzag(value))))
        }
        for value: UInt64 in [0, 1, 2, 3, UInt64.max, UInt64.max - 1] {
            cases.append(SharedAnswers.Case(["unzigzag": String(value)], String(Protobuf.unzigzag(value))))
        }
        for name in ["user_id", "a__b", "_x", "x_", "already", "UPPER_case", "é_ü", ""] {
            cases.append(SharedAnswers.Case(["camelCase": name], Protobuf.camelCase(name)))
        }
        SharedAnswers.check("api", "protobuf-pieces", cases)
    }
}
