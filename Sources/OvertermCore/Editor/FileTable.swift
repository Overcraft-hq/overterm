import Foundation
import OvertermModelKit
import UniformTypeIdentifiers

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
/// an image or a PDF — binary, only ever a preview —, a document Quick Look
/// draws (Word, Excel, PowerPoint, iWork, OpenDocument), a table of a data
/// file's rows, or an SVG drawn — each of those text too, the header's eye
/// between the two. Pure.
package enum FileViewKind: Equatable, Sendable {
    case image, pdf, svg
    /// An office or iWork document: Quick Look's preview, read only.
    case document
    /// `,` CSV, a tab TSV, nil JSON Lines.
    case table(Character?)
    /// A 3D file: drawn from what the helper reads of it. `isText` where the
    /// format is written as text too (OBJ, STEP, an ASCII STL) — by the name,
    /// then by the first bytes (`settled`).
    case model(ModelFormat, isText: Bool)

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
        case let ext where ModelFormat.of(extension: ext) != nil:
            ModelFormat.of(extension: ext).map { .model($0, isText: ModelFormat.mayBeText(extension: ext)) }
        case let ext where isDocument(ext) && !ambiguousDocuments.contains(ext): .document
        default: nil
        }
    }

    /// `of(name)`, and a document whose extension is also a text file's
    /// (`.key`: Keynote's and a PEM private key's; `.dot`: Word's template
    /// and Graphviz's; `.pot`: PowerPoint's and gettext's) by its first bytes —
    /// `head` nil for a package (a folder), which is never text.
    package static func of(_ name: String, head: Data?) -> FileViewKind? {
        if let kind = of(name) { return kind }
        let ext = (name as NSString).pathExtension.lowercased()
        guard ambiguousDocuments.contains(ext), isDocument(ext) else { return nil }
        guard let head else { return .document }
        // A zip (every Keynote since '09) or a NUL: not text.
        return head.starts(with: [0x50, 0x4B, 0x03, 0x04]) || head.contains(0) ? .document : nil
    }

    /// Whether the kind waits for the file's first bytes: an STL, a PLY and a
    /// USD are text or binary under one name.
    package var isSettledByBytes: Bool { if case .model(_, isText: true) = self { true } else { false } }

    /// The kind by the file's first bytes: a 3D file that isn't text is only
    /// ever a preview.
    package func settled(by head: Data) -> FileViewKind {
        guard case .model(let format, isText: true) = self else { return self }
        return .model(format, isText: !head.contains(0))
    }

    /// The same way of showing, whichever of text or binary it is.
    package func isSameKind(as other: FileViewKind?) -> Bool {
        if case .model(let format, _) = self, case .model(let new, _) = other { return format == new }
        return self == other
    }

    /// Extensions a text file has too: decided by the bytes, never the name.
    package static let ambiguousDocuments: Set<String> = ["key", "dot", "pot"]

    /// Extensions Quick Look previews as a document even where the type
    /// isn't registered on this Mac (Pages, Numbers or Keynote never installed).
    private static let documentExtensions: Set<String> = [
        "doc", "docx", "docm", "dot", "dotx", "xls", "xlsx", "xlsm", "xlsb", "xlt", "xltx", "ppt", "pptx", "pptm", "pps", "ppsx", "pot",
        "potx", "pages", "numbers", "key", "odt", "ods", "odp", "rtfd",
    ]

    /// Word's, Pages', OpenDocument's and RTFD's types: a spreadsheet and a
    /// presentation are said by conformance.
    private static let documentTypes = [
        "com.microsoft.word.doc", "org.openxmlformats.wordprocessingml.document", "org.openxmlformats.wordprocessingml.template",
        "com.microsoft.word.wordml", "org.oasis-open.opendocument.text", "com.apple.iwork.pages.sec-pages", "com.apple.iwork.pages.pages",
        "com.apple.rtfd", "com.apple.flat-rtfd",
    ]

    /// Previewed by Quick Look as a document: by its type where this Mac
    /// knows it, else by the extension. Text formats (RTF, CSV) are not:
    /// they stay text, editable.
    package static func isDocument(_ ext: String) -> Bool {
        let ext = ext.lowercased()
        guard !ext.isEmpty else { return false }
        if let type = UTType(filenameExtension: ext), type.isDeclared, !type.conforms(to: .text) {
            if type.conforms(to: .spreadsheet) || type.conforms(to: .presentation) { return true }
            if documentTypes.contains(where: { UTType($0).map(type.conforms(to:)) ?? false }) { return true }
        }
        return documentExtensions.contains(ext)
    }

    /// The file is text too: the editor holds its buffer and the eye
    /// switches between that and the preview.
    package var isText: Bool {
        switch self {
        case .image, .pdf, .document: false
        case .svg, .table: true
        case .model(_, let isText): isText
        }
    }

    /// Opened as the preview rather than as its text: every binary kind, and
    /// a data file's rows — an SVG opens as the text it usually is edited as.
    package var opensAsPreview: Bool { self != .svg }

    /// What the eye says it shows.
    package var previewKind: PreviewKind {
        switch self {
        case .table: .table
        case .model: .model
        case .image, .pdf, .svg, .document: .image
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
