import Foundation

/// Sticky headers (EDIT-N10), the pure half: which lines stay at the top of
/// the editor while the text under them scrolls — the header of every block
/// the top of the viewport is inside, outermost first, as VS Code's and
/// Zed's sticky scroll.
///
/// A block is read off the indentation, VS Code's own fallback: a line and
/// the deeper lines under it. Nothing is parsed and no language server is
/// asked — neither the grammars' tags (none for YAML, HCL or Swift) nor a
/// server's outline (there only while one runs) says where a block ends in
/// every file, and the indentation does, the same way in each.
package enum StickyScroll {
    /// A header line and the last line under it, both 0-based.
    package struct Scope: Equatable, Sendable {
        package let header: Int
        package let end: Int
        /// The scope around this one, an index into the same list.
        package let parent: Int?

        package init(header: Int, end: Int, parent: Int?) {
            self.header = header
            self.end = end
            self.parent = parent
        }
    }

    /// What is pinned: the header lines, outermost first, and how far the
    /// last one is pushed up by its block's end (0, or down to -1, in rows).
    package struct Pinned: Equatable, Sendable {
        package var lines: [Int] = []
        package var lastOffset: Double = 0

        package init(lines: [Int] = [], lastOffset: Double = 0) {
            self.lines = lines
            self.lastOffset = lastOffset
        }

        /// The pinned lines' height, in rows.
        package var rows: Double { lines.isEmpty ? 0 : Double(lines.count) + lastOffset }
    }

    /// Past this many lines a file has no sticky headers: its blocks are
    /// read again at every edit.
    package static let maxLines = 200_000

    /// How many lines may be pinned in a pane `rows` lines tall: `most`, and
    /// never more than a quarter of the pane.
    package static func limit(rows: Int, most: Int = 5) -> Int {
        max(0, min(most, rows / 4))
    }

    /// The blocks of `text`, in the order of their headers. A blank line
    /// belongs to the block around it; a line that opens with a closing
    /// bracket at its opener's depth (`) {`, `} else {`, the last `}`)
    /// continues the opener's block rather than starting one, so a
    /// signature broken over lines pins its first line. `dashItems`: a
    /// YAML sequence's `- ` is half a level deeper than its column, so a
    /// list written at its key's own column (kubectl's way) is the key's.
    package static func scopes(in text: NSString, lineStarts: [Int], tabWidth: Int = 4, dashItems: Bool = false) -> [Scope] {
        struct Entry {
            let header: Int
            let indent: Int
            /// The last deeper line, and the last line of all (closers too).
            var end: Int
            var last: Int
            let parent: Int?
        }
        let length = text.length
        let count = lineStarts.count
        let tab = max(1, tabWidth)
        var entries: [Entry] = []
        var stack: [Int] = []
        func pop() {
            let closed = entries[stack.removeLast()]
            guard let top = stack.last else { return }
            entries[top].end = max(entries[top].end, closed.last)
            entries[top].last = max(entries[top].last, closed.last)
        }
        for line in 0..<count {
            let start = lineStarts[line]
            let end = line + 1 < count ? lineStarts[line + 1] : length
            guard start < end, end <= length else { continue }
            var column = 0
            var first: unichar = 0
            var i = start
            while i < end {
                let unit = text.character(at: i)
                if unit == 0x20 {
                    column += 1
                } else if unit == 0x09 {
                    column += tab - column % tab
                } else {
                    if unit != 0x0A && unit != 0x0D { first = unit }
                    break
                }
                i += 1
            }
            guard first != 0 else { continue }
            var indent = column * 2
            if dashItems, first == 0x2D {
                let next: unichar = i + 1 < end ? text.character(at: i + 1) : 0x0A
                if next == 0x20 || next == 0x0A || next == 0x0D { indent += 1 }
            }
            let closer = first == 0x29 || first == 0x5D || first == 0x7D
            while let top = stack.last, entries[top].indent > indent || (entries[top].indent == indent && !closer) { pop() }
            if let top = stack.last {
                if entries[top].indent == indent {
                    // Its opener's closing line: the same block goes on.
                    entries[top].last = line
                    continue
                }
                entries[top].end = line
                entries[top].last = line
            }
            entries.append(Entry(header: line, indent: indent, end: line, last: line, parent: stack.last))
            stack.append(entries.count - 1)
        }
        while !stack.isEmpty { pop() }
        // Only a line with lines under it is a header. Every scope around
        // one that is has lines under it too, so parents keep their place.
        var place = [Int?](repeating: nil, count: entries.count)
        var scopes: [Scope] = []
        for (index, entry) in entries.enumerated() where entry.end > entry.header {
            place[index] = scopes.count
            scopes.append(Scope(header: entry.header, end: entry.end, parent: entry.parent.flatMap { place[$0] }))
        }
        return scopes
    }

    /// The scopes `line` is in (its own, if it is a header), outermost
    /// first, as indexes into `scopes` — which are in their headers' order.
    package static func chain(of line: Int, in scopes: [Scope]) -> [Int] {
        // The last scope whose header is at or above the line.
        var low = 0
        var high = scopes.count
        while low < high {
            let middle = (low + high) / 2
            if scopes[middle].header <= line { low = middle + 1 } else { high = middle }
        }
        var index: Int? = low > 0 ? low - 1 : nil
        var chain: [Int] = []
        // Bounded: a parent is always an earlier scope.
        var steps = 0
        while let current = index, steps <= scopes.count {
            if scopes[current].end >= line { chain.append(current) }
            index = scopes[current].parent
            steps += 1
        }
        return chain.reversed()
    }

    /// What is pinned with the viewport's top at `top` — a 0-based line and
    /// how far into it the text is scrolled (12.5: half of line 12 is gone)
    /// — and at most `limit` lines. The k-th pinned line is the k-th scope
    /// around the line that would show under it, once that scope's header
    /// has gone above; the last one moves up with its block's end, as the
    /// next block's header arrives.
    package static func pinned(scopes: [Scope], top: Double, limit: Int) -> Pinned {
        var pinned = Pinned()
        var chosen: [Int] = []
        guard top > 0, !scopes.isEmpty else { return pinned }
        while chosen.count < limit {
            let edge = top + Double(chosen.count)
            let around = chain(of: Int(edge.rounded(.down)), in: scopes).filter { Double(scopes[$0].header) < edge }
            guard around.count > chosen.count, Array(around.prefix(chosen.count)) == chosen else { break }
            let index = around[chosen.count]
            chosen.append(index)
            pinned.lines.append(scopes[index].header)
            let room = Double(scopes[index].end + 1) - edge
            if room < 1 {
                pinned.lastOffset = room - 1
                break
            }
        }
        return pinned
    }

    /// Where the viewport's top goes so that `line` shows just under the
    /// lines pinned over it: the fewest rows above it that what is then
    /// pinned fits in.
    package static func top(revealing line: Int, scopes: [Scope], limit: Int) -> Double {
        for above in 0...max(0, limit) {
            let top = max(0, Double(line - above))
            if pinned(scopes: scopes, top: top, limit: limit).rows.rounded(.up) <= Double(above) { return top }
        }
        return max(0, Double(line - max(0, limit)))
    }
}

/// The rows a file's lines take with some folded (EDIT-N10): a folded line
/// takes none, so the sticky headers count rows, not lines — a folded
/// block's header is never pinned (its block shows nothing), and a block
/// around a fold ends as many rows earlier as it hides.
package struct FoldedRows: Equatable, Sendable {
    /// The hidden lines, 0-based: sorted, disjoint.
    package let hidden: [ClosedRange<Int>]

    package init(hidden: [ClosedRange<Int>] = []) { self.hidden = hidden }

    /// The hidden lines of the hidden characters `runs` (`EditorFolds.hidden`).
    package init(runs: [NSRange], lineStarts: [Int]) {
        var lines: [ClosedRange<Int>] = []
        for run in runs where run.length > 0 {
            let first = LineIndex.line(of: run.location, in: lineStarts) - 1
            let last = LineIndex.line(of: NSMaxRange(run) - 1, in: lineStarts) - 1
            guard last >= first else { continue }
            if let previous = lines.last, previous.upperBound + 1 >= first {
                lines[lines.count - 1] = previous.lowerBound...max(previous.upperBound, last)
            } else {
                lines.append(first...last)
            }
        }
        hidden = lines
    }

    package var isEmpty: Bool { hidden.isEmpty }

    /// The row line `line` is on; a hidden line is on its fold's header's.
    package func row(of line: Int) -> Int {
        var row = line
        for run in hidden {
            if run.upperBound < line {
                row -= run.count
            } else if run.lowerBound <= line {
                row -= line - run.lowerBound + 1
                break
            } else {
                break
            }
        }
        return max(0, row)
    }

    /// The line row `row` shows.
    package func line(of row: Int) -> Int {
        var line = row
        for run in hidden where run.lowerBound <= line { line += run.count }
        return line
    }

    /// `scopes` in rows: a scope inside a fold, or whose lines under its
    /// header are all folded, is none.
    package func scopes(_ scopes: [StickyScroll.Scope]) -> [StickyScroll.Scope] {
        guard !hidden.isEmpty else { return scopes }
        func isHidden(_ line: Int) -> Bool {
            var low = 0
            var high = hidden.count
            while low < high {
                let middle = (low + high) / 2
                if hidden[middle].upperBound < line { low = middle + 1 } else { high = middle }
            }
            return low < hidden.count && hidden[low].contains(line)
        }
        var place = [Int?](repeating: nil, count: scopes.count)
        var result: [StickyScroll.Scope] = []
        for (index, scope) in scopes.enumerated() {
            guard !isHidden(scope.header) else { continue }
            let header = row(of: scope.header)
            let end = row(of: scope.end)
            guard end > header else { continue }
            // The nearest scope around it that is kept.
            var parent = scope.parent
            var steps = 0
            while let current = parent, place[current] == nil, steps <= scopes.count {
                parent = scopes[current].parent
                steps += 1
            }
            place[index] = result.count
            result.append(StickyScroll.Scope(header: header, end: end, parent: parent.flatMap { place[$0] }))
        }
        return result
    }
}
