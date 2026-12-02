import Foundation

/// One conflict in a file's text (GIT-N5): the `<<<<<<<` line through the
/// `>>>>>>>` line, each side's lines between them — and the base's, where
/// git wrote diff3's `|||||||` — as UTF-16 ranges of the text. Pure.
package struct ConflictHunk: Equatable, Sendable {
    /// The whole conflict, markers included, through the closing line's newline.
    package let range: NSRange
    /// Our lines: after `<<<<<<<`, up to `|||||||` or `=======` (each with its newline).
    package let ours: NSRange
    /// The common ancestor's lines, when the file was written in diff3 style.
    package let base: NSRange?
    /// Their lines: after `=======`, up to `>>>>>>>`.
    package let theirs: NSRange
    /// What follows each marker: `HEAD`, the merged branch, a commit.
    package let oursLabel: String
    package let theirsLabel: String
    /// 1-based line of `<<<<<<<`.
    package let line: Int
    /// The four marker lines (three without a base), each through its newline.
    package let markers: [NSRange]

    package enum Choice: Sendable, CaseIterable {
        case ours, theirs, both

        /// The editor's command for it (`KeyCommands`).
        package var commandID: String {
            switch self {
            case .ours: "editor.acceptOurs"
            case .theirs: "editor.acceptTheirs"
            case .both: "editor.acceptBoth"
            }
        }

        package var title: String {
            switch self {
            case .ours: "Accept Ours"
            case .theirs: "Accept Theirs"
            case .both: "Accept Both"
            }
        }
    }
}

package enum ConflictHunks {
    /// Larger texts aren't read for markers (as `ConflictMarkers.maxBytes`).
    package static let maxLength = ConflictMarkers.maxBytes

    /// Every complete conflict, in order. An opening without its separator
    /// and close is no conflict; a second `<<<<<<<` before the close starts
    /// over from it.
    package static func parse(_ text: NSString) -> [ConflictHunk] {
        guard text.length <= maxLength, text.range(of: "<<<<<<<").location != NSNotFound else { return [] }
        var hunks: [ConflictHunk] = []
        struct Open {
            var start: Int
            var line: Int
            var label: String
            var oursStart: Int
            var markers: [NSRange]
            var baseMarker: NSRange?
            var separator: NSRange?
        }
        var open: Open?
        var location = 0
        var number = 0
        while location < text.length {
            var end = 0
            var contentsEnd = 0
            text.getLineStart(nil, end: &end, contentsEnd: &contentsEnd, for: NSRange(location: location, length: 0))
            number += 1
            let lineRange = NSRange(location: location, length: end - location)
            let content = text.substring(with: NSRange(location: location, length: contentsEnd - location))
            if let label = marker(content, "<") {
                open = Open(start: location, line: number, label: label, oursStart: end, markers: [lineRange])
            } else if var current = open {
                if current.separator == nil, current.baseMarker == nil, marker(content, "|") != nil {
                    current.baseMarker = lineRange
                    current.markers.append(lineRange)
                    open = current
                } else if current.separator == nil, content == "=======" || content.hasPrefix("======= ") {
                    current.separator = lineRange
                    current.markers.append(lineRange)
                    open = current
                } else if let label = marker(content, ">") {
                    if let separator = current.separator {
                        let oursEnd = current.baseMarker?.location ?? separator.location
                        let base = current.baseMarker.map { NSRange(location: NSMaxRange($0), length: separator.location - NSMaxRange($0)) }
                        hunks.append(
                            ConflictHunk(
                                range: NSRange(location: current.start, length: end - current.start),
                                ours: NSRange(location: current.oursStart, length: oursEnd - current.oursStart),
                                base: base,
                                theirs: NSRange(location: NSMaxRange(separator), length: location - NSMaxRange(separator)),
                                oursLabel: current.label, theirsLabel: label, line: current.line,
                                markers: current.markers + [lineRange]))
                    }
                    open = nil
                }
            }
            location = end
        }
        return hunks
    }

    /// Seven of `character` at the line's start, then a space or the end:
    /// what follows, trimmed; nil when the line is no such marker.
    private static func marker(_ line: String, _ character: Character) -> String? {
        guard line.count >= 7, line.prefix(7).allSatisfy({ $0 == character }) else { return nil }
        let rest = line.dropFirst(7)
        guard rest.isEmpty || rest.first == " " else { return nil }
        return rest.trimmingCharacters(in: .whitespaces)
    }

    /// The conflict the caret is in, else the next one below it, else the
    /// last above it: the one the bar's buttons act on.
    package static func current(at location: Int, in hunks: [ConflictHunk]) -> Int? {
        guard !hunks.isEmpty else { return nil }
        if let index = hunks.firstIndex(where: { location >= $0.range.location && location < NSMaxRange($0.range) }) { return index }
        if let index = hunks.firstIndex(where: { $0.range.location >= location }) { return index }
        return hunks.count - 1
    }

    /// The next (or previous) conflict from the caret, round the file's end.
    package static func step(from location: Int, forward: Bool, in hunks: [ConflictHunk]) -> Int? {
        guard !hunks.isEmpty else { return nil }
        if forward {
            return hunks.firstIndex { $0.range.location > location } ?? 0
        }
        return hunks.lastIndex { NSMaxRange($0.range) <= location } ?? hunks.count - 1
    }

    /// The conflict replaced by the side chosen (both: ours, then theirs),
    /// the caret where it was — one change, so one undo.
    package static func resolve(_ hunk: ConflictHunk, _ choice: ConflictHunk.Choice, in text: NSString) -> TextEdit {
        let ours = text.substring(with: hunk.ours)
        let theirs = text.substring(with: hunk.theirs)
        let replacement: String
        switch choice {
        case .ours: replacement = ours
        case .theirs: replacement = theirs
        case .both: replacement = ours + theirs
        }
        return TextEdit(
            changes: [TextChange(range: hunk.range, replacement: replacement)],
            selections: [NSRange(location: hunk.range.location, length: 0)])
    }
}
