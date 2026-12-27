import XCTest

@testable import OvertermCore
@testable import OvertermShell

/// What is read of an agent's question off its screen, what answers it and
/// when words may be typed, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): both apps press a key in a running agent.
final class AgentAnswerTests: XCTestCase {
    static let edit = """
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

    /// Codex's, as its list draws it, `marked` the choice under the mark.
    static func codex(_ command: String = "make deploy", reason: String? = nil, marked: Int = 1, hint: Bool = true) -> String {
        let labels = ["Yes, proceed (y)", "Yes, and don't ask again for commands that start with `make` (p)", "No, and tell Codex what to do differently (esc)"]
        let choices = labels.enumerated().map { "\($0.offset + 1 == marked ? "›" : " ") \($0.offset + 1). \($0.element)" }
        return
            (["  Would you like to run the following command?", ""] + (reason.map { ["  Reason: \($0)", ""] } ?? [])
            + command.split(separator: "\n").enumerated().map { $0.offset == 0 ? "  $ \($0.element)" : "    \($0.element)" } + [""] + choices
            + (hint ? ["", "  Press enter to confirm or esc to cancel"] : [])).joined(separator: "\n")
    }

    /// Claude Code's in a box of its own, 60 columns wide.
    static func boxed(_ lines: [String], width: Int = 60) -> String {
        let rows = lines.map { "│ " + $0.padding(toLength: width - 4, withPad: " ", startingAt: 0) + " │" }
        return (["╭" + String(repeating: "─", count: width - 2) + "╮"] + rows + ["╰" + String(repeating: "─", count: width - 2) + "╯"]).joined(separator: "\n")
    }

    static let gemini = boxed([
        "?  Shell npm run migrate", "",
        "╭──────────────────────────────────────────────────────╮",
        "│ npm run migrate                                      │",
        "╰──────────────────────────────────────────────────────╯",
        "Allow execution of [npm]?", "",
        "● 1. Allow once", "  2. Allow for this session", "  3. Allow this command for all future sessions", "  4. No, suggest changes (esc)",
    ])

    static func claude(_ question: String, _ choices: [String], above: [String] = [], below: [String] = []) -> String {
        (above + [question] + choices + below).joined(separator: "\n")
    }

    static let yesNo = ["❯ 1. Yes", "  2. No"]
    static let rule = String(repeating: "─", count: 80)

    /// Each screen, and how many columns its pane has.
    static let screens: [(String, Int)] = [
        // An agent's own.
        (edit, 80),
        (codex(), 80),
        (codex("terraform plan -out tf.plan", reason: "the migration needs the schema"), 80),
        (codex(hint: false), 80),
        (gemini, 80),
        (gemini + "\n\n ~/shop (main*)      no sandbox (see /docs)      gemini-2.5-pro (99% context left)", 90),
        ("Allow execution of [npm]?\n● 1. Allow once\n  2. No, suggest changes (esc)", 80),
        (boxed(["Bash command", "", "  npm run test:unit", "  Run the unit tests", "", "Do you want to proceed?", "❯ 1. Yes", "  2. No"]), 80),
        ("Run this command?\n  1. Yes\n❯ 2. No", 80),
        ("Allow running xcodebuild clean -scheme App?\n❯ 1) Yes\n  2) No", 80),
        ("Do you want to proceed?\n> 1. Yes\n  2. No", 80),
        ("Pick one:\n  1. apples\n  2. pears\n\nDo you want to run this command?\n❯ 1. Yes\n  2. No", 80),
        ("Which database should I use?\n❯ 1. The one there\n  2. A new one", 80),
        ("Which file?\n" + (1...12).map { "\($0 == 11 ? "❯" : " ") \($0). part\($0).swift" }.joined(separator: "\n"), 80),
        // Nobody's question.
        ("", 80),
        ("Tests  1 failed | 20 passed (21)", 80),
        ("Steps:\n  1. install\n", 80),
        ("Allow running xcodebuild clean -scheme App?\n1) Yes\n2) No", 80),
        ("Here is the plan:\n1. Add the table\n2. Backfill it\n", 80),
        ("I would do it in three steps:\n\n1. Move the parser into Core.\n2. Point the callers at it.\n3. Delete the old copy.\n\n" + boxed([">"], width: 42), 80),
        ("┃  △ Permission required\n┃  # Shell command\n┃  $ npm run migrate\n┃\n┃  Allow once   Allow always   Reject", 80),
        ("△ Permission required\n(answered)", 80),
        ("π - api\n> ", 80),
        ("Which file should I start with?\n❯ 1. the parser", 80),
        // No longer the newest thing.
        (edit + String(repeating: "\noutput", count: 50), 80),
        (claude("Do you want to proceed?", yesNo, below: ["", "user@host shop % "]), 80),
        (claude("Do you want to proceed?", yesNo, below: ["", "⏺ Bash(make test)", "  ⎿  ok"]), 80),
        (gemini + "\n✦ The migration is done.", 80),
        // Its end in Windows' way, and rows that nothing is on.
        (edit.replacingOccurrences(of: "\n", with: "\r\n"), 80),
        (claude("Do you want to proceed?", yesNo) + String(repeating: "\n", count: 45), 80),
        // Letters of two columns, and letters made of two.
        (claude("变更要保存吗?", ["❯ 1. 是,保存", "  2. 是,不再询问", "  3. No (否)"]), 80),
        (claude("Do you want to edit cafe\u{301}.md?", ["❯ 1. Yes, for cafe\u{301}.md 👩\u{200d}💻", "  2. No"]), 80),
        (claude("Do you want to proceed?", ["\u{a0}❯\u{a0}1.\u{a0}Yes", "\u{a0}\u{a0}\u{a0}2.\u{a0}No"]), 80),
        // A choice over two rows, and a question.
        (
            boxed([
                "Bash command", "", "  npm run test:unit", "", "Do you want to proceed?", "❯ 1. Yes",
                "  2. Yes, and don't ask again for npm run test commands", "     in /repo/acme/shop", "  3. No, and tell Claude what to do differently (esc)",
            ]), 80
        ),
        ("Do you want to proceed?\n❯ 1. Yes, and allow it for the whole\n     of this session\n  2. No, and tell Claude what to do\n     differently", 40),
        ("Do you want to make this edit to\nverify-signature.test.ts?\n❯ 1. Yes\n  2. No", 34),
        // What each choice is, under it: a number there may ask for more.
        (
            "Which database should I use?\n\n❯ 1. Postgres\n     The one already in use\n  2. SQLite\n     A file\n  3. Type something.\n\n"
                + "Enter to select · ↑/↓ to navigate · Esc to cancel", 80
        ),
        // Cut.
        ("  2. Yes, and don't ask again\n❯ 3. No", 80),
        (claude("❯ 3. Three", ["  4. Four"], above: ["Which one?"]), 80),
        ("signature.test.ts?\n❯ 1. Yes\n  2. No", 80),
        (claude("Do you want to proceed?", ["❯ 1. Yes", "  2. Yes, and don't ask again", "  2. Yes, and don't ask again", "  3. No"]), 80),
        // What isn't an agent's list.
        ("What next?\n> 1. Add the table\n> 2. Drop it", 80),
        ("What next?\n* 1. Add the table\n* 2. Drop it", 80),
        // Codex says why, and the command has a question mark.
        (codex("make deploy", reason: "Do you want to allow the deploy to reach the network?"), 80),
        (codex("curl 'https://shop.test/search?"), 80),
        (codex((1...12).map { "step \($0)" }.joined(separator: "\n")), 80),
        // The words of a choice.
        (claude("Do you want to be told?", ["❯ 1. Yes", "  2. No", "  3. Notify me later"]), 80),
        (claude("Do you want to proceed?", ["❯ 1. Yes", "  2. No, and don't ask again", "  3. No"]), 80),
        (claude("Do you want to proceed?", ["❯ 1. Yes", "  2. Yes, and don’t ask again", "  3. No"]), 80),
        (claude("Do you want Claude to run this?", yesNo), 80),
        // A command in the line that Claude Code draws, with a free row in it.
        (
            claude(
                "Do you want to proceed?", yesNo,
                above: ["⏺ I write the file.", "", rule, "Bash command", "", "  cat > run.sh <<'END'", "  rm -rf build", "", "  make", "  END", "  Write the script", ""],
                below: ["", "Esc to cancel · Tab to amend · ctrl+e to explain"]), 80
        ),
        // What nobody else should read.
        (codex("mysql -u root -pmade-up-pw shop"), 80),
        (codex("curl -H 'Authorization: Bearer made-up-token-made-up-token-1234' https://shop.test"), 90),
        (claude("Do you want to run psql postgres://me:made-up-pw@db.test/shop?", yesNo), 80),
        (claude("Do you want to proceed?", ["❯ 1. Yes", "  2. Yes, and don't ask again for DB_PASSWORD=made-up-pw make", "  3. No"]), 80),
        (codex("login --password \\\nmade-up-pw --now"), 80),
        (claude("Do you want to proceed?", ["❯ 1. Yes", "  2. Yes, and don't ask again for `mysql -pmade-up-pw shop`", "  3. No"]), 80),
        (codex("rm \u{202e}txt.elif"), 80),
        // A command that says what another dialog would.
        (codex("cat > ask.sh <<'END'\nWould you like to run the following command?\n\nls\nEND"), 80),
        // One with free rows in it, and one that is all in the question.
        ("  Would you like to run the following command?\n\n  Reason: a clean build\n\n  $ rm -rf build\n\n    make\n\n› 1. Yes, proceed (y)\n  2. No", 80),
        ("• I need the package.\n\n  Do you want to approve network access to \"shop.test\"?\n\n› 1. Yes, just this once\n  2. No", 80),
        // The top of its box is above the screen.
        ("│   make                        │\n│ Do you want to proceed?       │\n│ ❯ 1. Yes                      │\n│   2. No                       │", 80),
        // The shell's own prompt above it.
        (claude("Do you want to proceed?", yesNo, above: ["$ claude", ""]), 80),
        // Choices without numbers, and a number typed after a list.
        ("Select a model\n❯ Opus\n  Sonnet\n\nEnter to confirm · Esc to cancel", 80),
        ("Two ways:\n1. One\n2. Two\n\n❯ 1. the first", 80),
    ]

    func testTheQuestionsAnswers() {
        SharedAnswers.check(
            "agents", "questions",
            Self.screens.map { screen, columns in
                SharedAnswers.Case(["screen": screen, "columns": columns], AgentPrompt.question(in: screen).map(Self.json) ?? NSNull())
            })
    }

    static func json(_ prompt: AgentPrompt) -> [String: Any] {
        [
            "question": prompt.shownQuestion,
            "choices": prompt.choices.map { ["key": $0.key, "label": $0.shown, "marked": $0.isDefault] as [String: Any] },
            "about": prompt.shownPreview,
            "above": prompt.beginsAbove,
            "deny": prompt.deny?.key ?? NSNull(),
            "always": prompt.always?.key ?? NSNull(),
            "approval": prompt.isApproval,
            "summary": prompt.summary,
        ]
    }

    /// What marks the tab of an agent that says nothing itself, and whether
    /// words may be typed there.
    func testTheDialogsAnswers() {
        SharedAnswers.check(
            "agents", "dialogs",
            Self.screens.map { screen, columns in
                SharedAnswers.Case(
                    ["screen": screen, "columns": columns],
                    [
                        "says": AgentScreenCheck.question(in: screen).map(AgentPrompt.masked) ?? NSNull(),
                        "words": AgentPrompt.question(in: screen) == nil && !AgentPrompt.showsDialog(in: screen),
                    ] as [String: Any])
            })
    }

    /// The screen a choice is taken on, its number, and the two screens read
    /// after its key.
    static let presses: [(String, Int, [String])] = [
        (codex(), 1, []),
        (codex(), 2, []),
        (codex(), 3, []),
        (codex(), 7, []),
        (codex(marked: 3), 3, []),
        (codex(marked: 3), 1, []),
        (gemini, 1, []),
        (gemini, 4, [gemini, gemini]),
        // Its list took the digit: gone, or the next one is asked.
        (codex(), 3, ["› Ask Codex to do anything", "› Ask Codex to do anything"]),
        (codex(), 3, [codex("make destroy"), codex("make destroy")]),
        (codex(), 3, [codex("make destroy", marked: 3), codex("make destroy", marked: 3)]),
        (codex(), 3, [codex(marked: 3), codex("make destroy", marked: 3)]),
        // Its list only moved the mark.
        (codex(), 3, [codex(marked: 3), codex(marked: 3)]),
        (edit, 3, [edit.replacingOccurrences(of: "❯ 1", with: "  1").replacingOccurrences(of: "  3. No", with: "❯ 3. No")]),
        (codex(), 3, [codex(), codex()]),
        (codex(), 3, [codex(marked: 2), codex(marked: 2)]),
        ("Which file?\n" + (1...12).map { "\($0 == 11 ? "❯" : " ") \($0). part\($0).swift" }.joined(separator: "\n"), 11, []),
        ("Which file?\n" + (1...12).map { "\($0 == 11 ? "❯" : " ") \($0). part\($0).swift" }.joined(separator: "\n"), 12, []),
        ("Which file?\n" + (1...12).map { "\($0 == 11 ? "❯" : " ") \($0). part\($0).swift" }.joined(separator: "\n"), 2, []),
    ]

    func testThePressesAnswers() {
        SharedAnswers.check(
            "agents", "presses",
            Self.presses.map { screen, number, later in
                let prompt = AgentPrompt.question(in: screen)
                let choice = prompt?.choices.first { $0.key == "\(number)" }
                let press = choice.flatMap { prompt?.press(for: $0) }
                let said: Any =
                    switch press {
                    case .confirm: "return"
                    case .digit(let digit): "\(digit)"
                    case nil: NSNull()
                    }
                var follows = false
                if case .digit = press, let prompt, let choice {
                    follows = later.count == 2 && later.allSatisfy { prompt.isMarked(choice, on: $0) }
                }
                return SharedAnswers.Case(["screen": screen, "columns": 90, "number": number, "later": later], ["press": said, "return": follows])
            })
    }

    /// A reply, the screen it is typed on, and the screen after.
    static let replies: [(String, String, String)] = [
        ("no, use the parser", "│ > ▌            │", "│ > no, use the   │\n│   parser        │"),
        ("no, use the parser", "│ > ▌            │", "│ > ▌            │"),
        ("yes", "Shall I? yes or no", "Shall I? yes or no"),
        ("yes", "Shall I? yes or no\n> ", "Shall I? yes or no\n> yes"),
        (" one\ntwo\tthree\u{7} ", "> ", "> one two three"),
        ("one\r\ntwo", "> ", "> one two"),
        ("evet, şu cafe\u{301} 保存", "> ", "> evet, şu cafe\u{301} 保存"),
        ("yes 👩\u{200d}💻", "> ", "> yes 👩\u{200d}💻"),
        ("  \n", "> ", "> "),
        (String(repeating: "word ", count: 300), "> ", "> [Pasted text #1 +3 lines]"),
        (String(repeating: "word ", count: 500), "> ", "> "),
    ]

    func testTheRepliesAnswers() {
        SharedAnswers.check(
            "agents", "replies",
            Self.replies.map { text, before, now in
                let line = InboxModel.reply(text)
                return SharedAnswers.Case(
                    ["text": text, "before": before, "now": now, "columns": 80],
                    ["line": line ?? NSNull(), "arrived": line.map { InboxModel.arrived($0, before: before, now: now) } ?? false] as [String: Any])
            })
    }
}
