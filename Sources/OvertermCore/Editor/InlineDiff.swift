import Foundation

/// A change of the file against a base (HEAD, or the branch's merge base),
/// as the editor's inline diff shows it (EDIT-N2): the base's lines it
/// removed, shown above `lines`, and the lines of the text now that are new
/// or changed. Cut from `LineDiff.blocks`, the gutter's diff.
package struct InlineDiffHunk: Equatable, Sendable {
    /// 0-based lines of the text now: added or modified; empty for a pure deletion.
    package let lines: Range<Int>
    /// 0-based lines of the base they replace; empty for a pure addition.
    package let baseLines: Range<Int>
    /// The base's text of `baseLines`, a line each, without line ends.
    package let removed: [String]

    package init(lines: Range<Int>, baseLines: Range<Int>, removed: [String]) {
        self.lines = lines
        self.baseLines = baseLines
        self.removed = removed
    }

    package var kind: GutterHunk.Kind {
        if baseLines.isEmpty { return .added }
        if lines.isEmpty { return .deleted }
        return .modified
    }
}

/// The editor's inline diff, pure: the hunks, the one at the caret, the
/// step to the previous and next, and Revert Hunk as one edit.
package enum InlineDiff {
    /// What the file is compared with.
    package enum Base: String, Equatable, Sendable, CaseIterable {
        /// The last commit.
        case head
        /// Where the branch left its base branch: everything the branch changed.
        case mergeBase

        package var title: String {
            switch self {
            case .head: "HEAD"
            case .mergeBase: "Branch Base"
            }
        }
    }

    package static func hunks(base: String, current: String) -> [InlineDiffHunk] {
        let blocks = LineDiff.blocks(base: base, current: current)
        guard !blocks.isEmpty else { return [] }
        let old = LineDiff.lines(base)
        return blocks.map { block in
            let removed = old[min(block.aLow, old.count)..<min(block.aHigh, old.count)].map { line in
                line.hasSuffix("\r") ? String(line.dropLast()) : line
            }
            return InlineDiffHunk(lines: block.bLow..<block.bHigh, baseLines: block.aLow..<block.aHigh, removed: removed)
        }
    }

    /// Where line `line` (0-based) starts in a text whose line starts are
    /// `starts` (`LineIndex.starts`): past the last line, the text's end.
    package static func offset(ofLine line: Int, starts: [Int], length: Int) -> Int {
        line < starts.count ? min(starts[line], length) : length
    }

    /// The hunk the caret's line (0-based) is in or just under — a
    /// deletion's lines stand above the line after it — else the next one
    /// below; else the last above.
    package static func current(atLine line: Int, in hunks: [InlineDiffHunk]) -> Int? {
        guard !hunks.isEmpty else { return nil }
        if let index = hunks.firstIndex(where: { contains($0, line) }) { return index }
        if let below = hunks.firstIndex(where: { $0.lines.lowerBound > line }) { return below }
        return hunks.count - 1
    }

    private static func contains(_ hunk: InlineDiffHunk, _ line: Int) -> Bool {
        hunk.lines.isEmpty ? hunk.lines.lowerBound == line : hunk.lines.contains(line)
    }

    /// The hunk a press on the gutter's bar at `line` (0-based) means
    /// (EDIT-G10): one whose lines hold it, or a deletion's mark — drawn on
    /// the edge between the line above and `lines.lowerBound` — on either
    /// side of that edge. Nil: no mark there.
    package static func hunk(pressedAt line: Int, in hunks: [InlineDiffHunk]) -> Int? {
        if let index = hunks.firstIndex(where: { !$0.lines.isEmpty && $0.lines.contains(line) }) { return index }
        return hunks.firstIndex { $0.lines.isEmpty && ($0.lines.lowerBound == line || $0.lines.lowerBound == line + 1) }
    }

    /// What the gutter's popover says of `hunk`, the `index`th of `count`
    /// against `base`: its title, and the base's lines it replaced — at
    /// most `limit`, then how many more. Pure.
    package static func popover(_ hunk: InlineDiffHunk, index: Int, count: Int, against base: String, limit: Int = 12) -> (title: String, body: String) {
        let title = "Change \(index + 1) of \(count) against \(base)"
        guard !hunk.removed.isEmpty else {
            return (title, hunk.lines.count == 1 ? "A new line: \(base) has nothing here." : "\(hunk.lines.count) new lines: \(base) has nothing here.")
        }
        var lines = Array(hunk.removed.prefix(limit))
        if hunk.removed.count > limit { lines.append("… \(hunk.removed.count - limit) more") }
        return (title, lines.joined(separator: "\n"))
    }

    /// The previous or next hunk from the caret's line, round the file.
    package static func step(fromLine line: Int, forward: Bool, in hunks: [InlineDiffHunk]) -> Int? {
        guard !hunks.isEmpty else { return nil }
        if forward {
            return hunks.firstIndex { $0.lines.lowerBound > line } ?? 0
        }
        return hunks.lastIndex { $0.lines.lowerBound < line && !contains($0, line) } ?? hunks.count - 1
    }

    /// The hunk's lines put back as the base has them: the text now's
    /// `lines`, line ends and all, replaced by the base's `baseLines` — one
    /// change, the caret at its start. Nil when the hunk no longer fits the
    /// text (it was cut from an older one).
    package static func revert(_ hunk: InlineDiffHunk, base: String, in text: NSString) -> TextEdit? {
        let starts = LineIndex.starts(of: text)
        let lineCount = LineDiff.lines(text as String).count
        guard hunk.lines.upperBound <= lineCount else { return nil }
        let start = offset(ofLine: hunk.lines.lowerBound, starts: starts, length: text.length)
        let end = offset(ofLine: hunk.lines.upperBound, starts: starts, length: text.length)
        let baseText = base as NSString
        let baseStarts = LineIndex.starts(of: baseText)
        let from = offset(ofLine: hunk.baseLines.lowerBound, starts: baseStarts, length: baseText.length)
        let to = offset(ofLine: hunk.baseLines.upperBound, starts: baseStarts, length: baseText.length)
        var replacement = baseText.substring(with: NSRange(location: from, length: max(0, to - from)))
        // At the end of a text with no last newline the base's lines go in
        // after a line that has none: the line before needs its end.
        if !replacement.isEmpty, start == text.length, start > 0, text.character(at: start - 1) != 0x0A {
            replacement = "\n" + (replacement.hasSuffix("\n") ? String(replacement.dropLast()) : replacement)
        }
        let range = NSRange(location: start, length: end - start)
        guard range.length > 0 || !replacement.isEmpty else { return nil }
        return TextEdit(changes: [TextChange(range: range, replacement: replacement)], selections: [NSRange(location: start, length: 0)])
    }

    /// What the bar says: the hunk at the caret of how many, against what.
    package static func message(current: Int?, count: Int, against base: String) -> String {
        guard count > 0, let current else { return "No changes against \(base)." }
        return "Change \(current + 1) of \(count) against \(base)"
    }

    /// The question Revert Hunk asks, naming the lines it puts back.
    package static func revertQuestion(_ hunk: InlineDiffHunk, against base: String) -> (title: String, detail: String) {
        let lines = hunk.lines
        let what: String
        switch hunk.kind {
        case .added: what = lines.count == 1 ? "Line \(lines.lowerBound + 1) is removed" : "Lines \(lines.lowerBound + 1)–\(lines.upperBound) are removed"
        case .deleted:
            what = hunk.removed.count == 1 ? "The removed line comes back" : "The \(hunk.removed.count) removed lines come back"
        case .modified:
            what =
                lines.count == 1
                ? "Line \(lines.lowerBound + 1) goes back to \(base)'s text"
                : "Lines \(lines.lowerBound + 1)–\(lines.upperBound) go back to \(base)'s text"
        }
        return ("Revert this change?", "\(what). The file is not saved; Undo brings it back.")
    }
}
