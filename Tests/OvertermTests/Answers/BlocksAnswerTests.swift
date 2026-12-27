import XCTest

@testable import OvertermCore

/// What a pane has run, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): `CommandLedger` fed titles, exits and the
/// scrollbar in order, and asked what its blocks are and where; whether a
/// title is a prompt; `PaneCommandList`'s rows, each command's output out
/// of the scrollback's text, and what is said of one; `PaneOutputExport`'s
/// text. Every command and path here is made up.
final class BlocksAnswerTests: XCTestCase {
    // MARK: The ledger

    static func number(_ value: Double?) -> Any { value.map { $0 as Any } ?? NSNull() }

    static func json(_ block: CommandBlock) -> [String: Any] {
        [
            "id": block.id,
            "command": block.command,
            "startRow": block.startRow,
            "endRow": block.endRow,
            "exit": block.exit ?? NSNull(),
            "seconds": number(block.seconds),
            "finishedAt": block.finishedAt.map { Int($0.timeIntervalSince1970) } ?? NSNull(),
            "lost": block.lost,
            "isRunning": block.isRunning,
            "failed": block.failed,
            "rows": block.rows,
            "isLocated": block.isLocated,
            "detail": block.detail,
            "mapLabel": block.mapLabel,
        ]
    }

    /// A fraction to nine places: Foundation writes a double in 15 digits,
    /// which isn't always the double it was.
    static func range(_ range: ClosedRange<Double>?) -> Any {
        func short(_ value: Double) -> Double { (value * 1e9).rounded() / 1e9 }
        return range.map { [short($0.lowerBound), short($0.upperBound)] } ?? NSNull()
    }

    /// A ledger's state, and its answers to the questions the scroll map,
    /// ⌥⌘↓ and VoiceOver ask.
    static func state(_ ledger: CommandLedger) -> [String: Any] {
        func ids(_ blocks: [CommandBlock]) -> [Int] { blocks.map(\.id) }
        let fractions: [Double] = [-0.2, 0, 0.1, 0.25, 0.4, 0.5, 0.999, 1, 7]
        let rows: [UInt64] = [0, 10, 15, 150, 300, 500, 990, 999, 5_000]
        return [
            "blocks": ledger.blocks.map { json($0) as [String: Any] },
            "total": ledger.total,
            "offset": ledger.offset,
            "rows": ledger.rows,
            "running": ledger.running?.id ?? NSNull(),
            "lastFinished": ledger.lastFinished?.id ?? NSNull(),
            "failures": ids(ledger.failures),
            "locatedFailures": ids(ledger.locatedFailures),
            "framedFailures": ids(ledger.framedFailures),
            "positions": ledger.blocks.map { range(ledger.position(of: $0)) },
            "viewport": range(ledger.viewport),
            "lastOffset": ledger.lastOffset,
            "summary": ledger.accessibilitySummary,
            "rowAt": fractions.map { ledger.row(atFraction: $0) },
            "near": fractions.map { ledger.block(nearFraction: $0, tolerance: 0.01)?.id as Any? ?? NSNull() },
            "nearWide": fractions.map { ledger.block(nearFraction: $0, tolerance: 0.2)?.id as Any? ?? NSNull() },
            "nextFailure": rows.map { ledger.nextFailure(after: $0)?.id as Any? ?? NSNull() },
            "linesTo": rows.map { ledger.lines(toReach: $0) },
            "offsetTop": rows.map { ledger.offset(top: $0) },
            "offsetCentred": rows.map { ledger.offset(centredOn: $0) },
        ]
    }

    /// Operations, as a pane's events come: `scrolled` as libghostty says it,
    /// `at` a pane printed that far and at the bottom, `began`, `prompted`,
    /// `finished`, and `title` — the shell's title, a prompt or a command as
    /// `isPrompt` decides.
    static func run(_ operations: [[String: Any]]) -> CommandLedger {
        var ledger = CommandLedger()
        for operation in operations {
            switch operation["op"] as! String {
            case "scrolled":
                ledger.scrolled(
                    total: UInt64(operation["total"] as! Int), offset: UInt64(operation["offset"] as! Int), rows: UInt64(operation["rows"] as! Int))
            case "at":
                let total = UInt64(operation["rows"] as! Int)
                let screen = UInt64(operation["screen"] as? Int ?? 40)
                ledger.scrolled(total: total, offset: total > screen ? total - screen : 0, rows: min(screen, total))
            case "began": ledger.began(command: operation["command"] as! String)
            case "prompted": ledger.prompted()
            case "finished":
                ledger.finished(
                    exitCode: operation["exit"] as? Int, seconds: operation["seconds"] as! Double,
                    at: Date(timeIntervalSince1970: Double(operation["at"] as? Int ?? 1_798_000_000)))
            case "title":
                let title = operation["title"] as! String
                if CommandLedger.isPrompt(title, cwd: operation["cwd"] as? String) { ledger.prompted() } else { ledger.began(command: title) }
            default: XCTFail("no such operation")
            }
        }
        return ledger
    }

    func testTheLedger() {
        func at(_ rows: Int, screen: Int? = nil) -> [String: Any] {
            screen.map { ["op": "at", "rows": rows, "screen": $0] } ?? ["op": "at", "rows": rows]
        }
        func began(_ command: String) -> [String: Any] { ["op": "began", "command": command] }
        func finished(_ exit: Int?, _ seconds: Double) -> [String: Any] {
            ["op": "finished", "exit": exit ?? NSNull(), "seconds": seconds]
        }
        let prompted: [String: Any] = ["op": "prompted"]
        let deep = "/var/folders/3s/abc/T/overterm-isolated-1/start"
        var many: [[String: Any]] = []
        for index in 0..<(CommandLedger.limit + 20) {
            many += [at(index * 2 + 1), began("cmd \(index)"), finished(0, 1)]
        }
        let long = "echo " + String(repeating: "a", count: 120)
        let sequences: [[[String: Any]]] = [
            [],
            [at(10)],
            [at(100), began("pnpm build"), at(142), finished(0, 8.1)],
            [at(10), began("pnpm test --watch"), at(60), at(90)],
            [at(10), began("pnpm --filter api build"), at(30), finished(2, 8.1)],
            [at(10), began("vim"), began("vim"), prompted, began("git status")],
            [at(10), began("echo hi > "), began("echo hi > /tmp/out.txt"), finished(0, 0.1)],
            [at(10), began(String(long.prefix(97)) + "..."), began(long), began("✳ Working…"), began("ech")],
            [at(10), began("make …"), began("make test"), began("x…"), began("x")],
            [at(10), began("   …"), began("anything")],
            [at(100), began("claude"), at(300), began("✳ Working…"), at(500), began("✳ Port"), at(700), finished(130, 60)],
            [
                at(100), began("make"), at(150), finished(0, 1), prompted, began("claude"), at(400), began("✳ Working…"), finished(1, 30), prompted,
                began("ls"), at(450), finished(0, 0.1),
            ],
            [at(100), began("make test"), at(200), finished(2, 3), prompted, began("claude"), at(260)],
            [at(100), began("make test"), at(200), finished(2, 3), prompted, began("claude"), at(260), finished(0, 9), prompted],
            [
                at(100), began("make test"), at(900), finished(2, 3), prompted, began("claude --resume"), at(1_000), at(300), finished(0, 5), prompted,
                at(400), began("seq 1 5000"), at(5_000), finished(0, 1), at(4_800),
            ],
            [at(100), began("false"), at(160), finished(1, 0.1), prompted, at(40), at(120)],
            [began("   ")],
            [began(" \n spaced \t ")],
            [at(10), finished(1, 2)],
            [at(10), finished(nil, 2)],
            [at(100), began("first"), at(150), finished(0, 1), began("second"), at(1_000), finished(0, 1), at(800)],
            [at(40), began("noisy"), finished(0, 1), at(160)],
            [at(40), began("first"), finished(0, 1), at(100), began("second"), at(400), finished(0, 1), at(400)],
            [
                at(46), ["op": "title", "title": "for i in $(seq 1 120); do echo filler $i; done", "cwd": deep],
                ["op": "title", "title": "…/T/overterm-isolated-1/start", "cwd": deep], finished(0, 0.1), at(167),
            ],
            [at(40), began("noisy"), prompted, finished(0, 1), at(200)],
            [at(40), began("noisy"), prompted, prompted, finished(nil, 1)],
            [at(40), began("noisy"), prompted, began("next"), finished(3, 1)],
            [at(10), began("a"), at(20), finished(1, 1), began("b"), at(30), finished(0, 1), began("c"), at(40), finished(3, 1)],
            [["op": "scrolled", "total": 1000, "offset": 400, "rows": 40]],
            [at(100), began("x"), at(200, screen: 50), finished(0, 1)],
            [at(100), began("make"), at(300), finished(0, 4.2), began("make test"), at(600), finished(2, 8.1), began("make e2e"), at(1_000)],
            [at(100), began("slow"), at(300), finished(0, 9.95), began("slower"), at(301), finished(0, 10.5), began("slowest"), finished(-1, 125.4)],
            [at(10), began(String(repeating: "x", count: 300)), finished(0, 0.04)],
            [at(10), began(String(repeating: "é", count: 130))],
            [["op": "scrolled", "total": 30, "offset": 0, "rows": 40], began("tiny"), finished(0, 1), ["op": "scrolled", "total": 10, "offset": 0, "rows": 40]],
            [at(100), began("a"), at(300), ["op": "scrolled", "total": 0, "offset": 0, "rows": 0], finished(1, 1)],
            [["op": "scrolled", "total": 500, "offset": 480, "rows": 0], began("zero rows"), finished(0, 1)],
            many,
        ]
        SharedAnswers.check("blocks", "ledger", sequences.map { SharedAnswers.Case(["operations": $0], Self.state(Self.run($0))) })
    }

    func testIsPrompt() {
        let cwd = "/repo/acme/src/app"
        let deep = "/var/folders/3s/abc/T/overterm-isolated-1/start"
        let cases: [(String, String?)] = [
            (cwd, cwd), ("app", cwd), ("/var/log", cwd), ("", cwd), ("   ", nil), ("\n", nil),
            ("…/T/overterm-isolated-1/start", deep), ("…/a/b/c", nil), ("…/x y", deep), ("…/src/app", cwd), ("…/acme/src/app", cwd),
            ("…/x/src/app", cwd), ("…/app", "/repo/acme/src/myapp"),
            ("person@192:~", cwd), ("me@made-up-host-2:~/src/app", cwd), ("root@db-1:/var/log", cwd), ("scp file me@host:~/x", cwd),
            ("git@github.com:o/r.git", cwd), ("ssh me@host", cwd), ("@host:~", cwd), ("me@:~", cwd), ("me@host:", cwd), ("me@host", cwd),
            ("me@host:x:~/y", cwd), ("a@b@c:/d", cwd),
            ("cd ../other", cwd), ("pnpm build", cwd), ("./scripts/deploy.sh api", cwd), ("/usr/bin/env ruby", cwd), ("~/bin/tool --flag", cwd),
            ("~", nil), ("~/src", nil), ("/", "/"), ("repo", "/repo/"), ("acme", "/repo/acme/"), ("", nil), ("vim", nil), ("app ", cwd),
            ("  /repo/acme/src/app  ", cwd), ("make", "/"), ("x", ""), ("…/", nil),
        ]
        SharedAnswers.check(
            "blocks", "is-prompt",
            cases.map { SharedAnswers.Case(["title": $0.0, "cwd": $0.1 as Any? ?? NSNull()], CommandLedger.isPrompt($0.0, cwd: $0.1)) })
    }

    func testCompletes() {
        let cases: [(String, String)] = [
            ("echo hi > ", "echo hi > /tmp/out.txt"), ("echo hi >", "echo hi > out"), ("make ...", "make test"), ("make …", "make test"),
            ("make", "make"), ("make", "make test"), ("", "anything"), ("...", "anything"), ("…", "…x"), ("  …", "  x y"), ("x", "y z"),
            ("make test", "make"), ("e", "é"), ("ab…...", "abc"), ("ab...…", "abc"), ("\ta\t", "a b"), ("日本", "日本語"), ("a\n", "a\nb"),
        ]
        SharedAnswers.check(
            "blocks", "completes", cases.map { SharedAnswers.Case(["running": $0.0, "title": $0.1], CommandLedger.completes($0.0, with: $0.1)) })
    }

    // MARK: The list

    static func block(_ input: [String: Any]) -> CommandBlock {
        CommandBlock(
            id: input["id"] as! Int, command: input["command"] as! String, startRow: UInt64(input["startRow"] as! Int),
            endRow: UInt64(input["endRow"] as! Int), exit: input["exit"] as? Int, seconds: input["seconds"] as? Double)
    }

    static func made(_ id: Int, _ command: String, _ start: Int, _ end: Int, _ exit: Int? = nil, _ seconds: Double? = nil) -> [String: Any] {
        ["id": id, "command": command, "startRow": start, "endRow": end, "exit": exit ?? NSNull(), "seconds": seconds ?? NSNull()]
    }

    nonisolated(unsafe) static let lists: [[[String: Any]]] = [
        [],
        [
            made(0, "make build", 0, 4, 0, 3), made(1, "make test", 5, 9, 2, 8.1), made(2, "echo make test", 10, 11, 0, 0.1),
            made(3, "make test", 12, 20, 0, 7), made(4, "sleep 100", 21, 22),
        ],
        [
            made(0, "for i in 1 2; do; echo filler $i; done", 0, 3), made(1, "for i in 1 2; do echo filler $i; done", 0, 3, 0, 0.1),
            made(2, "sh -c 'for i in $(seq 1 3); do echo broke $i; done; exit 3'", 4, 9, 3, 0.2),
        ],
        [made(0, "make test", 1, 12, 2, 1)],
        [made(0, "make test", 1, 1, 2, 1)],
        [made(0, "ls", 0, 2, 0, 0.1), made(1, "ls", 3, 5, 1, 0.1), made(2, "ls  ", 6, 6), made(3, "LS", 7, 9, 0, 1)],
        [made(0, "Grep İstanbul", 0, 2, 0, 1), made(1, "git  status", 3, 4, 0, 1), made(2, "  ", 5, 6, 0, 1), made(3, "a;b", 7, 8, 0, 1)],
        [made(5, "cat notes.txt", 100, 140, 0, 1), made(6, "cat notes.txt", 141, 150, nil, 1), made(7, "tail -f log", 151, 151)],
    ]

    func testRows() {
        var cases: [SharedAnswers.Case] = []
        for list in Self.lists {
            let blocks = list.map(Self.block)
            for failuresOnly in [false, true] {
                for filter in ["", "  ", "ECHO", "make", "build", "ls", "istanbul", "İstanbul", "a;b", "git status", "Ş"] {
                    cases.append(
                        .init(
                            ["blocks": list, "failuresOnly": failuresOnly, "filter": filter],
                            PaneCommandList.rows(blocks, failuresOnly: failuresOnly, filter: filter).map(\.id)))
                }
            }
        }
        SharedAnswers.check("blocks", "rows", cases)
        SharedAnswers.check(
            "blocks", "distinct", Self.lists.map { .init(["blocks": $0], PaneCommandList.distinct($0.map(Self.block)).map { Self.json($0) as [String: Any] }) })
    }

    func testNormalized() {
        let commands = [
            "", "ls", "  ls  -la ", "for i in 1 2; do; echo $i; done", "a;;b", "a\tb\nc", "a\u{00A0}b", "a\u{3000}b", "é ;é", ";", "a\r\nb",
        ]
        SharedAnswers.check("blocks", "normalized", commands.map { .init($0, PaneCommandList.normalized($0)) })
    }

    func testOutputs() {
        let whole = """
            ~/acme $ make build
            built
            ~/acme $ make test
            FAIL: TestLedger
            exit status 2
            ~/acme $ echo make test
            make test
            ~/acme $ make test
            ok all
            ~/acme $ sleep 100
            """
        let wrapped = [
            "~/acme $ for i in 1 2; do echo filler $i; done", "filler 1", "filler 2", "~/acme $ sh -c 'for i in $(seq 1 3); do echo",
            "broke $i; done; exit 3'", "broke 1", "broke 2", "broke 3", "~/acme $",
        ].joined(separator: "\n")
        let failures = (1...10).map { "FAIL \($0)" }
        let again = (["~/acme $ make test"] + failures + ["~/acme $ make test", "~/acme $"]).joined(separator: "\n")
        let texts = [
            "", whole, whole.components(separatedBy: "\n").dropFirst(3).joined(separator: "\n"), wrapped,
            wrapped + "\n~/acme $ sh -c 'for i in $(seq 1 3); do echo broke $i; done; exit 3'", again,
            "$ ls\r\na\r\nb\r\n$ ls\r\nc\r\n$ ", "$ ls\n\n\n  \n$ ls\nx\n\n$\n\n", "$ cat notes.txt\nhello\n$ cat notes.txt\nworld\n$ tail -f log\nline",
            "$ git  status\nclean\n$ a;b\nab\n$ Grep İstanbul\nfound\n$", "ls\nls\nls\nls\n", "\n\n\n",
            "$ for i in 1 2; do echo filler $i;\n done\nfiller 1\n$",
        ]
        var cases: [SharedAnswers.Case] = []
        for list in Self.lists where !list.isEmpty {
            for text in texts {
                let outputs = PaneCommandList.outputs(text, blocks: list.map(Self.block))
                cases.append(.init(["whole": text, "blocks": list], Dictionary(uniqueKeysWithValues: outputs.map { (String($0.key), $0.value) })))
            }
        }
        SharedAnswers.check("blocks", "outputs", cases)
    }

    func testWhatIsSaid() {
        let samples = [
            Self.made(9, "terraform apply", 0, 4, 1, 2), Self.made(10, "terraform output", 5, 6, nil, 1), Self.made(11, "make", 0, 1, 0, 1),
            Self.made(12, String(repeating: "x", count: 60), 0, 1, -3, 1), Self.made(13, "first\nsecond", 0, 1), Self.made(14, "\nafter", 0, 1, 0, 0.1),
            Self.made(15, String(repeating: "é", count: 41), 0, 1),
        ]
        let all = Self.lists[1] + Self.lists[7] + samples
        SharedAnswers.check(
            "blocks", "said",
            all.map { input in
                let block = Self.block(input)
                return .init(
                    input,
                    [
                        "block": Self.json(block),
                        "question": PaneCommandList.question(block),
                        "withheld": PaneCommandList.withheld(block),
                        "copied": ["", "a", "a\nb\nc", "a\n", "a\r\nb"].map { PaneCommandList.copied($0, of: block) },
                    ] as [String: Any])
            })
        let shorts = ["", "ls", String(repeating: "x", count: 40), String(repeating: "x", count: 41), "first\nsecond", "\nafter", "\n", "a\r\nb", String(repeating: "é", count: 45)]
        SharedAnswers.check("blocks", "short", shorts.map { .init($0, PaneCommandList.short($0)) })
    }

    func testBounded() {
        let many = (1...300).map { "line \($0)" }.joined(separator: "\n")
        let cases: [(String, Int, Int)] = [
            ("a\nb", 200, 16_000), (many, 200, 16_000), (many, 10, 40), ("x\n" + String(repeating: "y", count: 50), 10, 20),
            (String(repeating: "z", count: 30), 200, 10), ("", 200, 16_000), ("\n\n", 1, 16_000), ("a\nb\nc", 0, 16_000), ("a\nb\nc", -4, 16_000),
            ("abc\ndef", 200, 3), ("abc\ndef", 200, 0), ("a\r\nb\r\nc", 2, 16_000), (String(repeating: "é\n", count: 20), 5, 6),
            ("one\ntwo\nthree", 2, 7), ("one\ntwo\nthree", 3, 7), ("👍🏽👍🏽👍🏽", 200, 2),
        ]
        SharedAnswers.check(
            "blocks", "bounded",
            cases.map { .init(["output": $0.0, "lines": $0.1, "characters": $0.2], PaneCommandList.bounded($0.0, lines: $0.1, characters: $0.2)) })
    }

    // MARK: Export

    func testExport() {
        let texts: [String?] = [nil, "", "\n\n", "   \n  ", "a  \nb \n\n\n", "only", "line\t \n", "a\r\n\r\n", "x\n \n"]
        var cases: [SharedAnswers.Case] = []
        for text in texts {
            for sensitive in [false, true] {
                let decision = PaneOutputExport.decide(text: text, terraformSensitive: sensitive) { "scrubbed:" + $0 }
                let answer: [String: Any] =
                    switch decision {
                    case .text(let text): ["text": text]
                    case .refused(let why): ["refused": why]
                    }
                cases.append(.init(["text": text as Any? ?? NSNull(), "terraformSensitive": sensitive], answer))
            }
        }
        SharedAnswers.check("blocks", "export", cases)
    }

    func testExportFileName() throws {
        let titles = [
            "web", "", "npm run dev", "~/src/app — zsh", "a--b", "---", "..a..", ".hidden", "-.-x-.-", "Ünïcödé", "e\u{301}t\u{301}e\u{301}", "日本語",
            "x²½", "emoji 👍🏽 here", String(repeating: "abcdefghij", count: 5), String(repeating: "x", count: 39) + "👍🏽tail",
            String(repeating: "x", count: 39) + "-.y", "a/b\\c:d", "tab\tname", "a !\u{301}b", "-\u{301}", "under_score.v1", "١٢٣", "  ", "a\r\nb",
        ]
        var gregorian = Calendar(identifier: .gregorian)
        gregorian.timeZone = .current
        var cases: [SharedAnswers.Case] = []
        for at in ["2026-12-01T14:05", "2026-01-09T00:00", "2001-02-03T23:59"] {
            let parts = at.split(whereSeparator: { "-T:".contains($0) }).map { Int($0)! }
            let date = try XCTUnwrap(
                gregorian.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: parts[3], minute: parts[4])))
            for title in titles {
                cases.append(.init(["title": title, "at": at], PaneOutputExport.fileName(title: title, at: date)))
            }
        }
        SharedAnswers.check("blocks", "file-name", cases)
    }
}
