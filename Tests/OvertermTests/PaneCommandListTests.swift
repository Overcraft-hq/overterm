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

/// A pane's commands as a list (TERM-N1): newest first, failures only, a
/// filter; each command's own output out of the scrollback — the same
/// command twice each its own, one that prints itself whole, one scrolled
/// out of what is kept none; the question an agent is asked.
final class PaneCommandListTests: XCTestCase {
    private let blocks = [
        CommandBlock(id: 0, command: "make build", startRow: 0, endRow: 4, exit: 0, seconds: 3),
        CommandBlock(id: 1, command: "make test", startRow: 5, endRow: 9, exit: 2, seconds: 8.1),
        CommandBlock(id: 2, command: "echo make test", startRow: 10, endRow: 11, exit: 0, seconds: 0.1),
        CommandBlock(id: 3, command: "make test", startRow: 12, endRow: 20, exit: 0, seconds: 7),
        CommandBlock(id: 4, command: "sleep 100", startRow: 21, endRow: 22),
    ]

    func testTheRows() {
        XCTAssertEqual(PaneCommandList.rows(blocks).map(\.id), [4, 3, 2, 1, 0])
        XCTAssertEqual(PaneCommandList.rows(blocks, failuresOnly: true).map(\.id), [1])
        XCTAssertEqual(PaneCommandList.rows(blocks, filter: "ECHO").map(\.id), [2])
        XCTAssertEqual(PaneCommandList.rows(blocks, failuresOnly: true, filter: "build").map(\.id), [])
    }

    func testEachCommandsOwnOutput() {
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
        let outputs = PaneCommandList.outputs(whole, blocks: blocks)
        XCTAssertEqual(outputs[0], "built")
        XCTAssertEqual(outputs[1], "FAIL: TestLedger\nexit status 2")
        XCTAssertEqual(outputs[2], "make test", "a command that prints itself keeps its output")
        XCTAssertEqual(outputs[3], "ok all", "the same command again: its own run")
        XCTAssertEqual(outputs[4], "")
        // Its prompt line scrolled out of what is kept: none.
        let trimmed = whole.components(separatedBy: "\n").dropFirst(3).joined(separator: "\n")
        let kept = PaneCommandList.outputs(trimmed, blocks: blocks)
        XCTAssertNil(kept[0])
        XCTAssertNil(kept[1])
        XCTAssertEqual(kept[3], "ok all")
    }

    func testAWrappedCommandAndZshsSecondTitle() {
        let loop = [
            CommandBlock(id: 0, command: "for i in 1 2; do; echo filler $i; done", startRow: 0, endRow: 3),
            CommandBlock(id: 1, command: "for i in 1 2; do echo filler $i; done", startRow: 0, endRow: 3, exit: 0, seconds: 0.1),
            CommandBlock(id: 2, command: "sh -c 'for i in $(seq 1 3); do echo broke $i; done; exit 3'", startRow: 4, endRow: 9, exit: 3, seconds: 0.2),
        ]
        XCTAssertEqual(PaneCommandList.rows(loop).map(\.id), [2, 1], "zsh's second title folded into the one typed")
        // The long command wrapped over two rows.
        let whole = [
            "~/acme $ for i in 1 2; do echo filler $i; done", "filler 1", "filler 2", "~/acme $ sh -c 'for i in $(seq 1 3); do echo",
            "broke $i; done; exit 3'", "broke 1", "broke 2", "broke 3", "~/acme $",
        ].joined(separator: "\n")
        let outputs = PaneCommandList.outputs(whole, blocks: loop)
        XCTAssertEqual(outputs[1], "filler 1\nfiller 2", "the wrapped command after it is its end")
        XCTAssertEqual(outputs[0], outputs[1], "the folded title shares it")
        XCTAssertEqual(outputs[2], "broke 1\nbroke 2\nbroke 3")
        // Typed again at the prompt (Rerun), not run: not its line.
        let typed = whole + "\n~/acme $ sh -c 'for i in $(seq 1 3); do echo broke $i; done; exit 3'"
        let again = PaneCommandList.outputs(typed, blocks: loop)
        XCTAssertEqual(again[1], "filler 1\nfiller 2")
        XCTAssertTrue(again[2]?.hasPrefix("broke 1\nbroke 2\nbroke 3") == true, again[2] ?? "none")
    }

    func testALocatedCommandIsLookedForWhereItsRowsSay() {
        let ran = [
            CommandBlock(id: 0, command: "make test", startRow: 1, endRow: 12, exit: 2, seconds: 1)
        ]
        // Run at row 0, ten lines of output, then typed again, ⌃C'd, and a prompt after it.
        let failures = (1...10).map { "FAIL \($0)" }
        let whole = (["~/acme $ make test"] + failures + ["~/acme $ make test", "~/acme $"]).joined(separator: "\n")
        XCTAssertEqual(
            PaneCommandList.outputs(whole, blocks: ran)[0], (failures + ["~/acme $ make test"]).joined(separator: "\n"),
            "up to the prompt after it, the line typed again in it")
        let unlocated = [CommandBlock(id: 0, command: "make test", startRow: 1, endRow: 1, exit: 2, seconds: 1)]
        XCTAssertEqual(PaneCommandList.outputs(whole, blocks: unlocated)[0], "", "unlocated: the last line that ends with it, the prompt after it left out")
    }

    func testWhatTheHeaderSays() {
        XCTAssertEqual(PaneCommandList.copied("a\nb\nc", of: blocks[1]), "Copied 3 lines of make test")
        XCTAssertEqual(PaneCommandList.copied("a", of: blocks[1]), "Copied 1 line of make test")
        XCTAssertEqual(PaneCommandList.short(String(repeating: "x", count: 60)), String(repeating: "x", count: 39) + "…")
        XCTAssertEqual(PaneCommandList.short("first\nsecond"), "first")
    }

    @MainActor func testTheNoticeGoesAfterAWhile() async throws {
        let blocks = PaneBlocks()
        blocks.say("No command recorded here", done: false)
        XCTAssertEqual(blocks.notice, PaneBlocks.Notice(text: "No command recorded here", done: false))
        blocks.say("Copied 1 line of ls", done: true)
        XCTAssertEqual(blocks.notice?.done, true, "a newer word replaces it")
        try await Task.sleep(for: PaneBlocks.noticeLasts + .milliseconds(300))
        XCTAssertNil(blocks.notice)
    }

    func testTheQuestion() {
        XCTAssertEqual(PaneCommandList.question(blocks[1]), "Why did `make test` fail (exit 2)?")
        XCTAssertEqual(PaneCommandList.question(blocks[0]), "About `make build` and its output:")
    }

    /// FLOW-U4: what Ask Why hands over is the output's end, bounded, and
    /// says what it left out.
    func testTheOutputAnAgentGetsIsBounded() {
        XCTAssertEqual(PaneCommandList.bounded("a\nb"), "a\nb")
        let many = (1...300).map { "line \($0)" }.joined(separator: "\n")
        let kept = PaneCommandList.bounded(many, lines: 200)
        XCTAssertTrue(kept.hasPrefix("(100 earlier lines left out)\nline 101\n"))
        XCTAssertTrue(kept.hasSuffix("line 300"))
        let wide = PaneCommandList.bounded("x\n" + String(repeating: "y", count: 50), lines: 10, characters: 20)
        XCTAssertEqual(wide, "(1 earlier line left out)\n" + String(repeating: "y", count: 20))
        let long = PaneCommandList.bounded(String(repeating: "z", count: 30), characters: 10)
        XCTAssertEqual(long, "(its start left out)\n" + String(repeating: "z", count: 10))
    }

    /// A Terraform-sensitive pane's Ask Why hands the exit code, no output.
    func testASensitivePanesOutputIsWithheld() {
        let failed = CommandBlock(id: 1, command: "terraform apply", startRow: 0, endRow: 4, exit: 1, seconds: 2)
        XCTAssertEqual(PaneCommandList.withheld(failed), "It exited 1. Its output isn't sent: this pane showed Terraform's sensitive values.")
        let unknown = CommandBlock(id: 2, command: "terraform output", startRow: 5, endRow: 6, exit: nil, seconds: 1)
        XCTAssertTrue(PaneCommandList.withheld(unknown).hasPrefix("Its exit code wasn't reported."))
    }
}
