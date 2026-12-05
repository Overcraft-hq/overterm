import Foundation

/// The three-pane resolver's sides (GIT-N5): the file with every conflict
/// taken from one side — ours or theirs, as the buffer's own markers have
/// them — and where each conflict's lines stand in that text, so a side
/// pane shades them and follows the conflict at the result's caret. Read
/// from the buffer, never the index: what the panes show is what Accept
/// Ours / Theirs would write. Pure.
package enum ConflictSides {
    package enum Side: Sendable, CaseIterable {
        case ours, theirs

        package var choice: ConflictHunk.Choice { self == .ours ? .ours : .theirs }
    }

    /// `text` with each of `hunks` replaced by `side`'s lines; for each
    /// hunk, in order, the UTF-16 range its lines take in that text (empty
    /// where the side has none).
    package static func text(_ side: Side, of text: NSString, hunks: [ConflictHunk]) -> (text: String, ranges: [NSRange]) {
        var out = ""
        var length = 0
        var ranges: [NSRange] = []
        var location = 0
        for hunk in hunks where hunk.range.location >= location && NSMaxRange(hunk.range) <= text.length {
            let before = text.substring(with: NSRange(location: location, length: hunk.range.location - location))
            out += before
            length += (before as NSString).length
            let part = text.substring(with: side == .ours ? hunk.ours : hunk.theirs)
            let partLength = (part as NSString).length
            ranges.append(NSRange(location: length, length: partLength))
            out += part
            length += partLength
            location = NSMaxRange(hunk.range)
        }
        out += text.substring(from: location)
        return (out, ranges)
    }

    /// A pane's title: "Ours · HEAD", "Theirs · feature/cart".
    package static func title(_ side: Side, label: String?) -> String {
        let name = side == .ours ? "Ours" : "Theirs"
        guard let label, !label.isEmpty else { return name }
        return "\(name) · \(label)"
    }
}
