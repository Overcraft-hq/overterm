import Foundation

/// One row of a pane's grid as copy mode read it: its characters and the
/// columns they start at, a wide one taking two.
package struct CopyRow: Equatable, Sendable {
    package let text: String
    /// The line goes on in the row below: it was wrapped, not ended.
    package let wraps: Bool
    package let characters: [Character]
    /// Where each character starts, and one past the last one's end.
    package let columns: [Int]

    package init(_ text: String, wraps: Bool = false) {
        self.text = text
        self.wraps = wraps
        characters = Array(text)
        var column = 0
        var columns = [0]
        columns.reserveCapacity(characters.count + 1)
        for character in characters {
            column += Self.width(of: character)
            columns.append(column)
        }
        self.columns = columns
    }

    package static func == (a: CopyRow, b: CopyRow) -> Bool { a.text == b.text && a.wraps == b.wraps }

    /// Nothing written but spaces.
    package var isBlank: Bool { characters.allSatisfy(\.isWhitespace) }

    /// The character `column` falls on; past the end, the last one; nil in an empty row.
    package func index(at column: Int) -> Int? {
        guard !characters.isEmpty else { return nil }
        var low = 0
        var high = characters.count - 1
        while low < high {
            let middle = (low + high + 1) / 2
            if columns[middle] <= column { low = middle } else { high = middle - 1 }
        }
        return low
    }

    /// How many cells a character takes: two for East Asian wide ones and emoji.
    package static func width(of character: Character) -> Int {
        guard let first = character.unicodeScalars.first else { return 1 }
        if first.value < 0x1100 { return character.unicodeScalars.contains { $0.value == 0xFE0F } ? 2 : 1 }
        if first.properties.isEmojiPresentation || character.unicodeScalars.dropFirst().contains(where: { $0.value == 0xFE0F }) { return 2 }
        switch first.value {
        case 0x1100...0x115F, 0x2E80...0x303E, 0x3041...0x33FF, 0x3400...0x4DBF, 0x4E00...0x9FFF, 0xA000...0xA4CF, 0xA960...0xA97F, 0xAC00...0xD7A3,
            0xF900...0xFAFF, 0xFE10...0xFE19, 0xFE30...0xFE6F, 0xFF00...0xFF60, 0xFFE0...0xFFE6, 0x20000...0x3FFFD:
            return 2
        default: return 1
        }
    }
}

/// The pane under copy mode, as libghostty lets it be read: the rows on
/// screen, and which row of the whole is at their top.
@MainActor
package protocol CopyModeScreen: AnyObject {
    var copyGrid: (columns: Int, rows: Int) { get }
    /// Every row there is and the one at the top of the view, as last
    /// reported — a frame behind what is there now.
    var copyScrollbar: (total: Int, offset: Int) { get }
    /// The rows on screen now, top to bottom.
    func copyRows() -> [CopyRow]
    /// Puts row `row` at the top, at once; the last screenful follows the output.
    func copyScroll(toRow row: Int)
    /// Whether anything the pane holds has `needle` in it.
    func copyContains(_ needle: String, matchingCase: Bool) -> Bool
}

/// A key as copy mode reads it — vim's, and the arrows.
package enum CopyModeKey: Equatable, Sendable {
    case left, right, up, down
    case word(big: Bool), back(big: Bool), end(big: Bool)
    case lineStart, lineText, lineEnd
    case g, bottom, viewTop, viewMiddle, viewBottom
    case halfUp, halfDown, pageUp, pageDown
    case paragraphUp, paragraphDown
    case select, selectLines, swapEnds
    case search(forward: Bool), next, previous
    case digit(Int)
    case copy, leave

    /// By what the key types, so it follows the layout; the arrows and
    /// their like by code. A key with ⌘ is only ⌘C and ⌘F, the rest the menus'.
    package init?(keyCode: UInt16, characters: String, ignoringModifiers: String, control: Bool, command: Bool) {
        if command {
            switch ignoringModifiers.lowercased() {
            case "c": self = .copy
            case "f": self = .search(forward: true)
            default: return nil
            }
            return
        }
        if control {
            switch ignoringModifiers.lowercased() {
            case "u": self = .halfUp
            case "d": self = .halfDown
            case "b": self = .pageUp
            case "f": self = .pageDown
            case "c", "[": self = .leave
            default: return nil
            }
            return
        }
        switch keyCode {
        case 123: self = .left
        case 124: self = .right
        case 125: self = .down
        case 126: self = .up
        case 115: self = .lineStart
        case 119: self = .lineEnd
        case 116: self = .pageUp
        case 121: self = .pageDown
        case 36, 76: self = .copy
        case 53: self = .leave
        default:
            switch characters {
            case "h": self = .left
            case "l": self = .right
            case "j": self = .down
            case "k": self = .up
            case "w": self = .word(big: false)
            case "W": self = .word(big: true)
            case "b": self = .back(big: false)
            case "B": self = .back(big: true)
            case "e": self = .end(big: false)
            case "E": self = .end(big: true)
            case "^": self = .lineText
            case "$": self = .lineEnd
            case "g": self = .g
            case "G": self = .bottom
            case "H": self = .viewTop
            case "M": self = .viewMiddle
            case "L": self = .viewBottom
            case "{": self = .paragraphUp
            case "}": self = .paragraphDown
            case "v", " ": self = .select
            case "V": self = .selectLines
            case "o": self = .swapEnds
            case "/": self = .search(forward: true)
            case "?": self = .search(forward: false)
            case "n": self = .next
            case "N": self = .previous
            case "y": self = .copy
            case "q": self = .leave
            default:
                guard characters.count == 1, let digit = characters.first?.wholeNumberValue, characters.first?.isASCII == true else { return nil }
                self = .digit(digit)
            }
        }
    }
}

/// Copy mode over one pane: a cursor and a selection of its own.
///
/// libghostty 1.4 has no way to set a selection from outside, or to draw
/// one: this keeps its own, over what it can do — read the rows on screen,
/// and put a row at the top of it. Two things follow.
///
/// The view is held still by its rows, not by their number: output may
/// scroll them on, and a full scrollback drops rows off its top, which
/// renumbers every one left. `settle` finds the rows it last saw and
/// numbers from there. And a selection is the text read as it was walked
/// over, so what is copied is what was on screen, whatever went since.
///
/// Rows are named here by a number of their own, that no trim changes.
@MainActor
package final class CopyModeSession {
    package struct Position: Equatable, Comparable, Sendable {
        package var row: Int
        package var column: Int

        package init(row: Int, column: Int) {
            self.row = row
            self.column = column
        }

        package static func < (a: Position, b: Position) -> Bool { (a.row, a.column) < (b.row, b.column) }
    }

    package enum Selecting: Equatable, Sendable { case characters, lines }

    package enum Outcome: Equatable, Sendable {
        case stayed
        /// Nothing to do it on; `said` has why, when there is something to say.
        case refused
        case copied(String)
        case left
    }

    private unowned let screen: any CopyModeScreen
    private var grid: (columns: Int, rows: Int)
    /// The row at the top of the view, as the scrollback numbers it now.
    private var top: Int
    private var total: Int
    /// Ours = the scrollback's + `shift`: what trims have dropped so far.
    private var shift = 0
    private var rows: [Int: CopyRow] = [:]
    /// Rows only ever read as a view's last: whether they wrap isn't known.
    private var unsure: Set<Int> = []

    package private(set) var cursor = Position(row: 0, column: 0)
    /// The column ↑↓ keep to over shorter rows.
    private var wantedColumn: Int?
    package private(set) var anchor: Position?
    package private(set) var selecting: Selecting?
    private var count = 0
    private var pendingG = false
    /// Where the view was: its top row, or the bottom, following the output.
    private let home: Int?

    /// The needle being typed, and which way it goes.
    package private(set) var typing: (needle: String, forward: Bool)?
    package private(set) var needle = ""
    private var searchesForward = true
    /// A word on what just happened, until the next key.
    package private(set) var said: String?

    /// `cursor`: where to begin, a row and column of the view.
    package init(screen: any CopyModeScreen, cursor: (row: Int, column: Int)?) {
        self.screen = screen
        grid = screen.copyGrid
        let bar = screen.copyScrollbar
        total = max(bar.total, grid.rows)
        top = min(max(bar.offset, 0), max(total - grid.rows, 0))
        home = top >= total - grid.rows ? nil : top
        load(screen.copyRows())
        let row = cursor.map { min(max($0.row, 0), grid.rows - 1) } ?? lastWritten
        place(row: viewTop + row, column: cursor?.column ?? 0)
    }

    // MARK: What is drawn

    /// The row at the top of the view.
    package var viewTop: Int { top + shift }
    package var rowsInView: Range<Int> { viewTop..<viewTop + grid.rows }

    /// The cells the cursor covers, on its row.
    package var cursorColumns: Range<Int> {
        guard let row = rows[cursor.row], let index = row.index(at: cursor.column) else { return 0..<1 }
        return row.columns[index]..<max(row.columns[index + 1], row.columns[index] + 1)
    }

    /// The selected cells of `row`; an empty row shows one.
    package func selected(in row: Int) -> Range<Int>? {
        guard let (from, to) = ends, (from.row...to.row).contains(row) else { return nil }
        if selecting == .lines { return 0..<grid.columns }
        let start = row == from.row ? from.column : 0
        let end = row == to.row ? endColumn(of: to) : grid.columns
        return start..<max(end, start + 1)
    }

    /// Where the needle is on `row`.
    package func matches(in row: Int) -> [Range<Int>] {
        guard !needle.isEmpty, let row = rows[row] else { return [] }
        return ranges(in: row.text).map { row.columns[$0.lowerBound]..<row.columns[$0.upperBound] }
    }

    /// The row the cursor is on, as text.
    package var cursorLine: String? { rows[cursor.row]?.text }

    /// Whether anything is selected.
    package var hasSelection: Bool { anchor != nil }
    package var selectedRowCount: Int { ends.map { $0.to.row - $0.from.row + 1 } ?? 0 }

    // MARK: Keys

    package func press(_ key: CopyModeKey) -> Outcome {
        said = nil
        settle()
        if case .digit(let digit) = key {
            pendingG = false
            if digit > 0 || count > 0 {
                count = min(count * 10 + digit, 100_000)
            } else {
                move(to: Position(row: cursor.row, column: 0))
            }
            return .stayed
        }
        let times = max(count, 1)
        let counted = count > 0
        count = 0
        let secondG = pendingG && key == .g
        pendingG = false
        switch key {
        case .digit: break
        case .left: for _ in 0..<times where !stepColumn(by: -1) { break }
        case .right: for _ in 0..<times where !stepColumn(by: 1) { break }
        case .up: moveRows(by: -times)
        case .down: moveRows(by: times)
        case .word(let big): repeated(times) { self.wordStart(after: $0, big: big) }
        case .back(let big): repeated(times) { self.wordStart(before: $0, big: big) }
        case .end(let big): repeated(times) { self.wordEnd(after: $0, big: big) }
        case .lineStart: move(to: Position(row: cursor.row, column: 0))
        case .lineText:
            let row = row(at: cursor.row)
            let index = row?.characters.firstIndex { !$0.isWhitespace } ?? 0
            move(to: Position(row: cursor.row, column: row?.columns[index] ?? 0))
        case .lineEnd:
            move(to: Position(row: cursor.row, column: lastColumn(of: cursor.row)))
            wantedColumn = .max
        case .g:
            guard secondG else {
                pendingG = true
                return .stayed
            }
            show(first)
            place(row: first, column: 0)
        case .bottom:
            show(last)
            place(row: viewTop + lastWritten, column: 0)
        case .viewTop: place(row: min(viewTop + (counted ? times - 1 : 0), viewTop + grid.rows - 1), column: 0)
        case .viewMiddle: place(row: viewTop + lastWritten / 2, column: 0)
        case .viewBottom: place(row: viewTop + lastWritten, column: 0)
        case .halfUp: scroll(by: -times * max(grid.rows / 2, 1))
        case .halfDown: scroll(by: times * max(grid.rows / 2, 1))
        case .pageUp: scroll(by: -times * max(grid.rows - 2, 1))
        case .pageDown: scroll(by: times * max(grid.rows - 2, 1))
        case .paragraphUp: repeated(times) { Position(row: self.blankRow(from: $0.row, step: -1), column: 0) }
        case .paragraphDown: repeated(times) { Position(row: self.blankRow(from: $0.row, step: 1), column: 0) }
        case .select: select(.characters)
        case .selectLines: select(.lines)
        case .swapEnds:
            guard let anchor else { return .refused }
            self.anchor = cursor
            show(anchor.row)
            place(row: anchor.row, column: anchor.column)
        case .search(let forward): typing = ("", forward)
        case .next: return find(forward: searchesForward, times: times)
        case .previous: return find(forward: !searchesForward, times: times)
        case .copy:
            guard anchor != nil else {
                said = "Nothing selected: v selects, V whole lines"
                return .refused
            }
            let text = selectedText(whole: true)
            guard !text.isEmpty else {
                said = "Nothing written there"
                return .refused
            }
            return .copied(text)
        case .leave: return .left
        }
        return .stayed
    }

    /// The pointer put the cursor on a cell of the view, or drags to it.
    package func point(row: Int, column: Int, dragging: Bool) {
        said = nil
        settle()
        if dragging {
            if anchor == nil {
                anchor = cursor
                selecting = .characters
            }
        } else {
            anchor = nil
            selecting = nil
        }
        place(row: viewTop + min(max(row, 0), grid.rows - 1), column: max(column, 0))
        prune()
    }

    /// The wheel: the view moves, the cursor only to stay on it.
    package func wheel(by lines: Int) {
        settle()
        show(viewTop + lines + (lines > 0 ? grid.rows - 1 : 0))
        place(row: min(max(cursor.row, viewTop), viewTop + grid.rows - 1), column: wantedColumn ?? cursor.column)
    }

    // MARK: Typing a needle

    package func type(_ text: String) {
        guard typing != nil else { return }
        said = nil
        typing?.needle += text.filter { !$0.isNewline && $0 != "\t" }
    }

    package func deleteTyped() {
        guard typing?.needle.isEmpty == false else { return cancelTyping() }
        typing?.needle.removeLast()
    }

    package func cancelTyping() { typing = nil }

    /// Return: the needle searched for; an empty one is the last again.
    package func searchTyped() -> Outcome {
        guard let typed = typing else { return .refused }
        typing = nil
        if !typed.needle.isEmpty { needle = typed.needle }
        searchesForward = typed.forward
        guard !needle.isEmpty else { return .stayed }
        settle()
        return find(forward: typed.forward, times: 1)
    }

    // MARK: What is selected

    /// The two ends in reading order.
    private var ends: (from: Position, to: Position)? {
        guard let anchor else { return nil }
        return anchor <= cursor ? (anchor, cursor) : (cursor, anchor)
    }

    /// What is selected: a wrapped line whole again, each line's trailing
    /// blanks gone, no line break at the end — pasted into a shell, one
    /// would run it. `whole`: V's lines from their first row to their last,
    /// read if they are off screen.
    package func selectedText(whole: Bool = false) -> String {
        guard var (from, to) = ends else { return "" }
        if selecting == .lines {
            from.column = 0
            to.column = .max
            func goesOn(_ row: Int) -> Bool { whole ? wraps(row) : rows[row]?.wraps == true }
            while from.row > first, goesOn(from.row - 1) { from.row -= 1 }
            while to.row < last, goesOn(to.row) { to.row += 1 }
            if whole { _ = self.row(at: to.row) }
        }
        var lines: [String] = []
        var line = ""
        for at in from.row...to.row {
            if let row = rows[at], !row.characters.isEmpty {
                let start = at == from.row ? row.characters.indices.first { row.columns[$0 + 1] > from.column } ?? row.characters.count : 0
                let end = at == to.row ? (row.index(at: to.column) ?? -1) + 1 : row.characters.count
                if start < end { line += String(row.characters[start..<end]) }
            }
            if at < to.row, rows[at]?.wraps == true { continue }
            while line.last == " " { line.removeLast() }
            lines.append(line)
            line = ""
        }
        return lines.joined(separator: "\n")
    }

    private func select(_ kind: Selecting) {
        if selecting == kind {
            anchor = nil
            selecting = nil
            prune()
        } else {
            if anchor == nil { anchor = cursor }
            selecting = kind
        }
    }

    private func endColumn(of position: Position) -> Int {
        guard let row = rows[position.row], let index = row.index(at: position.column) else { return position.column + 1 }
        return max(row.columns[index + 1], position.column + 1)
    }

    // MARK: Moving

    private var first: Int { shift }
    private var last: Int { shift + total - 1 }

    /// The last row of the view with anything on it: below the prompt a
    /// screen is empty.
    private var lastWritten: Int { rowsInView.last { rows[$0]?.isBlank == false }.map { $0 - viewTop } ?? 0 }

    private func lastColumn(of row: Int) -> Int {
        guard let row = self.row(at: row), !row.characters.isEmpty else { return 0 }
        return row.columns[row.characters.count - 1]
    }

    /// The cursor on a row in view, on the character `column` falls on.
    private func place(row: Int, column: Int) {
        let content = rows[row]
        let index = content?.index(at: column)
        cursor = Position(row: row, column: index.map { content!.columns[$0] } ?? 0)
        wantedColumn = nil
    }

    private func move(to position: Position) {
        show(position.row)
        place(row: position.row, column: position.column)
    }

    private func moveRows(by step: Int) {
        let wanted = wantedColumn ?? cursor.column
        move(to: Position(row: min(max(cursor.row + step, first), last), column: wanted))
        wantedColumn = wanted
    }

    /// One character along the row; false at its end.
    private func stepColumn(by step: Int) -> Bool {
        guard let row = rows[cursor.row], let index = row.index(at: cursor.column), row.characters.indices.contains(index + step) else { return false }
        place(row: cursor.row, column: row.columns[index + step])
        return true
    }

    /// The view and the cursor with it, as ⌃U and ⌃D do.
    private func scroll(by step: Int) {
        let wanted = wantedColumn ?? cursor.column
        let line = cursor.row - viewTop
        let from = viewTop
        show(step < 0 ? viewTop + step : viewTop + grid.rows - 1 + step)
        // Nowhere left to scroll: the cursor alone goes on.
        let row = viewTop == from ? min(max(cursor.row + step, viewTop), viewTop + max(lastWritten, line)) : viewTop + line
        place(row: row, column: wanted)
        wantedColumn = wanted
    }

    private func repeated(_ times: Int, _ step: (Position) -> Position) {
        let found = looking {
            var at = cursor
            for _ in 0..<times {
                let next = step(at)
                if next == at { break }
                at = next
            }
            return at
        }
        move(to: found)
    }

    private func blankRow(from row: Int, step: Int) -> Int {
        var at = row + step
        while at > first, at < last {
            if self.row(at: at)?.isBlank == true, self.row(at: at - step)?.isBlank == false { return at }
            at += step
        }
        return min(max(at, first), last)
    }

    // MARK: Words

    private enum Kind { case blank, word, sign }

    /// A character by its row and place in it; a row that ended is a blank after its last.
    private struct Spot {
        var row: Int
        var index: Int
    }

    private func kind(_ spot: Spot, big: Bool) -> Kind {
        guard let row = row(at: spot.row), spot.index < row.characters.count else { return .blank }
        let character = row.characters[spot.index]
        if character.isWhitespace { return .blank }
        return big || character.isLetter || character.isNumber || character == "_" ? .word : .sign
    }

    private func spot(_ position: Position) -> Spot { Spot(row: position.row, index: row(at: position.row)?.index(at: position.column) ?? 0) }

    private func position(_ spot: Spot) -> Position {
        guard let row = row(at: spot.row), !row.characters.isEmpty else { return Position(row: spot.row, column: 0) }
        return Position(row: spot.row, column: row.columns[min(spot.index, row.characters.count - 1)])
    }

    private func after(_ spot: Spot) -> Spot? {
        let row = row(at: spot.row)
        let length = row?.characters.count ?? 0
        if spot.index + 1 < length { return Spot(row: spot.row, index: spot.index + 1) }
        // The blank a line's end is, but not a wrapped one's.
        if spot.index + 1 == length, !wraps(spot.row) { return Spot(row: spot.row, index: length) }
        return spot.row < last ? Spot(row: spot.row + 1, index: 0) : nil
    }

    private func before(_ spot: Spot) -> Spot? {
        if spot.index > 0 { return Spot(row: spot.row, index: spot.index - 1) }
        guard spot.row > first, let row = row(at: spot.row - 1) else { return nil }
        return Spot(row: spot.row - 1, index: row.wraps ? max(row.characters.count - 1, 0) : row.characters.count)
    }

    private func wordStart(after position: Position, big: Bool) -> Position {
        var at = spot(position)
        let from = kind(at, big: big)
        while from != .blank, kind(at, big: big) == from {
            guard let next = after(at) else { return position }
            at = next
        }
        while kind(at, big: big) == .blank {
            guard let next = after(at) else { return position }
            at = next
        }
        return self.position(at)
    }

    private func wordStart(before position: Position, big: Bool) -> Position {
        guard var at = before(spot(position)) else { return position }
        while kind(at, big: big) == .blank {
            guard let previous = before(at) else { return Position(row: first, column: 0) }
            at = previous
        }
        let kind = kind(at, big: big)
        while let previous = before(at), self.kind(previous, big: big) == kind { at = previous }
        return self.position(at)
    }

    private func wordEnd(after position: Position, big: Bool) -> Position {
        guard var at = after(spot(position)) else { return position }
        while kind(at, big: big) == .blank {
            guard let next = after(at) else { return position }
            at = next
        }
        let kind = kind(at, big: big)
        while let next = after(at), self.kind(next, big: big) == kind { at = next }
        return self.position(at)
    }

    // MARK: Searching

    /// As vim's smartcase: a capital in the needle asks for its case.
    private var matchesCase: Bool { needle.contains(where: \.isUppercase) }

    private func ranges(in text: String) -> [Range<Int>] {
        var found: [Range<Int>] = []
        var from = text.startIndex
        while from < text.endIndex, let hit = text.range(of: needle, options: matchesCase ? [] : .caseInsensitive, range: from..<text.endIndex), !hit.isEmpty {
            let start = text.distance(from: text.startIndex, to: hit.lowerBound)
            found.append(start..<max(start + text.distance(from: hit.lowerBound, to: hit.upperBound), start + 1))
            from = hit.upperBound
        }
        return found
    }

    /// A line's rows at most, as one: longer is binary, not text.
    private static let longestLine = 400

    /// The whole line `row` is in — wrapped rows joined — and where in it the needle is.
    private func hits(around row: Int) -> (rows: ClosedRange<Int>, hits: [Position]) {
        var from = row
        while from > first, row - from < Self.longestLine, self.row(at: from - 1, paging: true)?.wraps == true { from -= 1 }
        var to = from
        var parts: [CopyRow] = []
        while let part = self.row(at: to, paging: true) {
            parts.append(part)
            guard wraps(to), to < last, to - from < 2 * Self.longestLine else { break }
            to += 1
        }
        let hits = ranges(in: parts.map(\.text).joined()).compactMap { range -> Position? in
            var index = range.lowerBound
            for (offset, part) in parts.enumerated() {
                if index < part.characters.count { return Position(row: from + offset, column: part.columns[index]) }
                index -= part.characters.count
            }
            return nil
        }
        return (from...max(to, from), hits)
    }

    private func find(forward: Bool, times: Int) -> Outcome {
        guard !needle.isEmpty else {
            said = "Nothing searched for yet: / searches"
            return .refused
        }
        guard screen.copyContains(needle, matchingCase: matchesCase) else {
            said = "No match for “\(needle)”"
            return .refused
        }
        let start = cursor
        let found = looking {
            var at = cursor
            for _ in 0..<times {
                guard let next = match(from: at, forward: forward) else { break }
                if forward ? next <= at : next >= at { said = forward ? "Went on from the top" : "Went on from the bottom" }
                at = next
            }
            return at
        }
        move(to: found)
        if found == start { said = "No other match" }
        return .stayed
    }

    private func match(from position: Position, forward: Bool) -> Position? {
        let here = hits(around: position.row)
        if let hit = forward ? here.hits.first(where: { $0 > position }) : here.hits.last(where: { $0 < position }) { return hit }
        var row = forward ? here.rows.upperBound + 1 : here.rows.lowerBound - 1
        var turned = false
        while true {
            if row > last || row < first {
                if turned { return nil }
                turned = true
                row = forward ? first : last
            }
            if turned, forward ? row >= here.rows.lowerBound : row <= here.rows.upperBound {
                // All round: the line it began on has the last word.
                return forward ? here.hits.first : here.hits.last
            }
            let line = hits(around: row)
            if let hit = forward ? line.hits.first : line.hits.last { return hit }
            row = forward ? line.rows.upperBound + 1 : line.rows.lowerBound - 1
        }
    }

    // MARK: The rows, and holding the view on them

    /// A row, scrolled to if it isn't at hand. `paging`: a screenful at a
    /// time, for a walk that goes on.
    private func row(at row: Int, paging: Bool = false) -> CopyRow? {
        guard row >= first, row <= last else { return nil }
        if let known = rows[row] { return known }
        if paging { show(min(max(row < viewTop ? row - grid.rows + 1 : row + grid.rows - 1, first), last)) }
        show(row)
        return rows[row]
    }

    /// `look` may scroll to read; the view is put back if what it found is in it.
    private func looking(_ look: () -> Position) -> Position {
        let before = viewTop
        let found = look()
        if viewTop != before, (before..<before + grid.rows).contains(found.row) {
            show(viewTop < before ? before + grid.rows - 1 : before)
        }
        return found
    }

    private func load(_ read: [CopyRow]) {
        for (index, row) in read.enumerated() {
            // Whether the last one wraps can't be seen without the next: what was known stays.
            let at = viewTop + index
            if index == read.count - 1, !row.wraps, at < last {
                if rows[at]?.text == row.text, !unsure.contains(at) { continue }
                unsure.insert(at)
            } else {
                unsure.remove(at)
            }
            rows[at] = row
        }
    }

    /// Whether `row`'s line goes on below it, the row below brought in to tell.
    private func wraps(_ row: Int) -> Bool {
        guard row < last, let known = self.row(at: row) else { return false }
        guard unsure.contains(row) else { return known.wraps }
        show(row)
        show(row + 1)
        return rows[row]?.wraps == true
    }

    /// Only a selection needs the rows off screen.
    private func prune() {
        guard anchor == nil else { return }
        let view = rowsInView
        rows = rows.filter { view.contains($0.key) }
        unsure.formIntersection(view)
    }

    /// Brings `row` into view, by as little as does it. With a selection
    /// it walks there a screen at a time, each overlapping the last: every
    /// row passed is one that will be copied.
    private func show(_ row: Int) {
        let bottom = max(total - grid.rows, 0)
        while true {
            let line = min(max(row, first), last)
            guard !rowsInView.contains(line) else { break }
            var target = line < viewTop ? line - shift : line - shift - grid.rows + 1
            if anchor != nil {
                let step = max(grid.rows - 2, 1)
                target = min(max(target, top - step), top + step)
            }
            target = min(max(target, 0), bottom)
            guard target != top else { break }
            top = target
            screen.copyScroll(toRow: top)
            let read = screen.copyRows()
            // Rows known from the last screen that aren't where they should
            // be: the scrollback dropped some since it was last reported.
            if score(read) < Self.same, let found = locate() {
                shift += top - found.top
                total = max(total - (top - found.top), grid.rows)
                top = found.top
                load(found.rows)
            } else {
                load(read)
            }
            prune()
        }
    }

    /// How much of what is written in the view as last seen is in `read`: 1 is all of it.
    private func score(_ read: [CopyRow]) -> Double {
        var written = 0
        var same = 0
        for (index, row) in read.enumerated() {
            guard let known = rows[viewTop + index], !known.isBlank else { continue }
            written += 1
            if known.text == row.text { same += 1 }
        }
        return written == 0 ? 1 : Double(same) / Double(written)
    }
    /// Enough of a screen to be the same one: a program may have redrawn some of it.
    private static let same = 0.6

    /// The rows last seen in this view, looked for above it: where they
    /// went when the scrollback dropped rows off its top.
    private func locate() -> (top: Int, rows: [CopyRow])? {
        screen.copyScroll(toRow: top)
        var above = screen.copyRows()
        var from = top
        for _ in 0..<40 where from > 0 {
            let page = max(from - grid.rows, 0)
            screen.copyScroll(toRow: page)
            above = Array(screen.copyRows().prefix(from - page)) + above.prefix(grid.rows)
            from = page
            // Rows of this page on: enough below each to compare with.
            for start in (0..<min(grid.rows, above.count)).reversed() where above.count - start >= grid.rows {
                let read = Array(above[start..<start + grid.rows])
                guard score(read) >= Self.same else { continue }
                screen.copyScroll(toRow: from + start)
                return (from + start, screen.copyRows())
            }
        }
        screen.copyScroll(toRow: top)
        return nil
    }

    /// The view put back on the rows it was on: called before every key,
    /// and when the pane says it scrolled.
    package func settle() {
        let now = screen.copyGrid
        guard now.rows == grid.rows, now.columns == grid.columns else { return restart(now) }
        let bar = screen.copyScrollbar
        let read = screen.copyRows()
        if zip(read, rowsInView).allSatisfy({ $0.text == rows[$1]?.text }) {
            load(read)
            // The same rows under another number: rows above them went. Put
            // by that number, they must be the same still — else the number
            // is an old one, from before the view last moved.
            if bar.offset != top, bar.offset >= 0 {
                screen.copyScroll(toRow: bar.offset)
                if screen.copyRows().map(\.text) == read.map(\.text) { renumber(bar.offset) } else { screen.copyScroll(toRow: top) }
            }
            total = max(bar.total, top + grid.rows)
            return
        }
        // Moved on by the output, or drawn over: the best of where it is
        // meant to be and where the pane says it is.
        screen.copyScroll(toRow: top)
        let held = screen.copyRows()
        let heldScore = score(held)
        if heldScore >= 1 {
            load(held)
        } else {
            var there: [CopyRow] = []
            if bar.offset != top {
                screen.copyScroll(toRow: bar.offset)
                there = screen.copyRows()
            }
            let thereScore = there.isEmpty ? 0 : score(there)
            if thereScore > heldScore, thereScore >= Self.same {
                renumber(bar.offset)
                load(there)
            } else if heldScore >= Self.same {
                screen.copyScroll(toRow: top)
                load(held)
            } else if let found = locate() {
                renumber(found.top)
                load(found.rows)
            } else if bar.offset == top, bar.total == total {
                // Drawn over where it stood: a full-screen program's own.
                load(held)
            } else {
                lose(bar)
            }
        }
        total = max(bar.total, top + grid.rows)
        if rowsInView.contains(cursor.row) { place(row: cursor.row, column: cursor.column, keeping: wantedColumn) }
    }

    private func place(row: Int, column: Int, keeping wanted: Int?) {
        place(row: row, column: column)
        wantedColumn = wanted
    }

    private func renumber(_ offset: Int) {
        shift += top - offset
        top = offset
    }

    /// The rows are gone — cleared, or dropped: the view is what it is.
    private func lose(_ bar: (total: Int, offset: Int)) {
        top = min(max(bar.offset, 0), max(bar.total - grid.rows, 0))
        shift = 0
        total = max(bar.total, grid.rows)
        begin()
        place(row: viewTop + lastWritten, column: 0)
        said = "The lines you were on are gone from the pane"
    }

    /// Another size: every row is wrapped anew.
    private func restart(_ now: (columns: Int, rows: Int)) {
        let line = cursor.row - viewTop
        grid = now
        let bar = screen.copyScrollbar
        total = max(bar.total, grid.rows)
        top = min(max(bar.offset, 0), total - grid.rows)
        shift = 0
        begin(line: line)
    }

    private func begin(line: Int? = nil) {
        anchor = nil
        selecting = nil
        rows = [:]
        unsure = []
        screen.copyScroll(toRow: top)
        load(screen.copyRows())
        place(row: viewTop + min(max(line ?? cursor.row - viewTop, 0), grid.rows - 1), column: cursor.column)
    }

    /// Back where the view was.
    package func restore() {
        let bar = screen.copyScrollbar
        screen.copyScroll(toRow: home.map { max($0 - shift, 0) } ?? max(bar.total, total))
    }
}
