import XCTest

@testable import Overterm
@testable import OvertermCore

/// ⌘F and Go to File, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): the fuzzy score, file names ranked, Go to File's
/// query, git grep's arguments and its output read back, the panes that
/// printed a query, and which rows each scope shows. Every path is made up.
@MainActor
final class SearchAnswerTests: XCTestCase {
    static let files = [
        "README.md", "Sources/App/main.swift", "Sources/App/MainView.swift", "Sources/Core/Ledger.swift", "Tests/LedgerTests.swift",
        "docs/rust.md", "Package.swift", "Sources/App/Résumé.swift", "scripts/build-ghostty.sh", "a/b/c/deep_main.swift",
    ]

    func testFuzzy() {
        let queries = ["", " ", "m", "main", "MAIN", "ms", "msw", "ledger", "lt", "ncl", "rsm", "résumé", "re sume", "zzz", "swift", "a b", "ß"]
        let candidates = ["New Claude Tab", "main.swift", "Sources/App/main.swift", "MainView.swift", "Résumé.swift", "", "a-b_c d", "Straße"]
        var cases: [SharedAnswers.Case] = []
        for query in queries {
            for candidate in candidates {
                cases.append(.init(["query": query, "candidate": candidate], FuzzyMatch.score(query, in: candidate) as Any? ?? NSNull()))
            }
        }
        SharedAnswers.check("search", "fuzzy", cases)
        var ranks: [SharedAnswers.Case] = []
        for query in ["", "main", "ledger", "swift", "md", "rs", "s", "zzz"] {
            for limit in [3, 12] {
                for recent in [[], ["Package.swift", "Sources/App/MainView.swift", "Package.swift"]] {
                    let found = CheckoutSearch.ranked(Self.files, query: query, limit: limit, recent: recent)
                    ranks.append(.init(["query": query, "limit": limit, "recent": recent], ["items": found.items, "cut": found.cut]))
                }
            }
        }
        SharedAnswers.check("search", "ranked", ranks)
        let typed = [
            "", "main", "main.swift:12", "main.swift:12:4", "main.swift:", "main.swift::", "a:b:c", "a:b:1", "x:0", "x:-1", "x: 12 ", "  name  ", ":5",
            "1:2:3", "f:+3", "f:1:2:3",
        ]
        SharedAnswers.check(
            "search", "go-to-file",
            typed.map { text in
                let query = GoToFileQuery(text)
                return .init(
                    text,
                    [
                        "name": query.name, "line": query.line as Any? ?? NSNull(), "column": query.column as Any? ?? NSNull(),
                        "rows": query.ranked(Self.files, recent: ["docs/rust.md", "gone.txt"], limit: 4),
                    ] as [String: Any])
            })
    }

    func testGrep() {
        var arguments: [SharedAnswers.Case] = []
        for (matchCase, wholeWord, regex) in [(false, false, false), (true, false, false), (false, true, true), (true, true, true)] {
            for query in ["needle", "-rf", "a(b"] {
                let options = CheckoutSearch.Options(matchCase: matchCase, wholeWord: wholeWord, regex: regex)
                arguments.append(
                    .init(
                        ["query": query, "matchCase": matchCase, "wholeWord": wholeWord, "regex": regex],
                        CheckoutSearch.grepArguments(query, options: options, perFile: 3)))
            }
        }
        SharedAnswers.check("search", "grep-arguments", arguments)
        let errors = [
            "", "fatal: -e option, 'a(': parentheses not balanced", "warning: x\nfatal: command line, '[': brackets not balanced\n",
            "fatal: -e option, 'a(': ", "fatal: -e option, no quote here", "fatal: not a git repository", "fatal: -e option, 'x': y': z",
        ]
        SharedAnswers.check("search", "regex-refusal", errors.map { .init($0, CheckoutSearch.regexRefusal(stderr: $0) as Any? ?? NSNull()) })
        let outputs = [
            "", "a.swift\u{0}12\u{0}  let x = 1\nb.swift\u{0}3\u{0}\tfunc y()\n", "bad record\n", "c\u{0}x\u{0}not a number\n",
            "d\u{0}7\u{0}text with \u{0} nul\n", "e\u{0}-2\u{0}negative\n", "f\u{0}+4\u{0}plus\n", "no newline\u{0}1\u{0}end",
            "with space/a b.txt\u{0}9\u{0}hit\n\n\n",
        ]
        SharedAnswers.check(
            "search", "parse-grep",
            outputs.map { output in
                .init(output, CheckoutSearch.parse(grep: output).map { [$0.path, $0.line, $0.text] as [Any] })
            })
        // A file with Windows' line endings: Swift takes `\r\n` for one character.
        let crlf = "w.txt\u{0}1\u{0}one\r\nw.txt\u{0}2\u{0}two\r\n"
        SharedAnswers.check(
            "search", "parse-grep-crlf", [.init(crlf, CheckoutSearch.parse(grep: crlf).map { [$0.path, $0.line, $0.text] as [Any] })])
        let matches = (0..<12).map { ContentMatch(path: $0 < 5 ? "a" : $0 < 7 ? "b" : "c\($0)", line: $0, text: "t\($0)") }
        var collects: [SharedAnswers.Case] = []
        for perFile in [1, 3, 10] {
            for limit in [0, 4, 50] {
                for stopped in [false, true] {
                    let found = CheckoutSearch.collect(matches, perFile: perFile, limit: limit, stopped: stopped)
                    collects.append(
                        .init(["perFile": perFile, "limit": limit, "stopped": stopped], ["lines": found.items.map(\.line), "cut": found.cut]))
                }
            }
        }
        SharedAnswers.check("search", "collect", collects)
    }

    func testPanes() {
        let tab = "11111111-2222-3333-4444-555555555555"
        let long = String(repeating: "x", count: 100) + " the Needle here " + String(repeating: "y", count: 100)
        let sources: [[String: Any]] = [
            ["pane": 0, "title": "build", "count": 1, "text": "make\nerror: needle\nok\nNEEDLE again", "hides": false],
            ["pane": 1, "title": "logs", "count": 2, "text": "nothing here", "hides": false],
            ["pane": 0, "title": "tf", "count": 2, "text": "secret needle", "hides": true],
            ["pane": 1, "title": "long", "count": 3, "text": long, "hides": false],
            ["pane": 2, "title": "accent", "count": 3, "text": "  café crème  \r\nnaïve needlé\r\n", "hides": false],
            ["pane": 3, "title": "end", "count": 4, "text": String(repeating: "z", count: 170) + "needle", "hides": false],
        ]
        let made = sources.map { source in
            PaneTextSearch.Source(
                tabID: UUID(uuidString: tab)!, paneIndex: source["pane"] as! Int, tabTitle: source["title"] as! String,
                paneCount: source["count"] as! Int, text: source["text"] as! String, hidesText: source["hides"] as! Bool)
        }
        SharedAnswers.check(
            "search", "pane-matches",
            ["", "n", "ne", "needle", " NEEDLE ", "cafe", "creme", "naive", "zz", "nope", "e c"].map { query in
                .init(
                    ["query": query, "sources": sources],
                    PaneTextSearch.matches(query, in: made).map { match -> [String: Any] in
                        [
                            "pane": match.paneIndex, "title": match.title, "lines": match.lines, "context": match.context as Any? ?? NSNull(),
                            "tab": match.tabID.uuidString,
                        ]
                    })
            })
        let lines = [
            "short", "  padded  ", long, String(repeating: "é", count: 200) + "needle", "needle" + String(repeating: "q", count: 200),
            String(repeating: "w", count: 300),
        ]
        SharedAnswers.check(
            "search", "context", lines.map { .init(["line": $0, "needle": "needle"], PaneTextSearch.context(Substring($0), around: "needle")) })
    }

    static func row(_ row: SpotlightModel.Row) -> Any {
        switch row {
        case .terminal(let total): ["terminal": total as Any? ?? NSNull()]
        case .file(let path): ["file": path]
        case .content(let match): ["content": [match.path, match.line, match.text] as [Any]]
        case .note(let match): ["note": [match.path, match.line, match.text] as [Any]]
        case .pane(let match): ["pane": match.title]
        case .more(let scope, let count, let cut): ["more": scope.rawValue, "count": count, "cut": cut]
        case .refine(let scope): ["refine": scope.rawValue]
        }
    }

    func testRows() {
        let tab = UUID(uuidString: "11111111-2222-3333-4444-555555555555")!
        let names = (1...7).map { "file\($0).swift" }
        let contents = (1...3).map { ContentMatch(path: "a.swift", line: $0, text: "line \($0)") }
        let notes = (1...2).map { ContentMatch(path: "Note \($0).md", line: 0, text: "Note \($0)") }
        let panes = (0..<6).map { PaneMatch(tabID: tab, paneIndex: $0, tabTitle: "tab", paneCount: 6, lines: 1, context: nil) }
        var cases: [SharedAnswers.Case] = []
        for scope in SpotlightModel.Scope.allCases {
            for query in ["", "ab"] {
                for cut in [[], ["files", "notes", "tabs"]] {
                    for full in [false, true] {
                        let rows = SpotlightModel.rows(
                            scope: scope, query: query, terminalTotal: full ? 4 : nil, names: full ? names : [], contents: full ? contents : [],
                            notes: full ? notes : [], panes: full ? panes : [], cut: Set(cut.compactMap(SpotlightModel.Scope.init(rawValue:))))
                        var answer: [String: Any] = ["rows": rows.map(Self.row), "ids": rows.map(\.id)]
                        answer["targets"] = rows.map { row -> Any in
                            SpotlightModel.fileTarget(of: row).map { [$0.path, $0.line as Any? ?? NSNull()] as [Any] } ?? NSNull()
                        }
                        for searching in [false, true] {
                            for unavailable in [false, true] {
                                let key = "status-\(searching ? "s" : "-")\(unavailable ? "u" : "-")"
                                answer[key] =
                                    SpotlightModel.status(
                                        scope: scope, query: query, rows: rows, searching: searching, unavailable: unavailable,
                                        failure: full ? nil : "git failed", refused: cut.isEmpty ? nil : "Not a regular expression git can read",
                                        notDownloaded: full ? 2 : 1) as Any? ?? NSNull()
                            }
                        }
                        cases.append(.init(["scope": scope.rawValue, "query": query, "cut": cut, "full": full], answer))
                    }
                }
            }
        }
        SharedAnswers.check("search", "rows", cases)
        SharedAnswers.check(
            "search", "words",
            [
                .init(
                    "words",
                    [
                        "titles": SpotlightModel.Scope.allCases.map(\.title),
                        "counts": [SpotlightModel.countLabel(nil, cut: true) as Any? ?? NSNull(), SpotlightModel.countLabel(3, cut: false)!, SpotlightModel.countLabel(50, cut: true)!],
                        "notDownloaded": [0, 1, 7].map { SpotlightModel.notDownloadedLine($0) as Any? ?? NSNull() },
                        "insertions": [
                            SpotlightModel.insertion(relativePath: "Sources/main.swift", line: nil), SpotlightModel.insertion(relativePath: "a b/c.swift", line: 12),
                            SpotlightModel.insertion(relativePath: "it's.txt", line: 3),
                        ],
                    ] as [String: Any])
            ])
        let selections = ["", "  word  ", "two\nlines", "tab\there", String(repeating: "x", count: 200), String(repeating: "x", count: 201), "a\u{2028}b", "\n\nx\n"]
        SharedAnswers.check("search", "needle", selections.map { .init($0, SpotlightModel.needle(fromSelection: $0) as Any? ?? NSNull()) })
    }
}
