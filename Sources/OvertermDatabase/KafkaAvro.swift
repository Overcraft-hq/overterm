import Foundation

/// A decoded value as JSON, its keys in the schema's order. Rendered
/// compactly by `text`. Pure.
package indirect enum KafkaJSON: Sendable {
    case null
    case bool(Bool)
    /// As it is written: an integer's digits, a float's shortest form.
    case number(String)
    case string(String)
    case array([KafkaJSON])
    case object([(String, KafkaJSON)])

    package var text: String {
        var out = ""
        write(into: &out)
        return out
    }

    private func write(into out: inout String) {
        switch self {
        case .null: out += "null"
        case .bool(let value): out += value ? "true" : "false"
        case .number(let value): out += value
        case .string(let value): Self.quote(value, into: &out)
        case .array(let items):
            out += "["
            for (i, item) in items.enumerated() {
                if i > 0 { out += "," }
                item.write(into: &out)
            }
            out += "]"
        case .object(let pairs):
            out += "{"
            for (i, pair) in pairs.enumerated() {
                if i > 0 { out += "," }
                Self.quote(pair.0, into: &out)
                out += ":"
                pair.1.write(into: &out)
            }
            out += "}"
        }
    }

    private static func quote(_ text: String, into out: inout String) {
        out += "\""
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "\t": out += "\\t"
            default:
                if scalar.value < 0x20 {
                    out += String(format: "\\u%04x", scalar.value)
                } else {
                    out.unicodeScalars.append(scalar)
                }
            }
        }
        out += "\""
    }

    /// A float as JSON has it: NaN and the infinities as strings.
    static func float(_ value: Double) -> KafkaJSON {
        guard value.isFinite else { return .string(value.isNaN ? "NaN" : value > 0 ? "Infinity" : "-Infinity") }
        if value == value.rounded(), abs(value) < 1e15 { return .number(String(Int64(value))) }
        return .number("\(value)")
    }

    static func bytes(_ bytes: ArraySlice<UInt8>) -> KafkaJSON { .string(Data(bytes).base64EncodedString()) }
}

/// What a decoder over untrusted bytes stops at, said.
package struct KafkaDecodeFailure: Error, Equatable, Sendable {
    package let message: String
    package init(_ message: String) { self.message = message }
}

/// The limits every decoder of a message's bytes keeps: data is untrusted,
/// so nesting, item counts and the schema's own size are bounded.
package enum KafkaDecodeLimits {
    /// Nested records, arrays, maps, messages.
    package static let depth = 64
    /// Items across a whole value (array elements, map entries, fields).
    package static let items = 100_000
    /// A schema's text.
    package static let schemaText = 1 << 20
    /// Named types, fields, symbols across a schema.
    package static let schemaParts = 20_000
}

/// Avro, as Confluent's serializer writes it after the five-byte header:
/// the schema the registry holds (its JSON), and the binary encoding read
/// against it — no reader schema, no resolution. Pure.
package enum KafkaAvro {
    package indirect enum Schema: Sendable {
        case null, boolean, int, long, float, double, bytes, string
        case record(name: String, fields: [Field])
        case enumeration(name: String, symbols: [String])
        case array(Schema)
        case map(Schema)
        case union([Schema])
        case fixed(name: String, size: Int)
        /// A named type, by its full name: records may hold themselves.
        case named(String)
        /// A logical type over its base: date, timestamp-millis, decimal…
        case logical(String, Schema, scale: Int)
    }

    package struct Field: Sendable {
        package let name: String
        package let type: Schema
    }

    /// A schema and the named types it (and what it references) defines.
    package struct Parsed: Sendable {
        package let root: Schema
        package let named: [String: Schema]
    }

    // MARK: The schema

    /// The schema's JSON; `references`, the texts of schemas it names
    /// types from (the registry's references), parsed first.
    package static func parse(_ text: String, references: [String] = []) throws -> Parsed {
        var parser = Parser()
        for reference in references { _ = try parser.parse(text: reference) }
        let root = try parser.parse(text: text)
        return Parsed(root: root, named: parser.named)
    }

    private struct Parser {
        var named: [String: Schema] = [:]
        var parts = 0

        mutating func parse(text: String) throws -> Schema {
            guard text.utf8.count <= KafkaDecodeLimits.schemaText else { throw KafkaDecodeFailure("the schema is over 1 MB") }
            guard let json = try? JSONSerialization.jsonObject(with: Data(text.utf8), options: [.fragmentsAllowed]) else {
                throw KafkaDecodeFailure("the Avro schema isn't JSON")
            }
            return try schema(json, namespace: "", depth: 0)
        }

        private func fullName(_ name: String, _ namespace: String) -> String {
            name.contains(".") || namespace.isEmpty ? name : "\(namespace).\(name)"
        }

        private mutating func count() throws {
            parts += 1
            if parts > KafkaDecodeLimits.schemaParts { throw KafkaDecodeFailure("the Avro schema has too many parts") }
        }

        mutating func schema(_ json: Any, namespace: String, depth: Int) throws -> Schema {
            guard depth < KafkaDecodeLimits.depth else { throw KafkaDecodeFailure("the Avro schema nests too deep") }
            try count()
            if let name = json as? String { return try reference(name, namespace: namespace) }
            if let union = json as? [Any] { return .union(try union.map { try schema($0, namespace: namespace, depth: depth + 1) }) }
            guard let object = json as? [String: Any] else { throw KafkaDecodeFailure("an Avro type is neither a name, a list nor an object") }
            let type = object["type"]
            // {"type": {"type": "string"}} and {"type": ["null", …]}: the inner one.
            if !(type is String) {
                guard let type else { throw KafkaDecodeFailure("an Avro type has no \"type\"") }
                return try schema(type, namespace: namespace, depth: depth + 1)
            }
            let kind = type as? String ?? ""
            let base: Schema
            switch kind {
            case "record", "error":
                guard let name = object["name"] as? String else { throw KafkaDecodeFailure("a record has no name") }
                let own = (object["namespace"] as? String) ?? namespace
                let full = fullName(name, own)
                let inner = full.contains(".") ? String(full[..<full.lastIndex(of: ".")!]) : ""
                // Its name first: a field may be the record itself.
                named[full] = .record(name: full, fields: [])
                guard let fields = object["fields"] as? [[String: Any]] else { throw KafkaDecodeFailure("record \(name) has no fields") }
                var out: [Field] = []
                for field in fields {
                    guard let fieldName = field["name"] as? String, let fieldType = field["type"] else {
                        throw KafkaDecodeFailure("a field of \(name) has no name or type")
                    }
                    try count()
                    out.append(Field(name: fieldName, type: try schema(fieldType, namespace: inner, depth: depth + 1)))
                }
                let record = Schema.record(name: full, fields: out)
                named[full] = record
                return record
            case "enum":
                guard let name = object["name"] as? String, let symbols = object["symbols"] as? [String] else {
                    throw KafkaDecodeFailure("an enum has no name or symbols")
                }
                parts += symbols.count
                let full = fullName(name, (object["namespace"] as? String) ?? namespace)
                let made = Schema.enumeration(name: full, symbols: symbols)
                named[full] = made
                return made
            case "array":
                guard let items = object["items"] else { throw KafkaDecodeFailure("an array has no items") }
                base = .array(try schema(items, namespace: namespace, depth: depth + 1))
            case "map":
                guard let values = object["values"] else { throw KafkaDecodeFailure("a map has no values") }
                base = .map(try schema(values, namespace: namespace, depth: depth + 1))
            case "fixed":
                guard let name = object["name"] as? String, let size = object["size"] as? Int, size >= 0, size <= 1 << 20 else {
                    throw KafkaDecodeFailure("a fixed has no name or size")
                }
                let full = fullName(name, (object["namespace"] as? String) ?? namespace)
                base = .fixed(name: full, size: size)
                named[full] = base
            default:
                base = try reference(kind, namespace: namespace)
            }
            if let logical = object["logicalType"] as? String {
                return .logical(logical, base, scale: object["scale"] as? Int ?? 0)
            }
            return base
        }

        private func reference(_ name: String, namespace: String) throws -> Schema {
            switch name {
            case "null": return .null
            case "boolean": return .boolean
            case "int": return .int
            case "long": return .long
            case "float": return .float
            case "double": return .double
            case "bytes": return .bytes
            case "string": return .string
            default:
                let full = fullName(name, namespace)
                if named[full] != nil { return .named(full) }
                if named[name] != nil { return .named(name) }
                throw KafkaDecodeFailure("the Avro schema names \(name), which it doesn't define")
            }
        }
    }

    // MARK: The bytes

    /// The binary encoding of one datum of `schema`, as JSON. Every byte
    /// must be read: what is left over says the schema isn't the writer's.
    package static func decode(_ bytes: ArraySlice<UInt8>, _ schema: Parsed) throws -> KafkaJSON {
        var reader = Reader(bytes: bytes, named: schema.named)
        let value = try reader.value(schema.root, depth: 0)
        guard reader.at == bytes.endIndex else {
            throw KafkaDecodeFailure("\(bytes.endIndex - reader.at) bytes are left after the value — it wasn't written with this schema")
        }
        return value
    }

    private struct Reader {
        let bytes: ArraySlice<UInt8>
        let named: [String: Schema]
        var at: Int
        var items = 0

        init(bytes: ArraySlice<UInt8>, named: [String: Schema]) {
            self.bytes = bytes
            self.named = named
            at = bytes.startIndex
        }

        mutating func byte() throws -> UInt8 {
            guard at < bytes.endIndex else { throw KafkaDecodeFailure("the value ends early") }
            defer { at += 1 }
            return bytes[at]
        }

        mutating func take(_ count: Int) throws -> ArraySlice<UInt8> {
            guard count >= 0, count <= bytes.endIndex - at else { throw KafkaDecodeFailure("the value ends early") }
            defer { at += count }
            return bytes[at..<(at + count)]
        }

        mutating func long() throws -> Int64 {
            var raw: UInt64 = 0
            var shift: UInt64 = 0
            while true {
                let b = try byte()
                guard shift < 64 else { throw KafkaDecodeFailure("a number is longer than 10 bytes") }
                raw |= UInt64(b & 0x7F) << shift
                if b & 0x80 == 0 { break }
                shift += 7
            }
            return Int64(bitPattern: (raw >> 1) ^ (0 &- (raw & 1)))
        }

        mutating func count() throws {
            items += 1
            if items > KafkaDecodeLimits.items { throw KafkaDecodeFailure("the value has over \(KafkaDecodeLimits.items) items") }
        }

        mutating func value(_ schema: Schema, depth: Int) throws -> KafkaJSON {
            guard depth < KafkaDecodeLimits.depth else { throw KafkaDecodeFailure("the value nests too deep") }
            switch schema {
            case .null: return .null
            case .boolean:
                let b = try byte()
                guard b <= 1 else { throw KafkaDecodeFailure("a boolean is \(b)") }
                return .bool(b == 1)
            case .int:
                let n = try long()
                guard n >= Int64(Int32.min), n <= Int64(Int32.max) else { throw KafkaDecodeFailure("an int is out of range") }
                return .number(String(n))
            case .long: return .number(String(try long()))
            case .float:
                let raw = try take(4)
                let bits = raw.reversed().reduce(UInt32(0)) { $0 << 8 | UInt32($1) }
                return KafkaJSON.float(Double(Float(bitPattern: bits)))
            case .double:
                let raw = try take(8)
                let bits = raw.reversed().reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
                return KafkaJSON.float(Double(bitPattern: bits))
            case .bytes: return KafkaJSON.bytes(try take(Int(clamping: try long())))
            case .string:
                let raw = try take(Int(clamping: try long()))
                guard let text = String(bytes: raw, encoding: .utf8) else { throw KafkaDecodeFailure("a string isn't UTF-8") }
                return .string(text)
            case .record(_, let fields):
                var out: [(String, KafkaJSON)] = []
                for field in fields {
                    try count()
                    out.append((field.name, try value(field.type, depth: depth + 1)))
                }
                return .object(out)
            case .enumeration(let name, let symbols):
                let index = try long()
                guard index >= 0, index < symbols.count else { throw KafkaDecodeFailure("enum \(name) has no symbol \(index)") }
                return .string(symbols[Int(index)])
            case .array(let items):
                var out: [KafkaJSON] = []
                try blocks { reader in out.append(try reader.value(items, depth: depth + 1)) }
                return .array(out)
            case .map(let values):
                var out: [(String, KafkaJSON)] = []
                try blocks { reader in
                    let raw = try reader.take(Int(clamping: try reader.long()))
                    guard let key = String(bytes: raw, encoding: .utf8) else { throw KafkaDecodeFailure("a map key isn't UTF-8") }
                    out.append((key, try reader.value(values, depth: depth + 1)))
                }
                return .object(out)
            case .union(let branches):
                let index = try long()
                guard index >= 0, index < branches.count else { throw KafkaDecodeFailure("a union has no branch \(index)") }
                return try value(branches[Int(index)], depth: depth + 1)
            case .fixed(_, let size): return KafkaJSON.bytes(try take(size))
            case .named(let name):
                guard let resolved = named[name] else { throw KafkaDecodeFailure("the schema names \(name), which it doesn't define") }
                return try value(resolved, depth: depth + 1)
            case .logical(let logical, let base, let scale):
                return try self.logical(logical, base, scale: scale, depth: depth)
            }
        }

        /// Arrays and maps: blocks of a count (negative: its size follows),
        /// until a count of 0.
        mutating func blocks(_ item: (inout Reader) throws -> Void) throws {
            while true {
                var n = try long()
                if n == 0 { return }
                if n < 0 {
                    n = n == .min ? .max : -n
                    _ = try long()
                }
                guard n <= Int64(KafkaDecodeLimits.items) else { throw KafkaDecodeFailure("a block claims \(n) items") }
                for _ in 0..<n {
                    try count()
                    try item(&self)
                }
            }
        }

        mutating func logical(_ logical: String, _ base: Schema, scale: Int, depth: Int) throws -> KafkaJSON {
            let plain = try value(base, depth: depth + 1)
            switch (logical, plain) {
            case ("date", .number(let days)):
                guard let days = Int64(days) else { return plain }
                return .string(Self.format(Double(days) * 86_400, "yyyy-MM-dd"))
            case ("timestamp-millis", .number(let ms)), ("local-timestamp-millis", .number(let ms)):
                guard let ms = Int64(ms) else { return plain }
                return .string(Self.format(Double(ms) / 1000, "yyyy-MM-dd'T'HH:mm:ss.SSS'Z'"))
            case ("timestamp-micros", .number(let us)), ("local-timestamp-micros", .number(let us)):
                guard let us = Int64(us) else { return plain }
                return .string(Self.format(Double(us) / 1_000_000, "yyyy-MM-dd'T'HH:mm:ss.SSSSSS'Z'"))
            case ("decimal", .string(let encoded)):
                guard let raw = Data(base64Encoded: encoded), raw.count <= 64 else { return plain }
                return .number(KafkaAvro.decimal(Array(raw), scale: scale))
            default:
                return plain
            }
        }

        static func format(_ seconds: Double, _ pattern: String) -> String {
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.timeZone = TimeZone(identifier: "UTC")
            formatter.dateFormat = pattern
            return formatter.string(from: Date(timeIntervalSince1970: seconds))
        }

    }

    /// A decimal's two's-complement big-endian unscaled value, with its scale.
    package static func decimal(_ raw: [UInt8], scale: Int) -> String {
        guard !raw.isEmpty else { return "0" }
        let negative = raw[0] & 0x80 != 0
        var magnitude = raw
        if negative {
            // Two's complement: invert and add one.
            magnitude = magnitude.map { ~$0 }
            var i = magnitude.count - 1
            while i >= 0 {
                let (sum, carry) = magnitude[i].addingReportingOverflow(1)
                magnitude[i] = sum
                if !carry { break }
                i -= 1
            }
        }
        // Base-256 digits divided by ten, one decimal digit at a time.
        var digits: [UInt8] = []
        var number = magnitude
        while number.contains(where: { $0 != 0 }) {
            var remainder = 0
            for i in number.indices {
                let current = remainder << 8 | Int(number[i])
                number[i] = UInt8(current / 10)
                remainder = current % 10
            }
            digits.append(UInt8(remainder))
        }
        var text = digits.isEmpty ? "0" : String(digits.reversed().map { Character(String($0)) })
        let scale = max(0, min(scale, 1000))
        if scale > 0 {
            if text.count <= scale { text = String(repeating: "0", count: scale - text.count + 1) + text }
            text.insert(".", at: text.index(text.endIndex, offsetBy: -scale))
        }
        return negative ? "-" + text : text
    }
}
