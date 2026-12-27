import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// AGT-U9's second half, D-12 (b) (Overcraft-hq/issue-tracker#64, #72):
/// a waiting agent answered from its notification. What the notification
/// offers and what a press asks for — no notification is posted here.
@MainActor
final class NotificationAnswersTests: XCTestCase {
    private let screen = """
        Bash command
          rm -rf build && swift build

        Do you want to proceed?
        ❯ 1. Yes
          2. Yes, and don't ask again for swift build commands in /tmp/x
          3. No, and tell Claude what to do differently (esc)
        """

    private func prompt() throws -> AgentPrompt { try XCTUnwrap(AgentPrompt.question(in: screen)) }

    func testTheAgentsOwnChoicesBecomeButtonsThenOpen() throws {
        let asked = try prompt()
        let answers = try XCTUnwrap(
            NotificationAnswers.make(
                enabled: true, waiting: true, agent: .claude, terraformAsking: false, mcpAsked: false, prompt: asked, repliable: false))
        XCTAssertEqual(answers.buttons.map(\.identifier), ["overterm.choice.1", "overterm.choice.2", "overterm.choice.3", "overterm.open"])
        XCTAssertEqual(answers.buttons.first?.title, "1. Yes")
        XCTAssertEqual(answers.buttons.map(\.destructive), [false, false, true, false], "the one that says no is drawn so")
        XCTAssertTrue(answers.buttons.allSatisfy { $0.title.count <= NotificationAnswers.titleLimit }, "long labels cut")
        XCTAssertFalse(answers.reply, "choices read: no reply field")
        XCTAssertEqual(answers.prompt, asked)
    }

    func testAReplyOnlyWhereTheInboxTakesOne() throws {
        let reply = try XCTUnwrap(
            NotificationAnswers.make(enabled: true, waiting: true, agent: .opencode, terraformAsking: false, mcpAsked: false, prompt: nil, repliable: true))
        XCTAssertTrue(reply.reply)
        XCTAssertEqual(reply.buttons.map(\.identifier), ["overterm.open"])
        XCTAssertEqual(reply.replyPlaceholder, "Reply to \(Agent.opencode.name)")
        XCTAssertNil(
            NotificationAnswers.make(enabled: true, waiting: true, agent: .claude, terraformAsking: false, mcpAsked: false, prompt: nil, repliable: false),
            "no choices and no reply: Open alone, as before")
    }

    func testNoAnswerWhereTheInboxWouldNotGiveOne() throws {
        let asked = try prompt()
        func make(enabled: Bool = true, waiting: Bool = true, agent: Agent? = .claude, terraform: Bool = false, mcp: Bool = false) -> NotificationAnswers? {
            NotificationAnswers.make(enabled: enabled, waiting: waiting, agent: agent, terraformAsking: terraform, mcpAsked: mcp, prompt: asked, repliable: true)
        }
        XCTAssertNotNil(make())
        XCTAssertNil(make(enabled: false), "the setting off")
        XCTAssertNil(make(waiting: false), "nothing waits")
        XCTAssertNil(make(agent: nil), "no agent seen in the pane: a choice would run in a shell")
        XCTAssertNil(make(terraform: true), "a Terraform write is never answered by Overterm")
        XCTAssertNil(make(mcp: true), "an MCP write is answered by its own card")
        let many = AgentPrompt(
            question: "Which one?", choices: (1...5).map { .init(key: "\($0)", label: "Option \($0)", isDefault: $0 == 1) }, preview: [])
        XCTAssertNil(
            NotificationAnswers.make(enabled: true, waiting: true, agent: .claude, terraformAsking: false, mcpAsked: false, prompt: many, repliable: false),
            "more choices than buttons: answered in the tab")
    }

    func testAButtonShowsNoPassword() {
        let choice = AgentPrompt.Choice(key: "2", label: "Yes, always for mysql -pmade-up-pw", isDefault: false)
        XCTAssertEqual(NotificationAnswers.title(choice), "2. Yes, always for mysql -p••••••")
    }

    func testTheSameButtonsShareACategory() throws {
        let asked = try prompt()
        let one = NotificationAnswers.make(enabled: true, waiting: true, agent: .claude, terraformAsking: false, mcpAsked: false, prompt: asked, repliable: false)
        let again = NotificationAnswers.make(enabled: true, waiting: true, agent: .claude, terraformAsking: false, mcpAsked: false, prompt: asked, repliable: false)
        let reply = NotificationAnswers.make(enabled: true, waiting: true, agent: .claude, terraformAsking: false, mcpAsked: false, prompt: nil, repliable: true)
        XCTAssertEqual(one?.categoryIdentifier, again?.categoryIdentifier)
        XCTAssertNotEqual(one?.categoryIdentifier, reply?.categoryIdentifier)
        XCTAssertTrue(one?.categoryIdentifier.hasPrefix("overterm.answers.") ?? false)
    }

    func testAPressIsReadAsWhatItAsks() {
        func read(_ action: String, _ text: String? = nil) -> NotificationAnswers.Response {
            NotificationAnswers.response(action: action, text: text, defaultIdentifier: "default", dismissIdentifier: "dismiss")
        }
        XCTAssertEqual(read("default"), .open, "the notification itself")
        XCTAssertEqual(read("overterm.open"), .open)
        XCTAssertEqual(read("dismiss"), .none)
        XCTAssertEqual(read("overterm.choice.2"), .choice("2"))
        XCTAssertEqual(read("overterm.choice."), .none)
        XCTAssertEqual(read("overterm.reply", "run the tests"), .reply("run the tests"))
        XCTAssertEqual(read("overterm.reply"), .reply(""))
        XCTAssertEqual(read("something.else"), .none, "a button this version doesn't know does nothing")
    }

    func testTheBodyShowsTheQuestionAndWhatItIsAbout() {
        XCTAssertEqual(
            NotificationAnswers.body(question: "Do you want to proceed?", preview: ["Bash command", "", "  swift build"], note: "waiting"),
            "Bash command\nswift build\nDo you want to proceed?")
        XCTAssertEqual(NotificationAnswers.body(question: nil, preview: [], note: "Claude is waiting for you"), "Claude is waiting for you")
        let long = NotificationAnswers.body(question: "Proceed?", preview: [String(repeating: "x", count: 500)], note: "", limit: 100)
        XCTAssertEqual(long.count, 100)
        XCTAssertTrue(long.hasSuffix("x…\nProceed?"), "the question is kept, and it is said that the command is cut")
        XCTAssertEqual(
            NotificationAnswers.body(question: "Proceed?", preview: ["rm -rf build", "", "make", "make test", "make lint", "make app"], note: ""),
            "rm -rf build\nmake\nmake test\n… 2 more lines: read it in the tab\nProceed?", "from its beginning, and how much is left out")
        XCTAssertEqual(
            NotificationAnswers.body(question: "Proceed?", preview: ["make"], beginsAbove: true, note: ""),
            "make\n… the beginning isn't on its screen: read it in the tab\nProceed?")
    }
}
