import Foundation

/// A data file's rows, as text — CSV, TSV, JSON Lines. The editor's
/// preview and a bucket object's (`FilePreview`) read them alike. Pure.
package struct FileTable: Equatable, Sendable {
    package var columns: [String] = []
    /// nil: no value (a JSON Lines key the object doesn't have, a short row).
    package var rows: [[String?]] = []
    /// More rows than were kept: the limit, or a file read only in part.
    package var truncated = false

    package init(columns: [String] = [], rows: [[String?]] = [], truncated: Bool = false) {
        self.columns = columns
        self.rows = rows
        self.truncated = truncated
    }

    /// `text` as rows: `separator`'s delimited rows, JSON Lines when nil.
    /// `cut`: the text is the file's first bytes, so its last line is half
    /// a row — dropped, and the table said to be the file's first part.
    package static func parse(_ text: String, separator: Character?, cut: Bool, limit: Int) -> FileTable {
        var text = text
        if cut, let end = text.lastIndex(of: "\n") { text = String(text[..<end]) }
        var table = separator.map { delimited(text, separator: $0, limit: limit) } ?? jsonLines(text, limit: limit)
        table.truncated = table.truncated || cut
        return table
    }

    /// CSV (RFC 4180: quotes, doubled quotes, newlines inside quotes) or TSV;
    /// the first row is the header.
    package static func delimited(_ text: String, separator: Character, limit: Int) -> FileTable {
        var rows: [[String?]] = []
        var row: [String?] = []
        var field = ""
        var quoted = false
        var iterator = text.makeIterator()
        var pending: Character?
        var more = false
        func endRow() {
            row.append(field)
            field = ""
            if !(row.count == 1 && row[0] == "") { rows.append(row) }
            row = []
        }
        while let c = pending ?? iterator.next() {
            pending = nil
            if rows.count > limit {
                more = true
                break
            }
            if quoted {
                if c == "\"" {
                    let next = iterator.next()
                    if next == "\"" {
                        field.append("\"")
                    } else {
                        quoted = false
                        pending = next
                    }
                } else {
                    field.append(c)
                }
                continue
            }
            switch c {
            case "\"" where field.isEmpty: quoted = true
            case separator:
                row.append(field)
                field = ""
            case "\n", "\r\n": endRow()
            case "\r": continue
            default: field.append(c)
            }
        }
        if !more, !field.isEmpty || !row.isEmpty { endRow() }
        guard let header = rows.first else { return FileTable() }
        let width = header.count
        let body = rows.dropFirst().prefix(limit).map { row in (0..<width).map { $0 < row.count ? row[$0] : nil } }
        return FileTable(columns: header.map { $0 ?? "" }, rows: Array(body), truncated: more || rows.count - 1 > limit)
    }

    /// JSON Lines: an object a line; the columns are every key seen, in order.
    package static func jsonLines(_ text: String, limit: Int) -> FileTable {
        var columns: [String] = []
        var objects: [[String: Any]] = []
        var more = false
        for line in text.split(whereSeparator: \.isNewline) where !line.trimmingCharacters(in: .whitespaces).isEmpty {
            if objects.count >= limit {
                more = true
                break
            }
            guard let object = (try? JSONSerialization.jsonObject(with: Data(line.utf8))) as? [String: Any] else { continue }
            for key in object.keys.sorted() where !columns.contains(key) { columns.append(key) }
            objects.append(object)
        }
        let rows = objects.map { object in columns.map { object[$0].flatMap(cell) } }
        return FileTable(columns: columns, rows: rows, truncated: more)
    }

    /// A JSON value as a grid shows it: nil for null, a string as itself,
    /// anything else as compact JSON.
    package static func cell(_ value: Any) -> String? {
        switch value {
        case is NSNull: return nil
        case let string as String: return string
        case let number as NSNumber: return number.stringValue
        default:
            let data = try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed, .sortedKeys])
            return data.map { String(decoding: $0, as: UTF8.self) } ?? "\(value)"
        }
    }
}

/// What the editor shows a file as besides its text, from its name (EDIT-N4):
/// an image or a PDF — binary, only ever a preview —, a table of a data
/// file's rows, or an SVG drawn — each of those text too, the header's eye
/// between the two. Pure.
package enum FileViewKind: Equatable, Sendable {
    case image, pdf, svg
    /// `,` CSV, a tab TSV, nil JSON Lines.
    case table(Character?)

    /// Rows past this many aren't shown; the footer says the file has more.
    package static let rowLimit = 5000
    /// A data file bigger than the editor reads as text is previewed from its
    /// first this many bytes.
    package static let tableBytes = 4 << 20
    /// An image or a PDF bigger than this isn't read at all.
    package static let fileBytes = 100 << 20
    /// An image is drawn at most this many pixels on its longer side: a
    /// 20,000 px screenshot decoded whole is gigabytes.
    package static let imagePixels = 4096

    package static func of(_ name: String) -> FileViewKind? {
        switch (name as NSString).pathExtension.lowercased() {
        case "png", "jpg", "jpeg", "gif", "heic", "heif", "webp", "bmp", "tiff", "tif", "ico": .image
        case "pdf": .pdf
        case "svg": .svg
        case "csv": .table(",")
        case "tsv", "tab": .table("\t")
        case "jsonl", "ndjson": .table(nil)
        default: nil
        }
    }

    /// The file is text too: the editor holds its buffer and the eye
    /// switches between that and the preview.
    package var isText: Bool {
        switch self {
        case .image, .pdf: false
        case .svg, .table: true
        }
    }

    /// Opened as the preview rather than as its text: every binary kind, and
    /// a data file's rows — an SVG opens as the text it usually is edited as.
    package var opensAsPreview: Bool { self != .svg }

    /// What the eye says it shows.
    package var previewKind: PreviewKind {
        switch self {
        case .table: .table
        case .image, .pdf, .svg: .image
        }
    }

    /// The footer under a table: how many rows, and whether that is all.
    package static func rowsSentence(_ table: FileTable, readInPart: Bool) -> String {
        let count = table.rows.count.formatted()
        let columns = table.columns.count == 1 ? "1 column" : "\(table.columns.count.formatted()) columns"
        if readInPart { return "\(count) rows, \(columns) — the file's first \(byteSize(Int64(tableBytes))) only" }
        if table.truncated { return "The first \(count) rows, \(columns) — the file has more" }
        return "\(count) \(table.rows.count == 1 ? "row" : "rows"), \(columns)"
    }

    package static func byteSize(_ bytes: Int64) -> String { ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) }
}
