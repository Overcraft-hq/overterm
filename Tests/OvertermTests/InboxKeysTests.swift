import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// The Inbox's keys (AGT-U1, AGT-U2) and Clear Finished (AGT-U6):
/// Overcraft-hq/issue-tracker#77.
@MainActor
final class InboxKeysTests: XCTestCase {
    private let question = """
        Bash command

          rm -rf build

        Do you want to proceed?
        ❯ 1. Yes
          2. Yes, and don't ask again for rm commands in this project
          3. No, and tell Claude what to do differently (esc)
        """

    private func waitingTab(_ title: String) -> Tab {
        let tab = Tab(terminal: TerminalView())
        tab.customTitle = title
        tab.activity.handle(.bell, visible: false)
        return tab
    }

    func testEachKeyGivesTheButtonItsCardShows() throws {
        let tab = waitingTab("agent")
        let inbox = InboxModel()
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in self.question })
        XCTAssertEqual(inbox.choice(for: .answer)?.1.key, "1")
        XCTAssertEqual(inbox.choice(for: .always)?.1.key, "2", "A is the don't-ask-again choice, found by its words")
        XCTAssertEqual(inbox.choice(for: .deny)?.1.key, "3")
        XCTAssertEqual(inbox.choice(for: .deny)?.0, tab.id)
    }

    func testAKeyWithNoSuchButtonGivesNothing() {
        let tab = waitingTab("agent")
        let inbox = InboxModel()
        let plain = """
            Do you want to make this edit?
            ❯ 1. Yes
              2. No
            """
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in plain })
        XCTAssertNil(inbox.choice(for: .always), "no don't-ask-again on the card: A types nothing")
        XCTAssertEqual(inbox.choice(for: .deny)?.1.key, "2")
        // A card without choices: no key answers it.
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in "$ " })
        XCTAssertNil(inbox.choice(for: .answer))
        XCTAssertNil(inbox.choice(for: .deny))
    }

    func testATerraformAskIsNeverAnsweredByAKey() {
        let tab = waitingTab("infra")
        let inbox = InboxModel()
        let terraform = """
            Do you want to perform these actions?
              Terraform will perform the actions described above.
              Only 'yes' will be accepted to approve.

              Enter a value:
            """
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in terraform })
        XCTAssertNil(inbox.choice(for: .answer))
        XCTAssertNil(inbox.choice(for: .always))
        XCTAssertNil(inbox.choice(for: .deny))
    }

    func testOthersWaitLeavesOutTheOneAnswered() {
        let a = waitingTab("a")
        let b = waitingTab("b")
        let inbox = InboxModel()
        inbox.refresh(tabs: [a, b], group: { _ in nil }, screen: { _ in nil })
        XCTAssertTrue(inbox.othersWait(besides: a.id))
        inbox.refresh(tabs: [a], group: { _ in nil }, screen: { _ in nil })
        XCTAssertFalse(inbox.othersWait(besides: a.id), "the last answer gives the keyboard back to the terminal")
    }

    func testTheLegendNamesEveryKeyAndTheWayIn() {
        let lines = InboxModel.keyLegend(focus: "⌃⌥⌘5", close: "⌘I")
        XCTAssertEqual(lines.first, "J / K move · ↩ answer · A always · ⌫ deny · X dismiss")
        XCTAssertEqual(lines.last, "⌃⌥⌘5 gives the Inbox the keyboard · ⌘I closes")
        XCTAssertEqual(InboxModel.keyLegend(focus: nil, close: nil).count, 1, "an unbound command is left out, not drawn with a gap")
    }

    func testClearFinishedTakesOnlyWhatDismissCould() {
        let waiting = waitingTab("agent")
        let failed = Tab(terminal: TerminalView())
        failed.customTitle = "build"
        failed.activity.handle(.commandFinished(exitCode: 1, seconds: 30), visible: false)
        let done = Tab(terminal: TerminalView())
        done.customTitle = "tests"
        done.activity.handle(.commandFinished(exitCode: 0, seconds: 30), visible: false)
        let cluster = Tab(terminal: TerminalView())
        cluster.customTitle = "pod"
        _ = cluster.activity.clusterFailed("pod/web-1 crashed", visible: false)
        let behind = Tab(terminal: TerminalView())
        behind.customTitle = "left"
        _ = behind.activity.leftBehind("left 2 processes running", visible: false)
        let inbox = InboxModel()
        inbox.refresh(tabs: [waiting, failed, done, cluster, behind], group: { _ in nil }, screen: { _ in nil })
        XCTAssertEqual(Set(inbox.finished), [failed.id, done.id], "a cluster's and Left Behind's marks go on their own")
    }
}
