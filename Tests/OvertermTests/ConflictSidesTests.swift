import XCTest

@testable import OvertermCore

final class ConflictSidesTests: XCTestCase {
    private let text = """
        top
        <<<<<<< HEAD
        ours 1
        =======
        theirs 1
        theirs 2
        >>>>>>> feature
        middle
        <<<<<<< HEAD
        ||||||| base
        was
        =======
        theirs 3
        >>>>>>> feature
        end

        """ as NSString

    func testEachSideIsTheFileWithThatSideTaken() {
        let hunks = ConflictHunks.parse(text)
        XCTAssertEqual(hunks.count, 2)
        let ours = ConflictSides.text(.ours, of: text, hunks: hunks)
        XCTAssertEqual(ours.text, "top\nours 1\nmiddle\nend\n")
        let theirs = ConflictSides.text(.theirs, of: text, hunks: hunks)
        XCTAssertEqual(theirs.text, "top\ntheirs 1\ntheirs 2\nmiddle\ntheirs 3\nend\n")
    }

    func testRangesPointAtEachConflictsLines() {
        let hunks = ConflictHunks.parse(text)
        let ours = ConflictSides.text(.ours, of: text, hunks: hunks)
        let oursText = ours.text as NSString
        XCTAssertEqual(ours.ranges.count, 2)
        XCTAssertEqual(oursText.substring(with: ours.ranges[0]), "ours 1\n")
        XCTAssertEqual(ours.ranges[1].length, 0, "ours has nothing for the second")
        XCTAssertEqual(ours.ranges[1].location, ("top\nours 1\nmiddle\n" as NSString).length)
        let theirs = ConflictSides.text(.theirs, of: text, hunks: hunks)
        let theirsText = theirs.text as NSString
        XCTAssertEqual(theirsText.substring(with: theirs.ranges[0]), "theirs 1\ntheirs 2\n")
        XCTAssertEqual(theirsText.substring(with: theirs.ranges[1]), "theirs 3\n")
    }

    func testNoConflictsTheTextItself() {
        let plain = "a\nb\n" as NSString
        let side = ConflictSides.text(.theirs, of: plain, hunks: [])
        XCTAssertEqual(side.text, "a\nb\n")
        XCTAssertTrue(side.ranges.isEmpty)
    }

    func testTitles() {
        XCTAssertEqual(ConflictSides.title(.ours, label: "HEAD"), "Ours · HEAD")
        XCTAssertEqual(ConflictSides.title(.theirs, label: nil), "Theirs")
    }
}
