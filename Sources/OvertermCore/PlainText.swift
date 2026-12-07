import Foundation

/// Foundation's string answers the census asks thousands of times a tick,
/// made without bridging where the text allows it (docs/design/activity/
/// analysis.md, 10.4): an `NSString`'s result is a foreign string, slow to
/// hash and compare, and Foundation's `contains` costs microseconds a call.
/// Each answers exactly as Foundation does — `PlainTextTests` holds them to
/// it. Pure.
package enum PlainText {
    /// `NSString.lastPathComponent`, as a native string: trailing slashes
    /// dropped, the text after the last slash; `/` for slashes alone, the
    /// text itself without one. Byte by byte: a slash is never part of
    /// another character's bytes.
    package static func lastPathComponent(_ path: String) -> String {
        let slash = UInt8(ascii: "/")
        let utf8 = path.utf8
        var end = utf8.endIndex
        while end > utf8.startIndex, utf8[utf8.index(before: end)] == slash { end = utf8.index(before: end) }
        if end == utf8.startIndex { return path.isEmpty ? "" : "/" }
        var start = end
        while start > utf8.startIndex, utf8[utf8.index(before: start)] != slash { start = utf8.index(before: start) }
        if start == utf8.startIndex, end == utf8.endIndex { return path }
        return String(path[start..<end])
    }

    /// Whether `text` holds `needle`, as Foundation's `contains` says: a
    /// byte search where both are plain ASCII (no carriage return, which
    /// joins a line feed into one character), Foundation's own otherwise.
    package static func contains(_ text: String, _ needle: String) -> Bool {
        if !needle.isEmpty, let found = plainSearch(text, needle) { return found }
        return text.contains(needle)
    }

    /// `text` with every `target` replaced by `replacement`, as Foundation's
    /// `replacingOccurrences(of:with:)` makes it: byte for byte where all
    /// three are plain ASCII, Foundation's own otherwise.
    package static func replacing(_ target: String, with replacement: String, in text: String) -> String {
        guard target.utf8.count == 1, replacement.utf8.count == 1, let from = target.utf8.first, let to = replacement.utf8.first,
            isPlain(from), isPlain(to), isPlain(text)
        else { return text.replacingOccurrences(of: target, with: replacement) }
        guard text.utf8.contains(from) else { return text }
        return String(decoding: text.utf8.map { $0 == from ? to : $0 }, as: UTF8.self)
    }

    /// Whether every byte of `text` is ASCII and none a carriage return.
    package static func isPlain(_ text: String) -> Bool {
        var text = text
        return text.withUTF8 { bytes in bytes.allSatisfy(isPlain) }
    }

    private static func isPlain(_ byte: UInt8) -> Bool { byte < 0x80 && byte != 0x0D }

    /// The search over the bytes; nil where either isn't plain.
    private static func plainSearch(_ text: String, _ needle: String) -> Bool? {
        var text = text
        var needle = needle
        return text.withUTF8 { haystack in
            needle.withUTF8 { wanted -> Bool? in
                guard haystack.allSatisfy(isPlain), wanted.allSatisfy(isPlain) else { return nil }
                guard wanted.count <= haystack.count, let base = haystack.baseAddress, let first = wanted.baseAddress else { return false }
                return memmem(base, haystack.count, first, wanted.count) != nil
            }
        }
    }
}
