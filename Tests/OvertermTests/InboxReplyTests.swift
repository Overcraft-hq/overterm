import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// A reply from the Inbox (AGT-N4, Overcraft-hq/issue-tracker#109): only an
/// agent's pane waiting with no choices on screen takes one, and what is
/// typed is one plain line.
@MainActor
final class InboxReplyTests: XCTestCase {
    private func waiting(_ agent: Agent?) -> Tab {
        let tab = Tab(terminal: TerminalView(), agent: agent)
        tab.activity.handle(.notification(title: "Claude", body: "is waiting for your input"), visible: false)
        return tab
    }

    func testAnAgentWaitingWithNoChoicesTakesAReply() throws {
        let tab = waiting(.claude)
        let inbox = InboxModel()
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in "Which file should I start with?\n> " })
        let entry = try XCTUnwrap(inbox.entries.first)
        XCTAssertEqual(entry.askingAgent, .claude)
        XCTAssertTrue(InboxModel.repliable(entry))
    }

    func testAPlainShellNeverTakesOne() throws {
        let tab = waiting(nil)
        let inbox = InboxModel()
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in "$ " })
        let entry = try XCTUnwrap(inbox.entries.first)
        XCTAssertNil(entry.askingAgent)
        XCTAssertFalse(InboxModel.repliable(entry), "a shell would run the reply as a command")
    }

    func testChoicesOnScreenAreAnsweredByTheirButtonsNotAReply() throws {
        let tab = waiting(.claude)
        let inbox = InboxModel()
        let question = """
            Do you want to make this edit?
            ❯ 1. Yes
              2. No
            """
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in question })
        let entry = try XCTUnwrap(inbox.entries.first)
        XCTAssertNotNil(entry.prompt)
        XCTAssertFalse(InboxModel.repliable(entry))
    }

    func testAFinishedTabTakesNoReply() throws {
        let tab = Tab(terminal: TerminalView(), agent: .claude)
        tab.activity.handle(.commandFinished(exitCode: 0, seconds: 60), visible: false)
        let inbox = InboxModel()
        inbox.refresh(tabs: [tab], group: { _ in nil }, screen: { _ in "" })
        let entry = try XCTUnwrap(inbox.entries.first)
        XCTAssertFalse(InboxModel.repliable(entry))
    }

    func testTheReplyIsOneLineWithNoControlCharacters() {
        XCTAssertEqual(InboxModel.reply("  start with the parser\n"), "start with the parser")
        XCTAssertEqual(InboxModel.reply("one\ntwo\tthree"), "one two three")
        XCTAssertEqual(InboxModel.reply("a\u{1b}[201~b\u{7}"), "a[201~b", "no escape can end the paste early")
        XCTAssertNil(InboxModel.reply(" \n\t "))
        XCTAssertEqual(InboxModel.reply(String(repeating: "x", count: 50), limit: 10)?.count, 10)
    }

    /// opencode's dialog, or choices that wrapped: the words would be
    /// dropped and the Return after them would allow it.
    func testADialogTakesNoReply() throws {
        for screen in [
            "△ Permission required\n  $ npm run migrate\n  Allow once   Allow always   Reject",
            "Run this command?\n› 1. Yes\n  2. Yes, for commands that start with\n     `make` (p)\n  3. No",
        ] {
            let inbox = InboxModel()
            inbox.refresh(tabs: [waiting(.opencode)], group: { _ in nil }, screen: { _ in screen })
            let entry = try XCTUnwrap(inbox.entries.first)
            XCTAssertNil(entry.prompt)
            XCTAssertTrue(entry.dialog)
            XCTAssertFalse(InboxModel.repliable(entry))
        }
    }

    /// Return goes after the words only once they are on the screen.
    func testTheWordsHaveArrivedOnlyWhenTheScreenShowsThem() {
        let box = "│ > ▌            │"
        XCTAssertTrue(InboxModel.arrived("no, use the parser", before: box, now: "│ > no, use the   │\n│   parser        │"), "wrapped in its box")
        XCTAssertFalse(InboxModel.arrived("no, use the parser", before: box, now: box), "dropped")
        XCTAssertFalse(InboxModel.arrived("yes", before: "Shall I? yes or no", now: "Shall I? yes or no"), "there before")
        XCTAssertTrue(InboxModel.arrived("yes", before: "Shall I? yes or no\n> ", now: "Shall I? yes or no\n> yes"))
        XCTAssertTrue(InboxModel.arrived(String(repeating: "word ", count: 300), before: box, now: "│ > [Pasted text #1] │"), "folded")
        XCTAssertFalse(InboxModel.arrived("  ", before: box, now: box + " "))
    }
}
