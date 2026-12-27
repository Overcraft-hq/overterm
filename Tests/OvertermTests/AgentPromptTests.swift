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

/// Reading an agent's question off the screen. The inbox answers these by
/// typing a number, so a wrong parse is a wrong answer sent to a running
/// agent — the one place in the app where guessing is not allowed.
final class AgentPromptTests: XCTestCase {
    private let edit = """
        ⏺ Read apps/api/src/webhooks/bank.ts (142 lines)
        ⏺ Webhook payloads are parsed without signature verification.

        Edit file  apps/api/src/webhooks/bank.ts
         41 -   const event = JSON.parse(body)
         41 +   const event = verifySignature(body, headers)

        Do you want to make this edit?
        ❯ 1. Yes
          2. Yes, and don't ask again this session
          3. No, and tell Claude what to do differently
        """

    func testItReadsTheQuestionAndEveryChoice() {
        guard let prompt = AgentPrompt.parse(edit) else { return XCTFail("no prompt") }
        XCTAssertEqual(prompt.question, "Do you want to make this edit?")
        XCTAssertEqual(prompt.choices.map(\.key), ["1", "2", "3"])
        XCTAssertEqual(prompt.choices[0].label, "Yes")
        XCTAssertEqual(prompt.default?.key, "1")
    }

    /// The marked one is what Return takes, and it is not always the first.
    func testTheMarkedChoiceIsTheDefault() {
        let text = """
            Run this command?
              1. Yes
            ❯ 2. No
            """
        XCTAssertEqual(AgentPrompt.parse(text)?.default?.key, "2")
    }

    /// "Don't ask again" is not a yes and not a no; it gets its own button
    /// so neither of the others is pressed by position.
    func testDenyAndAlwaysAreFoundByTheirWords() {
        guard let prompt = AgentPrompt.parse(edit) else { return XCTFail("no prompt") }
        XCTAssertEqual(prompt.deny?.key, "3")
        XCTAssertEqual(prompt.always?.key, "2")
    }

    /// "No" is a word: a label that begins with its letters isn't one, and
    /// a no that is for good is still a no.
    func testNoIsAWordAndNeverTheAlwaysButton() throws {
        func prompt(_ labels: String...) throws -> AgentPrompt {
            let choices = labels.enumerated().map { "\($0.offset == 0 ? "❯" : " ") \($0.offset + 1). \($0.element)" }
            return try XCTUnwrap(AgentPrompt.question(in: (["Do you want to proceed?"] + choices).joined(separator: "\n")))
        }
        XCTAssertEqual(try prompt("Yes", "No", "Notify me later").deny?.key, "2")
        XCTAssertNil(try prompt("Yes", "Nothing more").deny)
        XCTAssertFalse(try prompt("Yes", "Notify me later").isApproval)
        XCTAssertEqual(try prompt("Yes", "NO (esc)").deny?.key, "2")
        let forGood = try prompt("Yes", "No, and don't ask again", "No, and tell Claude what to do differently")
        XCTAssertNil(forGood.always, "a button that says Always must allow")
        XCTAssertEqual(forGood.deny?.key, "3")
        XCTAssertEqual(try prompt("Yes", "No, and don't ask again", "Yes, and don't ask again").always?.key, "3")
    }

    /// The lines above the question are what you need to judge it.
    func testThePreviewIsTheBlockAboveTheQuestion() {
        guard let prompt = AgentPrompt.parse(edit) else { return XCTFail("no prompt") }
        XCTAssertEqual(prompt.preview.first, "Edit file  apps/api/src/webhooks/bank.ts")
        XCTAssertTrue(prompt.preview.contains { $0.contains("verifySignature") })
        XCTAssertFalse(prompt.preview.contains { $0.contains("Read apps/api") })
    }

    /// Claude Code's dialog, under the line it draws across the pane. A
    /// script has empty lines: what stands above one is allowed too, and
    /// the card once began under the last of them.
    private let script = """
        ⏺ I'll write the script and run it.

        ────────────────────────────────────────────────────────────
         Bash command

           cat > run.sh <<'END'
           rm -rf build

           make
           END
           Write the script

         Do you want to proceed?
         ❯ 1. Yes
           2. No

         Esc to cancel · Tab to amend
        """

    func testACommandIsShownWholeItsEmptyLinesToo() throws {
        let prompt = try XCTUnwrap(AgentPrompt.question(in: script))
        XCTAssertEqual(prompt.preview, ["cat > run.sh <<'END'", "rm -rf build", "", "make", "END", "Write the script"])
        XCTAssertFalse(prompt.beginsAbove)

        // In a box of its own, as older versions drew it.
        let boxed = """
            ⏺ On it.
            ╭───────────────────────────────╮
            │ Bash command                  │
            │                               │
            │   rm -rf build                │
            │                               │
            │   make                        │
            │                               │
            │ Do you want to proceed?       │
            │ ❯ 1. Yes                      │
            │   2. No                       │
            ╰───────────────────────────────╯
            """
        let inside = try XCTUnwrap(AgentPrompt.question(in: boxed))
        XCTAssertEqual(inside.preview, ["rm -rf build", "", "make"])
        XCTAssertFalse(inside.beginsAbove)

        let codex = """
              Would you like to run the following command?

              Reason: a clean build

              $ rm -rf build

                make

            › 1. Yes, proceed (y)
              2. No, and tell Codex what to do differently (esc)
            """
        XCTAssertEqual(AgentPrompt.question(in: codex)?.preview, ["Reason: a clean build", "$ rm -rf build", "", "make"])
    }

    /// The top of the dialog scrolled off, or one that isn't recognised:
    /// what is seen of it, and that more may stand above.
    func testWhereItsBeginningIsNotOnTheScreenItIsSaid() throws {
        let lines = script.components(separatedBy: "\n")
        let cut = try XCTUnwrap(AgentPrompt.question(in: lines[6...].joined(separator: "\n")))
        XCTAssertTrue(cut.beginsAbove)
        XCTAssertEqual(cut.preview, ["make", "END", "Write the script"])
        XCTAssertEqual(AgentPrompt.rest(more: 0, beginsAbove: true), "… the beginning isn't on its screen: read it in the tab")

        let box = "│   make                        │\n│ Do you want to proceed?       │\n│ ❯ 1. Yes                      │\n│   2. No                       │"
        XCTAssertEqual(AgentPrompt.question(in: box)?.beginsAbove, true)
        XCTAssertEqual(AgentPrompt.question(in: "Allow command?\n› 1. Yes, proceed\n  2. No")?.beginsAbove, false, "Codex says all of it in the question")
    }

    /// Too long for its card: the first lines, and how many there are more.
    func testACardSaysHowMuchItLeavesOut() throws {
        let steps = (1...60).map { "   step \($0)" }
        let long = ([String(repeating: "─", count: 80), " Bash command", ""] + steps + ["", " Do you want to proceed?", " ❯ 1. Yes", "   2. No"])
            .joined(separator: "\n")
        let prompt = try XCTUnwrap(AgentPrompt.question(in: long), "its choices are among the last 40 lines, its beginning isn't")
        XCTAssertEqual(prompt.preview.count, 60)
        let shown = prompt.shown(14)
        XCTAssertEqual(shown.lines, (1...14).map { "step \($0)" })
        XCTAssertEqual(shown.more, 46)
        XCTAssertEqual(AgentPrompt.rest(more: shown.more, beginsAbove: false), "… 46 more lines: read it in the tab")
        XCTAssertNil(AgentPrompt.rest(more: 0, beginsAbove: false))

        func of(_ preview: [String]) -> AgentPrompt { AgentPrompt(question: "Do you want to proceed?", choices: prompt.choices, preview: preview) }
        XCTAssertEqual(of(["a", "b", "c"]).shown(2).lines, ["a", "b", "c"], "one more line takes the place of saying so")
        XCTAssertEqual(of([String(repeating: "x", count: 700)]).shown(2).lines, [String(repeating: "x", count: 600) + "… (100 more characters)"])
    }

    /// A card, a notification, the strip and VoiceOver show no password of
    /// what is asked. What is compared before a key is pressed is still the
    /// agent's own words: two commands masked alike are two questions.
    func testWhatIsShownIsMaskedAndWhatIsComparedIsNot() throws {
        func asked(_ command: String) throws -> AgentPrompt {
            try XCTUnwrap(
                AgentPrompt.question(
                    in: "Would you like to run the following command?\n\n  $ \(command)\n\n› 1. Yes\n  2. Yes, and don't ask again for `\(command)`\n  3. No"))
        }
        let one = try asked("mysql -u root -pmade-up-pw shop")
        XCTAssertEqual(one.shown(14).lines, ["$ mysql -u root -p•••••• shop"])
        XCTAssertEqual(one.choices[1].shown, "Yes, and don't ask again for `mysql -u root -p•••••• shop`")
        XCTAssertEqual(one.preview, ["$ mysql -u root -pmade-up-pw shop"])
        let other = try asked("mysql -u root -pmade-up-too shop")
        XCTAssertEqual(one.shownPreview, other.shownPreview)
        XCTAssertNotEqual(one, other)
        XCTAssertFalse(
            one.isMarked(
                one.choices[2],
                on: "Would you like to run the following command?\n\n  $ mysql -u root -pmade-up-too shop\n\n  1. Yes\n  2. Yes, and don't ask again for `mysql -u root -pmade-up-pw shop`\n› 3. No"))

        XCTAssertEqual(AgentPrompt.masked("psql postgres://me:made-up-pw@db.test/shop"), "psql postgres://me:••••••@db.test/shop")
        XCTAssertEqual(AgentPrompt.masked("curl -H 'Authorization: Bearer made-up-token-made-up-1234'"), "curl -H 'Authorization: Bearer ••••••'")
        XCTAssertEqual(AgentPrompt.masked("login --password 'made up pw' --now"), "login --password •••••• •••••• •••••• --now")
        XCTAssertEqual(AgentPrompt.masked(lines: ["login --password", "made-up-pw --now"]), ["login --password", "•••••• --now"], "under its flag")
        XCTAssertEqual(
            AgentPrompt.masked(lines: ["login --password \\", "  made-up-pw  --now"]), ["login --password \\", "  ••••••  --now"], "a line that goes on")
        XCTAssertEqual(AgentPrompt.masked("npm run test:unit  -- --watch"), "npm run test:unit  -- --watch")

        let question = try XCTUnwrap(AgentPrompt.question(in: "Do you want to run psql postgres://me:made-up-pw@db.test/shop?\n❯ 1. Yes\n  2. No"))
        XCTAssertEqual(question.summary, "wants to run psql postgres://me:••••••@db.test/shop")
    }

    /// Output that happens to be a numbered list is not a question, and
    /// neither is a single choice.
    func testOrdinaryOutputIsNotAPrompt() {
        XCTAssertNil(AgentPrompt.parse("Tests  1 failed | 20 passed (21)"))
        XCTAssertNil(AgentPrompt.parse("Steps:\n  1. install\n"))
        XCTAssertNil(AgentPrompt.parse(""))
    }

    /// An older list further up must not be taken for the question: the
    /// one being asked is always the newest thing on screen.
    func testTheNewestListWins() {
        let text = """
            Pick one:
              1. apples
              2. pears

            Do you want to run this command?
            ❯ 1. Yes
              2. No
            """
        guard let prompt = AgentPrompt.parse(text) else { return XCTFail("no prompt") }
        XCTAssertEqual(prompt.question, "Do you want to run this command?")
        XCTAssertEqual(prompt.choices.map(\.label), ["Yes", "No"])
    }

    func testTheSummaryReadsAsASentenceAboutTheAgent() {
        XCTAssertEqual(AgentPrompt.parse(edit)?.summary, "wants to make this edit")
    }

    /// Codex numbers its choices with a bracket and does not always mark
    /// one.
    func testOtherAgentsPunctuateDifferently() {
        let text = """
            Allow running xcodebuild clean -scheme App?
            1) Yes
            2) No
            """
        guard let prompt = AgentPrompt.parse(text) else { return XCTFail("no prompt") }
        XCTAssertEqual(prompt.choices.map(\.key), ["1", "2"])
        XCTAssertEqual(prompt.default?.key, "1")
        XCTAssertEqual(prompt.deny?.key, "2")
    }

    // MARK: What answers

    /// Codex's, as its list draws it, `marked` the choice under the mark.
    private func codex(_ command: String = "make deploy", marked: Int = 1) -> String {
        let labels = ["Yes, proceed (y)", "Yes, and don't ask again (p)", "No, and tell Codex what to do differently (esc)"]
        let choices = labels.enumerated().map { "\($0.offset + 1 == marked ? "›" : " ") \($0.offset + 1). \($0.element)" }
        return (["Would you like to run the following command?", "", "  $ \(command)", ""] + choices).joined(separator: "\n")
    }

    /// One key: Return for the marked choice, the digit for another — and
    /// never a number of two digits, whose first takes another choice.
    func testAnAnswerIsOneKey() throws {
        let prompt = try XCTUnwrap(AgentPrompt.question(in: codex()))
        XCTAssertEqual(prompt.press(for: try XCTUnwrap(prompt.default)), .confirm)
        XCTAssertEqual(prompt.press(for: try XCTUnwrap(prompt.deny)), .digit(3))
        let moved = try XCTUnwrap(AgentPrompt.question(in: codex(marked: 3)))
        XCTAssertEqual(moved.press(for: try XCTUnwrap(moved.deny)), .confirm, "the No is the marked one")
        XCTAssertEqual(moved.press(for: moved.choices[0]), .digit(1))

        let gemini = "Allow execution of [npm]?\n● 1. Allow once\n  2. No, suggest changes (esc)"
        let list = try XCTUnwrap(AgentPrompt.question(in: gemini))
        XCTAssertEqual(list.choices.map { list.press(for: $0) }, [.digit(1), .digit(2)], "Gemini's list takes the digit, the marked one's too")

        let many = AgentPrompt(question: "Which?", choices: (1...12).map { .init(key: "\($0)", label: "Option \($0)", isDefault: $0 == 11) }, preview: [])
        XCTAssertEqual(many.press(for: many.choices[10]), .confirm)
        XCTAssertNil(many.press(for: many.choices[11]), "1 alone would take the first")
        let both = AgentPrompt(question: "Which?", choices: (1...2).map { .init(key: "\($0)", label: "Option \($0)", isDefault: true) }, preview: [])
        XCTAssertEqual(both.press(for: both.choices[1]), .digit(2), "two marked: Return's choice isn't known")
    }

    /// Return after a digit only where the same question stands with that
    /// choice marked now: anything else is answered, or is the next one.
    func testAReturnAfterTheDigitOnlyWhereTheMarkMovedThere() throws {
        let prompt = try XCTUnwrap(AgentPrompt.question(in: codex()))
        let deny = try XCTUnwrap(prompt.deny)
        XCTAssertTrue(prompt.isMarked(deny, on: codex(marked: 3)))
        XCTAssertFalse(prompt.isMarked(deny, on: codex()), "not moved: the Return would say yes")
        XCTAssertFalse(prompt.isMarked(deny, on: codex(marked: 2)))
        XCTAssertFalse(prompt.isMarked(deny, on: codex("make destroy", marked: 3)), "the next approval")
        XCTAssertFalse(prompt.isMarked(deny, on: "› Ask Codex to do anything"), "answered")
        XCTAssertFalse(prompt.isMarked(deny, on: nil))
        XCTAssertFalse(prompt.isMarked(try XCTUnwrap(prompt.default), on: codex()), "a marked one took Return already")
    }

    /// A dialog that takes keys, read or not: words typed there are lost.
    func testADialogIsSeenEvenWhereItsChoicesCannotBeRead() {
        XCTAssertTrue(AgentPrompt.showsDialog(in: codex()))
        let wrapped = """
            Would you like to run the following command?
            › 1. Yes, proceed (y)
              2. Yes, and don't ask again for commands that start with
                 `make deploy` (p)
              3. No, and tell Codex what to do differently (esc)
            """
        XCTAssertNil(AgentPrompt.question(in: wrapped), "its choices aren't one run of lines")
        XCTAssertTrue(AgentPrompt.showsDialog(in: wrapped))
        XCTAssertTrue(AgentPrompt.showsDialog(in: "△ Permission required\n  $ npm run migrate\n  Allow once   Allow always   Reject"))
        XCTAssertFalse(AgentPrompt.showsDialog(in: "Three ways:\n1. One\n2. Two\n\n> "), "an answer's list")
        XCTAssertFalse(AgentPrompt.showsDialog(in: "Which file should I start with?\n❯ 1. the parser"), "words being typed")
    }
}
