import XCTest

@testable import Overterm
@testable import OvertermCore

/// What a waiting tab shows in place of its title (`TabQuestion`): only
/// while it waits with something to say, on one line, without its agent's
/// name in front — and never while presenting or with the setting off.
@MainActor
final class TabQuestionTests: XCTestCase {
    private func waiting(_ title: String, _ body: String) -> TabActivity {
        var activity = TabActivity()
        activity.handle(.notification(title: title, body: body), visible: false)
        return activity
    }

    func testTheQuestionWithoutWhoAsks() {
        XCTAssertEqual(TabQuestion.text(waiting("Claude Code", "needs your permission")), "Needs your permission")
        XCTAssertEqual(TabQuestion.text(waiting("Codex", "Allow `git push`?")), "Allow `git push`?")
        XCTAssertEqual(TabQuestion.text(waiting("make", "done?")), "make — done?", "someone who isn't an agent keeps its name")
        var hook = TabActivity()
        hook.hookAsked("Claude asks to run git push", visible: false)
        XCTAssertEqual(TabQuestion.text(hook), "Claude asks to run git push")
    }

    func testOnlyWhileItWaitsWithWords() {
        XCTAssertNil(TabQuestion.text(TabActivity()))
        var bell = TabActivity()
        bell.handle(.bell, visible: false)
        XCTAssertEqual(bell.mark, .waiting)
        XCTAssertNil(TabQuestion.text(bell), "a bell asks nothing: the title stays")
        var failed = TabActivity()
        failed.handle(.commandFinished(exitCode: 1, seconds: 60), visible: false)
        XCTAssertNil(TabQuestion.text(failed), "a failure is not a question")
        var answered = waiting("Claude Code", "needs your permission")
        answered.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertNil(TabQuestion.text(answered), "answered: the title is back")
    }

    func testOneLineAndCut() {
        XCTAssertEqual(TabQuestion.text(waiting("", "Run this?\n  rm -r build")), "Run this? rm -r build")
        let long = TabQuestion.text(waiting("", String(repeating: "a", count: 300)))
        XCTAssertEqual(long?.count, 120)
        XCTAssertEqual(long?.hasSuffix("…"), true)
    }

    func testHiddenWhilePresenting() {
        let tab = Tab(terminal: TerminalView())
        tab.activity = waiting("Claude Code", "needs your permission")
        XCTAssertEqual(tab.shownQuestion, "Needs your permission")
        SplitHostView.presenting = true
        defer { SplitHostView.presenting = false }
        XCTAssertNil(tab.shownQuestion)
    }
}
