import XCTest

@testable import Overterm

/// P05 (Overcraft-hq/issue-tracker#15), GIT-G11: New Task's text goes to
/// its agent once the agent is up and its screen has settled — never into
/// a shell whose agent didn't start.
final class TaskPromptTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_000_000)

    private func at(_ seconds: TimeInterval) -> Date { start.addingTimeInterval(seconds) }

    func testTheTextWaitsForTheAgentAndASettledScreen() {
        var wait = TaskPromptWait(started: start)
        XCTAssertEqual(wait.step(now: at(0.4), agentRunning: false, readsKeys: false, screen: "% claude"), .wait, "the shell still")
        XCTAssertEqual(wait.step(now: at(0.8), agentRunning: true, readsKeys: true, screen: ""), .wait, "the agent's screen not drawn yet")
        XCTAssertEqual(wait.step(now: at(1.2), agentRunning: true, readsKeys: true, screen: "╭ Welcome"), .wait)
        XCTAssertEqual(wait.step(now: at(1.6), agentRunning: true, readsKeys: true, screen: "╭ Welcome\n> "), .wait, "still drawing")
        XCTAssertEqual(wait.step(now: at(2.4), agentRunning: true, readsKeys: true, screen: "╭ Welcome\n> "), .wait, "not settled for long enough")
        XCTAssertEqual(wait.step(now: at(3.2), agentRunning: true, readsKeys: true, screen: "╭ Welcome\n> "), .deliver)
    }

    func testABlankScreenInBetweenSettlesAnew() {
        var wait = TaskPromptWait(started: start)
        _ = wait.step(now: at(0.2), agentRunning: true, readsKeys: true, screen: "> ")
        XCTAssertEqual(wait.step(now: at(1.2), agentRunning: true, readsKeys: true, screen: ""), .wait)
        XCTAssertEqual(wait.step(now: at(1.6), agentRunning: true, readsKeys: true, screen: "> "), .wait, "changed 0.4 s ago, not 1.4")
        XCTAssertEqual(wait.step(now: at(3.2), agentRunning: true, readsKeys: true, screen: "> "), .deliver)
    }

    func testAnAgentThatGoesStartsTheWaitOver() {
        var wait = TaskPromptWait(started: start)
        _ = wait.step(now: at(1), agentRunning: true, readsKeys: true, screen: "> ")
        XCTAssertEqual(wait.step(now: at(2), agentRunning: false, readsKeys: false, screen: "% "), .wait, "it exited: back to the shell")
        XCTAssertEqual(wait.step(now: at(3), agentRunning: true, readsKeys: true, screen: "> "), .wait)
        XCTAssertEqual(wait.step(now: at(3.8), agentRunning: true, readsKeys: true, screen: "> "), .wait, "its own time counts from its return")
        XCTAssertEqual(wait.step(now: at(4.6), agentRunning: true, readsKeys: true, screen: "> "), .deliver)
    }

    func testAnAgentThatNeverStartsIsGivenUp() {
        var wait = TaskPromptWait(started: start, timeout: 5)
        XCTAssertEqual(wait.step(now: at(4), agentRunning: false, readsKeys: false, screen: "% "), .wait)
        XCTAssertEqual(wait.step(now: at(5.1), agentRunning: false, readsKeys: false, screen: "% "), .giveUp, "never typed into the shell")
        var still = TaskPromptWait(started: start, timeout: 5)
        XCTAssertEqual(still.step(now: at(6), agentRunning: true, readsKeys: true, screen: "> "), .giveUp, "too late even with the agent there")
    }

    func testAnAgentSlowToDrawIsWaitedForLonger() {
        // Its command line still on the screen: its question may be about to come.
        var wait = TaskPromptWait(started: start)
        let line = "% claude"
        XCTAssertEqual(wait.step(now: at(0), agentRunning: true, readsKeys: false, screen: line), .wait)
        XCTAssertEqual(wait.step(now: at(9), agentRunning: true, readsKeys: false, screen: line), .wait)
        XCTAssertEqual(wait.step(now: at(10), agentRunning: true, readsKeys: false, screen: line), .deliver, "one that never reads keys gets it too")
    }

    func testAQuestionIsThePersonsToAnswer() {
        let trust = "Do you trust the files in this folder?\n\n❯ 1. Yes, I trust this folder\n  2. No, exit"
        let codex = "  Do you trust the contents of this directory?\n\n› 1. Yes, continue\n  2. No, quit\n\n  Press enter to continue"
        for question in [trust, codex] {
            XCTAssertTrue(TaskPromptWait.asks(question), question)
            var wait = TaskPromptWait(started: start)
            for second in stride(from: 0.0, through: 300, by: 10) {
                XCTAssertEqual(wait.step(now: at(second), agentRunning: true, readsKeys: true, screen: question), .wait, "\(second)")
            }
            XCTAssertEqual(wait.step(now: at(301), agentRunning: true, readsKeys: true, screen: "> "), .wait, "answered late: not given up")
            XCTAssertEqual(wait.step(now: at(302), agentRunning: true, readsKeys: true, screen: "> "), .wait)
            XCTAssertEqual(wait.step(now: at(302.5), agentRunning: true, readsKeys: true, screen: "> "), .deliver)
        }
        XCTAssertFalse(TaskPromptWait.asks("╭ Welcome\n> "))
        XCTAssertFalse(TaskPromptWait.asks("Tips:\n 1. Run /init\n 2. Ask for changes\n\n❯ "), "tips aren't a question")
    }

    func testATaskThatIsAListIsNoQuestion() {
        let list = "1. Fix the total\n2. Add a test"
        XCTAssertFalse(TaskPromptWait.asks("╭ Welcome\n\n❯ 1. Fix the total\n  2. Add a test", typed: list))
        XCTAssertTrue(TaskPromptWait.asks("Do you trust this folder?\n\n❯ 1. Yes\n  2. No", typed: "Fix the total"))
    }

    func testTheTextIsTheSheetsWithoutItsTrailingBlank() {
        XCTAssertEqual(TaskPromptWait.text("Sepete kupon kodu alanı ekle\n\n  "), "Sepete kupon kodu alanı ekle")
        XCTAssertEqual(TaskPromptWait.text("  first line\nsecond line\n"), "  first line\nsecond line", "its own lines kept")
        XCTAssertNil(TaskPromptWait.text(""), "no task: today's New Task")
        XCTAssertNil(TaskPromptWait.text(" \n\t"))
    }
}
