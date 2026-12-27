import XCTest

@testable import OvertermCore

/// What Overterm writes on GitHub for the person, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): a pull request's `gh` lines and
/// questions, a new one's title and body, and a body cut into the blocks
/// drawn. Every repository and branch here is made up.
final class GitHubWritesAnswerTests: XCTestCase {
    func testPullRequestWrite() {
        let writes: [(String, PullRequestWrite)] = [
            ("create", .create(title: "Fix login", body: "Body", base: "main", head: "fix/login", draft: false)),
            ("create-draft", .create(title: "  ", body: "", base: "main", head: "fix/login", draft: true)),
            ("create-no-base", .create(title: "T", body: "", base: " ", head: "x", draft: false)),
            ("create-same", .create(title: "T", body: "", base: "x", head: "x", draft: false)),
            ("ready", .ready(number: 12)), ("approve", .approve(number: 12, body: "")), ("approve-body", .approve(number: 12, body: "LGTM")),
            ("changes", .requestChanges(number: 12, body: "Rename it")), ("changes-empty", .requestChanges(number: 12, body: " \n")),
            ("merge", .merge(number: 12, method: .squash, head: "abc")), ("merge-any", .merge(number: 12, method: .rebase, head: nil)),
            ("merge-commit", .merge(number: 3, method: .merge, head: nil)), ("rerun", .rerunFailed(run: 777)),
        ]
        SharedAnswers.check(
            "github", "pull-request-write",
            writes.map { name, write in
                let question = write.question(repository: "acme/shop")
                return SharedAnswers.Case(
                    ["case": name],
                    [
                        "arguments": write.arguments, "problem": write.problem ?? NSNull(), "destroys": write.destroys,
                        "question": [question.title, question.scope, question.detail, question.button],
                    ] as [String: Any])
            })
        SharedAnswers.check(
            "github", "merge-methods",
            [SharedAnswers.Case(["case": "all"], PullRequestWrite.MergeMethod.allCases.map { [$0.rawValue, $0.title] })])
    }

    func testDraft() {
        let logs = [
            "Fix login\u{1f}The body.\n\n\u{1e}\n", "Third\u{1f}\u{1e}\nSecond\u{1f}b\u{1e}\nFirst\u{1f}\u{1e}\n", "\u{1f}no subject\u{1e}", "", "Only\u{1e}",
        ]
        SharedAnswers.check(
            "github", "draft",
            logs.flatMap { log in
                ["feat/kupon-kodu", "fix_the_thing", "plain"].map { branch in
                    let commits = PullRequestDraft.commits(log: log)
                    let fill = PullRequestDraft.fill(commits: commits, branch: branch)
                    return SharedAnswers.Case(
                        ["log": log, "branch": branch],
                        ["commits": commits.map { [$0.subject, $0.body] }, "title": fill.title, "body": fill.body])
                }
            })
        SharedAnswers.check(
            "github", "draft-title",
            ["feat/kupon-kodu", "a/b/çay-saati", "", "x/", "-lead"].map { SharedAnswers.Case(["branch": $0], PullRequestDraft.title(branch: $0)) })
        SharedAnswers.check(
            "github", "draft-number",
            [
                "https://github.com/acme/shop/pull/42\n", "Creating pull request\nhttps://github.com/acme/shop/pull/7 \nWarning: x", "no url", "/pull/abc",
                "a/pull/1\nb/pull/2\n", "",
            ].map { SharedAnswers.Case(["output": $0], PullRequestDraft.number(created: $0) ?? NSNull()) })
    }

    func testMarkdown() {
        let texts = [
            "# Title\n\nA paragraph\nwith two lines.\n\n- one\n- [ ] todo\n  - [X] done nested\n1. first\n2) second\n\n> quoted\n> more\n\n---\n\n| a | b |\n|---|:-:|\n| 1 | 2 |\n",
            "```swift\nlet x = 1\n```\n~~~\nraw\n~~~\n```\nunclosed",
            "<!-- guidance -->Text ![logo](https://x.example/l.png) and ![](u) and ![broken\n<!-- open",
            "#NotHeading\n####### seven\n## Closed ##\n***\n_ _ _\n--\n\r\nWindows\r\nline",
            "para\n> quote after para\n| table after quote\ntext after table",
            "\t- tabbed item\n10. ten\n1234567890. too long\n-not item\n*  two spaces",
            "",
        ]
        func json(_ block: MarkdownBlock) -> [String: Any] {
            switch block {
            case .heading(let level, let text): ["heading": text, "level": level]
            case .paragraph(let text): ["paragraph": text]
            case .listItem(let depth, let ordinal, let checked, let text):
                ["item": text, "depth": depth, "ordinal": ordinal ?? NSNull(), "checked": checked ?? NSNull()] as [String: Any]
            case .code(let language, let text): ["code": text, "language": language ?? NSNull()] as [String: Any]
            case .quote(let text): ["quote": text]
            case .rule: ["rule": true]
            case .table(let rows): ["table": rows]
            }
        }
        SharedAnswers.check("github", "markdown", texts.map { SharedAnswers.Case(["text": $0], MarkdownBlock.parse($0).map(json)) })
    }
}
