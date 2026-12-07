import Foundation

/// A link's target shown where the mouse rests on it (NOTE-N5): which link
/// is under it, and the first lines of the note it names — the heading's
/// section for `[[Note#Heading]]`, the block for `#^id`. Pure.
package enum NoteLinkPeek {
    package struct Link: Equatable, Sendable {
        package var target: String
        package var anchor: String?
        /// A Markdown link (`[text](path.md)`), relative to the note.
        package var markdown = false
    }

    /// The `[[target#anchor|alias]]` (or `![[…]]`) the UTF-16 `offset` of
    /// `line` falls in.
    package static func wikilink(in line: String, at offset: Int) -> Link? {
        let text = line as NSString
        var search = NSRange(location: 0, length: text.length)
        while search.length > 0 {
            let open = text.range(of: "[[", options: [], range: search)
            guard open.location != NSNotFound else { return nil }
            let rest = NSRange(location: open.upperBound, length: text.length - open.upperBound)
            let close = text.range(of: "]]", options: [], range: rest)
            guard close.location != NSNotFound else { return nil }
            if offset >= open.location, offset < close.upperBound {
                let inner = text.substring(with: NSRange(location: open.upperBound, length: close.location - open.upperBound))
                guard !inner.contains("[["), !inner.contains("\n") else { return nil }
                return split(inner.components(separatedBy: "|").first ?? inner)
            }
            search = NSRange(location: close.upperBound, length: text.length - close.upperBound)
        }
        return nil
    }

    /// `Note#Heading` as target and anchor; Live Preview's `md:` prefix
    /// (a Markdown link's) said as `markdown`.
    package static func split(_ value: String) -> Link {
        var target = value
        let markdown = target.hasPrefix("md:")
        if markdown { target.removeFirst(3) }
        var anchor: String?
        if let hash = target.firstIndex(of: "#") {
            anchor = String(target[target.index(after: hash)...])
            target = String(target[..<hash])
        }
        return Link(target: target.trimmingCharacters(in: .whitespaces), anchor: anchor?.isEmpty == true ? nil : anchor, markdown: markdown)
    }

    /// The note's first lines under its name — or its section's — no
    /// properties block, at most `maxLines` lines and `maxCharacters`.
    package static func preview(title: String, text: String, anchor: String?, maxLines: Int = 12, maxCharacters: Int = 1_200) -> String {
        let body = NoteSections.extract(text, anchor: anchor).trimmingCharacters(in: .whitespacesAndNewlines)
        let heading = title + (anchor.map { " › " + $0 } ?? "")
        guard !body.isEmpty else { return heading + "\n\n" + (anchor == nil ? "(an empty note)" : "(nothing under that heading)") }
        var lines = body.components(separatedBy: "\n")
        var cut = false
        if lines.count > maxLines {
            lines = Array(lines.prefix(maxLines))
            cut = true
        }
        var shown = lines.joined(separator: "\n")
        if shown.count > maxCharacters {
            shown = String(shown.prefix(maxCharacters))
            cut = true
        }
        return heading + "\n\n" + shown + (cut ? "\n…" : "")
    }

    /// A link to a note no one has written yet.
    package static func unwritten(_ target: String) -> String {
        "“\(target)” isn't written yet — following the link makes it."
    }
}
