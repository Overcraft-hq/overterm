import Foundation
import UniformTypeIdentifiers

/// What a response's body is to the pane: text to read, an image or a PDF
/// to look at, or bytes that decoded as text would only be noise (API-U6).
extension APIResponse {
    package enum BodyKind: Equatable, Sendable {
        case text, image, pdf, binary
    }

    /// The media type alone: `image/png; charset=…` → `image/png`.
    package var mediaType: String {
        contentType.split(separator: ";", maxSplits: 1).first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
    }

    /// By the media type the server named, else by the bytes' first marks:
    /// a text type is text whatever its bytes, an SVG too (it is XML).
    package var bodyKind: BodyKind { Self.bodyKind(mediaType: mediaType, body: body) }

    package static func bodyKind(mediaType: String, body: Data) -> BodyKind {
        if body.isEmpty { return .text }
        let type = mediaType.lowercased()
        if isTextType(type) { return .text }
        if type == "application/pdf" { return .pdf }
        if type.hasPrefix("image/") { return .image }
        if let sniffed = sniff(body) { return sniffed }
        return looksLikeText(body) ? .text : .binary
    }

    private static func isTextType(_ type: String) -> Bool {
        if type.hasPrefix("text/") || type == "image/svg+xml" { return true }
        let textual = ["json", "xml", "javascript", "ecmascript", "yaml", "graphql", "x-www-form-urlencoded", "csv", "html", "toml", "x-ndjson"]
        return type.hasPrefix("application/") && textual.contains { type.contains($0) }
    }

    /// PDF, PNG, JPEG, GIF, WebP, TIFF and BMP by their magic numbers.
    private static func sniff(_ body: Data) -> BodyKind? {
        let head = [UInt8](body.prefix(12))
        func starts(_ bytes: [UInt8]) -> Bool { head.count >= bytes.count && Array(head.prefix(bytes.count)) == bytes }
        if starts([0x25, 0x50, 0x44, 0x46]) { return .pdf }  // %PDF
        if starts([0x89, 0x50, 0x4E, 0x47]) || starts([0xFF, 0xD8, 0xFF]) || starts([0x47, 0x49, 0x46, 0x38])
            || starts([0x49, 0x49, 0x2A, 0x00]) || starts([0x4D, 0x4D, 0x00, 0x2A]) || starts([0x42, 0x4D])
        {
            return .image
        }
        if head.count >= 12, starts([0x52, 0x49, 0x46, 0x46]), Array(head[8..<12]) == [0x57, 0x45, 0x42, 0x50] { return .image }
        return nil
    }

    /// The first 8 KB: no NUL, and UTF-8 once a character the cut split is
    /// left off.
    package static func looksLikeText(_ body: Data) -> Bool {
        let head = body.prefix(8192)
        if head.contains(0) { return false }
        for trim in 0...3 where head.count > trim {
            if String(data: head.dropLast(trim), encoding: .utf8) != nil { return true }
            // Only a cut at the very end may be forgiven.
            if head.count < 8192 { return false }
        }
        return false
    }

    /// Save Body As…'s file: the bytes as they came.
    package func writeBody(to target: URL) throws {
        try body.write(to: target, options: .atomic)
    }

    /// "PNG image", "PDF", or the media type itself.
    package var bodyKindTitle: String {
        if let type = UTType(mimeType: mediaType), let description = type.localizedDescription, !mediaType.isEmpty { return description }
        return mediaType.isEmpty ? "unknown type" : mediaType
    }

    /// The name Save Body As… offers: Content-Disposition's filename, else the
    /// URL's last part when it has an extension, else "response" with the
    /// media type's extension.
    package var suggestedFileName: String {
        if let disposition = header("Content-Disposition"), let name = Self.dispositionFileName(disposition), !name.isEmpty {
            return name
        }
        if let last = url?.lastPathComponent, !last.isEmpty, last != "/", !(last as NSString).pathExtension.isEmpty { return last }
        let ext = UTType(mimeType: mediaType)?.preferredFilenameExtension ?? (isJSON ? "json" : bodyKind == .text ? "txt" : "bin")
        return "response.\(ext)"
    }

    /// `attachment; filename="report.pdf"` → report.pdf; a path in it is cut
    /// to its last part, so a server can't name a folder.
    package static func dispositionFileName(_ value: String) -> String? {
        for part in value.split(separator: ";") {
            let piece = part.trimmingCharacters(in: .whitespaces)
            guard piece.lowercased().hasPrefix("filename=") else { continue }
            var name = String(piece.dropFirst("filename=".count)).trimmingCharacters(in: .whitespaces)
            if name.hasPrefix("\""), name.hasSuffix("\""), name.count >= 2 { name = String(name.dropFirst().dropLast()) }
            name = (name as NSString).lastPathComponent
            return name == "." || name == ".." ? nil : name
        }
        return nil
    }
}
