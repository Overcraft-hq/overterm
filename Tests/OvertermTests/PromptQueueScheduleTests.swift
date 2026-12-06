import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// #61, scheduled sends: a queued prompt's time makes it eligible, never
/// sent — the queue's own rules still decide. A clock and calendar given.
final class PromptQueueScheduleTests: XCTestCase {
    private var calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Berlin")!
        return calendar
    }()

    private func date(_ day: Int, _ hour: Int, _ minute: Int = 0, month: Int = 12) -> Date {
        calendar.date(from: DateComponents(year: 2026, month: month, day: day, hour: hour, minute: minute))!
    }

    private func idle(_ at: Date) -> AgentHookPane { AgentHookPane(phase: .idle, since: at) }

    func testAPromptWithATimeWaitsForItThenGoesByTheUsualRules() {
        var queue = PromptQueue()
        queue.add("nightly review")
        let id = queue.items[0].id
        let now = date(6, 8)
        queue.schedule(id, at: date(6, 9), now: now, calendar: calendar)
        let hook = idle(now.addingTimeInterval(-60))
        XCTAssertEqual(queue.hold(.init(hook: hook), now: now), .scheduled(date(6, 9)))
        XCTAssertNil(queue.take(now: now), "nothing is taken before its time")
        let nine = date(6, 9)
        // Its time came: now only the queue's rules hold it.
        XCTAssertNil(queue.hold(.init(hook: hook), now: nine))
        XCTAssertEqual(queue.hold(.init(hook: AgentHookPane(phase: .working, since: nine)), now: nine), .working)
        XCTAssertEqual(queue.hold(.init(hook: AgentHookPane(phase: .asking, since: nine)), now: nine), .asking)
        XCTAssertEqual(queue.hold(.init(hook: hook, terraformAsk: true), now: nine), .terraformAsk)
        XCTAssertEqual(queue.hold(.init(hook: hook, mark: .failed), now: nine), .failed)
        XCTAssertEqual(queue.hold(.init(hook: nil), now: nine), .noHooks)
        XCTAssertEqual(queue.hold(.init(hook: hook, production: true), now: nine), .production)
        queue.paused = true
        XCTAssertEqual(queue.hold(.init(hook: hook), now: nine), .paused, "a paused queue stays paused at the time")
        queue.paused = false
        XCTAssertEqual(queue.take(now: nine)?.text, "nightly review")
        XCTAssertTrue(queue.isEmpty)
        XCTAssertNil(queue.late, "on time")
    }

    func testPromptsWithoutATimeGoPastOneWaitingForIts() {
        var queue = PromptQueue()
        queue.add("later")
        queue.add("now")
        let now = date(6, 8)
        queue.schedule(queue.items[0].id, at: date(6, 9), now: now, calendar: calendar)
        XCTAssertNil(queue.hold(.init(hook: idle(now.addingTimeInterval(-60))), now: now))
        XCTAssertEqual(queue.take(now: now)?.text, "now")
        XCTAssertEqual(queue.items.map(\.text), ["later"])
        XCTAssertEqual(queue.nextScheduled(after: now), date(6, 9))
    }

    func testDailyStaysForTheNextDayAtTheSameWallClockTime() {
        var queue = PromptQueue()
        queue.add("standup notes")
        let id = queue.items[0].id
        // Asked at 10:00 for 09:00 every day: tomorrow's.
        queue.schedule(id, at: date(6, 9), daily: true, now: date(6, 10), calendar: calendar)
        XCTAssertEqual(queue.items[0].schedule, PromptQueue.Schedule(notBefore: date(7, 9), daily: true))
        let taken = queue.take(now: date(7, 9), calendar: calendar)
        XCTAssertEqual(taken?.schedule?.notBefore, date(7, 9))
        XCTAssertEqual(queue.items.first?.schedule?.notBefore, date(8, 9), "kept, a day on")
        // Across summer time it stays 09:00 on the clock.
        XCTAssertEqual(
            PromptQueue.nextDay(after: date(29, 9, month: 3).addingTimeInterval(-1), from: date(28, 9, month: 3), calendar: calendar),
            date(29, 9, month: 3))
    }

    func testPutBackGivesADailyOneItsTimeBackAndAnotherItsPlace() {
        var queue = PromptQueue()
        queue.add("a")
        queue.add("b")
        queue.add("daily")
        let now = date(6, 8)
        queue.schedule(queue.items[2].id, at: date(6, 7), daily: true, now: date(6, 6), calendar: calendar)
        queue.schedule(queue.items[0].id, at: date(6, 12), now: now, calendar: calendar)
        let b = queue.take(now: now, calendar: calendar)!
        XCTAssertEqual(b.text, "b")
        queue.putBack(b)
        XCTAssertEqual(queue.items.map(\.text), ["a", "b", "daily"], "back where it was taken from")
        _ = queue.take(now: now, calendar: calendar)
        let daily = queue.take(now: now, calendar: calendar)!
        XCTAssertEqual(queue.items.last?.schedule?.notBefore, date(7, 7))
        queue.putBack(daily)
        XCTAssertEqual(queue.items.last?.schedule?.notBefore, date(6, 7), "its own time back")
    }

    func testLateAfterSleepIsSaid() {
        var queue = PromptQueue()
        queue.add("run the nightly")
        queue.schedule(queue.items[0].id, at: date(6, 2), now: date(6, 1), calendar: calendar)
        let slept = DateInterval(start: date(6, 1, 30), end: date(6, 7))
        let woke = date(6, 7, 5)
        _ = queue.take(now: woke, asleep: [slept], calendar: calendar)
        XCTAssertEqual(queue.late, PromptQueue.Late(text: "run the nightly", due: date(6, 2), sentAt: woke, afterSleep: true))
        XCTAssertTrue(PromptQueueView.lateWords(queue.late!, now: woke).contains("asleep"))

        var busy = PromptQueue()
        busy.add("x")
        busy.schedule(busy.items[0].id, at: date(6, 2), now: date(6, 1), calendar: calendar)
        _ = busy.take(now: date(6, 3), asleep: [DateInterval(start: date(5, 1), end: date(5, 2))])
        XCTAssertEqual(busy.late?.afterSleep, false)
    }

    func testOnlyScheduledPromptsAreSavedAndComeBackPausedUnlessTheirAgentResumes() throws {
        var queue = PromptQueue()
        queue.add("plain")
        queue.add("timed")
        queue.schedule(queue.items[1].id, at: date(7, 9), daily: true, now: date(6, 8), calendar: calendar)
        XCTAssertNil(PromptQueue().saved)
        let saved = try XCTUnwrap(queue.saved)
        XCTAssertEqual(saved.items.map(\.text), ["timed"])
        let data = try JSONEncoder().encode(SessionState.TabState(isPinned: false, paneQueues: [saved]))
        let back = try JSONDecoder().decode(SessionState.TabState.self, from: data)
        XCTAssertEqual(back.queue(ofPane: 0), saved)
        XCTAssertNil(back.queue(ofPane: 1))

        let resumed = PromptQueue(restoring: saved, resumesAgent: true)
        XCTAssertFalse(resumed.paused)
        XCTAssertEqual(resumed.items, saved.items)
        XCTAssertTrue(PromptQueue(restoring: saved, resumesAgent: false).paused, "never sent to whatever starts there instead")
        // An older session file has no queues.
        let old = try JSONDecoder().decode(SessionState.TabState.self, from: Data(#"{"isPinned":false}"#.utf8))
        XCTAssertNil(old.queue(ofPane: 0))
    }

    func testWords() {
        let now = date(6, 8)
        let english = Locale(identifier: "en_GB")
        XCTAssertEqual(PromptQueue.when(date(6, 9), now: now, calendar: calendar, locale: english), "09:00")
        XCTAssertEqual(PromptQueue.when(date(7, 9), now: now, calendar: calendar, locale: english), "tomorrow 09:00")
        XCTAssertTrue(PromptQueue.when(date(9, 9), now: now, calendar: calendar, locale: english).hasSuffix("09:00"))
        XCTAssertTrue(PromptQueue.Hold.scheduled(date(6, 9)).words.hasPrefix("next at"))
    }
}
