import XCTest

@testable import Overterm
@testable import OvertermCore

/// AGT-N8: a working agent with nothing new for a while, or one waiting
/// a long time, is quiet; nothing else is.
final class AgentQuietTests: XCTestCase {
    let now = Date(timeIntervalSince1970: 1_000_000)
    let after: TimeInterval = 600

    func testWorkingWithNothingNewIsQuietOnceLongEnough() {
        let since = now.addingTimeInterval(-700)
        let quiet = AgentQuiet.judge(
            working: true, workingSince: now.addingTimeInterval(-3_000), waitingSince: nil, lastChange: since, now: now, after: after)
        XCTAssertEqual(quiet, AgentQuiet(kind: .stalled, since: since))
        XCTAssertNil(
            AgentQuiet.judge(
                working: true, workingSince: nil, waitingSince: nil, lastChange: now.addingTimeInterval(-500), now: now, after: after))
    }

    func testWorkingCountsFromWhenItBeganIfNothingNewerWasSeen() {
        // Lines from long ago, but it only began working 2 minutes ago.
        XCTAssertNil(
            AgentQuiet.judge(
                working: true, workingSince: now.addingTimeInterval(-120), waitingSince: nil,
                lastChange: now.addingTimeInterval(-5_000), now: now, after: after))
    }

    func testAnIdleAgentIsNeverQuiet() {
        XCTAssertNil(
            AgentQuiet.judge(
                working: false, workingSince: nil, waitingSince: nil, lastChange: now.addingTimeInterval(-90_000), now: now, after: after))
    }

    func testWaitingLongIsQuietWhateverItsScreen() {
        let since = now.addingTimeInterval(-1_500)
        XCTAssertEqual(
            AgentQuiet.judge(working: true, workingSince: nil, waitingSince: since, lastChange: now, now: now, after: after),
            AgentQuiet(kind: .waiting, since: since))
        XCTAssertNil(
            AgentQuiet.judge(
                working: false, workingSince: nil, waitingSince: now.addingTimeInterval(-60), lastChange: nil, now: now, after: after))
    }

    func testZeroMinutesNeverMarks() {
        XCTAssertNil(
            AgentQuiet.judge(
                working: true, workingSince: .distantPast, waitingSince: .distantPast, lastChange: .distantPast, now: now, after: 0))
    }

    func testItsWords() {
        let quiet = AgentQuiet(kind: .stalled, since: now.addingTimeInterval(-12 * 60))
        XCTAssertEqual(quiet.text(agent: "Codex", now: now), "Codex seems to be working, but nothing new for 12 min")
        XCTAssertEqual(AgentQuiet(kind: .waiting, since: now.addingTimeInterval(-65 * 60)).text(agent: nil, now: now), "Waiting for you for 1 h 5 min")
        XCTAssertEqual(AgentQuiet.duration(7_200), "2 h")
        XCTAssertEqual(AgentQuiet.duration(10), "1 min")
    }

    func testATickingTimerIsNoChangeButNewWordsAre() {
        let a = "Running tests\n⠋ Working (12s • esc to interrupt)"
        let b = "Running tests\n⠙ Working (47s • esc to interrupt)"
        let c = "Running tests\nAll passed\n⠙ Working (47s • esc to interrupt)"
        XCTAssertEqual(AgentQuiet.digest(a), AgentQuiet.digest(b))
        XCTAssertNotEqual(AgentQuiet.digest(b), AgentQuiet.digest(c))
    }

    func testItsInterruptHintSaysItWorks() {
        XCTAssertTrue(AgentQuiet.workingOnScreen("• Working (3s • esc to interrupt)"))
        XCTAssertTrue(AgentQuiet.workingOnScreen("⠏ Thinking (esc to cancel, 4s)"))
        XCTAssertTrue(AgentQuiet.workingOnScreen("  esc interrupt"))
        XCTAssertFalse(AgentQuiet.workingOnScreen("> type a message\n? for shortcuts"))
    }

    func testWorkingSinceFollowsProgress() {
        var activity = TabActivity()
        XCTAssertNil(activity.workingSince)
        activity.handle(.progress(active: true, failed: false), visible: false)
        let began = activity.workingSince
        XCTAssertNotNil(began)
        activity.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertEqual(activity.workingSince, began)
        activity.handle(.progress(active: false, failed: false), visible: false)
        XCTAssertNil(activity.workingSince)
    }

    func testQuietSettingsAreOffForNotificationsByDefault() {
        let minutes = SettingsSchema.all.first { $0.key == "notifications.quietMinutes" }
        let notify = SettingsSchema.all.first { $0.key == "notifications.quiet" }
        XCTAssertEqual(minutes?.defaultValue, .int(AgentQuiet.defaultMinutes))
        XCTAssertEqual(notify?.defaultValue, .bool(false))
    }
}
