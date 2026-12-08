import Foundation

/// A range the editor can fold (EDIT-N10): its header line, which stays
/// shown, and its last line, both 0-based. Folded, every line after the
/// header through `end` is laid out as nothing.
package struct FoldRange: Hashable, Sendable, Comparable {
    package let start: Int
    package let end: Int

    package init(start: Int, end: Int) {
        self.start = start
        self.end = end
    }

    package static func < (a: Self, b: Self) -> Bool { a.start != b.start ? a.start < b.start : a.end > b.end }

    package func contains(line: Int) -> Bool { line >= start && line <= end }
}

/// Code folding, the pure half: where foldable ranges come from and how
/// they are merged, the indentation fallback, and a fold as the characters
/// it hides.
///
/// Three sources, merged by header line in this order — the first that has
/// a range for a line wins it:
/// 1. tree-sitter (`SyntaxDocument.foldRanges`): Helix's `folds.scm` where
///    the pin ships one (HCL, Kotlin, Lua), its `textobjects.scm` functions,
///    classes, tests and comment runs, and any multi-line node in brackets
///    or a block or body under its parent's line (Python's, YAML's);
/// 2. a language server's `textDocument/foldingRange`, for the lines the
///    tree folds nothing at (an import list, a `#region`), or every line
///    where the language has no query;
/// 3. indentation, for plain text and languages with no query.
package enum CodeFolding {
    /// Past this many lines a file offers no folds: its ranges would be read
    /// again at every edit.
    package static let maxLines = 200_000

    /// One range per header line, sorted: tree-sitter's, then the server's
    /// for lines the tree has none at, then — only where there is no tree
    /// query (`tree` nil) — the indentation's for the lines left.
    package static func merge(tree: [FoldRange]?, server: [FoldRange], indentation: () -> [FoldRange]) -> [FoldRange] {
        var byLine: [Int: FoldRange] = [:]
        func add(_ ranges: [FoldRange]) {
            for range in normalize(ranges) where byLine[range.start] == nil { byLine[range.start] = range }
        }
        if let tree {
            add(tree)
            add(server)
        } else {
            add(server)
            add(indentation())
        }
        return byLine.values.sorted()
    }

    /// One range per header line — the smallest that spans more than it
    /// (`if x {` folds its own block, not the `else` after it) — sorted.
    package static func normalize(_ ranges: [FoldRange]) -> [FoldRange] {
        var byLine: [Int: FoldRange] = [:]
        for range in ranges where range.end > range.start && range.start >= 0 {
            if let kept = byLine[range.start], kept.end <= range.end { continue }
            byLine[range.start] = range
        }
        return byLine.values.sorted()
    }

    // MARK: Indentation

    /// Each line with deeper lines under it folds them, VS Code's
    /// fallback: blank lines belong to the block around them, never end
    /// it, and are not its last line; a line that opens with a closing
    /// bracket at the header's depth (`}`, `])`) ends the block and is
    /// folded with it.
    package static func indentation(in text: NSString, lineStarts: [Int], tabWidth: Int = 4) -> [FoldRange] {
        guard lineStarts.count <= maxLines else { return [] }
        struct Open {
            let line: Int
            let indent: Int
            var last: Int
        }
        var ranges: [FoldRange] = []
        var stack: [Open] = []
        let count = lineStarts.count
        let length = text.length
        for line in 0..<count {
            guard let (indent, first) = lineIndent(text, from: lineStarts[line], to: line + 1 < count ? lineStarts[line + 1] : length, tabWidth: tabWidth)
            else { continue }
            let closer = isCloser(first)
            while let top = stack.last, top.indent >= indent {
                stack.removeLast()
                var end = top.last
                if top.indent == indent, closer, end > top.line { end = line }
                if end > top.line { ranges.append(FoldRange(start: top.line, end: end)) }
                if !stack.isEmpty { stack[stack.count - 1].last = max(stack[stack.count - 1].last, end) }
            }
            if !stack.isEmpty { stack[stack.count - 1].last = line }
            stack.append(Open(line: line, indent: indent, last: line))
        }
        while let top = stack.popLast() {
            if top.last > top.line { ranges.append(FoldRange(start: top.line, end: top.last)) }
            if !stack.isEmpty { stack[stack.count - 1].last = max(stack[stack.count - 1].last, top.last) }
        }
        return ranges.sorted()
    }

    /// A line's indent in columns and its first character; nil when blank.
    private static func lineIndent(_ text: NSString, from start: Int, to end: Int, tabWidth: Int) -> (Int, unichar)? {
        var column = 0
        var i = start
        let tab = max(1, tabWidth)
        while i < end {
            let unit = text.character(at: i)
            switch unit {
            case 0x20: column += 1
            case 0x09: column += tab - column % tab
            case 0x0A, 0x0D: return nil
            default: return (column, unit)
            }
            i += 1
        }
        return nil
    }

    private static func isCloser(_ unit: unichar) -> Bool { unit == 0x7D || unit == 0x5D || unit == 0x29 }

    // MARK: A language server's

    /// `textDocument/foldingRange`'s answer (line numbers) as ranges: a
    /// server ends a brace block on the line before its `}` (VS Code
    /// shows the brace), so a next line that is only a closing bracket at
    /// the header's depth is folded too, as the tree's ranges are.
    package static func serverRanges(_ raw: [(start: Int, end: Int)], in text: NSString, lineStarts: [Int], tabWidth: Int = 4) -> [FoldRange] {
        let count = lineStarts.count
        let length = text.length
        func indent(_ line: Int) -> (Int, unichar)? {
            guard line >= 0, line < count else { return nil }
            return lineIndent(text, from: lineStarts[line], to: line + 1 < count ? lineStarts[line + 1] : length, tabWidth: tabWidth)
        }
        var ranges: [FoldRange] = []
        for (start, end) in raw where start >= 0 && end > start && end < count {
            var last = end
            if let header = indent(start), let next = indent(end + 1), isCloser(next.1), next.0 <= header.0 { last = end + 1 }
            ranges.append(FoldRange(start: start, end: last))
        }
        return ranges
    }

    // MARK: Folds as characters

    /// The characters a fold of `range` hides: every line after its header
    /// through its last, line breaks included. Nil when the text has no
    /// such lines.
    package static func hiddenRange(of range: FoldRange, lineStarts: [Int], length: Int) -> NSRange? {
        guard range.start >= 0, range.end > range.start, range.start + 1 < lineStarts.count else { return nil }
        let from = lineStarts[range.start + 1]
        let to = range.end + 1 < lineStarts.count ? lineStarts[range.end + 1] : length
        guard to > from, to <= length else { return nil }
        return NSRange(location: from, length: to - from)
    }

    /// The innermost range around `line` — its own when it is a header.
    package static func innermost(containing line: Int, in ranges: [FoldRange]) -> FoldRange? {
        var best: FoldRange?
        for range in ranges where range.contains(line: line) {
            if let current = best, current.end - current.start <= range.end - range.start { continue }
            best = range
        }
        return best
    }

    /// Each range's depth, 1 for one inside no other — Fold Level N's.
    package static func levels(of ranges: [FoldRange]) -> [Int] {
        let sorted = ranges.sorted()
        var levels: [FoldRange: Int] = [:]
        var stack: [FoldRange] = []
        for range in sorted {
            // Sorted by start: the top holds this one if it ends no earlier.
            while let top = stack.last, top.end < range.end { stack.removeLast() }
            levels[range] = stack.count + 1
            stack.append(range)
        }
        return ranges.map { levels[$0] ?? 1 }
    }

    /// The gutter's chevrons for lines `lines` (0-based): every folded
    /// header, and — while the pointer is over the gutter (Zed's and VS
    /// Code's "on hover") — every foldable one. True: folded.
    package static func chevrons(foldable: [FoldRange], folded: Set<Int>, lines: Range<Int>, hovering: Bool) -> [(line: Int, folded: Bool)] {
        var marks: [Int: Bool] = [:]
        for line in folded where lines.contains(line) { marks[line] = true }
        if hovering {
            for range in foldable where lines.contains(range.start) && marks[range.start] == nil { marks[range.start] = false }
        }
        return marks.keys.sorted().map { ($0, marks[$0]!) }
    }
}

/// A buffer's folds (EDIT-N10): each the characters it hides, kept while
/// the buffer is open. Ranges, moved by every edit the buffer notes
/// (`edit`) — not an attribute, which the syntax painter and every theme
/// change set again over the whole text. Nested folds are kept: unfolding
/// the outer one leaves the inner folded. Read by the layout delegate
/// (`EditorLineHeight`) on the main thread.
package final class EditorFolds: @unchecked Sendable {
    /// Sorted by location, the longer first at one location.
    package private(set) var folds: [NSRange] = []
    /// Their union: sorted, disjoint — what is laid out as nothing.
    package private(set) var hidden: [NSRange] = []
    /// Bumped at every change.
    package private(set) var version = 0

    package init() {}

    package var isEmpty: Bool { folds.isEmpty }

    /// Adds a fold; one hiding the same characters is not added twice.
    package func add(_ range: NSRange) {
        guard range.length > 0, !folds.contains(range) else { return }
        folds.append(range)
        changed()
    }

    package func remove(_ ranges: [NSRange]) {
        let before = folds.count
        folds.removeAll { ranges.contains($0) }
        if folds.count != before { changed() }
    }

    package func removeAll() {
        guard !folds.isEmpty else { return }
        folds = []
        changed()
    }

    /// Whether the character at `index` is hidden.
    package func isHidden(_ index: Int) -> Bool { hiddenRange(containing: index) != nil }

    /// The hidden run holding `index`.
    package func hiddenRange(containing index: Int) -> NSRange? {
        var low = 0
        var high = hidden.count
        while low < high {
            let middle = (low + high) / 2
            if NSMaxRange(hidden[middle]) <= index { low = middle + 1 } else { high = middle }
        }
        guard low < hidden.count, hidden[low].location <= index else { return nil }
        return hidden[low]
    }

    /// Whether every character of `range` is hidden (a line laid out as nothing).
    package func hidesAll(of range: NSRange) -> Bool {
        guard range.length > 0, let run = hiddenRange(containing: range.location) else { return false }
        return NSMaxRange(run) >= NSMaxRange(range)
    }

    /// The folds a caret or a selection's end at `index` would be inside:
    /// from their first hidden character up to, not at, their end.
    package func folds(containing index: Int) -> [NSRange] {
        folds.filter { index >= $0.location && index < NSMaxRange($0) }
    }

    /// The folds whose header line ends just before them at `lineEnd` —
    /// the header's line break is `lineEnd`, the fold starting after it.

    /// The text changed `oldLength` characters at `location` into
    /// `newLength`: folds before it move, folds after it stay, and a fold
    /// the edit touches — inside, over its first character, or over its
    /// header's line break — is unfolded, as is any no longer whole lines
    /// of `text` (the text after the edit). The unfolded, in `text`'s
    /// characters, to be laid out again.
    @discardableResult
    package func edit(location: Int, oldLength: Int, newLength: Int, in text: NSString) -> [NSRange] {
        guard !folds.isEmpty else { return [] }
        let delta = newLength - oldLength
        let editEnd = location + oldLength
        var kept: [NSRange] = []
        var dropped: [NSRange] = []
        for fold in folds {
            if editEnd < fold.location {
                kept.append(NSRange(location: fold.location + delta, length: fold.length))
            } else if location >= NSMaxRange(fold) {
                kept.append(fold)
            } else {
                let start = min(fold.location, location)
                dropped.append(NSRange(location: start, length: max(0, max(NSMaxRange(fold) + delta, location + newLength) - start)))
            }
        }
        let length = text.length
        var whole: [NSRange] = []
        for fold in kept {
            let end = NSMaxRange(fold)
            let aligned =
                fold.length > 0 && fold.location > 0 && end <= length && text.character(at: fold.location - 1) == 0x0A
                && (end == length || text.character(at: end - 1) == 0x0A)
            if aligned { whole.append(fold) } else { dropped.append(NSRange(location: min(fold.location, length), length: max(0, min(end, length) - min(fold.location, length)))) }
        }
        let changedAny = whole != folds
        folds = whole
        if changedAny || !dropped.isEmpty { changed() }
        return dropped.map { NSIntersectionRange($0, NSRange(location: 0, length: length)) }
    }

    private func changed() {
        folds.sort { $0.location != $1.location ? $0.location < $1.location : $0.length > $1.length }
        var union: [NSRange] = []
        for fold in folds {
            if let last = union.last, fold.location <= NSMaxRange(last) {
                union[union.count - 1] = NSUnionRange(last, fold)
            } else {
                union.append(fold)
            }
        }
        hidden = union
        version += 1
    }
}
