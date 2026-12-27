import XCTest

@testable import Overterm
@testable import OvertermCore

/// Snippets, for the Rust side (`SharedAnswers`, docs/rust-answers.md): a
/// snippet's placeholders and how it is filled, the panel's filter and drag,
/// `snippets.json` read and written by `SnippetStore` itself, and a
/// repository's `.overterm/snippets.json` read and added to. Every command
/// here is made up.
@MainActor
final class SnippetsAnswerTests: XCTestCase {
    func testPlaceholdersAndFilling() {
        let commands = [
            "", "ls", "deploy {{service}} to {{ env }} then {{service}} again, {{bad name}} {{}}", "{{a}}{{b}}{{a}}", "{{ unclosed", "}} {{x}}",
            "{{é_1-x}}", "{{日本}}", "{{\tname\t}}", "{{a.b}}", "{{{{x}}}}", "{{x}", "{{ x }} {{x}}", "{{e\u{301}}}",
        ]
        SharedAnswers.check("snippets", "placeholders", commands.map { .init($0, Snippet(name: "x", command: $0).placeholders) })
        let fills: [(String, [String: String])] = [
            ("deploy.sh release {{service}} {{sha}}", ["service": "llm-service"]), ("{{a}} {{a}}", ["a": "1"]), ("{{ a }}", ["a": "1"]),
            ("no placeholders", ["x": "y"]), ("{{x}}", [:]), ("{{x}}", ["x": ""]), ("{{x}}", ["x": "$(rm -rf ~)"]),
        ]
        SharedAnswers.check(
            "snippets", "filled",
            fills.map { .init(["command": $0.0, "values": $0.1], Snippet(name: "x", command: $0.0).filled(with: $0.1)) })
    }

    static let list: [[String]] = [
        ["00000000-0000-0000-0000-000000000001", "Deploy web", "infra/deploy.sh web"],
        ["00000000-0000-0000-0000-000000000002", "Café menu", "open https://example.com/menu"],
        ["00000000-0000-0000-0000-000000000003", "Tests", "swift test --filter Ledger"],
        ["00000000-0000-0000-0000-000000000004", "LOUD", "echo QUIET"],
    ]

    static var snippets: [Snippet] { list.map { Snippet(id: UUID(uuidString: $0[0])!, name: $0[1], command: $0[2]) } }

    func testTheFilterAndTheDrag() {
        let filters = ["", "  ", "deploy", "DEPLOY web", "cafe", "CAFÉ", "web menu", "ledger", "quiet", "loud quiet", "nothing", "é", "e\u{301}"]
        SharedAnswers.check(
            "snippets", "matching",
            filters.map { .init(["snippets": Self.list, "filter": $0], SnippetStore.matching(Self.snippets, filter: $0).map(\.name)) })
        let ids = Self.list.map { $0[0] } + ["00000000-0000-0000-0000-000000000009"]
        var moves: [SharedAnswers.Case] = []
        for from in ids {
            for to in ids {
                let moved = SnippetStore.moving(UUID(uuidString: from)!, onto: UUID(uuidString: to)!, in: Self.snippets)
                moves.append(.init(["snippets": Self.list, "id": from, "onto": to], moved.map(\.name)))
            }
        }
        SharedAnswers.check("snippets", "moving", moves)
        let question = SnippetStore.deleteQuestion(for: Self.snippets[0])
        SharedAnswers.check(
            "snippets", "delete-question",
            [.init(Self.list[0], ["title": question.title, "detail": question.detail, "button": question.button, "destroys": question.destroys])])
    }

    static let files: [String] = [
        "", "not json", "[]", "{}",
        #"[{"id":"E621E1F8-C36C-495A-93FC-0C247A3E6E5F","name":"Mine","command":"make test"}]"#,
        #"[{"id":"e621e1f8-c36c-495a-93fc-0c247a3e6e5f","name":"lower id","command":"ls /tmp"}]"#,
        #"[{"id":"not-a-uuid","name":"bad","command":"ls"}]"#,
        #"[{"id":"E621E1F8-C36C-495A-93FC-0C247A3E6E5F","name":"no command"}]"#,
        #"[{"id":"E621E1F8-C36C-495A-93FC-0C247A3E6E5F","name":"Validate everything","command":"mise run validate"},{"id":"11111111-2222-3333-4444-555555555555","name":"Rollout status","command":"kubectl rollout status deploy/api"}]"#,
        #"[{"id":"E621E1F8-C36C-495A-93FC-0C247A3E6E5F","name":"Worktrees","command":"git worktree list"}]"#,
        #"[{"id":"E621E1F8-C36C-495A-93FC-0C247A3E6E5F","name":"quote \" and / and \\","command":"echo \"a\tb\"\n","extra":1}]"#,
        #"[{"id":"{E621E1F8-C36C-495A-93FC-0C247A3E6E5F}","name":"braced","command":"ls"}]"#,
        #"[{"id":"E621E1F8C36C495A93FC0C247A3E6E5F","name":"bare","command":"ls"}]"#,
        #"[{"id":"E621E1F8-C36C-495A-93FC-0C247A3E6E5F","name":null,"command":"ls"}]"#,
    ]

    func testTheFile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snippet-answers-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        var cases: [SharedAnswers.Case] = []
        for text in Self.files {
            try? FileManager.default.removeItem(at: folder)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appendingPathComponent("snippets.json")
            try Data(text.utf8).write(to: file)
            let store = SnippetStore(url: file, watch: false)
            let read = store.snippets.map { [$0.id.uuidString, $0.name, $0.command] }
            let afterOpen = try? String(contentsOf: file, encoding: .utf8)
            store.upsert(Snippet(id: UUID(uuidString: "00000000-0000-0000-0000-0000000000AD")!, name: "added", command: "echo added"))
            let written = try String(contentsOf: file, encoding: .utf8)
            let aside = try FileManager.default.contentsOfDirectory(atPath: folder.path).filter { $0.contains(".unreadable-") }.count
            cases.append(
                .init(text, ["read": read, "afterOpen": afterOpen as Any? ?? NSNull(), "written": written, "setAside": aside] as [String: Any]))
        }
        SharedAnswers.check("snippets", "file", cases)
    }

    // MARK: A repository's file

    static func json(_ snippet: RepoSnippet) -> [String: Any] {
        ["name": snippet.name, "command": snippet.command, "description": snippet.description as Any? ?? NSNull(), "group": snippet.group as Any? ?? NSNull()]
    }

    static let repoFiles: [String] = [
        "", "  \n", "{}", "[]", "\"text\"", "{ broken", #"{"snippets": {}}"#, #"{"snippets": []}"#, #"{"other": 1}"#,
        #"{"snippets": [{"name": "Test one file", "command": "swift test --filter {{test}}", "description": "Runs a single test case", "group": "Tests"}]}"#,
        #"{"snippets": [1, {"command": "ls"}, {"name": "  ", "command": "ls"}, {"name": "x"}, {"name": "y", "command": " "}, {"name": 5, "command": "ls"}, {"name": "ok", "command": "ls", "description": "  ", "group": 3}]}"#,
        "{\n  \"snippets\": [\n    {\n      \"name\": \"a\",\n      \"command\": \"echo a\",\n      \"group\": \"G\"\n    },\n    {\n      \"name\": \"b\",\n      \"command\": \"echo b\"\n    }\n  ]\n}\n",
        "{\n\t\"version\": 1,\n\t\"snippets\": [\n\t\t{ \"name\": \"tabbed\", \"command\": \"ls\" }\n\t]\n}\n",
        "{\r\n  \"snippets\": []\r\n}\r\n",
        "{\"version\": 1}",
        "{\n    \"version\": 1\n}",
        "{ }",
        "{\"snippets\": [{\"name\": \"one line\", \"command\": \"ls\"}]}",
        "{\n  \"snippets\": [\n    {\"name\": \"a\", \"command\": \"x\", \"group\": \"Tests\"},\n    {\"name\": \"b\", \"command\": \"y\"},\n    {\"name\": \"c\", \"command\": \"z\", \"group\": \"Build\"},\n    {\"name\": \"d\", \"command\": \"w\", \"group\": \"Tests\"}\n  ]\n}",
        "{\"snippets\": [{\"name\": \"esc \\\"q\\\" \\\\ / \\u00e9\", \"command\": \"a\\nb\"}], \"z\": [\"]\", \"{\"]}",
        "{\"snippets\": \"no\"}",
        "{\"a\": {\"snippets\": []}, \"snippets\": []}",
    ]

    func testARepositorysFile() {
        let added = [
            RepoSnippet(name: "Lint", command: "swiftlint --strict", description: "Before a push", group: "Checks"),
            RepoSnippet(name: "Quoted \"x\"", command: "echo a/b\\c\t\u{1}"),
        ]
        var parses: [SharedAnswers.Case] = []
        var adds: [SharedAnswers.Case] = []
        var groups: [SharedAnswers.Case] = []
        for text in Self.repoFiles {
            switch RepoSnippetFile.parse(Data(text.utf8)) {
            case .success(let contents):
                parses.append(.init(text, ["snippets": contents.snippets.map(Self.json), "skipped": contents.skipped]))
                groups.append(
                    .init(text, RepoSnippetFile.grouped(contents.snippets).map { ["group": $0.group as Any? ?? NSNull(), "names": $0.snippets.map(\.name)] }))
            case .failure(let problem):
                // Foundation's own words for a JSON error aren't the Rust parser's: only ours are written.
                let ours = problem.line == nil
                parses.append(.init(text, ["problem": ours ? problem.message : "the JSON parser's"]))
            }
            for snippet in added {
                adds.append(.init(["text": text, "snippet": Self.json(snippet)], RepoSnippetFile.adding(snippet, to: text) as Any? ?? NSNull()))
            }
        }
        SharedAnswers.check("snippets", "repo-parse", parses)
        SharedAnswers.check("snippets", "repo-grouped", groups)
        SharedAnswers.check("snippets", "repo-adding", adds)
        SharedAnswers.check("snippets", "repo-new-file", [.init(added.map(Self.json), RepoSnippetFile.newFile(added))])
        var questions: [SharedAnswers.Case] = []
        for exists in [false, true] {
            for moving in [false, true] {
                let question = RepoSnippets.question(for: added[0], repository: "acme", fileExists: exists, moving: moving)
                questions.append(
                    .init(
                        ["fileExists": exists, "moving": moving],
                        ["title": question.title, "detail": question.detail, "button": question.button, "destroys": question.destroys]))
            }
        }
        SharedAnswers.check("snippets", "repo-question", questions)
        let errors: [(String, RepoSnippetFile.WriteError)] = [
            ("broken", .broken(RepoSnippetFile.Problem(message: "Badly formed object.", line: 3, column: 19))),
            ("broken-line", .broken(RepoSnippetFile.Problem(message: "Garbage.", line: 2))), ("broken-none", .broken(RepoSnippetFile.Problem(message: "Odd."))),
            ("refused", .refused(".overterm is a link or not a folder.")), ("already", .alreadyThere), ("failed", .failed("Permission denied")),
        ]
        SharedAnswers.check("snippets", "repo-sentence", errors.map { .init($0.0, $0.1.sentence) })
        let data = Data("ab\ncé\n\nxyz".utf8)
        SharedAnswers.check(
            "snippets", "repo-place",
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 100].map { offset in
                let (line, column) = RepoSnippetFile.place(ofByte: min(offset, data.count), in: data)
                return .init(offset, [line, column])
            })
    }
}
