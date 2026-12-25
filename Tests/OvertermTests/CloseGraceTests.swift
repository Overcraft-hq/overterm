import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// A closed tab's grace (docs/design/keepalive/design.md, 4): the clock,
/// the words, and what the strip and the live tabs each hold.
@MainActor
final class CloseGraceTests: XCTestCase {
    private func tab(_ name: String) -> Tab {
        let tab = Tab(terminal: TerminalView())
        tab.customTitle = name
        return tab
    }

    func testTheClockCountsDownToItsDeadlineAndNoFurther() {
        let clock = GraceClock(seconds: 30, now: 1_000)
        XCTAssertEqual(clock.words(1_000), "0:30")
        XCTAssertEqual(clock.words(1_005.2), "0:25", "rounded up: 24.8 s are left")
        XCTAssertFalse(clock.isOver(1_029.9))
        XCTAssertEqual(clock.words(1_029.9), "0:01")
        XCTAssertTrue(clock.isOver(1_030))
        XCTAssertEqual(clock.left(1_100), 0)
        XCTAssertEqual(GraceClock(seconds: 300, now: 0).words(0), "5:00")
    }

    func testTheSheetSaysWhatIsTrue() {
        XCTAssertEqual(
            CloseGrace.sheet(busy: 1, seconds: 30, key: "⇧⌘T"), "It keeps running for 30 seconds: ⇧⌘T brings it back. Then it is ended.")
        XCTAssertEqual(
            CloseGrace.sheet(busy: 3, seconds: 45, key: nil),
            "They keep running for 45 seconds: Reopen Closed Tab brings them back. Then they are ended.")
        XCTAssertTrue(CloseGrace.sheet(busy: 7, seconds: 30, key: nil).hasPrefix("The last 5 keep running"), "no more are kept")
        XCTAssertTrue(CloseGrace.sheet(busy: 7, seconds: 30, key: nil).hasSuffix("the others end now."))
    }

    func testAWindowsCloseNamesThem() {
        XCTAssertEqual(CloseGrace.ending([]), "")
        XCTAssertEqual(CloseGrace.ending(["api"]), "“api”, closed a moment ago, still runs and ends too.")
        XCTAssertEqual(CloseGrace.ending(["a", "b", "c", "d"]), "“a”, “b”, “c” and 1 more, closed a moment ago, still run and end too.")
    }

    func testAClosingTabIsOutOfTheStripAndStillLive() {
        let store = TabStore()
        let a = tab("a"), b = tab("b"), c = tab("c")
        for tab in [a, b, c] { store.insert(tab, after: store.tabs.last) }
        store.withdraw(ClosingTab(tab: c, clock: GraceClock(seconds: 30), after: b.id, island: nil))
        XCTAssertEqual(store.tabs.map(\.title), ["a", "b"])
        XCTAssertEqual(store.liveTabs.map(\.title), ["a", "b", "c"])
        XCTAssertTrue(store.isClosing(c))
        XCTAssertEqual(store.selected?.title, "b", "the selection moved on")
        store.select(c)
        XCTAssertEqual(store.selected?.title, "b", "it is in no strip to select")
        store.leaveClosing(c.id)
        XCTAssertEqual(store.liveTabs.map(\.title), ["a", "b"])
    }

    func testALaterQuestionsAnswerReplacesTheCloseSheets() {
        let store = TabStore()
        let a = tab("a"), b = tab("b")
        for tab in [a, b] { store.insert(tab, after: store.tabs.last) }
        let server = ActivityProcessID(pid: 42, start: 1)
        var entry = ClosingTab(tab: b, clock: GraceClock(seconds: 30), after: a.id, island: nil)
        entry.stop = [ActivitySignalTarget(server, path: nil)]
        store.withdraw(entry)
        XCTAssertEqual(store.closing.first?.stop.map(\.identity), [server])
        store.forgetClosingAnswers()
        XCTAssertEqual(store.closing.first?.stop.count, 0)
        XCTAssertEqual(store.closing.count, 1)
    }

    func testTheSettingsDefaultAndRange() throws {
        let spec = try XCTUnwrap(SettingsSchema.all.first { $0.key == "general.closeGrace" })
        XCTAssertEqual(spec.defaultValue, .int(30))
    }
}
