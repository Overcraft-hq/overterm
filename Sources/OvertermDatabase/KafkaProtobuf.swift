import Foundation

/// Protobuf, as Confluent's serializer writes it after the five-byte
/// header: the message indexes (which message of the schema's file), then
/// the message's wire bytes. The schema is the `.proto` text the registry
/// holds, read here for what decoding needs — messages, nested ones, enums,
/// fields, oneofs and maps; options, services and extensions skipped. When
/// it can't be read, the bytes are decoded by field numbers alone, and said
/// so. Pure.
package enum KafkaProtobuf {
    package struct FieldType: Sendable {
        /// A scalar's name (`int32`, `string`…) or a type's name as written.
        package let name: String
        /// The message the field is declared in: where its name resolves from.
        package let scope: String
    }

    package struct Field: Sendable {
        package let name: String
        package let number: Int
        package let type: FieldType
        package let repeated: Bool
        /// A map's key and value types: written as a repeated entry message.
        package let map: (key: FieldType, value: FieldType)?
    }

    package struct Message: Sendable {
        package let name: String
        package var fields: [Int: Field] = [:]
        /// Nested messages, in the order they are declared: the message
        /// indexes count them.
        package var nested: [String] = []
    }

    /// Every type the schema and its references declare, by full name
    /// (`.pkg.Outer.Inner`); the schema's own top-level messages in order.
    package struct Pool: Sendable {
        package var messages: [String: Message] = [:]
        package var enums: [String: [Int: String]] = [:]
        package var topLevel: [String] = []
    }

    // MARK: The schema

    /// The schema's `.proto` text; `references`, the files it imports
    /// (the registry's references), read first.
    package static func parse(_ text: String, references: [String] = []) throws -> Pool {
        var pool = Pool()
        for reference in references { _ = try read(reference, into: &pool) }
        pool.topLevel = try read(text, into: &pool)
        return pool
    }

    private static func read(_ text: String, into pool: inout Pool) throws -> [String] {
        guard text.utf8.count <= KafkaDecodeLimits.schemaText else { throw KafkaDecodeFailure("the schema is over 1 MB") }
        var parser = Parser(tokens: try tokens(text))
        return try parser.file(into: &pool)
    }

    private static func tokens(_ text: String) throws -> [String] {
        var out: [String] = []
        let chars = Array(text.unicodeScalars)
        var i = 0
        func isWord(_ c: Unicode.Scalar) -> Bool { CharacterSet.alphanumerics.contains(c) || c == "_" || c == "." }
        while i < chars.count {
            let c = chars[i]
            if CharacterSet.whitespacesAndNewlines.contains(c) {
                i += 1
            } else if c == "/", i + 1 < chars.count, chars[i + 1] == "/" {
                while i < chars.count, chars[i] != "\n" { i += 1 }
            } else if c == "/", i + 1 < chars.count, chars[i + 1] == "*" {
                i += 2
                while i + 1 < chars.count, !(chars[i] == "*" && chars[i + 1] == "/") { i += 1 }
                i += 2
            } else if c == "\"" || c == "'" {
                var j = i + 1
                var word = ""
                while j < chars.count, chars[j] != c {
                    if chars[j] == "\\", j + 1 < chars.count { j += 1 }
                    word.unicodeScalars.append(chars[j])
                    j += 1
                }
                out.append("\"" + word)
                i = j + 1
            } else if isWord(c) || c == "-" || c == "+" {
                var j = i + 1
                while j < chars.count, isWord(chars[j]) { j += 1 }
                out.append(String(String.UnicodeScalarView(chars[i..<j])))
                i = j
            } else {
                out.append(String(c))
                i += 1
            }
            if out.count > KafkaDecodeLimits.schemaParts * 8 { throw KafkaDecodeFailure("the .proto has too many parts") }
        }
        return out
    }

    private struct Parser {
        let tokens: [String]
        var at = 0
        var depth = 0
        var parts = 0

        init(tokens: [String]) { self.tokens = tokens }

        var peek: String? { at < tokens.count ? tokens[at] : nil }

        mutating func next() throws -> String {
            guard at < tokens.count else { throw KafkaDecodeFailure("the .proto ends early") }
            defer { at += 1 }
            return tokens[at]
        }

        mutating func expect(_ token: String) throws {
            let got = try next()
            guard got == token else { throw KafkaDecodeFailure("the .proto has “\(got)” where “\(token)” goes") }
        }

        /// Past the next `;` — or a `{…}` block, whichever ends it.
        mutating func skipStatement() throws {
            while let token = peek {
                at += 1
                if token == ";" { return }
                if token == "{" {
                    try skipBlock()
                    return
                }
            }
        }

        /// Past the `}` that closes a `{` just read.
        mutating func skipBlock() throws {
            var open = 1
            while open > 0 {
                let token = try next()
                if token == "{" { open += 1 }
                if token == "}" { open -= 1 }
            }
        }

        mutating func count() throws {
            parts += 1
            if parts > KafkaDecodeLimits.schemaParts { throw KafkaDecodeFailure("the .proto has too many parts") }
        }

        mutating func file(into pool: inout Pool) throws -> [String] {
            var package = ""
            var top: [String] = []
            while let token = peek {
                switch token {
                case "package":
                    at += 1
                    package = "." + (try next())
                    try expect(";")
                case "message":
                    at += 1
                    let name = try next()
                    let full = "\(package).\(name)"
                    try message(full, into: &pool)
                    top.append(full)
                case "enum":
                    at += 1
                    let name = try next()
                    try enumeration("\(package).\(name)", into: &pool)
                case ";": at += 1
                default: try skipStatement()  // syntax, edition, import, option, service, extend
                }
            }
            return top
        }

        mutating func enumeration(_ full: String, into pool: inout Pool) throws {
            try expect("{")
            var values: [Int: String] = [:]
            while let token = peek, token != "}" {
                if token == "option" || token == "reserved" || token == ";" {
                    try skipStatement()
                    continue
                }
                let name = try next()
                try expect("=")
                let number = try next()
                guard let value = Int(number) else { throw KafkaDecodeFailure("enum value \(name) isn't a number") }
                if values[value] == nil { values[value] = name }
                try count()
                try skipStatement()  // its options, then ;
            }
            try expect("}")
            pool.enums[full] = values
        }

        mutating func message(_ full: String, into pool: inout Pool) throws {
            depth += 1
            defer { depth -= 1 }
            guard depth < KafkaDecodeLimits.depth else { throw KafkaDecodeFailure("the .proto nests too deep") }
            try expect("{")
            var made = Message(name: full)
            try body(of: &made, until: "}", into: &pool)
            try expect("}")
            pool.messages[full] = made
        }

        /// A message's body, or a oneof's (whose fields are the message's).
        mutating func body(of made: inout Message, until end: String, into pool: inout Pool) throws {
            while let token = peek, token != end {
                switch token {
                case "message":
                    at += 1
                    let name = try next()
                    let nested = "\(made.name).\(name)"
                    try message(nested, into: &pool)
                    made.nested.append(nested)
                case "enum":
                    at += 1
                    let name = try next()
                    try enumeration("\(made.name).\(name)", into: &pool)
                case "oneof":
                    at += 1
                    _ = try next()
                    try expect("{")
                    try body(of: &made, until: "}", into: &pool)
                    try expect("}")
                case "option", "reserved", "extensions", "extend", ";": try skipStatement()
                case "map":
                    at += 1
                    try expect("<")
                    let key = try next()
                    try expect(",")
                    let value = try next()
                    try expect(">")
                    try field(
                        into: &made, type: "map", repeated: true,
                        map: (FieldType(name: key, scope: made.name), FieldType(name: value, scope: made.name)))
                default:
                    var repeated = false
                    var type = try next()
                    if ["optional", "required", "repeated"].contains(type) {
                        repeated = type == "repeated"
                        type = try next()
                    }
                    if type == "group" {
                        // proto2's groups: skipped, their fields shown by number.
                        try skipStatement()
                        continue
                    }
                    try field(into: &made, type: type, repeated: repeated, map: nil)
                }
            }
        }

        mutating func field(into made: inout Message, type: String, repeated: Bool, map: (key: FieldType, value: FieldType)?) throws {
            let name = try next()
            try expect("=")
            let number = try next()
            guard let value = Int(number), value > 0 else { throw KafkaDecodeFailure("field \(name)'s number isn't one") }
            try count()
            made.fields[value] = Field(name: name, number: value, type: FieldType(name: type, scope: made.name), repeated: repeated, map: map)
            if peek == "[" {
                while let token = peek, token != "]" { at += 1 }
                try expect("]")
            }
            try expect(";")
        }
    }

    // MARK: The message indexes

    /// Confluent's message indexes after the schema id: a zigzag count, then
    /// that many zigzag indexes — a lone 0 is the first message. Returns
    /// the message's full name and where its bytes start.
    package static func messageName(_ bytes: ArraySlice<UInt8>, in pool: Pool) throws -> (name: String, start: Int) {
        var reader = Wire(bytes)
        let count = zigzag(try reader.varint())
        guard count >= 0, count <= 64 else { throw KafkaDecodeFailure("the message indexes claim \(count)") }
        var path: [Int64] = []
        for _ in 0..<count { path.append(zigzag(try reader.varint())) }
        if path.isEmpty { path = [0] }
        var candidates = pool.topLevel
        var name = ""
        for index in path {
            guard index >= 0, index < candidates.count else { throw KafkaDecodeFailure("the schema has no message at index \(index)") }
            name = candidates[Int(index)]
            candidates = pool.messages[name]?.nested ?? []
        }
        return (name, reader.at)
    }

    /// Only the message indexes' length: for bytes decoded without a schema.
    package static func skipIndexes(_ bytes: ArraySlice<UInt8>) throws -> Int {
        var reader = Wire(bytes)
        let count = zigzag(try reader.varint())
        guard count >= 0, count <= 64 else { throw KafkaDecodeFailure("the message indexes claim \(count)") }
        for _ in 0..<count { _ = try reader.varint() }
        return reader.at
    }

    static func zigzag(_ raw: UInt64) -> Int64 { Int64(bitPattern: (raw >> 1) ^ (0 &- (raw & 1))) }

    // MARK: The bytes

    private struct Wire {
        let bytes: ArraySlice<UInt8>
        var at: Int

        init(_ bytes: ArraySlice<UInt8>) {
            self.bytes = bytes
            at = bytes.startIndex
        }

        var done: Bool { at >= bytes.endIndex }

        mutating func varint() throws -> UInt64 {
            var value: UInt64 = 0
            var shift: UInt64 = 0
            while true {
                guard at < bytes.endIndex else { throw KafkaDecodeFailure("the message ends early") }
                let b = bytes[at]
                at += 1
                guard shift < 64 else { throw KafkaDecodeFailure("a varint is longer than 10 bytes") }
                value |= UInt64(b & 0x7F) << shift
                if b & 0x80 == 0 { return value }
                shift += 7
            }
        }

        mutating func take(_ count: Int) throws -> ArraySlice<UInt8> {
            guard count >= 0, count <= bytes.endIndex - at else { throw KafkaDecodeFailure("the message ends early") }
            defer { at += count }
            return bytes[at..<(at + count)]
        }

        mutating func fixed(_ size: Int) throws -> UInt64 {
            try take(size).reversed().reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
        }
    }

    /// One field as read off the wire: its number and its raw value.
    private enum Raw {
        case varint(UInt64)
        case fixed64(UInt64)
        case fixed32(UInt64)
        case bytes(ArraySlice<UInt8>)
    }

    private struct Decoder {
        let pool: Pool?
        var items = 0

        mutating func count() throws {
            items += 1
            if items > KafkaDecodeLimits.items { throw KafkaDecodeFailure("the message has over \(KafkaDecodeLimits.items) fields") }
        }

        /// The fields in wire order, groups skipped.
        mutating func fields(_ bytes: ArraySlice<UInt8>) throws -> [(Int, Raw)] {
            var wire = Wire(bytes)
            var out: [(Int, Raw)] = []
            while !wire.done {
                try count()
                let tag = try wire.varint()
                let number = Int(tag >> 3)
                guard number > 0, number < 1 << 29 else { throw KafkaDecodeFailure("a field number is \(number)") }
                switch tag & 7 {
                case 0: out.append((number, .varint(try wire.varint())))
                case 1: out.append((number, .fixed64(try wire.fixed(8))))
                case 2: out.append((number, .bytes(try wire.take(Int(clamping: try wire.varint())))))
                case 5: out.append((number, .fixed32(try wire.fixed(4))))
                case 3: try skipGroup(&wire, number: number)
                default: throw KafkaDecodeFailure("wire type \(tag & 7) isn't protobuf's")
                }
            }
            return out
        }

        mutating func skipGroup(_ wire: inout Wire, number: Int) throws {
            var open = [number]
            while let top = open.last {
                try count()
                let tag = try wire.varint()
                let n = Int(tag >> 3)
                switch tag & 7 {
                case 0: _ = try wire.varint()
                case 1: _ = try wire.take(8)
                case 2: _ = try wire.take(Int(clamping: try wire.varint()))
                case 5: _ = try wire.take(4)
                case 3:
                    guard open.count < KafkaDecodeLimits.depth else { throw KafkaDecodeFailure("groups nest too deep") }
                    open.append(n)
                case 4:
                    guard n == top else { throw KafkaDecodeFailure("a group ends that didn't start") }
                    open.removeLast()
                default: throw KafkaDecodeFailure("wire type \(tag & 7) isn't protobuf's")
                }
            }
        }

        /// A message against its descriptor.
        mutating func message(_ bytes: ArraySlice<UInt8>, _ name: String, depth: Int) throws -> KafkaJSON {
            guard depth < KafkaDecodeLimits.depth else { throw KafkaDecodeFailure("the message nests too deep") }
            guard let pool, let descriptor = pool.messages[name] else { return try unknown(bytes, depth: depth) }
            var order: [String] = []
            var values: [String: KafkaJSON] = [:]
            var lists: [String: [KafkaJSON]] = [:]
            var maps: [String: [(String, KafkaJSON)]] = [:]
            for (number, raw) in try fields(bytes) {
                guard let field = descriptor.fields[number] else {
                    let key = String(number)
                    if values[key] == nil, lists[key] == nil { order.append(key) }
                    lists[key, default: []].append(try guess(raw, depth: depth + 1))
                    continue
                }
                if values[field.name] == nil, lists[field.name] == nil, maps[field.name] == nil { order.append(field.name) }
                if let map = field.map {
                    guard case .bytes(let entry) = raw else { throw KafkaDecodeFailure("map \(field.name) isn't length-delimited") }
                    var key = KafkaJSON.string("")
                    var value: KafkaJSON = .null
                    for (n, part) in try fields(entry) {
                        if n == 1 { key = try scalar(part, map.key, depth: depth + 1) }
                        if n == 2 { value = try scalar(part, map.value, depth: depth + 1) }
                    }
                    let text: String
                    switch key {
                    case .string(let s), .number(let s): text = s
                    case .bool(let b): text = b ? "true" : "false"
                    default: text = key.text
                    }
                    maps[field.name, default: []].append((text, value))
                } else if field.repeated {
                    if case .bytes(let packed) = raw, Self.isPackable(field.type.name) {
                        var wire = Wire(packed)
                        while !wire.done {
                            try count()
                            let element: Raw
                            switch Self.wireSize(field.type.name) {
                            case 8: element = .fixed64(try wire.fixed(8))
                            case 4: element = .fixed32(try wire.fixed(4))
                            default: element = .varint(try wire.varint())
                            }
                            lists[field.name, default: []].append(try scalar(element, field.type, depth: depth + 1))
                        }
                    } else {
                        lists[field.name, default: []].append(try scalar(raw, field.type, depth: depth + 1))
                    }
                } else {
                    values[field.name] = try scalar(raw, field.type, depth: depth + 1)
                }
            }
            return .object(
                order.map { key in
                    if let map = maps[key] { return (key, .object(map)) }
                    if let list = lists[key] { return (key, Int(key) != nil && list.count == 1 ? list[0] : .array(list)) }
                    return (key, values[key] ?? .null)
                })
        }

        static func isPackable(_ type: String) -> Bool {
            ["int32", "int64", "uint32", "uint64", "sint32", "sint64", "bool", "fixed32", "sfixed32", "float", "fixed64", "sfixed64", "double"]
                .contains(type)
        }

        static func wireSize(_ type: String) -> Int {
            switch type {
            case "fixed64", "sfixed64", "double": 8
            case "fixed32", "sfixed32", "float": 4
            default: 0
            }
        }

        /// A type's name resolved as protoc does: from the innermost scope out.
        func resolve(_ type: FieldType) -> (message: String?, enumeration: [Int: String]?) {
            guard let pool else { return (nil, nil) }
            if type.name.hasPrefix(".") { return (pool.messages[type.name] != nil ? type.name : nil, pool.enums[type.name]) }
            var scope = type.scope
            while true {
                let candidate = "\(scope).\(type.name)"
                if pool.messages[candidate] != nil { return (candidate, nil) }
                if let values = pool.enums[candidate] { return (nil, values) }
                guard let dot = scope.lastIndex(of: ".") else { break }
                scope = String(scope[..<dot])
            }
            return (nil, nil)
        }

        mutating func scalar(_ raw: Raw, _ type: FieldType, depth: Int) throws -> KafkaJSON {
            switch (type.name, raw) {
            case ("int32", .varint(let v)): return .number(String(Int32(truncatingIfNeeded: Int64(bitPattern: v))))
            case ("int64", .varint(let v)): return .number(String(Int64(bitPattern: v)))
            case ("uint32", .varint(let v)): return .number(String(UInt32(truncatingIfNeeded: v)))
            case ("uint64", .varint(let v)): return .number(String(v))
            case ("sint32", .varint(let v)), ("sint64", .varint(let v)): return .number(String(KafkaProtobuf.zigzag(v)))
            case ("bool", .varint(let v)): return .bool(v != 0)
            case ("fixed32", .fixed32(let v)): return .number(String(v))
            case ("sfixed32", .fixed32(let v)): return .number(String(Int32(bitPattern: UInt32(v))))
            case ("float", .fixed32(let v)): return KafkaJSON.float(Double(Float(bitPattern: UInt32(v))))
            case ("fixed64", .fixed64(let v)): return .number(String(v))
            case ("sfixed64", .fixed64(let v)): return .number(String(Int64(bitPattern: v)))
            case ("double", .fixed64(let v)): return KafkaJSON.float(Double(bitPattern: v))
            case ("string", .bytes(let b)):
                guard let text = String(bytes: b, encoding: .utf8) else { return KafkaJSON.bytes(b) }
                return .string(text)
            case ("bytes", .bytes(let b)): return KafkaJSON.bytes(b)
            default:
                let resolved = resolve(type)
                if let message = resolved.message, case .bytes(let b) = raw { return try self.message(b, message, depth: depth) }
                if let values = resolved.enumeration, case .varint(let v) = raw {
                    let number = Int(Int32(truncatingIfNeeded: Int64(bitPattern: v)))
                    return values[number].map { .string($0) } ?? .number(String(number))
                }
                // A type from an import the registry didn't give, or a wire
                // type the field's isn't: shown as it is.
                return try guess(raw, depth: depth)
            }
        }

        /// A field with no descriptor: a number as it is, length-delimited
        /// bytes as a message when they read as one, else text, else base64.
        mutating func guess(_ raw: Raw, depth: Int) throws -> KafkaJSON {
            switch raw {
            case .varint(let v), .fixed64(let v), .fixed32(let v): return .number(String(v))
            case .bytes(let b):
                if !b.isEmpty, depth + 1 < KafkaDecodeLimits.depth {
                    var trial = Decoder(pool: nil, items: items)
                    if let nested = try? trial.unknown(b, depth: depth + 1), case .object(let pairs) = nested, !pairs.isEmpty,
                        String(bytes: b, encoding: .utf8).map({ $0.unicodeScalars.contains { $0.value < 0x20 && $0 != "\n" && $0 != "\t" } }) != false
                    {
                        items = trial.items
                        return nested
                    }
                }
                if let text = String(bytes: b, encoding: .utf8) { return .string(text) }
                return KafkaJSON.bytes(b)
            }
        }

        /// A message with no descriptor: by field number.
        mutating func unknown(_ bytes: ArraySlice<UInt8>, depth: Int) throws -> KafkaJSON {
            guard depth < KafkaDecodeLimits.depth else { throw KafkaDecodeFailure("the message nests too deep") }
            var order: [String] = []
            var lists: [String: [KafkaJSON]] = [:]
            for (number, raw) in try fields(bytes) {
                let key = String(number)
                if lists[key] == nil { order.append(key) }
                lists[key, default: []].append(try guess(raw, depth: depth + 1))
            }
            return .object(order.map { key in (key, lists[key]!.count == 1 ? lists[key]![0] : .array(lists[key]!)) })
        }
    }

    /// The message `name` of the pool, from its wire bytes.
    package static func decode(_ bytes: ArraySlice<UInt8>, message name: String, pool: Pool) throws -> KafkaJSON {
        var decoder = Decoder(pool: pool)
        return try decoder.message(bytes, name, depth: 0)
    }

    /// Wire bytes with no schema: fields by their numbers.
    package static func decodeByNumbers(_ bytes: ArraySlice<UInt8>) throws -> KafkaJSON {
        var decoder = Decoder(pool: nil)
        return try decoder.unknown(bytes, depth: 0)
    }
}
