import Foundation
import OvertermModelKit

/// What a stored file is shown as, from its name and its first bytes:
/// rows (CSV, TSV, JSON Lines), JSON pretty-printed, text, an image, a PDF
/// — or nothing to show. Pure.
package enum FilePreview: Equatable {
    case table(QueryResult)
    case text(String, truncated: Bool)
    case image
    case pdf
    case model(ModelFormat)
    case none

    /// The first this many bytes are read for a text-like preview.
    package static let textLimit: Int64 = 2 << 20
    /// Images, PDFs and 3D files are read whole up to this.
    package static let fileLimit: Int64 = 30 << 20

    package enum Kind: Equatable {
        case table(Character?), json, text, image, pdf, model(ModelFormat), other

        /// Shown only from the whole file.
        package var isWhole: Bool {
            switch self {
            case .image, .pdf, .model: true
            default: false
            }
        }
    }

    package static func kind(of name: String) -> Kind {
        switch (name as NSString).pathExtension.lowercased() {
        case "csv": .table(",")
        case "tsv", "tab": .table("\t")
        case "jsonl", "ndjson": .table(nil)
        case "json", "geojson": .json
        case "png", "jpg", "jpeg", "gif", "webp", "heic", "bmp", "tiff", "tif", "svg", "ico": .image
        case "pdf": .pdf
        case let ext where ModelFormat.of(extension: ext) != nil: ModelFormat.of(extension: ext).map(Kind.model) ?? .other
        case "txt", "log", "md", "yaml", "yml", "xml", "html", "htm", "css", "js", "ts", "tsx", "jsx", "sql", "sh", "py", "rb", "go", "rs",
            "swift", "java", "kt", "c", "h", "cpp", "toml", "ini", "conf", "env", "properties", "csv.gz.txt", "gitignore", "dockerfile":
            .text
        case "": .text
        default: .other
        }
    }

    /// The preview of `data` — the file's first bytes when `truncated`.
    package static func make(name: String, data: Data, truncated: Bool, rowLimit: Int = 5000) -> FilePreview {
        switch kind(of: name) {
        case .image: return .image
        case .pdf: return .pdf
        case .model(let format): return .model(format)
        case .other:
            // Text after all, when it reads as UTF-8 with no NULs.
            guard let text = String(data: data, encoding: .utf8), !text.contains("\0") else { return .none }
            return .text(text, truncated: truncated)
        case .text:
            return .text(String(decoding: data, as: UTF8.self), truncated: truncated)
        case .json:
            let text = String(decoding: data, as: UTF8.self)
            if !truncated, let object = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]),
                let pretty = try? JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys, .fragmentsAllowed, .withoutEscapingSlashes])
            {
                return .text(String(decoding: pretty, as: UTF8.self), truncated: false)
            }
            return .text(text, truncated: truncated)
        case .table(let separator):
            return .table(QueryResult(FileTable.parse(String(decoding: data, as: UTF8.self), separator: separator, cut: truncated, limit: rowLimit)))
        }
    }

    /// CSV or TSV as a result's rows (`FileTable.delimited`, the editor's too).
    package static func delimited(_ text: String, separator: Character, limit: Int) -> QueryResult {
        QueryResult(FileTable.delimited(text, separator: separator, limit: limit))
    }

    /// JSON Lines as a result's rows (`FileTable.jsonLines`).
    package static func jsonLines(_ text: String, limit: Int) -> QueryResult {
        QueryResult(FileTable.jsonLines(text, limit: limit))
    }

    package static func size(_ bytes: Int64) -> String { ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) }

    /// A file's type for an upload, from its name.
    package static func contentType(of name: String) -> String {
        switch (name as NSString).pathExtension.lowercased() {
        case "json": "application/json"
        case "csv": "text/csv"
        case "txt", "log": "text/plain"
        case "html", "htm": "text/html"
        case "css": "text/css"
        case "js": "text/javascript"
        case "png": "image/png"
        case "jpg", "jpeg": "image/jpeg"
        case "gif": "image/gif"
        case "webp": "image/webp"
        case "svg": "image/svg+xml"
        case "pdf": "application/pdf"
        case "zip": "application/zip"
        case "gz": "application/gzip"
        case "parquet": "application/vnd.apache.parquet"
        case "xml": "application/xml"
        case "md": "text/markdown"
        default: "application/octet-stream"
        }
    }
}

extension QueryResult {
    /// A data file's rows (`FileTable`) as a result the grid shows.
    package init(_ table: FileTable) {
        self.init(columns: table.columns, types: [], rows: table.rows, truncated: table.truncated)
    }
}
