import XCTest

@testable import Overterm

/// A checkpoint's words, what the store says of them and which are let go
/// of, `Tests/Answers/checkpoints`: as `overterm-checkpoints` has them.
final class CheckpointAnswerTests: XCTestCase {
    private func maybe(_ value: Any?) -> Any { value ?? NSNull() }

    private func json(_ checkpoint: Checkpoint) -> [String: Any] {
        [
            "id": checkpoint.id, "tree": checkpoint.tree, "number": checkpoint.sequence, "at": Int(checkpoint.date.timeIntervalSince1970),
            "reason": checkpoint.reason.rawValue, "turn": checkpoint.turn, "agent": maybe(checkpoint.agent), "title": checkpoint.title,
        ]
    }

    func testWhatTheStoreSays() {
        let whole = "Overterm checkpoint\n\nReason: turn\nTurn: 4\nAgent: Claude Code\n"
        func ref(_ number: String, _ message: String, id: String = "c1", at: String = "1798000000") -> String {
            "refs/checkpoints/\(number)\u{1f}\(id)\u{1f}t1\u{1f}\(at)\u{1f}\(message)\n\u{1e}\n"
        }
        let printed = [
            "", ref("00000001", whole), ref("00000002", whole) + ref("00000010", whole, id: "c2") + ref("00000003", whole, id: "c3"),
            ref("00000001", "Overterm checkpoint\n\nReason: prompt\nTurn: 0\n"), ref("00000001", "Overterm checkpoint\n\nReason: restore\n"),
            ref("00000001", "Overterm checkpoint\n\nReason: other\nTurn: 1\n"), ref("00000001", "somebody else's\n\nReason: turn\n"),
            ref("00000001", "Overterm checkpoint\n\nTurn: 1\n"), ref("one", whole), ref("00000001", whole, id: ""), ref("00000001", whole, at: "then"),
            ref("00000001", "Overterm checkpoint\n\nReason: turn\nTurn: many\nAgent: \n"),
            ref("00000001", "Overterm checkpoint\n\nReason: turn\nReason: prompt\nAgent: a: b\n"), "refs/checkpoints/00000001\u{1f}c1\u{1e}",
        ]
        SharedAnswers.check("checkpoints", "read", printed.map { .init(["printed": $0], Checkpoint.parse(refs: $0).map(json)) })
        SharedAnswers.check(
            "checkpoints", "message",
            [("turn", 4, "Claude Code"), ("prompt", 0, nil), ("restore", 12, "two\nlines")].map { (reason: String, turn: Int, agent: String?) in
                .init(
                    ["reason": reason, "turn": turn, "agent": maybe(agent)],
                    Checkpoint.message(reason: .init(rawValue: reason)!, turn: turn, agent: agent))
            })
        SharedAnswers.check("checkpoints", "place", [0, 1, 99_999_999, 123_456_789].map { .init(["number": $0], Checkpoint.ref($0)) })
    }

    func testWhichIsShownAndHow() {
        func one(_ number: Int, tree: String, at: Int = 0, reason: Checkpoint.Reason = .turnEnded, agent: String? = "Codex") -> Checkpoint {
            Checkpoint(
                id: "c\(number)", tree: tree, sequence: number, date: Date(timeIntervalSince1970: TimeInterval(1_798_000_000 + at)), reason: reason,
                turn: number, agent: agent)
        }
        var picks: [SharedAnswers.Case] = []
        for trees in [[], ["a"], ["a", "b"], ["b", "a"], ["a", "a", "b"], ["b", "b"]] as [[String]] {
            for now in ["a", nil] as [String?] {
                let all = trees.enumerated().map { one(trees.count - $0, tree: $1) }
                picks.append(.init(["trees": trees, "now": maybe(now)], maybe(Checkpoint.defaultPick(all, now: now)?.id)))
            }
        }
        SharedAnswers.check("checkpoints", "first-choice", picks)

        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Istanbul")!
        var labels: [SharedAnswers.Case] = []
        for (after, reason, agent) in [
            (0, .turnEnded, "Codex"), (3600 * 13, .turnEnded, nil), (3600 * 24 * 5, .beforePrompt, "pi"), (-3600 * 24 * 60, .beforeRestore, nil),
        ] as [(Int, Checkpoint.Reason, String?)] {
            let found = one(4, tree: "a", reason: reason, agent: agent)
            labels.append(
                .init(
                    ["after": after, "reason": reason.rawValue, "agent": maybe(agent)],
                    found.label(now: Date(timeIntervalSince1970: TimeInterval(1_798_000_000 + after)), calendar: calendar)))
        }
        SharedAnswers.check("checkpoints", "label", labels)

        var gone: [SharedAnswers.Case] = []
        for ages in [[], [0], [9000], [0, 50, 100, 150], [90, 95, 200], [150, 10, 160], [100, 101]] as [[Int]] {
            for keep in [1, 2, 50] {
                let all = ages.enumerated().map { one(ages.count - $0, tree: "a", at: -$1) }
                let found = Checkpoint.expired(all, keep: keep, maxAge: 100, now: Date(timeIntervalSince1970: 1_798_000_000))
                gone.append(.init(["ages": ages, "keep": keep, "age": 100], found.map(\.sequence)))
            }
        }
        SharedAnswers.check("checkpoints", "expired", gone)
    }

    func testWhatIsTooMuch() {
        var cases: [SharedAnswers.Case] = []
        for (count, bytes) in [(0, 0), (100, 1000), (101, 0), (1, 1001), (101, 1001)] as [(Int, Int64)] {
            cases.append(.init(["files": count, "bytes": bytes], maybe(CheckpointCap.refusal(count: count, bytes: bytes, maxFiles: 100, maxBytes: 1000))))
        }
        SharedAnswers.check("checkpoints", "refusal", cases)
        let mb: Int64 = 1 << 20
        SharedAnswers.check(
            "checkpoints", "size",
            [0, 1, mb / 2 - 1, mb / 2, mb, 300 * mb, 1023 * mb, 1024 * mb - 1, 1024 * mb, 1025 * mb, 1434 * mb, 2048 * mb, 2047 * mb, 40_000 * mb].map {
                .init(["bytes": $0], CheckpointCap.size($0))
            })
    }
}
