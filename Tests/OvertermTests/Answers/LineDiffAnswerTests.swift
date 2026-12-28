import XCTest

@testable import OvertermCore

/// `LineDiff.unified` for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// what comparing two responses of a request shows (`APIHistory.difference`,
/// ported with it into `overterm-api-script`). Every text is made up.
final class LineDiffAnswerTests: XCTestCase {
    /// Lines from a small alphabet, so that many are alike and the diff has
    /// choices to make; the same every run.
    private static func made(_ seed: UInt64, lines: Int) -> String {
        var state = seed
        var out: [String] = []
        for _ in 0..<lines {
            state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            out.append(["a", "b", "c", "d", "", "{", "}"][Int((state >> 33) % 7)])
        }
        return out.joined(separator: "\n") + "\n"
    }

    func testUnified() {
        let lines = (1...30).map { "line \($0)" }
        func edited(_ changes: [Int: String]) -> String {
            lines.enumerated().map { changes[$0.offset] ?? $0.element }.joined(separator: "\n") + "\n"
        }
        let base = edited([:])
        var pairs: [(String, String, Int)] = [
            ("", "", 3), ("a\n", "a\n", 3), ("", "a\n", 3), ("a\n", "", 3), ("a", "a\n", 3), ("a\n", "a", 3), ("a", "b", 3), ("a\nb", "a\nc", 3),
            ("a\r\nb\r\n", "a\nb\n", 3), ("a\r\nb\r\n", "a\r\nc\r\n", 3), ("\n\n", "\n", 3), ("x\n\n\ny\n", "x\ny\n", 3),
            (base, edited([0: "first"]), 3), (base, edited([29: "last"]), 3), (base, edited([10: "ten"]), 3),
            (base, edited([5: "five", 11: "eleven"]), 3), (base, edited([5: "five", 12: "twelve"]), 3), (base, edited([5: "five", 11: "eleven"]), 2),
            (base, edited([5: "five", 6: "six"]), 0), (base, edited([5: "five", 7: "seven"]), 1),
            (base, lines.filter { $0 != "line 15" }.joined(separator: "\n") + "\n", 3), (base, base.replacingOccurrences(of: "line 20\n", with: "line 20\nnew\n"), 3),
            ("é\n👍🏽\n", "é\n👍\n", 3), (#"{"b": 1, "a": [1, 2]}"#, #"{"b": 2, "a": [1, 2]}"#, 3),
            ("200 OK\nContent-Type: application/json\n\n{\n  \"a\": 1\n}", "404 Not Found\n\nnot found", 3),
        ]
        for seed in UInt64(1)...40 {
            pairs.append((Self.made(seed, lines: Int(seed % 9) * 4 + 3), Self.made(seed &* 7919, lines: Int(seed % 5) * 6 + 2), 3))
        }
        // Past the edit distance a stretch is one change whole.
        pairs.append(((0..<2600).map { "a\($0)\n" }.joined(), (0..<2600).map { "b\($0)\n" }.joined(), 3))
        SharedAnswers.check(
            "api", "line-diff",
            pairs.map { before, after, context in
                let diff = LineDiff.unified(before: before, after: after, from: "old", to: "new", context: context)
                return SharedAnswers.Case(
                    ["before": before, "after": after, "context": context], ["text": diff.text, "added": diff.added, "removed": diff.removed] as [String: Any])
            })
    }
}
