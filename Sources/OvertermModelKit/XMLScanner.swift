import Foundation

/// XML's tags and their attributes, one at a time, straight off the bytes: a
/// 3MF's million triangles are a million elements. No document type at all —
/// 3MF forbids one, and it is where external files and entities that grow
/// without end come from — and no element deeper than the cap.
struct XMLScanner {
    enum Event { case open, close, end }

    private let bytes: UnsafeRawBufferPointer
    private var offset = 0
    private let maxDepth: Int
    private(set) var depth = 0
    /// The element's name without its prefix.
    private(set) var name = UnsafeRawBufferPointer(start: nil, count: 0)
    /// Its attributes' places: each name's and value's.
    private var attributes: [(name: Range<Int>, value: Range<Int>)] = []
    /// `<a/>`: its close comes next.
    private var selfClosing = false

    init(_ bytes: UnsafeRawBufferPointer, maxDepth: Int) throws {
        self.bytes = bytes
        self.maxDepth = maxDepth
        if bytes.count >= 2, bytes[0] == 0xFF && bytes[1] == 0xFE || bytes[0] == 0xFE && bytes[1] == 0xFF {
            throw ModelError("This 3MF file's model is UTF-16 text, which isn't read.")
        }
    }

    private static let damaged = ModelError("This 3MF file is damaged: its model isn't well-formed XML.")

    mutating func next() throws -> Event {
        if selfClosing {
            selfClosing = false
            depth -= 1
            return .close
        }
        while true {
            while offset < bytes.count, bytes[offset] != 0x3C { offset += 1 }
            guard offset + 1 < bytes.count else {
                guard depth == 0 else { throw Self.damaged }
                return .end
            }
            let mark = bytes[offset + 1]
            if mark == 0x3F {
                offset = try past("?>", from: offset + 2)
            } else if mark == 0x21 {
                if has("<!--", at: offset) {
                    offset = try past("-->", from: offset + 4)
                } else if has("<![CDATA[", at: offset) {
                    offset = try past("]]>", from: offset + 9)
                } else {
                    throw ModelError("This 3MF file declares a document type, which 3MF forbids. It wasn't read.")
                }
            } else if mark == 0x2F {
                offset += 2
                name = try readName()
                skipSpace()
                guard offset < bytes.count, bytes[offset] == 0x3E, depth > 0 else { throw Self.damaged }
                offset += 1
                depth -= 1
                return .close
            } else {
                offset += 1
                name = try readName()
                try readAttributes()
                depth += 1
                guard depth <= maxDepth else { throw ModelError("This 3MF file nests its elements too deep to read (more than \(maxDepth)).") }
                return .open
            }
        }
    }

    /// Past what `open` opened, everything in it unread.
    mutating func skipElement() throws {
        let outside = depth - 1
        while depth > outside { if try next() == .end { throw Self.damaged } }
    }

    // MARK: Attributes

    func has(_ attribute: StaticString) -> Bool { raw(attribute) != nil }

    func string(_ attribute: StaticString) -> String? {
        raw(attribute).map { Self.unescaped(String(decoding: $0, as: UTF8.self)) }
    }

    func integer(_ attribute: StaticString) -> Int? { raw(attribute).flatMap(ByteReader.integer) }

    func number(_ attribute: StaticString) -> Double? { raw(attribute).flatMap(ByteReader.number) }

    private func raw(_ attribute: StaticString) -> UnsafeRawBufferPointer? {
        for item in attributes where UnsafeRawBufferPointer(rebasing: bytes[item.name]).says(attribute) {
            return UnsafeRawBufferPointer(rebasing: bytes[item.value])
        }
        return nil
    }

    private static func unescaped(_ text: String) -> String {
        guard text.contains("&") else { return text }
        return text.replacingOccurrences(of: "&lt;", with: "<").replacingOccurrences(of: "&gt;", with: ">")
            .replacingOccurrences(of: "&quot;", with: "\"").replacingOccurrences(of: "&apos;", with: "'")
            .replacingOccurrences(of: "&amp;", with: "&")
    }

    // MARK: Bytes

    private func has(_ text: StaticString, at start: Int) -> Bool {
        guard start + text.utf8CodeUnitCount <= bytes.count else { return false }
        return (0..<text.utf8CodeUnitCount).allSatisfy { bytes[start + $0] == text.utf8Start[$0] }
    }

    private func past(_ text: StaticString, from start: Int) throws -> Int {
        var at = start
        while at < bytes.count {
            if has(text, at: at) { return at + text.utf8CodeUnitCount }
            at += 1
        }
        throw Self.damaged
    }

    private mutating func skipSpace() {
        while offset < bytes.count, ByteReader.isBlank(bytes[offset]) || bytes[offset] == 0x0A { offset += 1 }
    }

    private static func endsName(_ byte: UInt8) -> Bool {
        byte <= 0x20 || byte == 0x3D || byte == 0x3E || byte == 0x2F || byte == 0x22 || byte == 0x27 || byte == 0x3C
    }

    /// A name, past its prefix (`p:path`, `path`).
    private mutating func readName() throws -> UnsafeRawBufferPointer {
        let range = try nameRange()
        return UnsafeRawBufferPointer(rebasing: bytes[range])
    }

    private mutating func nameRange() throws -> Range<Int> {
        var start = offset
        while offset < bytes.count, !Self.endsName(bytes[offset]) {
            if bytes[offset] == 0x3A { start = offset + 1 }
            offset += 1
        }
        guard offset > start else { throw Self.damaged }
        return start..<offset
    }

    private mutating func readAttributes() throws {
        attributes.removeAll(keepingCapacity: true)
        while true {
            skipSpace()
            guard offset < bytes.count else { throw Self.damaged }
            if bytes[offset] == 0x3E {
                offset += 1
                return
            }
            if bytes[offset] == 0x2F {
                guard offset + 1 < bytes.count, bytes[offset + 1] == 0x3E else { throw Self.damaged }
                offset += 2
                selfClosing = true
                return
            }
            let name = try nameRange()
            skipSpace()
            guard offset < bytes.count, bytes[offset] == 0x3D else { throw Self.damaged }
            offset += 1
            skipSpace()
            guard offset < bytes.count, case let quote = bytes[offset], quote == 0x22 || quote == 0x27 else { throw Self.damaged }
            offset += 1
            let start = offset
            while offset < bytes.count, bytes[offset] != quote { offset += 1 }
            guard offset < bytes.count, attributes.count < 256 else { throw Self.damaged }
            attributes.append((name, start..<offset))
            offset += 1
        }
    }
}
