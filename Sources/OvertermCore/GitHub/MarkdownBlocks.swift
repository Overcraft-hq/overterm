import Foundation

/// A pull request's body (or a comment) cut into the blocks GitHub draws
/// (GIT-U12): headings, paragraphs, list items, fenced code, quotes, rules
/// and tables as their lines. Pure, and drawn natively — never a web view:
/// the body is someone else's text, and its images would fetch. An image
/// becomes a link to it (`![alt](url)` → `[🖼 alt](url)`), HTML comments
/// (a template's guidance) go. The inline syntax inside a block is left
/// for `AttributedString`'s inline parser.
package enum MarkdownBlock: Equatable, Sendable {
    case heading(level: Int, text: String)
    case paragraph(String)
    /// `ordinal` nil for a bullet; `checked` for a task list's box.
    case listItem(depth: Int, ordinal: Int?, checked: Bool?, text: String)
    case code(language: String?, text: String)
    case quote(String)
    case rule
    /// A table's rows as written, shown as monospaced lines.
    case table([String])

    package static func parse(_ text: String) -> [MarkdownBlock] {
        let lines = stripComments(text).replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        var blocks: [MarkdownBlock] = []
        var paragraph: [String] = []
        var quote: [String] = []
        var table: [String] = []
        var index = 0

        func flush() {
            if !paragraph.isEmpty { blocks.append(.paragraph(images(paragraph.joined(separator: "\n")))) }
            if !quote.isEmpty { blocks.append(.quote(images(quote.joined(separator: "\n")))) }
            if !table.isEmpty { blocks.append(.table(table)) }
            paragraph = []
            quote = []
            table = []
        }

        while index < lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            // A fence runs to its closing fence of the same kind, or the end.
            if let fence = Self.fence(trimmed) {
                flush()
                var body: [String] = []
                index += 1
                while index < lines.count, !lines[index].trimmingCharacters(in: .whitespaces).hasPrefix(fence.marker) {
                    body.append(lines[index])
                    index += 1
                }
                blocks.append(.code(language: fence.language, text: body.joined(separator: "\n")))
                index += 1
                continue
            }
            if trimmed.isEmpty {
                flush()
            } else if let heading = Self.heading(trimmed) {
                flush()
                blocks.append(heading)
            } else if Self.isRule(trimmed) {
                flush()
                blocks.append(.rule)
            } else if trimmed.hasPrefix(">") {
                if !paragraph.isEmpty || !table.isEmpty { flush() }
                quote.append(String(trimmed.dropFirst()).trimmingCharacters(in: .whitespaces))
            } else if trimmed.hasPrefix("|") {
                if !paragraph.isEmpty || !quote.isEmpty { flush() }
                // The header's separator row says nothing worth drawing.
                if !trimmed.allSatisfy({ "|-: ".contains($0) }) { table.append(trimmed) }
            } else if let item = Self.listItem(line) {
                flush()
                blocks.append(item)
            } else {
                if !quote.isEmpty || !table.isEmpty { flush() }
                paragraph.append(trimmed)
            }
            index += 1
        }
        flush()
        return blocks
    }

    private static func stripComments(_ text: String) -> String {
        var out = text
        while let start = out.range(of: "<!--") {
            guard let end = out.range(of: "-->", range: start.upperBound..<out.endIndex) else {
                out.removeSubrange(start.lowerBound..<out.endIndex)
                break
            }
            out.removeSubrange(start.lowerBound..<end.upperBound)
        }
        return out
    }

    /// `![alt](url)` as a link, never an image to fetch.
    package static func images(_ text: String) -> String {
        guard text.contains("![") else { return text }
        var out = ""
        var rest = Substring(text)
        while let bang = rest.range(of: "![") {
            out += rest[..<bang.lowerBound]
            let after = rest[bang.upperBound...]
            guard let close = after.range(of: "]("), let end = after[close.upperBound...].firstIndex(of: ")") else {
                out += "!["
                rest = after
                continue
            }
            let alt = after[..<close.lowerBound]
            let url = after[close.upperBound..<end]
            out += "[🖼 \(alt.isEmpty ? "image" : alt)](\(url))"
            rest = after[after.index(after: end)...]
        }
        return out + rest
    }

    private static func fence(_ trimmed: String) -> (marker: String, language: String?)? {
        for marker in ["```", "~~~"] where trimmed.hasPrefix(marker) {
            let language = trimmed.dropFirst(3).trimmingCharacters(in: .whitespaces)
            return (marker, language.isEmpty ? nil : language)
        }
        return nil
    }

    private static func heading(_ trimmed: String) -> MarkdownBlock? {
        let hashes = trimmed.prefix { $0 == "#" }.count
        guard (1...6).contains(hashes) else { return nil }
        let rest = trimmed.dropFirst(hashes)
        guard rest.isEmpty || rest.first == " " else { return nil }
        return .heading(level: hashes, text: images(rest.trimmingCharacters(in: CharacterSet(charactersIn: " #"))))
    }

    private static func isRule(_ trimmed: String) -> Bool {
        let compact = trimmed.replacingOccurrences(of: " ", with: "")
        guard compact.count >= 3, let first = compact.first, "-*_".contains(first) else { return false }
        return compact.allSatisfy { $0 == first }
    }

    private static func listItem(_ line: String) -> MarkdownBlock? {
        let indent = line.prefix { $0 == " " || $0 == "\t" }.reduce(0) { $0 + ($1 == "\t" ? 4 : 1) }
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        var ordinal: Int?
        var body: Substring
        if let marker = trimmed.first, "-*+".contains(marker), trimmed.dropFirst().first == " " {
            body = trimmed.dropFirst(2)
        } else {
            let digits = trimmed.prefix { $0.isNumber }
            guard !digits.isEmpty, digits.count <= 9 else { return nil }
            let after = trimmed.dropFirst(digits.count)
            guard let dot = after.first, dot == "." || dot == ")", after.dropFirst().first == " " else { return nil }
            ordinal = Int(digits)
            body = after.dropFirst(2)
        }
        var checked: Bool?
        if body.hasPrefix("[ ] ") {
            checked = false
            body = body.dropFirst(4)
        } else if body.lowercased().hasPrefix("[x] ") {
            checked = true
            body = body.dropFirst(4)
        }
        return .listItem(depth: indent / 2, ordinal: ordinal, checked: checked, text: images(String(body)))
    }
}
