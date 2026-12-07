import Foundation

/// A source map (version 3, the one every bundler writes): which line and
/// column of an original source a generated script's line and column came
/// from. Read for a stack frame's link to the editor (Stage 8 (a) of
/// docs/design/browser/analysis.md). Only the plain form — an index map's
/// `sections` is not read, and says nothing. Pure.
package struct BrowserSourceMap: Equatable, Sendable {
    /// One mapping: a generated column (0-based) and, when it maps to a
    /// source, that source's index, line and column (0-based).
    package struct Segment: Equatable, Sendable {
        package let column: Int
        package let source: Int?
        package let line: Int
        package let sourceColumn: Int
    }

    /// Where a generated place came from: a source as the map names it
    /// (`sourceRoot` in front), and its 1-based line and column.
    package struct Original: Equatable, Sendable {
        package let source: String
        package let line: Int
        package let column: Int
    }

    package let sources: [String]
    package let sourceRoot: String?
    /// Each generated line's segments, in the order written (by column).
    package let lines: [[Segment]]

    /// The most a map is read to: a bigger one says nothing.
    package static let byteLimit = 16 * 1024 * 1024

    package init?(json data: Data) {
        guard data.count <= Self.byteLimit,
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            (object["version"] as? Int) == 3, object["sections"] == nil,
            let sources = object["sources"] as? [Any], let mappings = object["mappings"] as? String,
            let lines = Self.decode(mappings)
        else { return nil }
        self.sources = sources.map { ($0 as? String) ?? "" }
        let root = (object["sourceRoot"] as? String) ?? ""
        sourceRoot = root.isEmpty ? nil : root
        self.lines = lines
    }

    /// Where the generated `line` and `column` (1-based; nil: the line's
    /// first mapping) came from: the last mapping at or before the column
    /// that names a source, else the line's first that does.
    package func original(line: Int, column: Int?) -> Original? {
        guard line >= 1, lines.indices.contains(line - 1) else { return nil }
        let segments = lines[line - 1].filter { $0.source != nil }
        guard !segments.isEmpty else { return nil }
        let chosen: Segment
        if let column {
            chosen = segments.last { $0.column <= column - 1 } ?? segments[0]
        } else {
            chosen = segments[0]
        }
        guard let index = chosen.source, sources.indices.contains(index) else { return nil }
        let name = sources[index]
        let source = sourceRoot.map { root in root.hasSuffix("/") || name.hasPrefix("/") ? root + name : root + "/" + name } ?? name
        return Original(source: source, line: chosen.line + 1, column: chosen.sourceColumn + 1)
    }

    // MARK: Mappings

    private static let base64: [UInt8: Int] = {
        var table: [UInt8: Int] = [:]
        for (index, character) in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".utf8.enumerated() { table[character] = index }
        return table
    }()

    /// `mappings` into lines of segments: `;` a line, `,` a segment, each
    /// field a base-64 VLQ relative to the one before it (the column within
    /// its line only). Nil when it isn't one.
    package static func decode(_ mappings: String) -> [[Segment]]? {
        var lines: [[Segment]] = [[]]
        var source = 0
        var sourceLine = 0
        var sourceColumn = 0
        var column = 0
        var fields: [Int] = []
        var value = 0
        var shift = 0
        func endSegment() -> Bool {
            guard !fields.isEmpty else { return true }
            guard fields.count == 1 || fields.count >= 4 else { return false }
            column += fields[0]
            if fields.count >= 4 {
                source += fields[1]
                sourceLine += fields[2]
                sourceColumn += fields[3]
                guard source >= 0, sourceLine >= 0, sourceColumn >= 0, column >= 0 else { return false }
                lines[lines.count - 1].append(Segment(column: column, source: source, line: sourceLine, sourceColumn: sourceColumn))
            } else {
                guard column >= 0 else { return false }
                lines[lines.count - 1].append(Segment(column: column, source: nil, line: 0, sourceColumn: 0))
            }
            fields = []
            return true
        }
        for byte in mappings.utf8 {
            switch byte {
            case UInt8(ascii: ";"):
                guard shift == 0, endSegment() else { return nil }
                lines.append([])
                column = 0
            case UInt8(ascii: ","):
                guard shift == 0, endSegment() else { return nil }
            default:
                guard let digit = base64[byte], shift <= 30 else { return nil }
                value += (digit & 31) << shift
                if digit & 32 != 0 {
                    shift += 5
                } else {
                    fields.append(value & 1 == 1 ? -(value >> 1) : value >> 1)
                    value = 0
                    shift = 0
                }
            }
        }
        guard shift == 0, endSegment() else { return nil }
        return lines
    }
}
