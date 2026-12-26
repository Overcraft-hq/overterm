import XCTest

@testable import OvertermCore

/// A pane of `rows` rows over a scrollback: scrolls at once, and says where
/// it is only when told to (`tell`), as Ghostty does.
@MainActor
private final class FakeScreen: CopyModeScreen {
    var lines: [CopyRow]
    var grid: (columns: Int, rows: Int)
    /// The row at the top, nil: the last screen, following the output.
    var pinned: Int?
    var told: (total: Int, offset: Int) = (0, 0)
    private(set) var reads = 0

    init(_ lines: [CopyRow], columns: Int = 40, rows: Int = 5) {
        self.lines = lines
        grid = (columns, rows)
        tell()
    }

    convenience init(_ lines: [String], columns: Int = 40, rows: Int = 5) { self.init(lines.map { CopyRow($0) }, columns: columns, rows: rows) }

    var bottom: Int { max(lines.count - grid.rows, 0) }
    var top: Int { pinned ?? bottom }
    func tell() { told = (max(lines.count, grid.rows), top) }

    /// Output of `new`, the scrollback holding `limit` rows.
    func output(_ new: [String], limit: Int = .max) {
        lines += new.map { CopyRow($0) }
        let gone = max(lines.count - limit, 0)
        lines.removeFirst(gone)
        pinned = pinned.map { max($0 - gone, 0) }
    }

    var copyGrid: (columns: Int, rows: Int) { grid }
    var copyScrollbar: (total: Int, offset: Int) { told }
    func copyRows() -> [CopyRow] {
        reads += 1
        return (top..<top + grid.rows).map { row in
            guard lines.indices.contains(row) else { return CopyRow("") }
            // The last row can't be seen to wrap.
            return row == top + grid.rows - 1 ? CopyRow(lines[row].text) : lines[row]
        }
    }
    func copyScroll(toRow row: Int) { pinned = row >= bottom ? nil : max(row, 0) }
    func copyContains(_ needle: String, matchingCase: Bool) -> Bool {
        lines.map { $0.text + ($0.wraps ? "" : "\n") }.joined().range(of: needle, options: matchingCase ? [] : .caseInsensitive) != nil
    }
}

@MainActor
final class CopyModeTests: XCTestCase {
    private func press(_ session: CopyModeSession, _ keys: CopyModeKey...) -> CopyModeSession.Outcome {
        var last = CopyModeSession.Outcome.stayed
        for key in keys { last = session.press(key) }
        return last
    }

    private func line(_ session: CopyModeSession) -> String { session.cursorLine ?? "none" }
    private let numbered = (0..<100).map { "line \($0)" }

    // MARK: Keys

    func testKeysReadAsVims() {
        func key(_ characters: String, code: UInt16 = 0, control: Bool = false, command: Bool = false) -> CopyModeKey? {
            CopyModeKey(keyCode: code, characters: characters, ignoringModifiers: characters, control: control, command: command)
        }
        XCTAssertEqual(key("h"), .left)
        XCTAssertEqual(key("W"), .word(big: true))
        XCTAssertEqual(key("V"), .selectLines)
        XCTAssertEqual(key("u", control: true), .halfUp)
        XCTAssertEqual(key("c", control: true), .leave)
        XCTAssertEqual(key("c", command: true), .copy)
        XCTAssertNil(key("k", command: true), "the other ⌘ keys are the menus'")
        XCTAssertEqual(key("\u{1b}", code: 53), .leave)
        XCTAssertEqual(key("\u{F700}", code: 126), .up)
        XCTAssertEqual(key("4"), .digit(4))
        XCTAssertNil(key("z"))
        XCTAssertNil(key("٤"), "only ASCII digits count")
    }

    // MARK: Rows

    func testColumnsOfWideCharacters() {
        let row = CopyRow("a日b👍c")
        XCTAssertEqual(row.columns, [0, 1, 3, 4, 6, 7])
        XCTAssertEqual(row.index(at: 2), 1, "its second cell is still it")
        XCTAssertEqual(row.index(at: 99), 4)
        XCTAssertNil(CopyRow("").index(at: 0))
    }

    // MARK: Moving

    func testBeginsWhereTheShellsCursorIsAndMovesByCharacterWordAndLine() {
        let screen = FakeScreen(["ls -la foo_bar", "", "  second line"])
        let session = CopyModeSession(screen: screen, cursor: (0, 6))
        XCTAssertEqual(session.cursor, .init(row: 0, column: 6))
        _ = press(session, .digit(0))
        XCTAssertEqual(session.cursor.column, 0)
        _ = press(session, .word(big: false))
        XCTAssertEqual(session.cursor.column, 3, "a sign is a word of its own")
        _ = press(session, .word(big: false))
        XCTAssertEqual(session.cursor.column, 4)
        _ = press(session, .back(big: true))
        XCTAssertEqual(session.cursor.column, 3)
        _ = press(session, .word(big: true), .end(big: false))
        XCTAssertEqual(session.cursor.column, 13)
        _ = press(session, .word(big: false))
        XCTAssertEqual(session.cursor, .init(row: 2, column: 2), "over the empty line to the next word")
        _ = press(session, .lineEnd, .up)
        XCTAssertEqual(session.cursor, .init(row: 1, column: 0))
        _ = press(session, .up)
        XCTAssertEqual(session.cursor, .init(row: 0, column: 13), "$ keeps to the ends")
        _ = press(session, .down, .down, .lineStart, .lineText)
        XCTAssertEqual(session.cursor, .init(row: 2, column: 2))
    }

    func testCountsAndTheScrollback() {
        let screen = FakeScreen(numbered)
        let session = CopyModeSession(screen: screen, cursor: (4, 0))
        XCTAssertEqual(line(session), "line 99")
        _ = press(session, .digit(1), .digit(0), .up)
        XCTAssertEqual(line(session), "line 89")
        XCTAssertEqual(screen.top, 89, "scrolled by as little as shows it")
        _ = press(session, .g, .g)
        XCTAssertEqual(line(session), "line 0")
        _ = press(session, .bottom)
        XCTAssertEqual(line(session), "line 99")
        _ = press(session, .halfUp)
        XCTAssertEqual(line(session), "line 97")
        _ = press(session, .viewTop)
        XCTAssertEqual(line(session), "line 93")
    }

    func testLeavingPutsTheViewBack() {
        let screen = FakeScreen(numbered)
        let session = CopyModeSession(screen: screen, cursor: nil)
        _ = press(session, .g, .g)
        XCTAssertEqual(screen.pinned, 0)
        XCTAssertEqual(press(session, .leave), .left)
        session.restore()
        XCTAssertNil(screen.pinned, "following the output again")

        screen.pinned = 40
        screen.tell()
        let second = CopyModeSession(screen: screen, cursor: nil)
        _ = press(second, .bottom)
        second.restore()
        XCTAssertEqual(screen.top, 40)
    }

    // MARK: Selecting

    func testSelectsByCharacterOverLinesAndTrimsTheirEnds() {
        let screen = FakeScreen(["one two   ", "three", "four five"])
        let session = CopyModeSession(screen: screen, cursor: (0, 4))
        XCTAssertEqual(press(session, .copy), .refused)
        XCTAssertNotNil(session.said)
        _ = press(session, .select, .down, .down)
        XCTAssertEqual(session.selected(in: 0), 4..<40)
        XCTAssertEqual(session.selected(in: 2), 0..<5)
        XCTAssertEqual(press(session, .copy), .copied("two\nthree\nfour"))
        _ = press(session, .swapEnds)
        XCTAssertEqual(session.cursor, .init(row: 0, column: 4))
        XCTAssertEqual(press(session, .copy), .copied("two\nthree\nfour"), "o changes which end moves, not what is selected")
        _ = press(session, .select)
        XCTAssertFalse(session.hasSelection, "v again lets go")
    }

    func testALineIsWholeThoughItWrapsAndEndsWithoutABreak() {
        let rows = [CopyRow("before"), CopyRow("0123456789", wraps: true), CopyRow("abcdefghij", wraps: true), CopyRow("end"), CopyRow("after")]
        for (rowsShown, row) in [(5, 2), (2, 1)] {
            let screen = FakeScreen(rows, columns: 10, rows: rowsShown)
            screen.pinned = rowsShown == 2 ? 1 : nil
            screen.tell()
            let session = CopyModeSession(screen: screen, cursor: (rowsShown == 2 ? 1 : row, 0))
            _ = press(session, .selectLines)
            XCTAssertEqual(press(session, .copy), .copied("0123456789abcdefghijend"), "\(rowsShown) rows")
        }
        let screen = FakeScreen(rows, columns: 10, rows: 5)
        let session = CopyModeSession(screen: screen, cursor: (1, 8))
        _ = press(session, .select, .down)
        XCTAssertEqual(press(session, .copy), .copied("89abcdefghi"), "a wrap is no line break")
    }

    func testASelectionOverManyScreensIsWhole() {
        let screen = FakeScreen(numbered)
        let session = CopyModeSession(screen: screen, cursor: (4, 0))
        _ = press(session, .selectLines, .g, .g)
        XCTAssertEqual(press(session, .copy), .copied(numbered.joined(separator: "\n")))
    }

    func testThePointerSelects() {
        let screen = FakeScreen(["one two", "three"])
        let session = CopyModeSession(screen: screen, cursor: nil)
        session.point(row: 0, column: 4, dragging: false)
        session.point(row: 1, column: 1, dragging: true)
        XCTAssertEqual(press(session, .copy), .copied("two\nth"))
        session.point(row: 0, column: 0, dragging: false)
        XCTAssertFalse(session.hasSelection)
    }

    // MARK: The output goes on

    func testTheViewIsHeldWhileOutputArrives() {
        let screen = FakeScreen(numbered)
        let session = CopyModeSession(screen: screen, cursor: (2, 0))
        _ = press(session, .select, .up)
        screen.output(["more 1", "more 2", "more 3"])
        screen.tell()
        session.settle()
        XCTAssertEqual(screen.top, 95)
        XCTAssertEqual(line(session), "line 96")
        XCTAssertEqual(press(session, .copy), .copied("line 96\nl"))
        _ = press(session, .bottom)
        XCTAssertEqual(line(session), "more 3", "what came is there to go to")
    }

    func testRowsDroppedOffAFullScrollbackAreFollowed() {
        for told in [true, false] {
            let screen = FakeScreen(numbered)
            let session = CopyModeSession(screen: screen, cursor: (4, 0))
            _ = press(session, .digit(3), .digit(0), .up, .selectLines)
            XCTAssertEqual(line(session), "line 69")
            screen.output((0..<20).map { "more \($0)" }, limit: 100)
            if told { screen.tell() }
            session.settle()
            XCTAssertEqual(line(session), "line 69")
            _ = press(session, .down)
            XCTAssertEqual(press(session, .copy), .copied("line 69\nline 70"), "told: \(told)")
        }
    }

    /// At the bottom of a full scrollback nothing Ghostty says changes, and
    /// every row moves.
    func testAFullScrollbacksLastScreenIsHeldToo() {
        let screen = FakeScreen(numbered)
        let session = CopyModeSession(screen: screen, cursor: (0, 0))
        screen.output((0..<7).map { "more \($0)" }, limit: 100)
        screen.tell()
        session.settle()
        XCTAssertEqual(line(session), "line 95")
        XCTAssertEqual(screen.lines[screen.top].text, "line 95")
    }

    func testWhatIsGoneIsSaidAndWhatIsRedrawnIsKept() {
        let screen = FakeScreen(numbered)
        let session = CopyModeSession(screen: screen, cursor: (0, 0))
        _ = press(session, .select)
        screen.lines = [CopyRow("prompt")]
        screen.pinned = nil
        screen.tell()
        session.settle()
        XCTAssertNotNil(session.said)
        XCTAssertFalse(session.hasSelection)
        XCTAssertEqual(line(session), "prompt")

        let program = FakeScreen(["a", "b", "c", "d", "e"])
        let over = CopyModeSession(screen: program, cursor: (1, 0))
        program.lines = ["v", "w", "x", "y", "z"].map { CopyRow($0) }
        over.settle()
        XCTAssertNil(over.said, "a full-screen program drew over it")
        XCTAssertEqual(line(over), "w")
    }

    func testAnotherSizeBeginsAgain() {
        let screen = FakeScreen(numbered)
        let session = CopyModeSession(screen: screen, cursor: (4, 0))
        _ = press(session, .select, .up)
        screen.grid = (20, 8)
        screen.tell()
        session.settle()
        XCTAssertFalse(session.hasSelection)
        XCTAssertTrue(session.rowsInView.contains(session.cursor.row))
        XCTAssertEqual(session.rowsInView.count, 8)
    }

    // MARK: Searching

    private func search(_ session: CopyModeSession, _ needle: String, forward: Bool = false) -> CopyModeSession.Outcome {
        _ = session.press(.search(forward: forward))
        session.type(needle)
        return session.searchTyped()
    }

    func testSearchesTheScrollbackBothWaysAndRound() {
        var lines = numbered
        lines[10] = "the Needle here"
        lines[50] = "needle needle"
        let screen = FakeScreen(lines)
        let session = CopyModeSession(screen: screen, cursor: (4, 0))
        XCTAssertEqual(search(session, "needle"), .stayed)
        XCTAssertEqual(session.cursor, .init(row: 50, column: 7))
        XCTAssertEqual(session.matches(in: 50), [0..<6, 7..<13])
        _ = press(session, .next)
        XCTAssertEqual(session.cursor, .init(row: 50, column: 0))
        _ = press(session, .next)
        XCTAssertEqual(session.cursor, .init(row: 10, column: 4))
        XCTAssertNil(session.said)
        _ = press(session, .next)
        XCTAssertEqual(session.cursor, .init(row: 50, column: 7))
        XCTAssertNotNil(session.said, "round the top")
        _ = press(session, .previous)
        XCTAssertEqual(session.cursor, .init(row: 10, column: 4))
        XCTAssertLessThan(screen.reads, 400, "read a screen at a time")
        _ = search(session, "Needle", forward: true)
        XCTAssertEqual(session.cursor.row, 10)
        XCTAssertEqual(session.said, "No other match", "a capital asks for its case")
    }

    func testANeedleOverAWrapAndNoMatch() {
        let screen = FakeScreen([CopyRow("0123456nee", wraps: true), CopyRow("dle"), CopyRow("x")], columns: 10)
        let session = CopyModeSession(screen: screen, cursor: (2, 0))
        XCTAssertEqual(search(session, "needle"), .stayed)
        XCTAssertEqual(session.cursor, .init(row: 0, column: 7))
        XCTAssertEqual(search(session, "nothing"), .refused)
        XCTAssertEqual(session.cursor, .init(row: 0, column: 7), "stays where it was")
        _ = session.press(.search(forward: true))
        session.type("ab")
        session.deleteTyped()
        XCTAssertEqual(session.typing?.needle, "a")
        session.cancelTyping()
        XCTAssertNil(session.typing)
        XCTAssertEqual(session.needle, "nothing")
    }
}
