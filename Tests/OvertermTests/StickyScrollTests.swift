import XCTest

@testable import Overterm
@testable import OvertermCore

/// Sticky headers (EDIT-N10): which lines are blocks' headers, and which
/// of them are pinned for a place in the text.
@MainActor
final class StickyScrollTests: XCTestCase {
    private func scopes(_ text: String, dashItems: Bool = false, tabWidth: Int = 4) -> [StickyScroll.Scope] {
        let string = text as NSString
        return StickyScroll.scopes(in: string, lineStarts: LineIndex.starts(of: string), tabWidth: tabWidth, dashItems: dashItems)
    }

    private func spans(_ scopes: [StickyScroll.Scope]) -> [[Int]] { scopes.map { [$0.header, $0.end] } }

    // MARK: Blocks

    func testALineWithDeeperLinesUnderItIsAHeader() {
        let found = scopes(
            """
            spec:
              replicas: 2
              template:
                metadata:
                  name: web

                spec:
                  restartPolicy: Always
            status: {}
            """, dashItems: true)
        XCTAssertEqual(spans(found), [[0, 7], [2, 7], [3, 4], [6, 7]])
        XCTAssertEqual(found.map(\.parent), [nil, 0, 1, 1])
    }

    func testABlankLineStaysInItsBlockAndTrailingOnesDoNot() {
        let found = scopes("a:\n  b: 1\n\n  c: 2\n\n\nd: 3\n")
        XCTAssertEqual(spans(found), [[0, 3]])
    }

    func testAYAMLListAtItsKeysColumnBelongsToTheKey() {
        let text = """
            containers:
            - name: a
              image: one
              ports:
              - containerPort: 80
                protocol: TCP
            - name: b
              image: two
            volumes: []
            """
        XCTAssertEqual(spans(scopes(text, dashItems: true)), [[0, 7], [1, 5], [3, 5], [4, 5], [6, 7]])
        // Elsewhere a dash is only a character: the list's key has nothing under it.
        XCTAssertEqual(spans(scopes(text)), [[1, 5], [4, 5], [6, 7]])
    }

    func testAClosingLineContinuesItsOpenersBlock() {
        // A signature broken over lines pins its first line, not `) {`.
        let found = scopes(
            """
            struct Thing {
                func make(
                    a: Int
                ) -> Int {
                    if a > 0 {
                        return a
                    } else {
                        return 0
                    }
                }

                var other = 1
            }
            let after = 2
            """)
        XCTAssertEqual(spans(found), [[0, 11], [1, 8], [4, 7]])
        XCTAssertEqual(found.map(\.parent), [nil, 0, 1])
    }

    func testAnHCLBlockAndItsNestedBlocks() {
        let found = scopes(
            """
            resource "aws_instance" "web" {
              ami = "x"

              lifecycle {
                prevent_destroy = true
              }
              tags = {
                Name = "web"
              }
            }

            output "id" {
              value = aws_instance.web.id
            }
            """)
        XCTAssertEqual(spans(found), [[0, 8], [3, 4], [6, 7], [11, 12]])
    }

    func testTabsCountAsTheirWidth() {
        XCTAssertEqual(spans(scopes("a {\n\tb {\n\t\tc\n\t}\n}\n")), [[0, 3], [1, 2]])
        // A tab and four spaces are the same depth at a width of 4.
        XCTAssertEqual(spans(scopes("a\n\tb\n    c\n", tabWidth: 4)), [[0, 2]])
        XCTAssertEqual(spans(scopes("a\n\tb\n    c\n", tabWidth: 2)), [[0, 2], [1, 2]])
    }

    func testNoBlocksInFlatOrEmptyText() {
        XCTAssertEqual(scopes(""), [])
        XCTAssertEqual(scopes("a\nb\nc\n"), [])
        XCTAssertEqual(scopes("\n\n   \n"), [])
    }

    func testStaleLineStartsPastTheTextAreIgnored() {
        let text = "a:\n  b\n" as NSString
        XCTAssertEqual(StickyScroll.scopes(in: text, lineStarts: [0, 3, 7, 40, 90]).map(\.header), [0])
    }

    // MARK: The chain around a line

    func testTheChainIsOutermostFirst() {
        let found = scopes("a:\n  b:\n    c: 1\n  d:\n    e: 2\nf: 3\n")
        XCTAssertEqual(spans(found), [[0, 4], [1, 2], [3, 4]])
        XCTAssertEqual(StickyScroll.chain(of: 0, in: found), [0])
        XCTAssertEqual(StickyScroll.chain(of: 2, in: found), [0, 1])
        XCTAssertEqual(StickyScroll.chain(of: 4, in: found), [0, 2])
        XCTAssertEqual(StickyScroll.chain(of: 5, in: found), [])
        XCTAssertEqual(StickyScroll.chain(of: -1, in: found), [])
        XCTAssertEqual(StickyScroll.chain(of: 3, in: []), [])
    }

    // MARK: What is pinned

    /// 0 a:           (0…9)
    /// 1   b:         (1…4)
    /// 2     c: 1
    /// 3     c: 2
    /// 4     c: 3
    /// 5   d:         (5…9)
    /// 6     e:       (6…8)
    /// 7       f: 1
    /// 8       f: 2
    /// 9     g: 1
    /// 10 h: 1
    private var nested: [StickyScroll.Scope] {
        scopes("a:\n  b:\n    c: 1\n    c: 2\n    c: 3\n  d:\n    e:\n      f: 1\n      f: 2\n    g: 1\nh: 1\n")
    }

    func testNothingIsPinnedAtTheTopOrWhileAHeaderStillShows() {
        XCTAssertEqual(spans(nested), [[0, 9], [1, 4], [5, 9], [6, 8]])
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 0, limit: 5), .init())
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: -2, limit: 5), .init())
        XCTAssertEqual(StickyScroll.pinned(scopes: [], top: 3, limit: 5), .init())
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 3, limit: 0), .init())
    }

    func testAHeaderIsPinnedOnceItStartsToScrollAway() {
        // A little of line 0 gone: it is pinned, and line 1, part of it
        // under that row, in the row after.
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 0.25, limit: 5), .init(lines: [0, 1]))
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 0.25, limit: 1), .init(lines: [0]))
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 1, limit: 5), .init(lines: [0, 1]))
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 2, limit: 5), .init(lines: [0, 1]))
    }

    func testTheNextBlockPushesTheLastPinnedLineUp() {
        // b ends with line 4; the second row's top is at top + 1.
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 3, limit: 5), .init(lines: [0, 1]))
        let pushed = StickyScroll.pinned(scopes: nested, top: 3.5, limit: 5)
        XCTAssertEqual(pushed.lines, [0, 1])
        XCTAssertEqual(pushed.lastOffset, -0.5, accuracy: 0.0001)
        XCTAssertEqual(pushed.rows, 1.5, accuracy: 0.0001)
        // d's header is exactly under the first row: b is gone, d not pinned yet.
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 4, limit: 5), .init(lines: [0]))
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 4.5, limit: 5), .init(lines: [0, 5, 6]))
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 5, limit: 5), .init(lines: [0, 5, 6]))
    }

    func testTheLimitCapsTheDepth() {
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 5, limit: 2), .init(lines: [0, 5]))
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 5, limit: 1), .init(lines: [0]))
        XCTAssertEqual(StickyScroll.limit(rows: 40), 5)
        XCTAssertEqual(StickyScroll.limit(rows: 12), 3)
        XCTAssertEqual(StickyScroll.limit(rows: 3), 0)
        XCTAssertEqual(StickyScroll.limit(rows: 40, most: 2), 2)
    }

    func testTheWholeFilesLastBlockLeavesAsItEnds() {
        // a ends with line 9: its row goes up with it, then nothing is pinned.
        let leaving = StickyScroll.pinned(scopes: nested, top: 9.5, limit: 5)
        XCTAssertEqual(leaving.lines, [0])
        XCTAssertEqual(leaving.lastOffset, -0.5, accuracy: 0.0001)
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 10, limit: 5), .init())
    }

    func testRevealingALineLeavesRoomForWhatStaysPinnedOverIt() {
        // e (line 6) is inside a and d: it shows under their two rows.
        XCTAssertEqual(StickyScroll.top(revealing: 6, scopes: nested, limit: 5), 4)
        XCTAssertEqual(StickyScroll.pinned(scopes: nested, top: 4, limit: 5).lines, [0])
        // The outermost header has nothing over it.
        XCTAssertEqual(StickyScroll.top(revealing: 0, scopes: nested, limit: 5), 0)
        // f (line 8) is inside a, d and e.
        let top = StickyScroll.top(revealing: 8, scopes: nested, limit: 5)
        let over = StickyScroll.pinned(scopes: nested, top: top, limit: 5)
        XCTAssertLessThanOrEqual(top + over.rows, 8, "line 8 is not under the pinned rows")
        XCTAssertGreaterThanOrEqual(top, 4)
    }

    // MARK: The view

    func testThePushedRowSitsUnderTheRowsBeforeIt() {
        let view = EditorStickyHeaderView(frame: NSRect(x: 0, y: 0, width: 300, height: 30))
        XCTAssertFalse(view.acceptsFirstResponder, "a press never takes the keyboard from the text")
        XCTAssertTrue(view.clipsToBounds)
        let rows = [3, 9].map { EditorStickyHeaderView.Row(line: $0, text: NSAttributedString(string: "line \($0)")) }
        view.show(rows, lastOffset: -10, rowHeight: 20, gutterWidth: 40, textX: 52)
        XCTAssertEqual(EditorStickyHeaderView.height(rows: 2, lastOffset: -10, rowHeight: 20), 30)
        XCTAssertEqual(EditorStickyHeaderView.height(rows: 0, lastOffset: 0, rowHeight: 20), 0)
        XCTAssertEqual(view.lines, [3, 9])
        XCTAssertEqual(view.rect(ofRow: 1).minY, 10)
        XCTAssertEqual(view.row(at: NSPoint(x: 100, y: 15)), 0, "the first row covers the pushed one")
        XCTAssertEqual(view.row(at: NSPoint(x: 100, y: 25)), 1)
        XCTAssertNil(view.row(at: NSPoint(x: 100, y: 31)))
    }

    func testTheSettingIsOnByDefault() {
        let spec = SettingsSchema.all.first { $0.key == "editor.stickyScroll" }
        XCTAssertNotNil(spec)
        XCTAssertEqual(spec?.defaultValue, .bool(true))
    }
}
