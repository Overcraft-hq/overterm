import Foundation

/// Numbers and words out of a file's bytes, never past their end: what is
/// missing is nil. The text formats' reader too — a million lines of `vertex
/// 1.0 2.0 3.0` read as Strings took longer than drawing them.
package struct ByteReader {
    package let bytes: UnsafeRawBufferPointer
    package var offset: Int
    package let end: Int

    package init(_ bytes: UnsafeRawBufferPointer, from start: Int = 0, to end: Int? = nil) {
        self.bytes = bytes
        self.end = Swift.min(Swift.max(end ?? bytes.count, 0), bytes.count)
        offset = Swift.min(Swift.max(start, 0), self.end)
    }

    package var isAtEnd: Bool { offset >= end }
    package var remaining: Int { end - offset }

    package mutating func skip(_ count: Int) -> Bool {
        guard count >= 0, count <= remaining else { return false }
        offset += count
        return true
    }

    package mutating func integer<T: FixedWidthInteger>(_: T.Type = T.self, bigEndian: Bool = false) -> T? {
        let size = MemoryLayout<T>.size
        guard remaining >= size else { return nil }
        let value = bytes.loadUnaligned(fromByteOffset: offset, as: T.self)
        offset += size
        return bigEndian ? T(bigEndian: value) : T(littleEndian: value)
    }

    package mutating func float(bigEndian: Bool = false) -> Float? {
        integer(UInt32.self, bigEndian: bigEndian).map(Float.init(bitPattern:))
    }

    package mutating func double(bigEndian: Bool = false) -> Double? {
        integer(UInt64.self, bigEndian: bigEndian).map(Double.init(bitPattern:))
    }

    // MARK: Text

    static func isBlank(_ byte: UInt8) -> Bool { byte == 0x20 || byte == 0x09 || byte == 0x0D || byte == 0x0B || byte == 0x0C }

    /// Past the spaces of this line; the line's end stays.
    package mutating func skipBlanks() {
        while offset < end, Self.isBlank(bytes[offset]) { offset += 1 }
    }

    /// Past spaces and line ends.
    package mutating func skipWhitespace() {
        while offset < end, Self.isBlank(bytes[offset]) || bytes[offset] == 0x0A { offset += 1 }
    }

    package mutating func skipLine() {
        while offset < end, bytes[offset] != 0x0A { offset += 1 }
        if offset < end { offset += 1 }
    }

    /// The next word on this line; nil at its end.
    package mutating func word() -> UnsafeRawBufferPointer? {
        skipBlanks()
        let start = offset
        while offset < end, bytes[offset] != 0x0A, !Self.isBlank(bytes[offset]) { offset += 1 }
        return offset > start ? UnsafeRawBufferPointer(rebasing: bytes[start..<offset]) : nil
    }

    /// The rest of this line, trimmed, and past it.
    package mutating func restOfLine() -> String {
        skipBlanks()
        let start = offset
        while offset < end, bytes[offset] != 0x0A { offset += 1 }
        var stop = offset
        while stop > start, Self.isBlank(bytes[stop - 1]) { stop -= 1 }
        if offset < end { offset += 1 }
        return String(decoding: bytes[start..<Swift.min(stop, start + 4096)], as: UTF8.self)
    }

    /// The next word on this line as a number.
    package mutating func number() -> Double? {
        word().flatMap(Self.number)
    }

    package static func number(_ word: UnsafeRawBufferPointer) -> Double? {
        var index = 0
        var negative = false
        guard !word.isEmpty else { return nil }
        if word[0] == 0x2D || word[0] == 0x2B {
            negative = word[0] == 0x2D
            index = 1
        }
        var mantissa: UInt64 = 0
        var digits = 0
        var scale = 0
        var seen = false
        while index < word.count, case let digit = word[index] &- 0x30, digit < 10 {
            seen = true
            if digits < 18 { mantissa = mantissa * 10 + UInt64(digit); if mantissa > 0 { digits += 1 } } else { scale += 1 }
            index += 1
        }
        if index < word.count, word[index] == 0x2E {
            index += 1
            while index < word.count, case let digit = word[index] &- 0x30, digit < 10 {
                seen = true
                if digits < 18 {
                    mantissa = mantissa * 10 + UInt64(digit)
                    if mantissa > 0 { digits += 1 }
                    scale -= 1
                }
                index += 1
            }
        }
        guard seen else { return nil }
        if index < word.count, word[index] | 0x20 == 0x65 {
            index += 1
            var down = false
            if index < word.count, word[index] == 0x2D || word[index] == 0x2B {
                down = word[index] == 0x2D
                index += 1
            }
            var exponent = 0
            guard index < word.count else { return nil }
            while index < word.count, case let digit = word[index] &- 0x30, digit < 10 {
                if exponent < 10_000 { exponent = exponent * 10 + Int(digit) }
                index += 1
            }
            scale += down ? -exponent : exponent
        }
        guard index == word.count else { return nil }
        var value = Double(mantissa)
        if scale < 0, scale >= -22 { value /= powers[-scale] } else if scale > 0, scale <= 22 { value *= powers[scale] } else if scale != 0 { value *= pow(10, Double(scale)) }
        return negative ? -value : value
    }

    private static let powers: [Double] = (0...22).map { pow(10, Double($0)) }

    package static func integer(_ word: UnsafeRawBufferPointer) -> Int? {
        guard !word.isEmpty else { return nil }
        let negative = word[0] == 0x2D
        var index = negative || word[0] == 0x2B ? 1 : 0
        guard index < word.count, word.count - index <= 18 else { return nil }
        var value = 0
        while index < word.count {
            let digit = word[index] &- 0x30
            guard digit < 10 else { return nil }
            value = value * 10 + Int(digit)
            index += 1
        }
        return negative ? -value : value
    }
}

extension UnsafeRawBufferPointer {
    /// Whether it is exactly `text`, letters in either case.
    func says(_ text: StaticString) -> Bool {
        guard count == text.utf8CodeUnitCount else { return false }
        for index in 0..<count {
            let ours = text.utf8Start[index]
            let theirs = self[index]
            guard theirs == ours || (0x41...0x5A).contains(theirs) && theirs | 0x20 == ours else { return false }
        }
        return true
    }
}

extension Float {
    /// A coordinate the GPU can draw: a number, not past what single
    /// precision multiplies without overflowing.
    init?(coordinate value: Double) {
        guard value.isFinite, abs(value) < 1e15 else { return nil }
        self = Float(value)
    }
}
