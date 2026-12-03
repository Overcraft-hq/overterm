import Foundation
import XCTest

@testable import Overterm

/// AGT-U9: which marks get a notice in the window, and what it says.
@MainActor
final class InAppNoticeTests: XCTestCase {
    func testShowsOnlyAWaitingTabOutOfSightWhileInFront() {
        XCTAssertTrue(InAppNotice.shows(enabled: true, appActive: true, mark: .waiting, onScreen: false))
        // In the background the system's notification says it.
        XCTAssertFalse(InAppNotice.shows(enabled: true, appActive: false, mark: .waiting, onScreen: false))
        // Its tab on screen: nothing to tell.
        XCTAssertFalse(InAppNotice.shows(enabled: true, appActive: true, mark: .waiting, onScreen: true))
        // Done and failed stay the strip's.
        XCTAssertFalse(InAppNotice.shows(enabled: true, appActive: true, mark: .done, onScreen: false))
        XCTAssertFalse(InAppNotice.shows(enabled: true, appActive: true, mark: .failed, onScreen: false))
        // The setting off.
        XCTAssertFalse(InAppNotice.shows(enabled: false, appActive: true, mark: .waiting, onScreen: false))
    }

    func testWordsPreferTheQuestionThenTheNote() {
        let tab = UUID()
        let asked = InAppNotice.make(tab: tab, title: "api", agent: .claude, question: "Run make test?", note: "needs your permission")
        XCTAssertEqual(asked.title, "api — Claude")
        XCTAssertEqual(asked.text, "Run make test?")
        XCTAssertEqual(asked.tab, tab)

        let noted = InAppNotice.make(tab: tab, title: "api", agent: .claude, question: "  ", note: "needs your permission")
        XCTAssertEqual(noted.text, "needs your permission")

        let bare = InAppNotice.make(tab: tab, title: "shell", agent: nil, question: nil, note: nil)
        XCTAssertEqual(bare.title, "shell")
        XCTAssertEqual(bare.text, "It is waiting for you")
    }

    func testANewerNoticeTakesItsPlaceAndItsTabSeenDismissesIt() {
        let model = InAppNoticeModel()
        let first = UUID()
        let second = UUID()
        model.show(InAppNotice(tab: first, title: "a", text: "x"))
        model.show(InAppNotice(tab: second, title: "b", text: "y"))
        XCTAssertEqual(model.notice?.tab, second)
        model.seen(first)
        XCTAssertEqual(model.notice?.tab, second, "another tab seen leaves it")
        model.seen(second)
        XCTAssertNil(model.notice)
        model.show(InAppNotice(tab: first, title: "a", text: "x"))
        model.dismiss()
        XCTAssertNil(model.notice)
    }
}
