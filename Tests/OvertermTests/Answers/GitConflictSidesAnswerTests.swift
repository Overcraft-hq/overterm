import XCTest

@testable import OvertermCore

/// The three-pane resolver's sides, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a file with every conflict taken from one side,
/// where each conflict's lines stand in it (UTF-16, as the panes count),
/// and each pane's title. Every text here is made up.
final class GitConflictSidesAnswerTests: XCTestCase {
    func testSides() {
        let texts = [
            "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feat\nb\n",
            "<<<<<<< HEAD\none\ntwo\n||||||| base\nold\n=======\n>>>>>>> cart\nmiddle ünïcode ✓\n<<<<<<< HEAD\n=======\nnew 😀\n>>>>>>> cart\nend",
            "no conflicts here\n",
            "",
            "x\r\n<<<<<<< HEAD\r\nwin\r\n=======\r\nlinux\r\n>>>>>>> b\r\ntail\r\n",
            "<<<<<<< HEAD\nlast\n=======\nother\n>>>>>>> b",
        ]
        SharedAnswers.check(
            "git", "conflict-sides",
            texts.map { text in
                let string = text as NSString
                let hunks = ConflictHunks.parse(string)
                let side = { (side: ConflictSides.Side) -> [String: Any] in
                    let made = ConflictSides.text(side, of: string, hunks: hunks)
                    return ["text": made.text, "ranges": made.ranges.map { [$0.location, $0.length] }]
                }
                return SharedAnswers.Case(
                    ["text": text], ["ours": side(.ours), "theirs": side(.theirs), "labels": hunks.map { [$0.oursLabel, $0.theirsLabel] }])
            })
        SharedAnswers.check(
            "git", "conflict-side-title",
            [("HEAD", "ours"), ("feature/cart", "theirs"), ("", "ours"), (nil, "theirs")].map { (label: String?, side: String) in
                SharedAnswers.Case(
                    ["label": label ?? NSNull(), "side": side] as [String: Any], ConflictSides.title(side == "ours" ? .ours : .theirs, label: label))
            })
    }
}
