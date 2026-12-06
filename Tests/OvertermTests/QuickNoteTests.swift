import XCTest

@testable import OvertermNotes

final class QuickNoteTests: XCTestCase {
    func testLineIsAListItemOrATask() {
        XCTAssertEqual(QuickNote.line("check the retry path", task: false), "- check the retry path")
        XCTAssertEqual(QuickNote.line("  ask about the flag  ", task: true), "- [ ] ask about the flag")
        XCTAssertEqual(QuickNote.line("two\nlines", task: false), "- two lines")
        XCTAssertNil(QuickNote.line("  \n ", task: true))
    }

    func testHeadingIsTheTimeAndTheCheckout() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let date = calendar.date(from: DateComponents(year: 2026, month: 12, day: 6, hour: 14, minute: 5))!
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        XCTAssertEqual(
            QuickNote.heading(date: date, timeFormat: "HH:mm", checkout: home + "/code/app", branch: "feature-x"),
            "#### 14:05 — ~/code/app (feature-x)")
        XCTAssertEqual(QuickNote.heading(date: date, timeFormat: "HH:mm", checkout: "/srv/app", branch: nil), "#### 14:05 — /srv/app")
        XCTAssertEqual(QuickNote.heading(date: date, timeFormat: "HH:mm", checkout: nil, branch: "x"), "#### 14:05")
    }

    func testAppendStartsAHeadingUnderTheNote() {
        XCTAssertEqual(QuickNote.append("- one", under: "#### 14:05", to: ""), "#### 14:05\n- one\n")
        XCTAssertEqual(
            QuickNote.append("- one", under: "#### 14:05", to: "# Today\n\nSome text"),
            "# Today\n\nSome text\n\n#### 14:05\n- one\n")
    }

    func testASecondLineInTheSameMinuteJoinsItsHeading() {
        let first = QuickNote.append("- one", under: "#### 14:05 — ~/app", to: "# Today\n")
        let second = QuickNote.append("- [ ] two", under: "#### 14:05 — ~/app", to: first + "\n")
        XCTAssertEqual(second, "# Today\n\n#### 14:05 — ~/app\n- one\n- [ ] two\n")
    }

    func testAnotherHeadingOrTextAfterItStartsAgain() {
        let other = QuickNote.append("- two", under: "#### 14:06 — ~/app", to: "#### 14:05 — ~/app\n- one\n")
        XCTAssertEqual(other, "#### 14:05 — ~/app\n- one\n\n#### 14:06 — ~/app\n- two\n")
        let afterText = QuickNote.append("- two", under: "#### 14:05", to: "#### 14:05\n- one\nwritten by hand\n")
        XCTAssertEqual(afterText, "#### 14:05\n- one\nwritten by hand\n\n#### 14:05\n- two\n")
    }
}
