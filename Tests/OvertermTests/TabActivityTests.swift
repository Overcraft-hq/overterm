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

final class TabActivityTests: XCTestCase {
    func testBellInABackgroundTabMarksItWaitingOnce() {
        var activity = TabActivity()
        XCTAssertTrue(activity.handle(.bell, visible: false))
        XCTAssertEqual(activity.mark, .waiting)
        XCTAssertTrue(activity.needsAttention)
        XCTAssertFalse(activity.handle(.bell, visible: false), "already waiting: no second notification")
    }

    func testNothingIsMarkedWhileYouAreLooking() {
        var activity = TabActivity()
        XCTAssertFalse(activity.handle(.bell, visible: true))
        XCTAssertFalse(activity.handle(.notification(title: "Claude", body: "Waiting"), visible: true))
        XCTAssertEqual(activity.mark, .none)
    }

    func testWorkingIsTrackedEvenWhileVisible() {
        var activity = TabActivity()
        activity.handle(.progress(active: true, failed: false), visible: true)
        XCTAssertTrue(activity.isWorking, "the working animation shows on the tab you're looking at too")
        activity.handle(.progress(active: false, failed: false), visible: true)
        XCTAssertFalse(activity.isWorking)
        XCTAssertEqual(activity.mark, .none, "you saw it finish")
    }

    func testNotificationCarriesItsText() {
        var activity = TabActivity()
        activity.handle(.notification(title: "Claude Code", body: "needs your permission"), visible: false)
        XCTAssertEqual(activity.note, "Claude Code — needs your permission")
    }

    /// Codex's says the whole command it asks for.
    func testANotificationShowsNoPassword() {
        var activity = TabActivity()
        activity.handle(.notification(title: "Codex", body: "Approval requested: mysql -pmade-up-pw shop"), visible: false)
        XCTAssertEqual(activity.note, "Codex — Approval requested: mysql -p•••••• shop")
    }

    func testFinishingOutOfSightMarksDone() {
        var activity = TabActivity()
        activity.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertEqual(activity.mark, .none, "starting work is not news")
        XCTAssertTrue(activity.handle(.progress(active: false, failed: false), visible: false))
        XCTAssertEqual(activity.mark, .done)
        XCTAssertFalse(activity.isWorking)
    }

    func testProgressRemovedWithoutWorkIsNotNews() {
        var activity = TabActivity()
        XCTAssertFalse(activity.handle(.progress(active: false, failed: false), visible: false))
    }

    func testFailures() {
        var activity = TabActivity()
        XCTAssertTrue(activity.handle(.progress(active: false, failed: true), visible: false))
        XCTAssertEqual(activity.mark, .failed)
        var command = TabActivity()
        XCTAssertFalse(command.handle(.commandFinished(exitCode: 0, seconds: 2), visible: false), "short commands are not news")
        XCTAssertTrue(command.handle(.commandFinished(exitCode: 1, seconds: 42), visible: false))
        XCTAssertEqual(command.mark, .failed)
        XCTAssertEqual(command.note, "Command failed (exit 1)")
        var ok = TabActivity()
        ok.handle(.commandFinished(exitCode: 0, seconds: 42), visible: false)
        XCTAssertEqual(ok.mark, .done)
    }

    func testMarksOnlyGoUpUntilSeen() {
        var activity = TabActivity()
        activity.handle(.notification(title: "Claude Code", body: "?"), visible: false)
        activity.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertEqual(activity.mark, .none, "work resumed: the question was answered")
        activity.handle(.bell, visible: false)
        activity.handle(.progress(active: false, failed: false), visible: false)
        XCTAssertEqual(activity.mark, .waiting, "done doesn't hide that it wants you")
        activity.handle(.progress(active: false, failed: true), visible: false)
        XCTAssertEqual(activity.mark, .waiting, "nor does failed")
    }

    /// An agent that called one of Overterm's tools works until the tool
    /// has answered: its progress is no answer to the write that waits.
    func testAWriteThatWaitsKeepsItsMarkWhileItsAgentWorks() {
        var tool = TabActivity()
        XCTAssertTrue(tool.mcpAsked("scale deployment/api to 0", visible: false))
        tool.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertEqual(tool.mark, .waiting)
        XCTAssertEqual(tool.note, "scale deployment/api to 0")
        XCTAssertNotNil(tool.waitingSince)
        XCTAssertTrue(tool.isWorking)
        XCTAssertTrue(tool.mcpAnswered("scale deployment/api to 0"), "and goes once it is answered")
        XCTAssertEqual(tool.mark, .none)
        tool.handle(.bell, visible: false)
        tool.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertEqual(tool.mark, .none, "another question after it is the agent's own again")

        var terraform = TabActivity()
        terraform.terraformAsked("asks to run terraform apply", visible: false)
        terraform.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertEqual(terraform.mark, .waiting, "another pane's agent works: the ask is still on the screen")
        XCTAssertTrue(terraform.terraformAnswered())

        var hook = TabActivity()
        hook.hookAsked("Claude asks to run make", visible: false)
        hook.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertEqual(hook.mark, .none, "the agent's own question was answered")
    }

    func testSeenClears() {
        var activity = TabActivity()
        activity.handle(.bell, visible: false)
        activity.seen()
        XCTAssertEqual(activity.mark, .none)
        XCTAssertNil(activity.note)
        XCTAssertTrue(activity.handle(.bell, visible: false), "can be marked again after being seen")
    }

    /// Left Behind's note (docs/design/activity/analysis.md, 6.9, D-17).
    func testAnAgentsLeftoversAreADoneNoteWithItsProvenance() {
        var activity = TabActivity()
        XCTAssertTrue(activity.leftBehind("Claude finished — left acme-server :3001 running", visible: false))
        XCTAssertEqual(activity.mark, .done, "done, never failed: the agent did finish")
        XCTAssertTrue(activity.fromLeftBehind)
        XCTAssertEqual(activity.note, "Claude finished — left acme-server :3001 running")
        XCTAssertFalse(activity.leftBehind("Claude finished — left acme-server :3001 running", visible: false), "the same note isn't news twice")
        XCTAssertTrue(activity.leftBehind("Claude finished — left acme-server :3001 and 1 more running", visible: false), "a newer one says itself")
        XCTAssertTrue(activity.handle(.bell, visible: false))
        XCTAssertFalse(activity.fromLeftBehind, "a higher mark is someone else's")
        XCTAssertFalse(activity.leftBehind("Codex finished — left acme-sleep running", visible: false), "under a higher mark the mark stays")
        XCTAssertEqual(activity.mark, .waiting)
        activity.seen()
        XCTAssertFalse(activity.leftBehind("Codex finished — left acme-sleep running", visible: true), "looked at: marked, not told")
        XCTAssertEqual(activity.mark, .done, "what it left isn't on the screen")
        XCTAssertTrue(activity.fromLeftBehind)
    }

    func testTheLongCommandThresholdIsTheSettingsNotTen() {
        var slow = TabActivity()
        XCTAssertFalse(slow.handle(.commandFinished(exitCode: 0, seconds: 42), visible: false, longCommand: 60), "under a minute: not news")
        XCTAssertTrue(slow.handle(.commandFinished(exitCode: 0, seconds: 61), visible: false, longCommand: 60))
        var quick = TabActivity()
        XCTAssertTrue(quick.handle(.commandFinished(exitCode: 1, seconds: 3), visible: false, longCommand: 2))
        XCTAssertEqual(quick.mark, .failed)
    }

    func testABellThatDoesntMarkLeavesTheTabAlone() {
        var activity = TabActivity()
        XCTAssertFalse(activity.handle(.bell, visible: false, bellMarks: false))
        XCTAssertEqual(activity.mark, .none, "terminal.bell sound or off: no waiting mark")
        XCTAssertTrue(activity.handle(.notification(title: "Claude", body: "waits"), visible: false, bellMarks: false), "a notification still marks")
    }

    func testAPercentageComesAndGoesWithTheWork() {
        var activity = TabActivity()
        activity.handle(.progress(active: true, failed: false, percent: 40), visible: false)
        XCTAssertEqual(activity.percent, 40)
        activity.handle(.progress(active: true, failed: false, percent: 140), visible: false)
        XCTAssertEqual(activity.percent, 100, "never past the end")
        activity.handle(.progress(active: true, failed: false), visible: false)
        XCTAssertNil(activity.percent, "no number any more: the bar sweeps")
        XCTAssertTrue(activity.isWorking)
        activity.handle(.progress(active: true, failed: false, percent: 80), visible: false)
        activity.handle(.progress(active: false, failed: false), visible: false)
        XCTAssertNil(activity.percent)
        XCTAssertEqual(activity.mark, .done)
    }

    func testTheBarFillsWithThePercentage() {
        XCTAssertEqual(WorkingBar.filled(50, of: 100), 50)
        XCTAssertEqual(WorkingBar.filled(0, of: 100), 2, "begun, though nothing is done")
        XCTAssertEqual(WorkingBar.filled(100, of: 100), 100)
        XCTAssertEqual(WorkingBar.filled(130, of: 100), 100)
    }

    func testMarkAsUnreadPutsBackWhatYouLookedAt() {
        var activity = TabActivity()
        activity.handle(.notification(title: "Claude Code", body: "needs your permission"), visible: false)
        let since = activity.waitingSince
        activity.seen()
        activity.seen()
        XCTAssertEqual(activity.mark, .none, "a second look forgets nothing")
        activity.markedUnread()
        XCTAssertEqual(activity.mark, .waiting)
        XCTAssertEqual(activity.note, "Claude Code — needs your permission")
        XCTAssertEqual(activity.waitingSince, since, "it has waited since it asked")
        activity.seen()
        XCTAssertEqual(activity.mark, .none, "the next visit takes it")
    }

    /// A question is more urgent than the failure before it, and says
    /// nothing of it: once it is answered, the failure is still news.
    func testAnAnsweredQuestionLeavesAFailureNobodyHasSeen() {
        let ways: [(name: String, ask: (inout TabActivity) -> Void, answer: (inout TabActivity) -> Void)] = [
            ("screen", { $0.agentAsked("Claude asks", visible: false) }, { $0.agentAnswered() }),
            ("hooks", { $0.hookAsked("Claude asks", visible: false) }, { $0.hookAnswered() }),
            ("tool", { $0.mcpAsked("scale api to 0", visible: false) }, { $0.mcpAnswered("scale api to 0") }),
            ("terraform", { $0.terraformAsked("asks to apply", visible: false) }, { $0.terraformAnswered() }),
            ("work", { $0.handle(.bell, visible: false) }, { $0.handle(.progress(active: true, failed: false), visible: false) }),
        ]
        for way in ways {
            var activity = TabActivity()
            activity.handle(.commandFinished(exitCode: 2, seconds: 60), visible: false)
            way.ask(&activity)
            XCTAssertEqual(activity.mark, .waiting, way.name)
            way.answer(&activity)
            XCTAssertEqual(activity.mark, .failed, way.name)
            XCTAssertEqual(activity.note, "Command failed (exit 2)", way.name)
            XCTAssertNil(activity.waitingSince, way.name)

            // Looked at while it asked: both are seen.
            way.ask(&activity)
            activity.seen()
            way.ask(&activity)
            way.answer(&activity)
            XCTAssertEqual(activity.mark, .none, way.name)

            // Something finished is no failure: it goes with the question, as ever.
            activity.handle(.commandFinished(exitCode: 0, seconds: 60), visible: false)
            way.ask(&activity)
            way.answer(&activity)
            XCTAssertEqual(activity.mark, .none, way.name)
        }
    }

    /// What says when it is over does so under a question too.
    func testAFailureThatEndsWhileAQuestionWaitsIsOver() {
        let ways: [(name: String, fail: (inout TabActivity) -> Void, recover: (inout TabActivity) -> Void)] = [
            ("cluster", { $0.clusterFailed("api: CrashLoopBackOff", visible: false) }, { $0.clusterRecovered() }),
            ("CI", { $0.ciFailed("#7 is red", visible: false) }, { $0.ciRecovered() }),
            ("disk", { $0.diskFull("The disk is full", visible: false) }, { $0.diskRecovered() }),
        ]
        for way in ways {
            for isOver in [true, false] {
                var activity = TabActivity()
                way.fail(&activity)
                let before = activity.note
                activity.terraformAsked("asks to apply", visible: false)
                if isOver { way.recover(&activity) }
                XCTAssertEqual(activity.mark, .waiting, way.name)
                activity.terraformAnswered()
                XCTAssertEqual(activity.mark, isOver ? .none : .failed, way.name)
                XCTAssertEqual(activity.note, isOver ? nil : before, way.name)
                // Its own still: it goes when it is over.
                way.recover(&activity)
                XCTAssertEqual(activity.mark, .none, way.name)
            }
        }
    }

    func testMarkAsUnreadAfterTheTabMovedOnIsAPlainMark() {
        var activity = TabActivity()
        activity.markedUnread()
        XCTAssertEqual(activity.mark, .done)
        XCTAssertEqual(activity.note, "Marked as unread")
        var moved = TabActivity()
        moved.handle(.notification(title: "", body: "Run it?"), visible: false)
        moved.seen()
        moved.handle(.progress(active: true, failed: false), visible: true)
        moved.markedUnread()
        XCTAssertEqual(moved.mark, .done, "the question was answered: it isn't asked again")
        var answered = TabActivity()
        answered.hookAsked("Claude asks to run make", visible: false)
        answered.hookAnswered()
        answered.markedUnread()
        XCTAssertEqual(answered.mark, .done, "nor one its hooks said was answered")
    }

    func testMarkAsUnreadLeavesAMarkAlone() {
        var activity = TabActivity()
        activity.handle(.commandFinished(exitCode: 2, seconds: 60), visible: false)
        activity.markedUnread()
        XCTAssertEqual(activity.mark, .failed)
    }
}
