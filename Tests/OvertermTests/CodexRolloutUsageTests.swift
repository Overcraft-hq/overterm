import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermUsage

/// Codex's rollouts, read as whole files in a scratch sessions folder,
/// never ~/.codex: what is in two of a line's numbers counts once.
/// `core/crates/usage` says the same of these files.
final class CodexRolloutUsageTests: XCTestCase {
    private var root: URL!
    private let first = "0199a1b2-0000-7000-8000-00000000000a"
    private let morning = "2026-10-15T00:00:00Z"

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("codex-rollouts-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    // MARK: The lines, as Codex writes them

    private func meta(_ at: String, id: String) -> String {
        #"{"timestamp":"\#(at)","type":"session_meta","payload":{"id":"\#(id)","cwd":"/src/app"}}"#
    }

    private func context(_ at: String, model: String = "gpt-5.5") -> String {
        #"{"timestamp":"\#(at)","type":"turn_context","payload":{"cwd":"/src/app","model":"\#(model)"}}"#
    }

    /// Input, cached, written into a cache, output.
    private typealias Count = (Int, Int, Int, Int)

    private func usage(_ count: Count) -> String {
        #"{"input_tokens":\#(count.0),"cached_input_tokens":\#(count.1),"cache_write_input_tokens":\#(count.2),"output_tokens":\#(count.3),"reasoning_output_tokens":0,"total_tokens":\#(count.0 + count.3)}"#
    }

    private func count(_ at: String, total: Count, last: Count) -> String {
        #"{"timestamp":"\#(at)","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":\#(usage(total)),"last_token_usage":\#(usage(last))},"rate_limits":null}}"#
    }

    @discardableResult
    private func rollout(_ id: String, written: String = "2026-10-15T10:30:00Z", _ lines: [String]) throws -> URL {
        let file = root.appendingPathComponent("rollout-2026-10-15T09-00-00-\(id).jsonl")
        try lines.joined(separator: "\n").appending("\n").write(to: file, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: try XCTUnwrap(UsageBytes.instant(written))], ofItemAtPath: file.path)
        return file
    }

    private func spend() throws -> UsageSpend {
        CodexUsageSource.breakdown(since: try XCTUnwrap(UsageBytes.instant(morning)), scanner: UsageTailScanner(), in: root).spend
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
}
