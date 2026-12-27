import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermUsage

/// Codex's rollouts, read as whole files in a scratch sessions folder,
/// never ~/.codex: what is said twice counts once, a fork isn't charged
/// with what its parent used, and the limits shown are everybody's newest.
/// `core/crates/usage` says the same of these files.
final class CodexRolloutUsageTests: XCTestCase {
    private var root: URL!
    private let first = "0199a1b2-0000-7000-8000-00000000000a"
    private let second = "0199a1b2-0000-7000-8000-00000000000b"
    private let morning = "2026-10-15T00:00:00Z"

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("codex-rollouts-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    // MARK: The lines, as Codex writes them

    private func meta(_ at: String, id: String, forkedFrom parent: String? = nil) -> String {
        let fork = parent.map { #","forked_from_id":"\#($0)""# } ?? ""
        return #"{"timestamp":"\#(at)","type":"session_meta","payload":{"id":"\#(id)","cwd":"/src/app"\#(fork)}}"#
    }

    private func context(_ at: String, model: String = "gpt-5.5") -> String {
        #"{"timestamp":"\#(at)","type":"turn_context","payload":{"cwd":"/src/app","model":"\#(model)"}}"#
    }

    /// Input, cached, written into a cache, output.
    private typealias Count = (Int, Int, Int, Int)

    private func usage(_ count: Count) -> String {
        #"{"input_tokens":\#(count.0),"cached_input_tokens":\#(count.1),"cache_write_input_tokens":\#(count.2),"output_tokens":\#(count.3),"reasoning_output_tokens":0,"total_tokens":\#(count.0 + count.3)}"#
    }

    private func count(_ at: String, total: Count, last: Count, limits: String = "null") -> String {
        #"{"timestamp":"\#(at)","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":\#(usage(total)),"last_token_usage":\#(usage(last))},"rate_limits":\#(limits)}}"#
    }

    private func limits(_ percent: Int, id: String = "codex", name: String = "null") -> String {
        #"{"limit_id":"\#(id)","limit_name":\#(name),"primary":{"used_percent":\#(percent),"window_minutes":300,"resets_at":1792065600},"secondary":null,"plan_type":"plus"}"#
    }

    private func limitsLine(id: String) -> String {
        count("2026-10-15T09:00:05.000Z", total: (10, 0, 0, 1), last: (10, 0, 0, 1), limits: limits(10, id: id))
    }

    @discardableResult
    private func rollout(_ id: String, written: String = "2026-10-15T10:30:00Z", _ lines: [String]) throws -> URL {
        let file = root.appendingPathComponent("rollout-2026-10-15T09-00-00-\(id).jsonl")
        try lines.joined(separator: "\n").appending("\n").write(to: file, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: try XCTUnwrap(UsageBytes.instant(written))], ofItemAtPath: file.path)
        return file
    }

    private func breakdown(since: String? = nil, scanner: UsageTailScanner = UsageTailScanner()) throws -> UsageBreakdown {
        CodexUsageSource.breakdown(since: try XCTUnwrap(UsageBytes.instant(since ?? morning)), scanner: scanner, in: root)
    }

    private func spend(since: String? = nil, scanner: UsageTailScanner = UsageTailScanner()) throws -> UsageSpend {
        try breakdown(since: since, scanner: scanner).spend
    }

    // MARK: What is said again

    private func saidAgain(at: String) -> [String] {
        [
            meta("2026-10-15T09:00:00.000Z", id: first), context("2026-10-15T09:00:00.000Z"),
            count("2026-10-15T09:00:05.000Z", total: (1000, 0, 0, 100), last: (1000, 0, 0, 100), limits: limits(10)),
            count(at, total: (1000, 0, 0, 100), last: (1000, 0, 0, 100), limits: limits(11)),
        ]
    }

    func testACountSaidAgainWithNewLimitsCountsOnce() throws {
        try rollout(first, saidAgain(at: "2026-10-15T09:00:06.000Z"))
        let spend = try spend()
        XCTAssertEqual(spend.tokens, UsageTokens(input: 1000, output: 100))
        XCTAssertEqual(spend.dollars ?? 0, 0.008, accuracy: 1e-9)
        XCTAssertEqual(CodexUsageSource.newestLimits(in: root)?.meters.map(\.usedPercent), [11], "its limits are the newer ones")
    }

    /// Two turns that took the same are two: the running total tells.
    func testTwoTurnsAlikeAreTwo() throws {
        try rollout(
            first,
            [
                meta("2026-10-15T09:00:00.000Z", id: first), context("2026-10-15T09:00:00.000Z"),
                count("2026-10-15T09:00:05.000Z", total: (1000, 0, 0, 100), last: (1000, 0, 0, 100)),
                count("2026-10-15T09:00:15.000Z", total: (2000, 0, 0, 200), last: (1000, 0, 0, 100)),
            ])
        XCTAssertEqual(try spend().tokens, UsageTokens(input: 2000, output: 200))
    }

    /// Opened again the next day it says its last count again: that was
    /// used the day before, also when the file was read in between.
    func testACountSaidAgainTheNextDayIsTheDayBefores() throws {
        let scanner = UsageTailScanner()
        let nextDay = "2026-10-16T00:00:00Z"
        let lines = saidAgain(at: "2026-10-16T08:00:00.000Z")
        try rollout(first, written: "2026-10-16T08:00:00Z", lines)
        XCTAssertEqual(try spend(since: nextDay).tokens.total, 0)
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = try XCTUnwrap(TimeZone(identifier: "UTC"))
        let days = try breakdown().byDay(
            from: try XCTUnwrap(UsageBytes.instant(morning)), to: try XCTUnwrap(UsageBytes.instant("2026-10-16T12:00:00Z")), calendar: utc)
        XCTAssertEqual(days.map(\.spend.tokens.total), [1100, 0], "and once in the two days")

        try rollout(first, written: "2026-10-16T07:00:00Z", Array(lines.dropLast()))
        XCTAssertEqual(try spend(since: nextDay, scanner: scanner).tokens.total, 0)
        try rollout(first, written: "2026-10-16T08:00:00Z", lines)
        XCTAssertEqual(try spend(since: nextDay, scanner: scanner).tokens.total, 0, "only what it grew by is read now")
    }

    // MARK: Forks

    /// Its parent used the 3,300 a week before; Codex dates what it copies
    /// to the fork.
    private var forked: [String] {
        [
            meta("2026-10-15T10:00:00.000Z", id: second, forkedFrom: first), meta("2026-10-15T10:00:00.000Z", id: first),
            context("2026-10-15T10:00:00.000Z"),
            count("2026-10-15T10:00:00.000Z", total: (1000, 0, 0, 100), last: (1000, 0, 0, 100), limits: limits(90)),
            count("2026-10-15T10:00:00.000Z", total: (3000, 0, 0, 300), last: (2000, 0, 0, 200), limits: limits(90)),
        ]
    }

    func testAForkIsNotChargedWithWhatItsParentUsed() throws {
        let answer = count("2026-10-15T10:01:00.000Z", total: (3050, 0, 0, 305), last: (50, 0, 0, 5), limits: limits(12))
        let file = try rollout(second, forked + [answer])
        XCTAssertEqual(try spend().tokens, UsageTokens(input: 50, output: 5))
        XCTAssertEqual(CodexUsageSource.newestLimits(in: root)?.meters.map(\.usedPercent), [12])
        XCTAssertEqual(CodexSessionUsage.read(file)?.tokens, UsageTokens(input: 50, output: 5), "Tab Info says the same")
    }

    /// Forked and nothing asked yet: nothing used, and the parent's old
    /// limits aren't today's.
    func testAForkThatAskedNothingUsedNothing() throws {
        let file = try rollout(second, forked)
        XCTAssertEqual(try spend().tokens.total, 0)
        XCTAssertNil(CodexUsageSource.newestLimits(in: root))
        XCTAssertNil(CodexSessionUsage.read(file))
        // The limits changed, and the parent's last count is said again.
        let again = count("2026-10-15T10:00:30.000Z", total: (3000, 0, 0, 300), last: (2000, 0, 0, 200), limits: limits(13))
        try rollout(second, forked + [again])
        XCTAssertEqual(try spend().tokens.total, 0)
        XCTAssertEqual(CodexUsageSource.newestLimits(in: root)?.meters.map(\.usedPercent), [13])
        XCTAssertEqual(CodexSessionUsage.read(file)?.tokens, UsageTokens())
    }

    // MARK: The cache

    /// What was written into the cache is part of the input, as what was
    /// read from it is: 110 tokens, which is the line's own total.
    func testWhatWasWrittenIntoTheCacheCountsOnce() throws {
        let file = try rollout(
            first,
            [
                meta("2026-10-15T09:00:00.000Z", id: first), context("2026-10-15T09:00:00.000Z"),
                count("2026-10-15T09:00:05.000Z", total: (100, 40, 60, 10), last: (100, 40, 60, 10)),
            ])
        let tokens = UsageTokens(input: 0, output: 10, cacheRead: 40, cacheWrite5m: 60)
        let spend = try spend()
        XCTAssertEqual(spend.tokens, tokens)
        XCTAssertEqual(spend.tokens.total, 110)
        // GPT-5.5 asks for a write what it asks for an input: 60 × $5,
        // 40 × $0.50 and 10 × $30, for a million.
        XCTAssertEqual(spend.dollars ?? 0, 0.000_62, accuracy: 1e-12)
        XCTAssertEqual(CodexSessionUsage.read(file)?.tokens, tokens)
    }

    // MARK: The limits

    /// Two sessions at once: the one that wrote last only talked.
    func testTheNewestLimitsAreNotTheNewestFiles() throws {
        func lines(_ id: String, _ at: String, _ percent: Int) -> [String] {
            [
                meta("2026-10-15T09:00:00.000Z", id: id), context("2026-10-15T09:00:00.000Z"),
                count(at, total: (10, 0, 0, 1), last: (10, 0, 0, 1), limits: limits(percent)),
            ]
        }
        try rollout(first, written: "2026-10-15T09:10:00Z", lines(first, "2026-10-15T09:10:00.000Z", 50))
        let said = #"{"timestamp":"2026-10-15T09:20:00.000Z","type":"event_msg","payload":{"type":"agent_message","message":"done"}}"#
        try rollout(second, written: "2026-10-15T09:20:00Z", lines(second, "2026-10-15T09:05:00.000Z", 20) + [said])
        let found = try XCTUnwrap(CodexUsageSource.newestLimits(in: root))
        XCTAssertEqual(found.meters.map(\.usedPercent), [50])
        XCTAssertEqual(found.at, UsageBytes.instant("2026-10-15T09:10:00Z"))
    }

    /// A limit that one model has comes in a line of its own.
    func testOneModelsLimitIsNotEverybodys() throws {
        try rollout(
            first,
            [
                meta("2026-10-15T09:00:00.000Z", id: first), context("2026-10-15T09:00:00.000Z"),
                count("2026-10-15T09:00:05.000Z", total: (10, 0, 0, 1), last: (10, 0, 0, 1), limits: limits(10)),
                count(
                    "2026-10-15T09:00:06.000Z", total: (10, 0, 0, 1), last: (10, 0, 0, 1),
                    limits: limits(80, id: "codex_other", name: #""Another model""#)),
            ])
        XCTAssertEqual(CodexUsageSource.newestLimits(in: root)?.meters.map(\.usedPercent), [10])
        XCTAssertEqual(try spend().tokens.total, 11)
        XCTAssertNotNil(Array(limitsLine(id: "").utf8).withUnsafeBytes { CodexUsageSource.limits(in: $0) }, "without a name it is everybody's")
    }
}
