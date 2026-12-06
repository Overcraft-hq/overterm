import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

final class InlineDiffTests: XCTestCase {
    private func reverted(_ base: String, _ current: String, hunk index: Int = 0) -> String? {
        let hunks = InlineDiff.hunks(base: base, current: current)
        guard hunks.indices.contains(index), let edit = InlineDiff.revert(hunks[index], base: base, in: current as NSString) else { return nil }
        return edit.applied(to: current)
    }

    func testHunksCarryTheRemovedLines() {
        let base = "a\nb\nc\nd\n"
        let current = "a\nB\nc\nnew\nd\n"
        let hunks = InlineDiff.hunks(base: base, current: current)
        XCTAssertEqual(hunks.count, 2)
        XCTAssertEqual(hunks[0], InlineDiffHunk(lines: 1..<2, baseLines: 1..<2, removed: ["b"]))
        XCTAssertEqual(hunks[0].kind, .modified)
        XCTAssertEqual(hunks[1].kind, .added)
        XCTAssertEqual(hunks[1].lines, 3..<4)
        XCTAssertTrue(hunks[1].removed.isEmpty)
    }

    func testADeletionStandsAboveTheLineAfterIt() {
        let hunks = InlineDiff.hunks(base: "a\nb\nc\n", current: "a\nc\n")
        XCTAssertEqual(hunks, [InlineDiffHunk(lines: 1..<1, baseLines: 1..<2, removed: ["b"])])
        XCTAssertEqual(hunks[0].kind, .deleted)
    }

    func testCarriageReturnsAreNotShown() {
        let hunks = InlineDiff.hunks(base: "a\r\nb\r\n", current: "a\r\nc\r\n")
        XCTAssertEqual(hunks.first?.removed, ["b"])
    }

    func testNoChangesNoHunks() {
        XCTAssertTrue(InlineDiff.hunks(base: "same\n", current: "same\n").isEmpty)
    }

    func testRevertPutsEachKindBack() {
        XCTAssertEqual(reverted("a\nb\nc\n", "a\nB\nc\n"), "a\nb\nc\n")
        XCTAssertEqual(reverted("a\nb\nc\n", "a\nnew\nb\nc\n"), "a\nb\nc\n")
        XCTAssertEqual(reverted("a\nb\nc\n", "a\nc\n"), "a\nb\nc\n")
        // At either end.
        XCTAssertEqual(reverted("a\nb\n", "a\n"), "a\nb\n")
        XCTAssertEqual(reverted("a\nb\n", "x\na\nb\n"), "a\nb\n")
        XCTAssertEqual(reverted("a\nb\n", "a\nb\nc\n"), "a\nb\n")
        // Only the hunk asked for.
        XCTAssertEqual(reverted("a\nb\nc\nd\n", "A\nb\nc\nD\n", hunk: 1), "A\nb\nc\nd\n")
    }

    func testRevertAtAnEndWithNoNewline() {
        XCTAssertEqual(reverted("a\nb\n", "a"), "a\nb")
        XCTAssertEqual(reverted("a\nb", "a\nB"), "a\nb")
    }

    func testRevertOfAStaleHunkIsRefused() {
        let hunk = InlineDiffHunk(lines: 5..<7, baseLines: 5..<6, removed: ["x"])
        XCTAssertNil(InlineDiff.revert(hunk, base: "a\n", in: "a\nb\n"))
    }

    func testCurrentAndStep() {
        // Changes at lines 1, 4 (a deletion before line 4) and 7–8.
        let hunks = [
            InlineDiffHunk(lines: 1..<2, baseLines: 1..<2, removed: ["x"]),
            InlineDiffHunk(lines: 4..<4, baseLines: 4..<5, removed: ["y"]),
            InlineDiffHunk(lines: 7..<9, baseLines: 8..<8, removed: []),
        ]
        XCTAssertEqual(InlineDiff.current(atLine: 1, in: hunks), 0)
        XCTAssertEqual(InlineDiff.current(atLine: 4, in: hunks), 1)
        XCTAssertEqual(InlineDiff.current(atLine: 2, in: hunks), 1)
        XCTAssertEqual(InlineDiff.current(atLine: 8, in: hunks), 2)
        XCTAssertEqual(InlineDiff.current(atLine: 20, in: hunks), 2)
        XCTAssertNil(InlineDiff.current(atLine: 0, in: []))
        XCTAssertEqual(InlineDiff.step(fromLine: 0, forward: true, in: hunks), 0)
        XCTAssertEqual(InlineDiff.step(fromLine: 1, forward: true, in: hunks), 1)
        XCTAssertEqual(InlineDiff.step(fromLine: 8, forward: true, in: hunks), 0, "round the file")
        XCTAssertEqual(InlineDiff.step(fromLine: 8, forward: false, in: hunks), 1)
        XCTAssertEqual(InlineDiff.step(fromLine: 1, forward: false, in: hunks), 2, "round the file")
    }

    /// EDIT-G10: which change a press on the gutter's bar means, and what
    /// its popover says.
    func testAPressOnTheGutterAndItsPopover() {
        let hunks = [
            InlineDiffHunk(lines: 1..<2, baseLines: 1..<2, removed: ["x"]),
            InlineDiffHunk(lines: 4..<4, baseLines: 4..<5, removed: ["y"]),
            InlineDiffHunk(lines: 7..<9, baseLines: 8..<8, removed: []),
        ]
        XCTAssertEqual(InlineDiff.hunk(pressedAt: 1, in: hunks), 0)
        XCTAssertEqual(InlineDiff.hunk(pressedAt: 4, in: hunks), 1, "a deletion's mark, from the line under it")
        XCTAssertEqual(InlineDiff.hunk(pressedAt: 3, in: hunks), 1, "…or the line above it")
        XCTAssertEqual(InlineDiff.hunk(pressedAt: 8, in: hunks), 2)
        XCTAssertNil(InlineDiff.hunk(pressedAt: 0, in: hunks), "no mark there: the line is selected as before")
        XCTAssertNil(InlineDiff.hunk(pressedAt: 6, in: hunks))

        let modified = InlineDiff.popover(hunks[0], index: 0, count: 3, against: "HEAD")
        XCTAssertEqual(modified.title, "Change 1 of 3 against HEAD")
        XCTAssertEqual(modified.body, "x")
        XCTAssertEqual(InlineDiff.popover(hunks[2], index: 2, count: 3, against: "HEAD").body, "2 new lines: HEAD has nothing here.")
        let long = InlineDiffHunk(lines: 0..<1, baseLines: 0..<5, removed: ["a", "b", "c", "d", "e"])
        XCTAssertEqual(InlineDiff.popover(long, index: 0, count: 1, against: "HEAD", limit: 2).body, "a\nb\n… 3 more")
    }

    func testWords() {
        XCTAssertEqual(InlineDiff.message(current: 1, count: 3, against: "HEAD"), "Change 2 of 3 against HEAD")
        XCTAssertEqual(InlineDiff.message(current: nil, count: 0, against: "HEAD"), "No changes against HEAD.")
        let question = InlineDiff.revertQuestion(InlineDiffHunk(lines: 2..<4, baseLines: 2..<3, removed: ["a"]), against: "HEAD")
        XCTAssertEqual(question.detail, "Lines 3–4 go back to HEAD's text. The file is not saved; Undo brings it back.")
        XCTAssertTrue(
            InlineDiff.revertQuestion(InlineDiffHunk(lines: 2..<2, baseLines: 2..<4, removed: ["a", "b"]), against: "HEAD").detail
                .hasPrefix("The 2 removed lines come back"))
    }

    @MainActor
    func testGapsAreLaidOutAndTheCaretKeepsToItsLine() {
        let storage = NSTextStorage(string: "one\ntwo\nthree\n")
        let layout = NSLayoutManager()
        let lineHeight = EditorLineHeight(font: .monospacedSystemFont(ofSize: 13, weight: .regular), multiple: 1.4)
        layout.delegate = lineHeight
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 400, height: CGFloat.greatestFiniteMagnitude))
        layout.addTextContainer(container)
        let view = CodeTextView(frame: NSRect(x: 0, y: 0, width: 400, height: 400), textContainer: container)
        lineHeight.textView = view
        view.inlineLineHeight = lineHeight.height
        let plain = view.lineRect(at: 4)
        view.inlineDiff = [.init(anchor: 4, removed: ["old 1", "old 2"], added: NSRange(location: 4, length: 4))]
        layout.invalidateLayout(forCharacterRange: NSRange(location: 0, length: storage.length), actualCharacterRange: nil)
        let fragment = layout.lineFragmentRect(forGlyphAt: layout.glyphIndexForCharacter(at: 4), effectiveRange: nil)
        XCTAssertEqual(fragment.height, plain.height + 2 * lineHeight.height, accuracy: 0.5, "the gap is two lines tall")
        let line = view.lineRect(at: 4)
        XCTAssertEqual(line.height, plain.height, accuracy: 0.5, "the line itself keeps its height")
        XCTAssertEqual(line.minY, plain.minY + 2 * lineHeight.height, accuracy: 0.5, "below its gap")
        XCTAssertEqual(view.inlineGapLines, [4: 2])
        // At the end: below the last line.
        view.inlineDiff = [.init(anchor: storage.length, removed: ["gone"], added: NSRange(location: storage.length, length: 0))]
        XCTAssertEqual(view.inlineGapLinesAtEnd, 1)
        XCTAssertEqual(view.inlineGaps(forFragmentAt: NSRange(location: 8, length: 6)).below, lineHeight.height, accuracy: 0.5)
    }
}
