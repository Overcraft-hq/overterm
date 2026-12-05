import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore

final class PromptQueueTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_000_000)

    private func idle(_ at: Date) -> AgentHookPane { AgentHookPane(phase: .idle, since: at) }

    func testAddKeepsOneLineAndRefusesNothingOrTooMany() {
        var queue = PromptQueue()
        XCTAssertFalse(queue.add("   \n\t "))
        XCTAssertTrue(queue.add("fix the tests\nthen commit\u{1B}[31m"))
        XCTAssertEqual(queue.items.first?.text, "fix the tests then commit[31m")
        for index in 1..<PromptQueue.capacity { XCTAssertTrue(queue.add("p\(index)")) }
        XCTAssertFalse(queue.add("one too many"))
        XCTAssertEqual(queue.count, PromptQueue.capacity)
        XCTAssertEqual(PromptQueue.clean(String(repeating: "a", count: 9000))?.count, PromptQueue.longest)
    }

    func testMoveRemoveAndClear() {
        var queue = PromptQueue()
        queue.add("a")
        queue.add("b")
        queue.add("c")
        let c = queue.items[2].id
        queue.move(c, by: -1)
        XCTAssertEqual(queue.items.map(\.text), ["a", "c", "b"])
        queue.move(c, by: -5)
        XCTAssertEqual(queue.items.map(\.text), ["c", "a", "b"])
        queue.remove(c)
        XCTAssertEqual(queue.items.map(\.text), ["a", "b"])
        queue.clear()
        XCTAssertTrue(queue.isEmpty)
    }

    func testNothingGoesWithoutTheHooksSayingTheTurnEnded() {
        var queue = PromptQueue()
        queue.add("next")
        let now = start.addingTimeInterval(10)
        XCTAssertEqual(queue.hold(.init(hook: nil), now: now), .noHooks)
        XCTAssertEqual(queue.hold(.init(hook: AgentHookPane(phase: .working, since: start)), now: now), .working)
        XCTAssertEqual(queue.hold(.init(hook: AgentHookPane(phase: .asking, since: start)), now: now), .asking)
        // Just ended: a moment for the input to come back.
        XCTAssertEqual(queue.hold(.init(hook: idle(now.addingTimeInterval(-0.5))), now: now), .settling)
        XCTAssertNil(queue.hold(.init(hook: idle(start)), now: now))
    }

    func testHoldsAtMarksAsksLocksPausesAndProduction() {
        var queue = PromptQueue()
        queue.add("next")
        let now = start.addingTimeInterval(10)
        let hook = idle(start)
        XCTAssertEqual(queue.hold(.init(hook: hook, mark: .waiting), now: now), .waitsForYou)
        XCTAssertEqual(queue.hold(.init(hook: hook, mark: .failed), now: now), .failed)
        XCTAssertEqual(queue.hold(.init(hook: hook, terraformAsk: true), now: now), .terraformAsk)
        XCTAssertEqual(queue.hold(.init(hook: hook, locked: true), now: now), .locked)
        XCTAssertEqual(queue.hold(.init(hook: hook, production: true), now: now), .production)
        queue.paused = true
        XCTAssertEqual(queue.hold(.init(hook: hook), now: now), .paused)
        // Production says so even when paused: it is never sent there.
        XCTAssertEqual(queue.hold(.init(hook: hook, production: true), now: now), .production)
        XCTAssertEqual(PromptQueue().hold(.init(hook: hook), now: now), .empty)
    }

    func testOneAtATimeUntilTheNextTurnHasBegunAndEnded() {
        var queue = PromptQueue()
        queue.add("first")
        queue.add("second")
        let now = start.addingTimeInterval(10)
        XCTAssertEqual(queue.take(now: now)?.text, "first")
        // The hooks haven't moved since: the same idle doesn't send the next.
        XCTAssertEqual(queue.hold(.init(hook: idle(start)), now: now.addingTimeInterval(5)), .sent)
        // Its turn ran and ended.
        let ended = now.addingTimeInterval(20)
        XCTAssertNil(queue.hold(.init(hook: idle(ended)), now: ended.addingTimeInterval(2)))
        XCTAssertEqual(queue.take(now: ended.addingTimeInterval(2))?.text, "second")
        XCTAssertNil(queue.take())
    }

    func testPutBackReturnsItToTheFront() {
        var queue = PromptQueue()
        queue.add("a")
        queue.add("b")
        let a = queue.take(now: start)!
        queue.putBack(a)
        XCTAssertEqual(queue.items.map(\.text), ["a", "b"])
        XCTAssertNil(queue.hold(.init(hook: idle(start.addingTimeInterval(-10))), now: start.addingTimeInterval(5)))
    }
}
