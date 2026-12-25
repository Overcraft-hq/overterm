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

/// The command ledger. libghostty gives no command boundaries, so these
/// are inferred from the title, the finish event and the scrollbar — which
/// makes every case here row arithmetic, and row arithmetic is what goes
/// wrong silently.
final class CommandLedgerTests: XCTestCase {
    /// A pane that has printed `rows` lines, scrolled to the bottom.
    private func at(_ ledger: inout CommandLedger, rows total: UInt64, screen: UInt64 = 40) {
        ledger.scrolled(total: total, offset: total > screen ? total - screen : 0, rows: min(screen, total))
    }

    func testACommandSpansTheRowsItPrinted() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "pnpm build")
        at(&ledger, rows: 142)
        ledger.finished(exitCode: 0, seconds: 8.1)
        XCTAssertEqual(ledger.blocks.count, 1)
        XCTAssertEqual(ledger.blocks[0].startRow, 100)
        XCTAssertEqual(ledger.blocks[0].endRow, 141)
        XCTAssertEqual(ledger.blocks[0].rows, 42)
        XCTAssertTrue(ledger.blocks[0].isLocated)
        XCTAssertFalse(ledger.blocks[0].failed)
        XCTAssertEqual(ledger.blocks[0].detail, "8.1 s")
    }

    /// While it runs it owns everything down to the newest row, so its
    /// frame grows with its output instead of staying one line tall.
    func testARunningCommandGrowsWithItsOutput() {
        var ledger = CommandLedger()
        at(&ledger, rows: 10)
        ledger.began(command: "pnpm test --watch")
        at(&ledger, rows: 60)
        XCTAssertEqual(ledger.running?.endRow, 59)
        at(&ledger, rows: 90)
        XCTAssertEqual(ledger.running?.endRow, 89)
        XCTAssertEqual(ledger.running?.detail, "running")
    }

    func testAFailureKeepsItsExitCode() {
        var ledger = CommandLedger()
        at(&ledger, rows: 10)
        ledger.began(command: "pnpm --filter api build")
        at(&ledger, rows: 30)
        ledger.finished(exitCode: 2, seconds: 8.1)
        XCTAssertTrue(ledger.blocks[0].failed)
        XCTAssertEqual(ledger.blocks[0].detail, "exit 2 · 8.1 s")
        XCTAssertEqual(ledger.failures.count, 1)
    }

    /// The shell re-announcing the same command is not a second run; the
    /// next command is one once the prompt came back between them, as it
    /// does in a real shell.
    func testTheSameTitleTwiceIsOneCommand() {
        var ledger = CommandLedger()
        at(&ledger, rows: 10)
        ledger.began(command: "vim")
        ledger.began(command: "vim")
        XCTAssertEqual(ledger.blocks.count, 1)
        ledger.prompted()
        ledger.began(command: "git status")
        XCTAssertEqual(ledger.blocks.count, 2)
        XCTAssertFalse(ledger.blocks[0].isRunning)
        XCTAssertTrue(ledger.blocks[1].isRunning)
    }

    /// A zsh whose own config titles at preexec too (oh-my-zsh's, cut at
    /// the first `>`) sends that before Ghostty's whole line: one command,
    /// named by the whole line — the history kept `echo hi >`.
    func testAShellsShortTitleThenTheWholeLineIsOneCommandNamedInFull() {
        var ledger = CommandLedger()
        at(&ledger, rows: 10)
        ledger.began(command: "echo hi > ")
        ledger.began(command: "echo hi > /tmp/out.txt")
        XCTAssertEqual(ledger.blocks.map(\.command), ["echo hi > /tmp/out.txt"])
        ledger.finished(exitCode: 0, seconds: 0.1)
        XCTAssertEqual(ledger.lastFinished?.command, "echo hi > /tmp/out.txt")
        // Cut at 100 characters with "...".
        let long = "echo " + String(repeating: "a", count: 120)
        ledger.began(command: String(long.prefix(97)) + "...")
        ledger.began(command: long)
        XCTAssertEqual(ledger.blocks.last?.command, long)
        // A program's own title that isn't the line said in full changes nothing.
        ledger.began(command: "✳ Working…")
        ledger.began(command: "ech")
        XCTAssertEqual(ledger.blocks.last?.command, long)
        XCTAssertEqual(ledger.blocks.count, 2)
    }

    /// An agent retitles itself while it runs ("✳ Working…", "✳ Port"):
    /// those are its own titles, not commands. Taken for commands, each
    /// opened a block mid-output, and its exit marked one over its own
    /// text failed — red frames over the conversation.
    func testAnAgentRetitlingWhileItRunsIsStillOneCommand() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "claude")
        at(&ledger, rows: 300)
        ledger.began(command: "✳ Working…")
        at(&ledger, rows: 500)
        ledger.began(command: "✳ Port")
        at(&ledger, rows: 700)
        XCTAssertEqual(ledger.blocks.map(\.command), ["claude"])
        XCTAssertEqual(ledger.running?.startRow, 100)
        XCTAssertEqual(ledger.running?.endRow, 699)
        ledger.finished(exitCode: 130, seconds: 60)
        XCTAssertEqual(ledger.blocks.count, 1)
        XCTAssertEqual(ledger.blocks[0].exit, 130)
        XCTAssertNil(ledger.running)
    }

    /// Its exit is its own: the command before it keeps how it went, and
    /// the next one after the prompt starts clean.
    func testAnAgentsExitAppliesToItsBlockOnly() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "make")
        at(&ledger, rows: 150)
        ledger.finished(exitCode: 0, seconds: 1)
        ledger.prompted()
        ledger.began(command: "claude")
        at(&ledger, rows: 400)
        ledger.began(command: "✳ Working…")
        ledger.finished(exitCode: 1, seconds: 30)
        ledger.prompted()
        ledger.began(command: "ls")
        at(&ledger, rows: 450)
        ledger.finished(exitCode: 0, seconds: 0.1)
        XCTAssertEqual(ledger.blocks.map(\.command), ["make", "claude", "ls"])
        XCTAssertEqual(ledger.blocks.map(\.exit), [0, 1, 0])
        XCTAssertEqual(ledger.failures.map(\.command), ["claude"])
    }

    /// While something runs no failure is framed nor walked to: the
    /// program owns the screen, and old rows no longer say what is drawn.
    /// At the prompt they are back.
    func testNoFailureIsFramedWhileACommandRuns() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "make test")
        at(&ledger, rows: 200)
        ledger.finished(exitCode: 2, seconds: 3)
        ledger.prompted()
        XCTAssertEqual(ledger.framedFailures.map(\.command), ["make test"])
        ledger.began(command: "claude")
        at(&ledger, rows: 260)
        XCTAssertEqual(ledger.locatedFailures.map(\.command), ["make test"])
        XCTAssertTrue(ledger.framedFailures.isEmpty)
        XCTAssertNil(ledger.nextFailure(after: 0))
        ledger.finished(exitCode: 0, seconds: 9)
        ledger.prompted()
        XCTAssertEqual(ledger.framedFailures.map(\.command), ["make test"])
        XCTAssertEqual(ledger.nextFailure(after: 0)?.command, "make test")
    }

    /// The scrollback cleared (`clear`, `\e[3J`, an agent reprinting its
    /// transcript): the old blocks stay listed but at no row — slid down,
    /// a failure was framed over whatever was printed there next. What is
    /// running owns what is there now.
    func testClearingTheScrollbackLeavesNoBlockOnRowsThatAreGone() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "make test")
        at(&ledger, rows: 900)
        ledger.finished(exitCode: 2, seconds: 3)
        ledger.prompted()
        ledger.began(command: "claude --resume")
        at(&ledger, rows: 1_000)
        // Cleared, then reprinted before the renderer said so: 1,000 → 300.
        at(&ledger, rows: 300)
        XCTAssertEqual(ledger.blocks.map(\.command), ["make test", "claude --resume"])
        XCTAssertTrue(ledger.blocks[0].lost)
        XCTAssertFalse(ledger.blocks[0].isLocated)
        XCTAssertNil(ledger.position(of: ledger.blocks[0]))
        XCTAssertEqual(ledger.running?.startRow, 0)
        XCTAssertEqual(ledger.running?.endRow, 299)
        ledger.finished(exitCode: 0, seconds: 5)
        ledger.prompted()
        at(&ledger, rows: 400)
        XCTAssertTrue(ledger.framedFailures.isEmpty, "the failure's rows are gone")
        XCTAssertNil(ledger.nextFailure(after: 0))
        XCTAssertEqual(ledger.failures.count, 1, "still counted, still listed")
        // A trim after it leaves the lost block alone.
        ledger.began(command: "seq 1 5000")
        at(&ledger, rows: 5_000)
        ledger.finished(exitCode: 0, seconds: 1)
        at(&ledger, rows: 4_800)
        XCTAssertEqual(ledger.blocks.first?.command, "make test")
        XCTAssertFalse(ledger.blocks[0].isLocated)
    }

    /// Cleared down to the screen alone (`clear` at a prompt): a finished
    /// block, the newest too, takes none of the rows printed after it.
    func testClearingToTheScreenUnplacesEvenTheNewestBlock() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "false")
        at(&ledger, rows: 160)
        ledger.finished(exitCode: 1, seconds: 0.1)
        ledger.prompted()
        at(&ledger, rows: 40)
        at(&ledger, rows: 120)
        XCTAssertFalse(ledger.blocks[0].isLocated)
        XCTAssertTrue(ledger.framedFailures.isEmpty)
    }

    func testAnEmptyTitleIsNotACommand() {
        var ledger = CommandLedger()
        ledger.began(command: "   ")
        XCTAssertTrue(ledger.blocks.isEmpty)
    }

    /// An exit reported for something that was never announced would
    /// otherwise invent an unnamed block, and the overlay would draw a
    /// frame with nothing in it.
    func testAnExitWithoutAStartIsIgnored() {
        var ledger = CommandLedger()
        at(&ledger, rows: 10)
        ledger.finished(exitCode: 1, seconds: 2)
        XCTAssertTrue(ledger.blocks.isEmpty)
    }

    /// The scrollback filling up moves every row down. Anything that falls
    /// off the top goes with it — drawn at row 0 it would frame the wrong
    /// output. A trim is a page off a full scrollback, a small part of it.
    func testTrimmingTheScrollbackSlidesTheBlocksDown() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "first")
        at(&ledger, rows: 150)
        ledger.finished(exitCode: 0, seconds: 1)
        ledger.began(command: "second")
        at(&ledger, rows: 1_000)
        ledger.finished(exitCode: 0, seconds: 1)
        // 200 rows dropped: "first" (100…149) is gone, "second" (150…999)
        // becomes 0…799.
        at(&ledger, rows: 800)
        XCTAssertEqual(ledger.blocks.map(\.command), ["second"])
        XCTAssertEqual(ledger.blocks[0].startRow, 0)
        XCTAssertEqual(ledger.blocks[0].endRow, 799)
        XCTAssertTrue(ledger.blocks[0].isLocated)
    }

    /// The renderer reports the scrollbar on its own cadence, so the scroll
    /// a command's last lines caused can land after its exit. The block
    /// has to take that late row, or it ends before its own output.
    func testAScrollArrivingAfterTheExitStillCloses() {
        var ledger = CommandLedger()
        at(&ledger, rows: 40)
        ledger.began(command: "noisy")
        ledger.finished(exitCode: 0, seconds: 1)
        XCTAssertFalse(ledger.blocks[0].isLocated)
        at(&ledger, rows: 160)
        XCTAssertTrue(ledger.blocks[0].isLocated)
        XCTAssertEqual(ledger.blocks[0].startRow, 40)
        XCTAssertEqual(ledger.blocks[0].endRow, 159)
    }

    /// Only the one that just finished, and only once: the next command's
    /// scrolling must not stretch the previous block over it.
    func testALaterCommandDoesNotStretchTheOneBefore() {
        var ledger = CommandLedger()
        at(&ledger, rows: 40)
        ledger.began(command: "first")
        ledger.finished(exitCode: 0, seconds: 1)
        at(&ledger, rows: 100)
        ledger.began(command: "second")
        at(&ledger, rows: 400)
        ledger.finished(exitCode: 0, seconds: 1)
        at(&ledger, rows: 400)
        XCTAssertEqual(ledger.blocks[0].endRow, 99)
        XCTAssertEqual(ledger.blocks[1].endRow, 399)
    }

    /// Half of what the title reports is the directory, not a command.
    /// Recording those made a block per prompt, and each one stole the rows
    /// of the command before it.
    func testADirectoryTitleIsThePromptNotACommand() {
        let cwd = NSHomeDirectory() + "/src/app"
        XCTAssertTrue(CommandLedger.isPrompt(cwd, cwd: cwd))
        XCTAssertTrue(CommandLedger.isPrompt("~/src/app", cwd: cwd))
        XCTAssertTrue(CommandLedger.isPrompt("app", cwd: cwd))
        XCTAssertTrue(CommandLedger.isPrompt("/var/log", cwd: cwd))
        XCTAssertTrue(CommandLedger.isPrompt("", cwd: cwd))
        XCTAssertTrue(CommandLedger.isPrompt("   ", cwd: nil))
    }

    /// Ghostty's zsh integration titles a prompt four folders deep or more
    /// `…/` and the last three (`%(4~|…/%3~|%~)`): every scenario's pane,
    /// in `$TMPDIR`, is one. Taken for a command, the prompt opened a block
    /// that took the rows of the command before it whenever that command's
    /// scroll arrived after the title.
    func testGhosttysShortenedDirectoryTitleIsThePrompt() {
        let deep = "/var/folders/3s/abc/T/overterm-isolated-1/start"
        XCTAssertTrue(CommandLedger.isPrompt("…/T/overterm-isolated-1/start", cwd: deep))
        XCTAssertTrue(CommandLedger.isPrompt("…/src/app/My Folder", cwd: NSHomeDirectory() + "/work/src/app/My Folder"))
        XCTAssertTrue(CommandLedger.isPrompt("…/a/b/c", cwd: nil))
        XCTAssertFalse(CommandLedger.isPrompt("…/x y", cwd: deep))
    }

    /// The ledger itself, fed in the order that broke it: the prompt's title
    /// before the scroll of the command it follows. The command keeps its rows.
    func testAShortenedPromptTitleBeforeTheScrollLeavesTheRowsToTheCommand() {
        let cwd = "/var/folders/3s/abc/T/overterm-isolated-1/start"
        var ledger = CommandLedger()
        at(&ledger, rows: 46)
        let title = "…/T/overterm-isolated-1/start"
        for event in ["for i in $(seq 1 120); do echo filler $i; done", title] {
            if CommandLedger.isPrompt(event, cwd: cwd) { ledger.prompted() } else { ledger.began(command: event) }
        }
        ledger.finished(exitCode: 0, seconds: 0.1)
        at(&ledger, rows: 167)
        XCTAssertEqual(ledger.blocks.count, 1)
        XCTAssertEqual(ledger.blocks[0].startRow, 46)
        XCTAssertEqual(ledger.blocks[0].endRow, 166)
        XCTAssertTrue(ledger.blocks[0].isLocated)
    }

    /// oh-my-zsh's title at every prompt: `user@host:path`. Taken for a
    /// command, each prompt opened a block and took the exit code and the
    /// rows of the command before it (blocks, ⇧⌘C, ⌥⌘↓ all broke).
    func testAUserAtHostTitleIsThePrompt() {
        let cwd = NSHomeDirectory() + "/src/app"
        XCTAssertTrue(CommandLedger.isPrompt("bahattincinic@192:~", cwd: cwd))
        XCTAssertTrue(CommandLedger.isPrompt("me@Bahattins-MacBook-Pro-2:~/src/app", cwd: cwd))
        XCTAssertTrue(CommandLedger.isPrompt("root@db-1:/var/log", cwd: cwd))
        XCTAssertFalse(CommandLedger.isPrompt("scp file me@host:~/x", cwd: cwd))
        XCTAssertFalse(CommandLedger.isPrompt("git@github.com:o/r.git", cwd: cwd))
        XCTAssertFalse(CommandLedger.isPrompt("ssh me@host", cwd: cwd))
    }

    /// A command that happens to start with a path is still a command, and
    /// so is `cd` — the shell announces it before showing where it landed.
    func testACommandIsStillACommand() {
        let cwd = NSHomeDirectory() + "/src/app"
        XCTAssertFalse(CommandLedger.isPrompt("cd ../other", cwd: cwd))
        XCTAssertFalse(CommandLedger.isPrompt("pnpm build", cwd: cwd))
        XCTAssertFalse(CommandLedger.isPrompt("./scripts/deploy.sh api", cwd: cwd))
        XCTAssertFalse(CommandLedger.isPrompt("/usr/bin/env ruby", cwd: cwd))
    }

    /// The prompt coming back ends what was running without starting
    /// anything, so the rows that arrive late still land on the command.
    func testThePromptEndsTheCommandWithoutTakingItsRows() {
        var ledger = CommandLedger()
        at(&ledger, rows: 40)
        ledger.began(command: "noisy")
        ledger.prompted()
        XCTAssertEqual(ledger.blocks.count, 1)
        XCTAssertFalse(ledger.blocks[0].isRunning)
        ledger.finished(exitCode: 0, seconds: 1)
        at(&ledger, rows: 200)
        XCTAssertEqual(ledger.blocks.count, 1)
        XCTAssertEqual(ledger.blocks[0].endRow, 199)
    }

    func testItKeepsOnlyTheMostRecentBlocks() {
        var ledger = CommandLedger()
        for i in 0..<(CommandLedger.limit + 20) {
            at(&ledger, rows: UInt64(i * 2 + 1))
            ledger.began(command: "cmd \(i)")
            ledger.finished(exitCode: 0, seconds: 1)
        }
        XCTAssertEqual(ledger.blocks.count, CommandLedger.limit)
        XCTAssertEqual(ledger.blocks.first?.command, "cmd 20")
    }

    /// ⌥⌘↓ walks the failures forwards and comes back round.
    func testNextFailureWrapsAround() {
        var ledger = CommandLedger()
        at(&ledger, rows: 10)
        ledger.began(command: "a")
        at(&ledger, rows: 20)
        ledger.finished(exitCode: 1, seconds: 1)
        ledger.began(command: "b")
        at(&ledger, rows: 30)
        ledger.finished(exitCode: 0, seconds: 1)
        ledger.began(command: "c")
        at(&ledger, rows: 40)
        ledger.finished(exitCode: 3, seconds: 1)
        XCTAssertEqual(ledger.nextFailure(after: 0)?.command, "a")
        XCTAssertEqual(ledger.nextFailure(after: 15)?.command, "c")
        XCTAssertEqual(ledger.nextFailure(after: 999)?.command, "a")
    }

    func testScrollingToARowIsADeltaFromWhereWeAre() {
        var ledger = CommandLedger()
        ledger.scrolled(total: 1000, offset: 400, rows: 40)
        XCTAssertEqual(ledger.lines(toReach: 500), 100)
        XCTAssertEqual(ledger.lines(toReach: 300), -100)
    }

    func testTheMapPlacesBlocksAndTheViewportAsFractions() {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "x")
        at(&ledger, rows: 200, screen: 50)
        ledger.finished(exitCode: 0, seconds: 1)
        XCTAssertEqual(ledger.position(of: ledger.blocks[0]), 0.5...1.0)
        XCTAssertEqual(ledger.viewport, 0.75...1.0)
    }

    func testAnEmptyPaneMapsToNothing() {
        let ledger = CommandLedger()
        XCTAssertNil(ledger.viewport)
        XCTAssertNil(ledger.lastFinished)
        XCTAssertNil(ledger.running)
    }

    // TERM-U7: the map dragged, and its marks said.

    /// Three commands over 1,000 rows, a 40-row screen at the bottom.
    private func mapped() -> CommandLedger {
        var ledger = CommandLedger()
        at(&ledger, rows: 100)
        ledger.began(command: "make")
        at(&ledger, rows: 300)
        ledger.finished(exitCode: 0, seconds: 4.2)
        ledger.began(command: "make test")
        at(&ledger, rows: 600)
        ledger.finished(exitCode: 2, seconds: 8.1)
        ledger.began(command: "make e2e")
        at(&ledger, rows: 1_000)
        return ledger
    }

    func testAPointOnTheMapIsARow() {
        let ledger = mapped()
        XCTAssertEqual(ledger.row(atFraction: 0), 0)
        XCTAssertEqual(ledger.row(atFraction: 0.5), 500)
        XCTAssertEqual(ledger.row(atFraction: 1), 999, "the last row, never past it")
        XCTAssertEqual(ledger.row(atFraction: -0.2), 0, "above the map is its top")
        XCTAssertEqual(ledger.row(atFraction: 7), 999)
        XCTAssertEqual(CommandLedger().row(atFraction: 0.5), 0, "nothing printed yet")
    }

    func testADragCentresTheViewportWithinTheScrollback() {
        let ledger = mapped()
        XCTAssertEqual(ledger.lastOffset, 960)
        XCTAssertEqual(ledger.offset(centredOn: 500), 480)
        XCTAssertEqual(ledger.offset(centredOn: 10), 0, "the top stops at the first row")
        XCTAssertEqual(ledger.offset(centredOn: 999), 960, "the bottom where libghostty stops")
        XCTAssertEqual(ledger.offset(top: 500), 500)
        XCTAssertEqual(ledger.offset(top: 990), 960)
    }

    func testTheMarkUnderThePointer() {
        let ledger = mapped()
        let test = ledger.blocks[1]
        let place = ledger.position(of: test)!.lowerBound
        XCTAssertEqual(ledger.block(nearFraction: place + 0.003, tolerance: 0.005)?.command, "make test")
        XCTAssertNil(ledger.block(nearFraction: place + 0.05, tolerance: 0.005), "nothing between marks")
        XCTAssertEqual(ledger.block(nearFraction: 0.4, tolerance: 0.2)?.command, "make test", "the nearest of two in reach")
        XCTAssertEqual(test.mapLabel, "make test — exit 2 · 8.1 s")
        XCTAssertEqual(ledger.blocks[0].mapLabel, "make — 4.2 s")
        XCTAssertEqual(ledger.blocks[2].mapLabel, "make e2e — running")
        let long = CommandBlock(id: 9, command: String(repeating: "x", count: 300), startRow: 0, endRow: 1)
        XCTAssertEqual(long.mapLabel.count, 120 + " — running".count, "a long command cut")
    }

    @MainActor func testAPressOnTheMapScrollsByWhatItAskedBefore() {
        let blocks = PaneBlocks()
        blocks.handle(.scrolled(total: 1_000, offset: 960, rows: 40))
        // A click: that row to the top.
        XCTAssertEqual(blocks.mapScroll(toFraction: 0.5, dragging: false), 500 - 960)
        blocks.mapScrollEnded()
        // A drag, before libghostty has said where the viewport went: each
        // step counted from the last one asked, never twice.
        XCTAssertEqual(blocks.mapScroll(toFraction: 0.5, dragging: true), 480 - 960)
        XCTAssertEqual(blocks.mapScroll(toFraction: 0.6, dragging: true), 580 - 480)
        XCTAssertEqual(blocks.mapScroll(toFraction: 0.6, dragging: true), 0)
        XCTAssertEqual(blocks.mapScroll(toFraction: 0, dragging: true), -580)
        blocks.mapScrollEnded()
        blocks.handle(.scrolled(total: 1_000, offset: 0, rows: 40))
        XCTAssertEqual(blocks.mapScroll(toFraction: 1, dragging: true), 960, "after it, the ledger's offset again")
        blocks.mapScrollEnded()
    }

    @MainActor func testAClickOnAMarkPutsItsCommandAtTheTop() {
        let blocks = PaneBlocks()
        blocks.handle(.scrolled(total: 100, offset: 60, rows: 40))
        blocks.titleChanged("make test", cwd: nil)
        blocks.handle(.scrolled(total: 1_000, offset: 960, rows: 40))
        guard let test = blocks.ledger.blocks.first, let place = blocks.ledger.position(of: test)?.lowerBound else {
            return XCTFail("a located block")
        }
        XCTAssertEqual(
            blocks.mapScroll(toFraction: place + 0.004, dragging: false, tolerance: 0.005), Int(test.startRow) - 960,
            "a click just off the mark still goes to its command")
        blocks.mapScrollEnded()
    }
}
