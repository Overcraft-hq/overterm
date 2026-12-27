import XCTest

@testable import OvertermCore

/// How a log is read and kept, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a line parsed — its time, level, a JSON line's
/// message and fields as Foundation prints them —, a chunk split into lines,
/// the feed's store and its caps, the Errors strip and pins, and the paths a
/// line names. Every log line here is made up.
@MainActor
final class LogsAnswerTests: XCTestCase {
    // MARK: Lines

    static func json(_ line: LogLine) -> [String: Any] {
        [
            "stream": line.stream == .stderr ? "stderr" : "stdout",
            "timestamp": line.timestamp ?? NSNull(),
            "level": line.level.map { "\($0)" } ?? NSNull(),
            "message": line.message,
            "fields": line.fields.map { [$0.0, $0.1] },
            "source": line.source ?? NSNull(),
            "container": line.container ?? NSNull(),
            "plain": line.plain,
            "bytes": line.bytes,
        ]
    }

    static let raws: [String] = [
        "plain text",
        "",
        " ",
        "2026-10-27T10:00:00.123456789Z hello world",
        "2026-10-27T10:00:00Z ",
        "2026-10-27T10:00:00Z",
        "Timeout reached after 5s",
        "1 2 3",
        "12:00:01 T-minus",
        "2026-10-27T10:00:00Z level=error msg=boom",
        "2026-10-27T10:00:00Z [WARN] disk almost full",
        "\u{1B}[31mERROR\u{1B}[0m: red",
        "\u{1B}[1;32m[INFO]\u{1B}[0m started",
        "\u{1B}[?25lhidden cursor",
        "\u{1B}]0;title\u{07}not a CSI",
        "E1027 10:00:00.000000 1 main.go:12] glog style",
        "something ERROR happened",
        "ERRORS are not ERROR?",
        "info lower case",
        "|DEBUG| piped",
        "x [TRACE] y",
        "PANIC: at the disco",
        "FATAL",
        "WARNING\tthen tab",
        "ERROR\n",
        "line with ERROR at the end ERROR",
        String(repeating: "x", count: 81) + " ERROR",
        String(repeating: "é", count: 79) + " ERROR",
        String(repeating: "e\u{301}", count: 78) + " ERROR",
        "level=WARNING upper",
        "level=notice spelled",
        "level= nothing",
        "level=30 pino",
        "level=über",
        "time=x level=err after",
        #"{"level":"info","msg":"started","port":8080}"#,
        #"{"lvl":"warn","message":"slow","took":1.5,"ok":true,"bad":false,"none":null}"#,
        #"{"severity":"ERROR","Message":"db down","err":{"code":7,"why":"refused"},"tags":["a b","c"]}"#,
        #"{"level":30,"msg":"pino info","pid":42,"hostname":"made-up-host"}"#,
        #"{"level":50,"msg":"pino error","time":1700000000000}"#,
        #"{"level":60,"msg":"pino fatal"}"#,
        #"{"level":35,"msg":"odd level"}"#,
        #"{"level":true,"msg":"bool level"}"#,
        #"{"level":null,"msg":"null level"}"#,
        #"{"levelname":"CRITICAL","event":"structlog","ts":"2026-10-27"}"#,
        #"{"log.level":"debug","MESSAGE":"ecs","@timestamp":"2026-10-27T10:00:00Z"}"#,
        #"{"Level":"Information","MESSAGE":"serilog"}"#,
        #"{"msg":7,"message":"number msg skipped"}"#,
        #"{"msg":7}"#,
        #"{"a":1}"#,
        "{}",
        "{",
        "{not json",
        #"{"msg":"x"} trailing"#,
        #"{"msg":"trailing comma",}"#,
        #"{"msg":"first","msg":"second"}"#,
        #"{"msg":"nested","list":[1,"x",true,null,-3,1.5,[],{}],"obj":{"z":1,"a":"hello world","b":[],"é":"ü","k k":"v;v"}}"#,
        #"{"msg":"deep","a":[[1,2],{"x":null}],"b":{"x":{"y":{"z":[1]}}}}"#,
        #"{"msg":"numbers","a":0.1,"b":1.0,"c":1e20,"d":12345678901234567890,"e":-0.0,"f":1e-7,"g":0.30000000000000004,"h":9007199254740993,"i":2.5e3,"j":1e16,"k":1e15,"l":5e-324,"m":-0}"#,
        #"{"msg":"decimals","a":12345678901234567.0,"b":123456789012345678901234,"c":100000000000000000000.0,"d":1.000000000000000000,"e":-12345678901234567890123.50,"f":123456789012345678901e-5,"g":18446744073709551616,"h":-9223372036854775809}"#,
        #"{"msg":"overflow","a":1E400}"#,
        #"{"msg":"underflow","a":1E-400,"b":-1e-400}"#,
        #"{"msg":"escapes","a":"tab\there","b":"a\\b","c":"q\"q","d":"\u00e9","e":"\ud83d\ude00","f":"\/","g":"nul\u0000x"}"#,
        #"{"msg":"quoted in a list","a":["Ab9","1x","_","$","a-b","","caf\u00e9","\ud83d\ude00","\u0007\b\f\u000b","\r\n","nul\u0000x","\u001b[0m","\u007f","<null>"]}"#,
        #"{"msg":"keys","o":{"b":1,"a b":2,"A":3,"\u00e9":4,"_":5,"1":6,"aa":8,"a":9,"":10,"~":12}}"#,
        #"{"msg":"top keys","\u00e9":1,"~":2,"B":3,"a":4,"":5}"#,
        #"{"msg":"bad escape \x"}"#,
        #"{"msg":"lone \ud800"}"#,
        "{\"msg\":\"raw\ttab\"}",
        #"{"msg":01}"#,
        #"{"msg":"x","a":[1,]}"#,
        #"{"msg":"x","a":[,1]}"#,
        #"{,}"#,
        "{\"msg\":\"spaces\"}  \n",
        "\u{1B}[32m{\"msg\":\"coloured json\",\"level\":\"info\"}\u{1B}[0m",
        "2026-10-27T10:00:00.5Z {\"msg\":\"stamped json\",\"level\":\"warn\",\"time\":\"x\"}",
        " {\"msg\":\"space before\"}",
        "[1,2,3]",
        "\"just a string\"",
        "1\u{301}2026-10-27T10:00:00Z combining",
        "2026T\u{301}10 x",
        "٢٠٢٦-10-27T10:00:00Z arabic digits",
    ]

    func testParse() {
        var cases: [SharedAnswers.Case] = []
        for raw in Self.raws {
            for timestamps in [true, false] {
                cases.append(
                    SharedAnswers.Case(
                        ["raw": raw, "stream": "stdout", "timestamps": timestamps],
                        Self.json(LogLine.parse(raw, stream: .stdout, timestamps: timestamps))))
            }
        }
        cases.append(
            SharedAnswers.Case(
                ["raw": "boom", "stream": "stderr", "timestamps": true, "source": "api", "container": "shop-api-1"],
                Self.json(LogLine.parse("boom", stream: .stderr, timestamps: true, source: "api", container: "shop-api-1"))))
        SharedAnswers.check("logs", "parse", cases)
    }

    func testLinesOfAChunk() {
        let texts = [
            "one\ntwo\n",
            "a\r\nb\rc\u{0B}d\u{0C}e\u{85}f\u{2028}g\u{2029}h",
            "\n\n\n",
            "",
            "no newline",
            "2026-10-27T10:00:00Z first\n2026-10-27T10:00:01Z second\n",
            "\r\n\r\n x \r",
            "e\u{301}\nf",
            "{\"msg\":\"a\"}\n{\"msg\":\"b\",\"level\":\"error\"}",
        ]
        var cases: [SharedAnswers.Case] = []
        for text in texts {
            for stream in [DockerLogChunk.Stream.stdout, .stderr, .stdin] {
                let lines = LogLine.lines(of: DockerLogChunk(stream: stream, text: text), timestamps: true, source: "web", container: "web-1")
                cases.append(
                    SharedAnswers.Case(
                        ["text": text, "stream": "\(stream)", "timestamps": true, "source": "web", "container": "web-1"], lines.map(Self.json)))
            }
        }
        let bare = "2026-10-27T10:00:00Z x\ny"
        cases.append(
            SharedAnswers.Case(
                ["text": bare, "stream": "stdout", "timestamps": false, "source": NSNull(), "container": NSNull()],
                LogLine.lines(of: DockerLogChunk(stream: .stdout, text: bare), timestamps: false).map(Self.json)))
        SharedAnswers.check("logs", "lines-of", cases)
    }

    func testLevels() {
        let words = [
            "trace", "TRACE", "debug", "dbg", "info", "Information", "notice", "warn", "WARNING", "error", "err", "fatal", "panic", "critical",
            "crit", "emergency", "10", "20", "30", "40", "50", "60", "35", "+30", "030", "-30", " 30", "", "verbose", "İNFO", "ınfo",
            "99999999999999999999",
        ]
        SharedAnswers.check("logs", "level-of", words.map { SharedAnswers.Case(["word": $0], LogLine.level(of: $0).map { "\($0)" } ?? NSNull()) })
        SharedAnswers.check(
            "logs", "inline-level", Self.raws.map { SharedAnswers.Case(["line": $0], LogLine.inlineLevel($0).map { "\($0)" } ?? NSNull()) })
        let ansi = [
            "plain", "", "\u{1B}[31mred\u{1B}[0m", "\u{1B}[1;2;3m", "\u{1B}[?1049h", "\u{1B}[ q", "\u{1B}", "\u{1B}[", "\u{1B}[31", "a\u{1B}[0mb\u{1B}[Kc",
            "\u{1B}]8;;http://x\u{1B}\\link", "\u{1B}[!p",
        ]
        SharedAnswers.check("logs", "strip-ansi", ansi.map { SharedAnswers.Case(["text": $0], LogLine.stripANSI($0)) })
    }

    // MARK: The feed

    static func line(_ entry: [Any]) -> LogLine {
        LogLine(
            timestamp: entry[0] as? String, level: (entry[1] as? String).flatMap(LogLine.level(of:)), message: entry[2] as! String,
            source: entry[3] as? String)
    }

    /// `["2026-12-25T10:00:00.000000005Z", null, "line 5", source]`
    static func made(_ number: Int, source: String? = nil, size: Int? = nil) -> [Any] {
        [
            String(format: "2026-12-25T10:00:00.%09dZ", number), NSNull(), size.map { String(repeating: "b", count: $0) } ?? "line \(number)",
            source ?? NSNull(),
        ]
    }

    func testStamps() {
        let stamps = [
            "2026-10-27T10:00:00.12Z", "2026-10-27T10:00:00.115Z", "2026-10-27T10:00:00Z", "2026-10-27T10:00:00.123456789Z",
            "2026-10-27T10:00:00.1234567891Z", "2026-10-27T10:00:00.5+02:00", "2026-10-27T10:00", "2026-10-27T10:00:00", "", "Timeout",
            "T", "2026-10-27T10:00:00.Z", "2026-10-27T10:00:00.٣Z", "2026-10-27T1é:00:00.5Z", "xT123456789.1",
        ]
        SharedAnswers.check("logs", "sortable", stamps.map { SharedAnswers.Case(["stamp": $0], LogFeed.sortable($0)) })
        let seconds = [
            "2026-10-27T10:00:00Z", "2026-10-27T10:00:00.123456789Z", "2026-10-27T10:00:00+05:30", "2026-10-27T10:00:00.5-05:30",
            "2026-10-27T10:00:00+0530", "2026-10-27T10:00:00+05", "1969-12-31T23:59:59Z", "1970-01-01T00:00:00Z", "2024-02-29T12:00:00Z",
            "2026-02-30T10:00:00Z", "2026-13-01T10:00:00Z", "2026-10-27T25:00:00Z", "2026-10-27T10:00:60Z", "2026-10-32T10:00:00Z",
            "2026-10-27T10:00:00", "2026-10-27 10:00:00Z", "2026-10-27t10:00:00Z", "2026-10-27T10:00Z", "", "Timeout", "2026-10-27",
            "2026-10-27T10:00:00Zjunk",
        ]
        SharedAnswers.check("logs", "seconds", seconds.map { SharedAnswers.Case(["stamp": $0], LogFeed.seconds($0) ?? NSNull()) })
    }

    func testTrimmedAndMerged() {
        let a: [[Any]] = [Self.made(1, source: "a"), Self.made(4, source: "a"), Self.made(4, source: "a"), Self.made(9, source: "a")]
        let b: [[Any]] = [Self.made(2, source: "b"), Self.made(4, source: "b"), ["2026-12-25T10:00:00.5Z", NSNull(), "half", "b"], [NSNull(), NSNull(), "none", "b"]]
        let lists: [([[Any]], [[Any]])] = [(a, b), (b, a), ([], a), (a, []), ([], []), ([[NSNull(), NSNull(), "x", NSNull()]], a)]
        SharedAnswers.check(
            "logs", "merged",
            lists.map { first, second in
                SharedAnswers.Case(["a": first, "b": second], LogFeed.merged(first.map(Self.line), second.map(Self.line)).map(\.message))
            })
        var mixed: [[Any]] = []
        for number in 0..<30 { mixed.append(Self.made(number, source: number % 5 == 0 ? "quiet" : number % 7 == 0 ? nil : "busy")) }
        let trims: [([[Any]], Int, Int)] = [(mixed, 10, 3), (mixed, 10, 0), (mixed, 30, 3), (mixed, 29, 1), (mixed, 0, 2), ([], 1, 1), (mixed, 5, 30)]
        SharedAnswers.check(
            "logs", "trimmed",
            trims.map { lines, keep, keepEach in
                SharedAnswers.Case(
                    ["lines": lines, "keep": keep, "keepEach": keepEach],
                    LogFeed.trimmed(lines.map(Self.line), keep: keep, keepEach: keepEach).map { $0.map(\.message) } ?? NSNull())
            })
    }

    /// A feed after each list of operations: `append`, `merge`, `prepend`,
    /// `insertOlder` take `lines` (or `make`: `from`, `count`, `source`,
    /// `size` for made ones), and `clear`.
    func testFeed() {
        func make(_ from: Int, _ count: Int, source: String? = nil, size: Int? = nil) -> [String: Any] {
            ["from": from, "count": count, "source": source ?? NSNull(), "size": size ?? NSNull()]
        }
        let sequences: [[[String: Any]]] = [
            [["op": "append", "make": make(0, 3)]],
            [["op": "append", "make": make(0, LogFeed.keep)], ["op": "append", "make": make(LogFeed.keep, 30)]],
            [["op": "append", "make": make(0, 3)], ["op": "append", "lines": [] as [Any]], ["op": "clear"], ["op": "append", "make": make(10, 2)]],
            [["op": "append", "make": make(0, 400, size: 100_000)]],
            [["op": "append", "make": make(0, 5)], ["op": "append", "make": make(5, 1, size: LogFeed.keepBytes + 1)]],
            [["op": "append", "make": make(0, 5)], ["op": "append", "make": make(5, 1, size: LogFeed.keepBytes + 1)], ["op": "append", "make": make(6, 2)]],
            [["op": "merge", "make": make(5, 3, source: "a")], ["op": "merge", "lines": [Self.made(1, source: "b"), Self.made(6, source: "b"), Self.made(9, source: "b")]]],
            [["op": "merge", "make": make(5, 3, source: "a")], ["op": "merge", "make": make(10, 2, source: "b")]],
            [["op": "merge", "make": make(5, 3, source: "a")], ["op": "merge", "lines": [[NSNull(), NSNull(), "no time", "b"]]]],
            [["op": "merge", "lines": [[NSNull(), NSNull(), "no time", "b"]]], ["op": "merge", "make": make(1, 2, source: "a")]],
            [["op": "merge", "make": make(5, 2, source: "a")], ["op": "merge", "lines": [Self.made(6, source: "b"), Self.made(5, source: "b")]]],
            [["op": "append", "make": make(10, 3)], ["op": "prepend", "make": make(0, 4)]],
            [["op": "append", "make": make(10, LogFeed.keep - 2)], ["op": "prepend", "make": make(0, 5)]],
            [["op": "append", "make": make(10, LogFeed.keep)], ["op": "prepend", "make": make(0, 5)]],
            [["op": "append", "make": make(10, 3)], ["op": "prepend", "lines": [] as [Any]]],
            [
                ["op": "merge", "make": make(100, 3, source: "chatty")], ["op": "merge", "make": make(200, 2, source: "quiet")],
                ["op": "insertOlder", "lines": [Self.made(1, source: "quiet"), Self.made(150, source: "chatty"), Self.made(50, source: "chatty")]],
            ],
            [["op": "append", "make": make(10, LogFeed.keep - 1)], ["op": "insertOlder", "make": make(0, 3)]],
            [["op": "merge", "make": make(0, 6000, source: "busy")], ["op": "merge", "make": make(6000, 3, source: "quiet")], ["op": "merge", "make": make(6003, 5000, source: "busy")]],
            [["op": "append", "make": make(0, 5)], ["op": "clear"], ["op": "prepend", "make": make(0, 2)], ["op": "insertOlder", "make": make(5, 1)]],
        ]
        SharedAnswers.check(
            "logs", "feed",
            sequences.map { operations in
                let feed = LogFeed()
                for operation in operations {
                    let lines: [LogLine]
                    if let made = operation["make"] as? [String: Any] {
                        let from = made["from"] as! Int
                        lines = (from..<(from + (made["count"] as! Int))).map {
                            Self.line(Self.made($0, source: made["source"] as? String, size: made["size"] as? Int))
                        }
                    } else {
                        lines = ((operation["lines"] as? [[Any]]) ?? []).map(Self.line)
                    }
                    switch operation["op"] as! String {
                    case "append": feed.append(lines)
                    case "merge": feed.merge(lines)
                    case "prepend": feed.prepend(lines)
                    case "insertOlder": feed.insertOlder(lines)
                    case "clear": feed.clear()
                    default: XCTFail("no such operation")
                    }
                }
                return SharedAnswers.Case(["operations": operations], Self.state(feed))
            })
    }

    /// A feed's lines, ids and counters; a long one by its ends.
    static func state(_ feed: LogFeed) -> [String: Any] {
        let messages = feed.lines.map { $0.message.count > 40 ? "\($0.message.prefix(1))×\($0.message.count)" : $0.message }
        return [
            "count": feed.lines.count,
            "head": Array(zip(feed.ids, messages).prefix(12).map { [$0.0, $0.1] as [Any] }),
            "tail": Array(zip(feed.ids, messages).suffix(12).map { [$0.0, $0.1] as [Any] }),
            "bytes": feed.lines.reduce(0) { $0 + $1.bytes },
            "idsSum": feed.ids.reduce(0, +),
            "sources": feed.lines.reduce(into: [String: Int]()) { $0[$1.source ?? "", default: 0] += 1 },
            "revision": feed.revision,
            "prepended": feed.prepended,
        ]
    }

    // MARK: Errors and pins

    func testErrors() {
        func at(_ second: Int, _ message: String, _ level: String?, _ source: String?) -> [Any] {
            [String(format: "2026-12-01T10:42:%02d.123Z", second), level ?? NSNull(), message, source ?? NSNull()]
        }
        var interleaved: [[Any]] = []
        for index in 0..<12 {
            interleaved.append(at(index, "api \(index)", "info", "api"))
            interleaved.append(at(index, "web \(index)", "info", "web"))
        }
        interleaved[12] = at(6, "api failed", "error", "api")
        interleaved[3] = at(1, "web fatal", "fatal", "web")
        let plain: [[Any]] = [
            at(1, "ok", "info", nil), at(2, "warned", "warn", nil), [NSNull(), "error", "no time", NSNull()], ["yesterday", "err", "odd time", NSNull()],
            at(5, "boom", "panic", nil), at(5, "boom", "panic", nil),
        ]
        let lists = [interleaved, plain, []]
        var recent: [SharedAnswers.Case] = []
        var pins: [SharedAnswers.Case] = []
        for lines in lists {
            for limit in [20, 1, 0] {
                let entries = LogErrors.recent(lines.map(Self.line), limit: limit)
                recent.append(
                    SharedAnswers.Case(
                        ["lines": lines, "limit": limit], entries.map { ["index": $0.index, "message": $0.line.message, "label": $0.label] as [String: Any] }))
            }
            let parsed = lines.map(Self.line)
            for entry in LogErrors.recent(parsed) {
                for around in [2, 5, 0] {
                    for drop in [0, 4, 20] {
                        let moved = Array(parsed.dropFirst(drop))
                        let pin = LogErrors.pin(entry, in: moved, around: around)
                        pins.append(
                            SharedAnswers.Case(
                                ["lines": Array(lines.dropFirst(drop)), "entryIndex": entry.index, "entry": lines[entry.index], "around": around],
                                pin.map { ["title": $0.title, "lines": $0.lines, "marked": $0.marked ?? NSNull()] as [String: Any] } ?? NSNull()))
                    }
                }
            }
        }
        SharedAnswers.check("logs", "errors-recent", recent)
        SharedAnswers.check("logs", "pin", pins)
        let stamps = ["2026-12-01T10:42:20Z", "2026-12-01T10:42:20.123+02:00", "yesterday", "T", "2026-12-01T10:42", "2026-12-01T1a:42:20Z", "xT٣٣:٣٣:٣٣", ""]
        SharedAnswers.check("logs", "time-of-day", stamps.map { SharedAnswers.Case(["stamp": $0], LogErrors.timeOfDay($0) ?? NSNull()) })
        let texts = ["line 4", "  \n", "", "a\nb", "a\n", "\t\u{A0}", "x\r\ny", "\n\nz", "a\r\n\r\nb", " \u{3000} "]
        SharedAnswers.check(
            "logs", "pin-text",
            texts.map { text in
                SharedAnswers.Case(
                    ["text": text], LogErrors.pin(text: text).map { ["title": $0.title, "lines": $0.lines, "marked": $0.marked ?? NSNull()] as [String: Any] } ?? NSNull())
            })
    }

    // MARK: Paths in a line

    func testFileLinks() {
        let lines = [
            "Error at src/orders/handler.ts:42:7 (thrown)",
            #"  File "/app/lib/util.py", line 9, in run"#,
            "GET https://acme.test:8443/v1 from 10.0.0.1:5432 at 12:30:45",
            "a.go:1 b.go:2 c.go:3 d.go:4 a.go:1",
            "at handler (/app/src/orders/handler.ts:42:7)",
            "~/proj/x.rb:3 ./y.rb:4 ../z.rb:5",
            "word.ts:1x and x.ts:2",
            "@scope/pkg/index.js:10",
            "über/straße.py:7",
            "C:\\x\\y.cs:3",
            "foo.c:12:  error",
            "/v1.2/a:3",
            "x:1",
            "a.b-c+d.rs:9 .hidden.yml:2",
            #"File "/a b/c.py", line 1 and c.py:2"#,
            "src/a.ts:42 then src/a.ts:42 again",
            "name.toolongext1:1",
            "a.1go:3",
            "",
            "path/to/file.swift:٣",
            "user@host.example.com:22",
            "x/y.js:99999999999999999999",
        ]
        SharedAnswers.check("logs", "file-tokens", lines.map { SharedAnswers.Case(["line": $0], LogFileLinks.tokens(in: $0)) })
        let line = "at handler (/app/src/orders/handler.ts:42:7) é x.go:5"
        let length = (line as NSString).length
        SharedAnswers.check(
            "logs", "file-token-at",
            [0, 1, 12, 13, 20, 41, 42, 43, 44, 47, 48, 52, length, length + 3].map { offset in
                SharedAnswers.Case(["line": line, "offset": offset], LogFileLinks.token(at: offset, in: line) ?? NSNull())
            })

        let mounts: [[String]] = [["/app", "/Users/me/shop"], ["/app/vendor", "/Users/me/vendor"], ["/", "/Users/me/root"], ["/srv/", "/Users/me/srv/"]]
        let mapped = ["/app/src/a.ts", "/app/vendor/x.rb", "/application/a.ts", "src/a.ts", "/app", "/app/", "/etc/x", "/", "/srv/a", "/app//x", "/app/vendor"]
        func mountList(_ pairs: [[String]]) -> [LogLinkPlace.Mount] { pairs.map { LogLinkPlace.Mount(destination: $0[0], source: $0[1]) } }
        var mappedCases: [SharedAnswers.Case] = []
        for list in [Array(mounts.prefix(2)), mounts, [mounts[1], mounts[0]], [["/app", "/a"], ["/app", "/b"]]] {
            for path in mapped {
                mappedCases.append(SharedAnswers.Case(["path": path, "mounts": list], LogFileLinks.mapped(path, mounts: mountList(list)) ?? NSNull()))
            }
        }
        SharedAnswers.check("logs", "file-mapped", mappedCases)

        let home = "/Users/me"
        let places: [(String?, [[String]])] = [
            ("/c", []), (nil, [["/app", "/Users/me/shop"]]), ("/Users/me/shop", [["/data", "/Users/me/data"]]), ("", []), (nil, []),
            ("/Users/me/shop/", [["/app", "/host_mnt/Users/me/shop"]]),
        ]
        func placeJSON(_ checkout: String?, _ list: [[String]]) -> [String: Any] { ["checkout": checkout ?? NSNull(), "mounts": list, "home": home] }
        let paths = ["/app/src/a.ts", "src/a.ts", "./x/../y.ts", "~/a.ts", "/", "a.ts", "/app", "../../etc/passwd"]
        var candidates: [SharedAnswers.Case] = []
        for (checkout, list) in places {
            let place = LogLinkPlace(checkout: checkout, mounts: mountList(list), home: home)
            for path in paths {
                candidates.append(SharedAnswers.Case(["path": path, "place": placeJSON(checkout, list)], LogFileLinks.candidates(path, place: place)))
            }
        }
        SharedAnswers.check("logs", "file-candidates", candidates)

        let files = [
            "/Users/me/shop/src/a.ts", "/Users/me/data/x.csv", "/Users/me/shop/../secrets.txt", "/etc/passwd", "/Users/me/shop", "/Users/me/shopping/a",
            "/Users/me/shop/./a/../b", "/x", "relative/a",
        ]
        var allowed: [SharedAnswers.Case] = []
        let allowPlaces: [(String?, [[String]])] = [
            ("/Users/me/shop", [["/data", "/Users/me/data"]]), (nil, [["/", "/"]]), ("/", []), ("/Users/me/shop/", []), ("relative", []),
        ]
        for (checkout, list) in allowPlaces {
            // Built without the init's filter, as the tests make one: the
            // check itself refuses `/`.
            var place = LogLinkPlace(checkout: checkout, mounts: [], home: home)
            place.mounts = mountList(list)
            for file in files {
                allowed.append(
                    SharedAnswers.Case(["file": file, "checkout": checkout ?? NSNull(), "mounts": list], LogFileLinks.allowed(file, place: place)))
            }
        }
        SharedAnswers.check("logs", "file-allowed", allowed)

        let normalized = ["/a/./b/../c", "a/b/..", "/..", "/../..", "", "/", "//a//b//", "./a", "../a", "a/../../b", "/a/b/c/../../..", "~/x"]
        SharedAnswers.check("logs", "file-normalized", normalized.map { SharedAnswers.Case(["path": $0], LogFileLinks.normalized($0)) })

        let tails: [(String, [String])] = [
            ("/c/src/orders/handler.ts", ["app", "src", "orders", "handler.ts"]), ("/c/a.ts", ["b.ts"]), ("/c/a.ts", []), ("", ["a"]), ("a.ts", ["a.ts"]),
            ("/x/y/z", ["w", "x", "y", "z"]),
        ]
        SharedAnswers.check(
            "logs", "file-matching-tail", tails.map { SharedAnswers.Case(["path": $0.0, "parts": $0.1], LogFileLinks.matchingTail($0.0, $0.1)) })

        let placeMounts: [[String]] = [
            ["/app", "/host_mnt/Users/me/shop"], ["/h", "/Users/me"], ["/u", "/Users"], ["/v", "/Volumes/Data"], ["/r", "/"], ["/v2", "/Volumes/Data/x"],
            ["relative", "/Users/me/a"], ["/rel", "Users/me/a"], ["/dots", "/Users/me/shop/../.."], ["/trail", "/Users/me/shop/"], ["/up", "/Users/me/shop/.."],
            ["/home-ish", "/Users/meme"],
        ]
        var placeCases: [SharedAnswers.Case] = []
        for checkout in ["/Users/me/shop", "", "/x"] as [String?] + [nil] {
            for known in [true, false] {
                let place = LogLinkPlace(checkout: checkout, checkoutKnown: known, mounts: mountList(placeMounts), home: home)
                placeCases.append(
                    SharedAnswers.Case(
                        ["checkout": checkout ?? NSNull(), "known": known, "mounts": placeMounts, "home": home],
                        [
                            "checkout": place.checkout ?? NSNull(), "known": place.checkoutKnown, "mounts": place.mounts.map { [$0.destination, $0.source] },
                            "empty": place.isEmpty,
                        ] as [String: Any]))
            }
        }
        SharedAnswers.check("logs", "link-place", placeCases)

        let splits = ["a.ts:12", "a.ts:12:5", "a.ts(12,5)", "a.ts(12)", "a.ts(12, 5)", "a.ts", ":12", "a:b:12", "C:\\x.cs:3", "a.ts:", "a.ts:x", "a.ts:٣", "a.ts:99999999999999999999"]
        SharedAnswers.check(
            "logs", "file-link-split",
            splits.map { text in
                let (path, line) = FileLink.split(text)
                return SharedAnswers.Case(["text": text], [path ?? NSNull(), line ?? NSNull()] as [Any])
            })
    }
}
