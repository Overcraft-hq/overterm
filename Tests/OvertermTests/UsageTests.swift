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

final class UsageMeterTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_792_000_000)

    func testReadingAndBar() {
        let meter = UsageMeter(name: "5-hour", usedPercent: 90, resetsAt: now.addingTimeInterval(3600))
        XCTAssertEqual(meter.reading(now), "90%")
        XCTAssertEqual(meter.fraction(now), 0.9, accuracy: 0.0001)
        XCTAssertEqual(meter.resets(now), "resets in 1 h")
        XCTAssertEqual(meter.level(now), .close)
    }

    /// Claude Code caches these figures and refreshes them only while it
    /// runs: eight hours later the window it measured is long gone, and
    /// 90% would be a lie about the one running now.
    func testAWindowThatHasRolledOverReadsAsNothing() {
        let meter = UsageMeter(name: "5-hour", usedPercent: 90, resetsAt: now.addingTimeInterval(-60))
        XCTAssertTrue(meter.isSpent(now))
        XCTAssertEqual(meter.reading(now), "—")
        XCTAssertEqual(meter.fraction(now), 0)
        XCTAssertEqual(meter.resets(now), "rolled over")
        XCTAssertEqual(meter.level(now), .easy)
    }

    func testCountdownsNeverRunBackwards() {
        for seconds in [-100_000.0, -1, 0] {
            let meter = UsageMeter(name: "x", usedPercent: 10, resetsAt: now.addingTimeInterval(seconds))
            XCTAssertEqual(meter.resets(now), "rolled over", "\(seconds)")
        }
        XCTAssertEqual(UsageMeter(name: "x", usedPercent: 1, resetsAt: now.addingTimeInterval(30)).resets(now), "resets in a moment")
        XCTAssertEqual(UsageMeter(name: "x", usedPercent: 1, resetsAt: now.addingTimeInterval(8100)).resets(now), "resets in 2 h 15 m")
        XCTAssertEqual(UsageMeter(name: "x", usedPercent: 1, resetsAt: now.addingTimeInterval(200_000)).resets(now), "resets in 2 d 7 h")
    }

    /// The strip shows the window you are working in, even when a weekly
    /// one is further along: that is the number you can do something
    /// about this afternoon.
    func testTheChipShowsTheSessionYouAreIn() {
        var snapshot = UsageSnapshot(provider: .claude)
        snapshot.meters = [
            UsageMeter(name: "Session", usedPercent: 9, resetsAt: now.addingTimeInterval(3600), isSession: true),
            UsageMeter(name: "Week (all models)", usedPercent: 34, resetsAt: now.addingTimeInterval(86_400)),
        ]
        XCTAssertEqual(snapshot.chipMeter(now)?.name, "Session")

        // No session window reported: the fullest of what there is.
        snapshot.meters = [
            UsageMeter(name: "Session", usedPercent: 99, resetsAt: now.addingTimeInterval(-1), isSession: true),  // rolled over
            UsageMeter(name: "Week (all models)", usedPercent: 28, resetsAt: now.addingTimeInterval(86_400)),
            UsageMeter(name: "Week (Opus)", usedPercent: 64, resetsAt: now.addingTimeInterval(86_400)),
        ]
        XCTAssertEqual(snapshot.chipMeter(now)?.name, "Week (Opus)")
    }

    func testMoneyAndAge() {
        XCTAssertEqual(UsageFormat.money(0), "$0.00")
        XCTAssertEqual(UsageFormat.money(0.004), "<$0.01")
        XCTAssertEqual(UsageFormat.money(4.127), "$4.13")
        XCTAssertEqual(UsageFormat.money(1204.9), "$1205")
        XCTAssertEqual(UsageFormat.age(now.addingTimeInterval(-30), now: now), "just now")
        XCTAssertEqual(UsageFormat.age(now.addingTimeInterval(-1200), now: now), "20 min ago")
        XCTAssertEqual(UsageFormat.age(now.addingTimeInterval(-31_500), now: now), "8 h ago")
    }
}

final class ModelPricingTests: XCTestCase {
    func testTheCacheWritesArePricedApart() {
        // Claude Code writes into the hour-long cache, which is twice the
        // base rate; pricing it as the five-minute one underpays by a third.
        let tokens = UsageTokens(input: 1_000_000, output: 1_000_000, cacheRead: 1_000_000, cacheWrite5m: 0, cacheWrite1h: 1_000_000)
        XCTAssertEqual(ModelPricing.cost(tokens, model: "claude-opus-5") ?? 0, 5 + 25 + 0.5 + 10, accuracy: 0.001)
    }

    /// The two pages' own columns, dollars for a million tokens: input, the
    /// two cache writes, cache read, output. "-": the page has no such
    /// price. A model's second line is its long request.
    private static let pages = """
        claude-fable-5-2      8      10        16        0.20   40
        claude-mythos-5-2     8      10        16        0.20   40
        claude-fable-5-1      10     12.50     20        0.25   50
        claude-mythos-5-1     10     12.50     20        0.25   50
        claude-fable-5        10     12.50     20        1      50
        claude-mythos-5       10     12.50     20        1      50
        claude-opus-5-6       4      5         8         0.20   20
        claude-opus-5-5       4      5         8         0.20   20
        claude-opus-5         5      6.25      10        0.50   25
        claude-opus-4-8       5      6.25      10        0.50   25
        claude-opus-4-7       5      6.25      10        0.50   25
        claude-opus-4-6       5      6.25      10        0.50   25
        claude-opus-4-5       5      6.25      10        0.50   25
        claude-opus-4-1       15     18.75     30        1.50   75
        claude-opus-4         15     18.75     30        1.50   75
        claude-sonnet-5-6     2      2.50      4         0.10   10
        claude-sonnet-5-5     2      2.50      4         0.10   10
        claude-sonnet-5       2      2.50      4         0.20   10
        claude-sonnet-4-6     3      3.75      6         0.30   15
        claude-sonnet-4-5     3      3.75      6         0.30   15
        claude-sonnet-4       3      3.75      6         0.30   15
        claude-haiku-5-5      0.10   0.125     0.20      0.01   0.50
        claude-haiku-5-5      0.50   0.625     1         0.05   2.50
        claude-haiku-4-5      1      1.25      2         0.10   5
        gpt-6.3-astra         8      10        20        0.40   40
        gpt-6.3-astra         16     20        40        0.80   60
        gpt-6.2-astra         8      10        20        0.40   40
        gpt-6.2-astra         16     20        40        0.80   60
        gpt-6-astra           10     12.50     25        1      50
        gpt-6-astra           20     25        50        2      75
        gpt-6.2-sol           2      2.50      5         0.10   10
        gpt-6.2-sol           4      5         10        0.20   15
        gpt-6.1-sol           2      2.50      5         0.10   10
        gpt-6.1-sol           4      5         10        0.20   15
        gpt-6-sol             2      2.50      5         0.20   10
        gpt-6-sol             4      5         10        0.40   15
        gpt-6.1-terra         1      1.25      2.50      0.05   5
        gpt-6.1-terra         2      2.50      5         0.10   7.50
        gpt-6-luna            0.10   0.125     0.25      0.01   0.50
        gpt-6-luna            0.20   0.25      0.50      0.02   0.75
        gpt-6.2-cyber         40     50        100       2      200
        gpt-6.2-cyber         80     100       200       4      300
        gpt-6-cyber           20     25        50        2      100
        gpt-6-cyber           40     50        100       4      150
        gpt-5.6-sol           5      6.25      12.50     0.50   30
        gpt-5.6-sol           10     12.50     25        1      45
        gpt-5.6               5      6.25      12.50     0.50   30
        gpt-5.6               10     12.50     25        1      45
        gpt-5.6-terra         2      2.50      5         0.20   12
        gpt-5.6-terra         4      5         10        0.40   18
        gpt-5.6-luna          0.20   0.25      0.50      0.02   1.20
        gpt-5.6-luna          0.40   0.50      1         0.04   1.80
        gpt-5.6-cyber         12.50  15.625    31.25     1.25   75
        gpt-5.5               5      -         -         0.50   30
        gpt-5.5               10     -         -         1      45
        gpt-5.5-pro           30     -         -         -      180
        gpt-5.5-pro           60     -         -         -      270
        gpt-5.4               2.50   -         -         0.25   15
        gpt-5.4               5      -         -         0.50   22.50
        gpt-5.4-pro           30     -         -         -      180
        gpt-5.4-pro           60     -         -         -      270
        gpt-5.4-mini          0.75   -         -         0.075  4.50
        gpt-5.4-nano          0.20   -         -         0.02   1.25
        gpt-5.3-codex         1.75   -         -         0.175  14
        gpt-5.2               1.75   -         -         0.175  14
        gpt-5.1               1.25   -         -         0.125  10
        gpt-5                 1.25   -         -         0.125  10
        o4-mini               1.10   -         -         0.275  4.40
        """

    /// Every name and number, the pages' and the table's: GPT-5.6 stood at
    /// GPT-5's price, a quarter of its own.
    func testEveryModelCostsWhatItsPageSays() throws {
        var rates = [String: [[Double]]]()
        for line in Self.pages.split(separator: "\n") {
            let words = line.split(separator: " ").map(String.init)
            // Without a price of its own it is input like any other.
            let numbers = try words.dropFirst().map { try XCTUnwrap(Double($0 == "-" ? words[1] : $0), String(line)) }
            rates[words[0], default: []].append(numbers)
        }
        XCTAssertEqual(ModelPricing.models, rates.keys.sorted())
        for (model, pages) in rates {
            let found = [ModelPricing.rate(for: model), ModelPricing.rate(for: model, isLong: true)].compactMap { $0 }
            let numbers = found.map { [$0.input, $0.cacheWrite5m, $0.cacheWrite1h, $0.cacheRead, $0.output] }
            XCTAssertEqual(numbers.count, pages.count, model)
            for (number, page) in zip(numbers.joined(), pages.joined()) { XCTAssertEqual(number, page, accuracy: 1e-9, model) }
        }
    }

    /// A model nobody here has heard of has no price at all, whatever its
    /// name is like: the pane shows its tokens and says they are unpriced.
    func testAModelIsKnownByAllOfItsName() {
        let known = [
            "claude-opus-5-20261001": 5, "claude-opus-5-6": 4, "claude-opus-4-5-20251101": 5, "claude-opus-4-1-20250805": 15,
            "claude-opus-4-20250514": 15, "Claude-Opus-5": 5, "gpt-5.6-sol": 5, "gpt-5-2025-08-07": 1.25, "o4-mini-2025-04-16": 1.10,
        ]
        for (model, input) in known { XCTAssertEqual(ModelPricing.rate(for: model)?.input, input, model) }
        for model in [
            "llama-9", "", "-20261001", "claude-opus", "claude-opus-5-9", "claude-opus-5-fast", "claude-opus-5-2026100", "claude-haiku-5", "gpt-6",
            "gpt-5.61", "gpt-5.6-nova", "gpt-5-codex", "us.anthropic.claude-opus-5-v1:0", "o4",
        ] {
            XCTAssertNil(ModelPricing.rate(for: model), model)
            XCTAssertNil(ModelPricing.cost(UsageTokens(input: 1_000_000), model: model), model)
        }
    }

    /// All of a long request costs more, its cached tokens counted; an
    /// answer makes none long.
    func testWhichRequestIsALongOne() {
        let upTo = UsageTokens(input: 1_000, output: 9_000, cacheRead: 98_000, cacheWrite1h: 1_000)
        XCTAssertFalse(ModelPricing.isLong(upTo, model: "claude-haiku-5-5"))
        XCTAssertTrue(ModelPricing.isLong(upTo + UsageTokens(input: 1), model: "claude-haiku-5-5"))
        let codex = UsageTokens(input: 72_000, output: 300_000, cacheRead: 200_000)
        XCTAssertFalse(ModelPricing.isLong(codex, model: "gpt-6.2-sol"))
        XCTAssertTrue(ModelPricing.isLong(codex + UsageTokens(cacheRead: 1), model: "gpt-6.2-sol"))
        for model in ["claude-sonnet-5-6", "gpt-5.3-codex", "llama-9"] {
            XCTAssertFalse(ModelPricing.isLong(UsageTokens(input: 1_000_000), model: model), model)
        }
    }

    func testSpendLeavesUnpricedTokensOutOfTheMoney() {
        let spend = UsageSpend.of([
            UsageCharge(model: "claude-opus-5"): UsageTokens(input: 1_000_000),
            UsageCharge(model: "llama-9"): UsageTokens(input: 2_000_000),
        ])
        XCTAssertEqual(spend.dollars ?? 0, 5, accuracy: 0.001)
        XCTAssertEqual(spend.unpriced, 2_000_000)
        XCTAssertEqual(spend.tokens.total, 3_000_000)
    }

    func testShortName() {
        XCTAssertEqual(ModelPricing.shortName("claude-opus-5"), "opus 5")
        XCTAssertEqual(ModelPricing.shortName("claude-haiku-4-5-20251001"), "haiku 4 5")
        XCTAssertEqual(ModelPricing.shortName("gpt-5.6-sol"), "gpt 5.6 sol")
        XCTAssertEqual(ModelPricing.shortName("gpt-5-2025-08-07"), "gpt 5")
    }
}

final class UsageBytesTests: XCTestCase {
    /// Both shapes occur in the files, and an ISO8601DateFormatter set up
    /// for one returns nil for the other.
    func testEveryTimestampShapeTheLogsUse() {
        let withFraction = UsageBytes.instant("2026-10-15T11:10:00.812478+00:00")
        let withZ = UsageBytes.instant("2026-10-15T11:10:00Z")
        let plain = UsageBytes.instant("2026-11-05T07:59:00+00:00")
        XCTAssertEqual(withFraction, withZ)
        XCTAssertEqual(withFraction?.timeIntervalSince1970, 1_792_062_600)
        XCTAssertEqual(plain?.timeIntervalSince1970, 1_793_865_540)
        XCTAssertNil(UsageBytes.instant("yesterday"))
        XCTAssertNil(UsageBytes.instant(""))
    }

    func testEpochAgreesWithTheCalendar() {
        var components = DateComponents()
        (components.year, components.month, components.day) = (2026, 2, 29 - 1)
        components.timeZone = TimeZone(identifier: "UTC")
        let calendar = Calendar(identifier: .gregorian)
        XCTAssertEqual(UsageBytes.epoch(year: 2026, month: 2, day: 28), calendar.date(from: components)!.timeIntervalSince1970)
    }
}

final class ClaudeUsageSourceTests: XCTestCase {
    /// The shape in ~/.claude.json, including the long tail of code-named
    /// windows — one of which is a live $250 allowance, and most of which
    /// are null.
    private let utilization: [String: Any] = [
        "five_hour": ["utilization": 90.0, "resets_at": "2026-10-15T11:10:00.812478+00:00"],
        "seven_day": ["utilization": 28.0, "resets_at": "2026-10-22T02:00:00.812532+00:00"],
        "seven_day_opus": NSNull(),
        "iguana_necktie": [
            "utilization": 12.0, "resets_at": "2026-11-05T07:59:00+00:00", "limit_dollars": 250.0, "used_dollars": 30.0,
        ],
        "extra_usage": ["is_enabled": false, "utilization": 4.0],
    ]

    func testTheWindowsItKnowsComeFirstAndTheOddOnesAreNotDropped() {
        let meters = ClaudeUsageSource.windows(in: utilization)
        XCTAssertEqual(meters.map(\.name), ["Session", "Week (all models)", "Iguana Necktie"])
        XCTAssertEqual(meters[0].usedPercent, 90)
        XCTAssertEqual(meters[0].resetsAt?.timeIntervalSince1970, 1_792_062_600)
        XCTAssertEqual(meters[2].limitDollars, 250)
        XCTAssertNil(meters.first { $0.name == "Extra usage" }, "switched off")
    }

    /// The file has grown a `limits` array; when it is there it is the
    /// truth, and the named keys beside it are the old shape. `is_active`
    /// there marks the window that is *biting*, not the ones that exist —
    /// reading it as "show this" left the session at 90% on screen and
    /// dropped the weekly one at 28%.
    func testTheLimitsArrayWinsAndEveryWindowInItIsShown() {
        var newer = utilization
        newer["limits"] = [
            ["kind": "session", "group": "session", "percent": 90.0, "resets_at": "2026-10-15T11:10:00.812478+00:00", "is_active": true],
            ["kind": "weekly_all", "group": "weekly", "percent": 28.0, "resets_at": "2026-10-22T02:00:00Z", "is_active": false],
            [
                "kind": "weekly_scoped", "group": "weekly", "percent": 0.0, "resets_at": "2026-10-22T02:00:00+00:00",
                "is_active": false, "scope": ["model": ["id": NSNull(), "display_name": "Fable"]],
            ],
        ]
        let meters = ClaudeUsageSource.windows(in: newer)
        XCTAssertEqual(meters.map(\.name), ["Session", "Week (all models)", "Week (Fable)"])
        XCTAssertEqual(meters[0].usedPercent, 90)
        XCTAssertEqual(meters[1].usedPercent, 28)
    }

    func testAReplyLineIsReadWithItsCacheSplit() throws {
        let line = #"""
            {"type":"assistant","timestamp":"2026-10-15T14:23:45.123Z","message":{"id":"msg_1","model":"claude-opus-5","usage":{"input_tokens":2,"cache_creation_input_tokens":20455,"cache_read_input_tokens":30344,"output_tokens":514,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":20455}}}}
            """#
        let found = try XCTUnwrap(Array(line.utf8).withUnsafeBytes { ClaudeUsageSource.line($0) })
        XCTAssertEqual(found.id, "msg_1")
        XCTAssertEqual(found.model, "claude-opus-5")
        XCTAssertEqual(found.tokens, UsageTokens(input: 2, output: 514, cacheRead: 30344, cacheWrite5m: 0, cacheWrite1h: 20455))
        XCTAssertEqual(found.at.timeIntervalSince1970, 1_792_074_225)
    }

    func testSyntheticRepliesAndOtherLinesAreNotSpend() {
        let synthetic = #"{"type":"assistant","timestamp":"2026-10-15T14:23:45.123Z","message":{"id":"m","model":"<synthetic>","usage":{"input_tokens":1,"output_tokens":1}}}"#
        let found = Array(synthetic.utf8).withUnsafeBytes { ClaudeUsageSource.line($0) }
        XCTAssertNil(found?.model, "nothing to charge it to")
        let user = #"{"type":"user","timestamp":"2026-10-15T14:23:45.123Z","message":{"role":"user","content":"hi"}}"#
        XCTAssertNil(Array(user.utf8).withUnsafeBytes { ClaudeUsageSource.line($0) })
    }
}

final class CodexUsageSourceTests: XCTestCase {
    private let event = #"""
        {"timestamp":"2026-08-21T17:05:35.453Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":19239,"cached_input_tokens":11008,"cache_write_input_tokens":0,"output_tokens":338,"reasoning_output_tokens":118,"total_tokens":19577},"last_token_usage":{"input_tokens":1200,"cached_input_tokens":1000,"cache_write_input_tokens":0,"output_tokens":90,"reasoning_output_tokens":40,"total_tokens":1290},"model_context_window":258400},"rate_limits":{"limit_id":"codex","primary":{"used_percent":4.0,"window_minutes":300,"resets_at":1787857752},"secondary":{"used_percent":37.0,"window_minutes":10080,"resets_at":1788277627},"credits":{"has_credits":false},"plan_type":"plus"}}}
        """#

    /// Codex counts the cached part *inside* the input, where Claude keeps
    /// them apart: added up as they stand, every turn is counted twice.
    func testATurnsOwnTokensWithTheCachedPartTakenOut() throws {
        let found = try XCTUnwrap(Array(event.utf8).withUnsafeBytes { CodexUsageSource.line($0, model: "gpt-5.6-sol") })
        XCTAssertEqual(found.tokens, UsageTokens(input: 200, output: 90, cacheRead: 1000, cacheWrite5m: 0, cacheWrite1h: 0))
        XCTAssertEqual(found.tokens.total, 1290, "what the event itself calls the total")
        XCTAssertEqual(found.model, "gpt-5.6-sol")
    }

    /// "primary" is not a window: early in a session it is the weekly one
    /// and there is no secondary at all. The minutes say which is which.
    func testTheWindowsAreReadOffTheirLength() throws {
        let found = try XCTUnwrap(Array(event.utf8).withUnsafeBytes { CodexUsageSource.limits(in: $0) })
        XCTAssertEqual(found.plan, "plus")
        XCTAssertEqual(found.meters.map(\.name).sorted(), ["5-hour", "Weekly"])
        let weekly = try XCTUnwrap(found.meters.first { $0.name == "Weekly" })
        XCTAssertEqual(weekly.usedPercent, 37)
        XCTAssertEqual(weekly.resetsAt?.timeIntervalSince1970, 1_788_277_627)
        XCTAssertEqual(CodexUsageSource.name(forWindow: 10080), "Weekly")
        XCTAssertEqual(CodexUsageSource.name(forWindow: 300), "5-hour")
        XCTAssertEqual(CodexUsageSource.name(forWindow: 1440), "Daily")
    }
}

final class UsageTailScannerTests: XCTestCase {
    private func write(_ lines: [String]) throws -> URL {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-usage-\(UUID().uuidString).jsonl")
        try lines.joined(separator: "\n").appending("\n").write(to: file, atomically: true, encoding: .utf8)
        return file
    }

    private func reply(_ id: String, at: String, input: Int, output: Int, model: String = "claude-opus-5") -> String {
        #"{"type":"assistant","timestamp":"\#(at)","message":{"id":"\#(id)","model":"\#(model)","usage":{"input_tokens":\#(input),"output_tokens":\#(output)}}}"#
    }

    func testOnlyTheWindowIsCounted() throws {
        let file = try write([
            reply("old", at: "2026-10-13T09:00:00.000Z", input: 999, output: 999),
            reply("in", at: "2026-10-15T09:00:00.000Z", input: 10, output: 2),
            reply("in", at: "2026-10-15T09:00:00.000Z", input: 10, output: 2),  // the same reply again
            reply("later", at: "2026-10-15T10:30:00.000Z", input: 1, output: 1),
        ])
        defer { try? FileManager.default.removeItem(at: file) }
        let since = try XCTUnwrap(UsageBytes.instant("2026-10-15T00:00:00Z"))
        let slices = UsageTailScanner().slices(of: file, since: since, parse: ClaudeUsageSource.line)
        XCTAssertEqual(slices.values.reduce(0) { $0 + $1.total }, 14, "the repeat counts once, the old line not at all")
        XCTAssertEqual(slices.count, 2, "an hour each")
        XCTAssertEqual(Set(slices.keys.map(\.model)), ["claude-opus-5"])
    }

    /// Whether a request was a long one is decided before it is added up:
    /// two of 60,000 tokens in one hour are none.
    func testALongRequestIsToldBeforeAnythingIsAddedUp() throws {
        let file = try write(
            [60_000, 60_000, 120_000].enumerated().map { index, input in
                reply("r\(index)", at: "2026-10-15T09:00:00.000Z", input: input, output: 0, model: "claude-haiku-5-5")
            })
        defer { try? FileManager.default.removeItem(at: file) }
        let since = try XCTUnwrap(UsageBytes.instant("2026-10-15T00:00:00Z"))
        let slices = UsageTailScanner().slices(of: file, since: since, parse: ClaudeUsageSource.line)
        let breakdown = UsageBreakdown(entries: [.init(provider: .claude, session: "s", folder: nil, slices: slices)])
        XCTAssertEqual(breakdown.spend.dollars ?? 0, 0.012 + 0.06, accuracy: 1e-9)
        XCTAssertEqual(breakdown.spend.models, ["claude-haiku-5-5"], "one model, whatever its requests' lengths")
        let rows = breakdown.byModel()
        XCTAssertEqual(rows.count, 1)
        XCTAssertEqual(rows.first?.spend, breakdown.spend)
    }

    /// Lines that carry no usage are written out of order by hours; only a
    /// reply older than the window may stop the walk back.
    func testAnUnorderedLineDoesNotStopTheWalk() throws {
        let file = try write([
            reply("in", at: "2026-10-15T09:00:00.000Z", input: 5, output: 5),
            #"{"type":"attachment","timestamp":"2026-10-10T04:00:00.000Z","content":"written late, dated early"}"#,
            reply("also-in", at: "2026-10-15T11:00:00.000Z", input: 7, output: 0),
        ])
        defer { try? FileManager.default.removeItem(at: file) }
        let since = try XCTUnwrap(UsageBytes.instant("2026-10-15T00:00:00Z"))
        let slices = UsageTailScanner().slices(of: file, since: since, parse: ClaudeUsageSource.line)
        XCTAssertEqual(slices.values.reduce(0) { $0 + $1.total }, 17)
    }

    func testAFileNobodyHasWrittenToIsNotReadTwice() throws {
        let file = try write([reply("a", at: "2026-10-15T09:00:00.000Z", input: 3, output: 4)])
        defer { try? FileManager.default.removeItem(at: file) }
        let since = try XCTUnwrap(UsageBytes.instant("2026-10-15T00:00:00Z"))
        let scanner = UsageTailScanner()
        let first = scanner.slices(of: file, since: since, parse: ClaudeUsageSource.line)
        var reads = 0
        let second = scanner.slices(
            of: file, since: since,
            parse: { line in
                reads += 1
                return ClaudeUsageSource.line(line)
            })
        XCTAssertEqual(first, second)
        XCTAssertEqual(reads, 0, "answered from what it already read")
    }

    private func append(_ text: String, to file: URL) throws {
        let handle = try FileHandle(forWritingTo: file)
        try handle.seekToEnd()
        handle.write(Data(text.utf8))
        try handle.close()
    }

    /// A transcript being written to is read only as far as it grew: the
    /// old lines aren't parsed again, a reply whose blocks straddle the
    /// two reads counts once, and a line half-written at the first read
    /// counts once it is whole.
    func testAGrowingFileIsReadOnlyWhereItGrew() throws {
        let file = try write([
            reply("a", at: "2026-10-15T09:00:00.000Z", input: 3, output: 4),
            reply("b", at: "2026-10-15T09:10:00.000Z", input: 10, output: 0),
        ])
        defer { try? FileManager.default.removeItem(at: file) }
        let since = try XCTUnwrap(UsageBytes.instant("2026-10-15T00:00:00Z"))
        let scanner = UsageTailScanner()
        // Half a line: the writer is mid-way through it.
        let next = reply("c", at: "2026-10-15T09:20:00.000Z", input: 100, output: 0)
        let half = next.index(next.startIndex, offsetBy: next.count / 2)
        try append(String(next[..<half]), to: file)
        XCTAssertEqual(scanner.slices(of: file, since: since, parse: ClaudeUsageSource.line).values.reduce(0) { $0 + $1.total }, 17)

        // The rest of it, then "b" again (another content block), then "d".
        try append(
            String(next[half...]) + "\n" + reply("b", at: "2026-10-15T09:10:00.000Z", input: 10, output: 0) + "\n"
                + reply("d", at: "2026-10-15T09:30:00.000Z", input: 1000, output: 0) + "\n", to: file)
        var parsed = 0
        let grown = scanner.slices(
            of: file, since: since,
            parse: { line in
                parsed += 1
                return ClaudeUsageSource.line(line)
            })
        XCTAssertEqual(grown.values.reduce(0) { $0 + $1.total }, 1117, "c and d added; b's second block not counted again")
        XCTAssertEqual(parsed, 3, "only the three new lines read")
    }

    /// A transcript past the old 64 MB cap is read to the start of the
    /// window — it was cut off there, and a month came up short.
    func testABigTranscriptIsReadToTheStartOfTheWindow() throws {
        let filler = #"{"type":"user","timestamp":"2026-10-15T08:00:00.000Z","content":""# + String(repeating: "x", count: 1_000_000) + #""}"#
        var lines = [reply("first", at: "2026-10-15T08:00:00.000Z", input: 5, output: 0)]
        lines += Array(repeating: filler, count: 70)
        lines.append(reply("last", at: "2026-10-15T09:00:00.000Z", input: 7, output: 0))
        let file = try write(lines)
        defer { try? FileManager.default.removeItem(at: file) }
        let since = try XCTUnwrap(UsageBytes.instant("2026-10-15T00:00:00Z"))
        let total = UsageTailScanner().slices(of: file, since: since, parse: ClaudeUsageSource.line).values.reduce(0) { $0 + $1.total }
        XCTAssertEqual(total, 12, "the reply 70 MB from the end counts too")
    }
}

/// More than one Claude config folder: each launch under CLAUDE_CONFIG_DIR
/// writes its own state file and transcripts.
final class ClaudeConfigFoldersTests: XCTestCase {
    func testTheNewestCachedAnswerWins() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-claude-\(UUID())")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        func state(_ name: String, at ms: Double, percent: Int) throws -> URL {
            let file = folder.appendingPathComponent(name)
            try #"{"cachedUsageUtilization":{"fetchedAtMs":\#(ms),"utilization":{"five_hour":{"utilization":\#(percent)}}}}"#
                .write(to: file, atomically: true, encoding: .utf8)
            return file
        }
        let old = try state("old.json", at: 1_000, percent: 0)
        let new = try state("new.json", at: 2_000, percent: 3)
        let none = folder.appendingPathComponent("missing.json")
        let best = try XCTUnwrap(ClaudeUsageSource.freshestCache(in: [old, none, new]))
        XCTAssertEqual(best.asOf, Date(timeIntervalSince1970: 2))
        XCTAssertEqual((best.cached["utilization"] as? [String: Any])?["five_hour"] as? [String: Int], ["utilization": 3])
        XCTAssertNil(ClaudeUsageSource.freshestCache(in: [none]))
    }

    /// ~/.claude keeps its state file beside it; any other folder inside.
    func testWhereEachFolderKeepsItsStateFile() {
        let home = FileManager.default.homeDirectoryForCurrentUser
        XCTAssertEqual(AppEnvironment.claudeConfigFile(of: home.appendingPathComponent(".claude")).path, home.appendingPathComponent(".claude.json").path)
        XCTAssertEqual(
            AppEnvironment.claudeConfigFile(of: home.appendingPathComponent(".claude-work")).path,
            home.appendingPathComponent(".claude-work/.claude.json").path)
    }
}

/// Canaries: the real files on this Mac, when they are there. They are what
/// catches a format that has moved — the fixtures above only prove we read
/// the format we wrote down. They are the person's own, so they are opened
/// only with OVERTERM_USAGE_TESTS=1.
final class UsageOnThisMacTests: XCTestCase {
    static func skipUnlessAsked() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["OVERTERM_USAGE_TESTS"] == "1", "OVERTERM_USAGE_TESTS=1 reads your own ~/.claude and ~/.codex")
    }

    override func setUpWithError() throws { try Self.skipUnlessAsked() }

    /// The real folders, read only: `AppEnvironment` gives an isolated
    /// process its own.
    static let home = FileManager.default.homeDirectoryForCurrentUser
    static var claudeConfigFile: URL {
        if let dir = ProcessInfo.processInfo.environment["CLAUDE_CONFIG_DIR"], !dir.isEmpty {
            return URL(fileURLWithPath: dir).appendingPathComponent(".claude.json")
        }
        return home.appendingPathComponent(".claude.json")
    }
    static var codexSessions: URL {
        if let dir = ProcessInfo.processInfo.environment["CODEX_HOME"], !dir.isEmpty {
            return URL(fileURLWithPath: dir).appendingPathComponent("sessions", isDirectory: true)
        }
        return home.appendingPathComponent(".codex/sessions", isDirectory: true)
    }

    func testClaudesOwnFileStillParses() throws {
        let file = Self.claudeConfigFile
        try XCTSkipUnless(FileManager.default.fileExists(atPath: file.path), "no ~/.claude.json")
        let data = try Data(contentsOf: file)
        let root = try XCTUnwrap((try? JSONSerialization.jsonObject(with: data)) as? [String: Any])
        // Written only once Claude Code has asked: a config folder that
        // never ran /usage has none, which says nothing about the format.
        try XCTSkipUnless(root["cachedUsageUtilization"] != nil, "no usage cached in \(file.path) yet — `claude -p /usage` once")
        let cached = try XCTUnwrap(root["cachedUsageUtilization"] as? [String: Any], "the key Claude Code caches limits in")
        let meters = ClaudeUsageSource.windows(in: cached["utilization"] as? [String: Any] ?? [:])
        XCTAssertFalse(meters.isEmpty, "a window with a percentage in it")
        XCTAssertTrue(meters.allSatisfy { (0...100).contains($0.usedPercent) }, "\(meters.map(\.usedPercent))")
    }

    func testCodexsNewestRolloutStillParses() throws {
        try XCTSkipUnless(CodexUsageSource.isPresent(in: Self.codexSessions), "no ~/.codex/sessions")
        try XCTSkipUnless(!CodexUsageSource.rollouts(limit: 1, in: Self.codexSessions).isEmpty, "no rollouts")
        // As the pane reads them: Codex writes two rollouts at once, and
        // only one of them carries the quota.
        let limits = try XCTUnwrap(CodexUsageSource.newestLimits(in: Self.codexSessions), "a token_count event in the newest rollouts")
        XCTAssertFalse(limits.meters.isEmpty)
    }
}
