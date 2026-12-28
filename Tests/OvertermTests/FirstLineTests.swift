import XCTest

@testable import Overterm

/// When a pane's first line is typed (`FirstLine`): looks a twentieth of a
/// second apart, as the pane takes them.
final class FirstLineTests: XCTestCase {
    private typealias Look = FirstLine.Look
    private static let every = 0.05
    private let prompt = Look(reported: true, atPrompt: true, mode: .keys)
    private let starting = Look(atPrompt: false, mode: .lines)

    /// The first step that isn't `.wait`, and when, looking at `look(time)`.
    private func first(_ line: inout FirstLine, from start: Double = 0, until end: Double = 100, _ look: (Double) -> Look) -> (FirstLine.Step, Double)? {
        for tick in 0... {
            let time = start + Double(tick) * Self.every
            guard time <= end else { break }
            let step = line.look(look(time), at: time)
            if step != .wait { return (step, time) }
        }
        return nil
    }

    func testAnAgentsLineWaitsForThePromptHoweverLongTheShellTakes() throws {
        for shellTakes in [0.1, 1, 12, 50] {
            var line = FirstLine(bytes: 9_000, marks: true)
            let (step, time) = try XCTUnwrap(first(&line) { $0 < shellTakes ? starting : prompt })
            XCTAssertEqual(step, .type)
            XCTAssertGreaterThanOrEqual(time, shellTakes + FirstLine.settles - 0.001)
            XCTAssertLessThan(time, shellTakes + 0.2)
        }
    }

    /// The prompt's mark comes before zsh starts to read keys: a slow
    /// `precmd` is between them, the terminal in line mode still.
    func testAPromptWhoseShellReadsNoKeysYetIsWaitedFor() throws {
        var line = FirstLine(bytes: 4_000, marks: true)
        let (step, time) = try XCTUnwrap(first(&line) { $0 < 2 ? Look(reported: true, atPrompt: true, mode: .lines) : prompt })
        XCTAssertEqual(step, .type)
        XCTAssertGreaterThan(time, 2)
    }

    func testALongLineIsNeverTypedIntoATerminalInLineMode() throws {
        for marks in [true, false] {
            var line = FirstLine(bytes: FirstLine.lineModeHolds, marks: marks)
            let (step, time) = try XCTUnwrap(first(&line) { _ in Look(atPrompt: false, mode: .lines) })
            XCTAssertEqual(step, .giveUp)
            XCTAssertEqual(time, FirstLine.limit, accuracy: 0.1)
        }
    }

    /// A shell that never reads keys (`unsetopt zle`, ksh): what it can hold is typed as it always was.
    func testAShortLineIsTypedInLineMode() throws {
        var line = FirstLine(bytes: FirstLine.lineModeHolds - 1, marks: false, staysInLines: true)
        XCTAssertEqual(try XCTUnwrap(first(&line) { _ in starting }).0, .typeOver)
        line = FirstLine(bytes: 20, marks: true)
        XCTAssertEqual(try XCTUnwrap(first(&line) { _ in Look(reported: true, atPrompt: true, mode: .lines) }).0, .typeOver)
        // bash edits its line: in line mode a question of its startup files may stand.
        line = FirstLine(bytes: 20, marks: false)
        XCTAssertEqual(try XCTUnwrap(first(&line) { _ in starting }).0, .giveUp)
        // One that is expected to say where it is, and hasn't: its startup files run.
        line = FirstLine(bytes: 20, marks: true)
        XCTAssertEqual(try XCTUnwrap(first(&line) { _ in starting }).0, .giveUp)
    }

    func testNothingIsTypedWhereAPasswordIsAsked() throws {
        for marks in [true, false] {
            var line = FirstLine(bytes: 20, marks: marks)
            XCTAssertEqual(try XCTUnwrap(first(&line) { _ in Look(atPrompt: false, mode: .secret) }).0, .giveUp)
        }
        // Answered: the shell goes on, and the line is typed at its prompt.
        var line = FirstLine(bytes: 20, marks: true)
        XCTAssertEqual(try XCTUnwrap(first(&line) { $0 < 20 ? Look(atPrompt: false, mode: .secret) : prompt }).0, .type)
    }

    /// Apple's bash says nothing of itself, and is seen editing its line: typed to at once.
    func testBashIsTypedToAtItsPrompt() throws {
        let bash = Look(atPrompt: false, mode: .editing, alone: true)
        var line = FirstLine(bytes: 9_000, marks: false)
        let (step, time) = try XCTUnwrap(first(&line) { $0 < 4 ? starting : bash })
        XCTAssertEqual(step, .type)
        XCTAssertLessThan(time, 4.2)
        // `read -n1` in its startup files, answered in time.
        line = FirstLine(bytes: 9_000, marks: false)
        let (_, after) = try XCTUnwrap(first(&line) { $0 < 0.9 ? Look(atPrompt: false, mode: .keys) : $0 < 2 ? starting : bash })
        XCTAssertGreaterThan(after, 2)
    }

    /// ⌃C stops what runs: it is typed at the shell's own prompt or not at all.
    func testAProgramIsNeverStoppedForWhatWasTyped() throws {
        let programs = [
            Look(reported: true, atPrompt: false, mode: .keys, typed: true), Look(reported: true, atPrompt: false, mode: .lines, typed: true),
            Look(reported: true, mode: .editing, typed: true), Look(atPrompt: false, mode: .keys, typed: true),
            Look(atPrompt: false, mode: .editing, typed: true), Look(atPrompt: false, mode: .keys, alone: true, typed: true),
        ]
        for program in programs {
            for marks in [true, false] {
                var line = FirstLine(bytes: 9_000, marks: marks)
                XCTAssertEqual(try XCTUnwrap(first(&line) { _ in program }).0, .giveUp, "\(program)")
            }
        }
        // A shell that should have said so, and hasn't: tmux may be what runs.
        var line = FirstLine(bytes: 9_000, marks: true)
        XCTAssertEqual(try XCTUnwrap(first(&line) { _ in Look(atPrompt: false, mode: .editing, alone: true, typed: true) }).0, .giveUp)
        for prompt in [Look(atPrompt: false, mode: .editing, alone: true, typed: true), Look(reported: true, mode: .keys, alone: true, typed: true)] {
            line = FirstLine(bytes: 9_000, marks: prompt.reported)
            XCTAssertEqual(try XCTUnwrap(first(&line) { _ in prompt }).0, .clear)
        }
    }

    /// One that neither says where it is nor is seen editing: zsh without its integration.
    func testAShellWithoutMarksIsTypedToOnceItReadsKeys() throws {
        var line = FirstLine(bytes: 9_000, marks: false)
        let (step, time) = try XCTUnwrap(first(&line) { $0 < 4 ? starting : Look(atPrompt: false, mode: .keys) })
        XCTAssertEqual(step, .type)
        XCTAssertEqual(time, 4 + FirstLine.settlesUnmarked, accuracy: 0.11)
    }

    /// A startup file that asks for one key reads keys for as long as the
    /// question stands: answered in time, it gets nothing of the line.
    func testAQuestionOfTheStartupFilesIsNotAnswered() throws {
        var line = FirstLine(bytes: 9_000, marks: true)
        let (step, time) = try XCTUnwrap(first(&line) { $0 < 4 ? Look(atPrompt: false, mode: .keys) : $0 < 5 ? starting : prompt })
        XCTAssertEqual(step, .type)
        XCTAssertGreaterThan(time, 5)
    }

    /// vim reads keys as a prompt does, and isn't one.
    func testAProgramThePersonStartedIsntTypedInto() throws {
        var line = FirstLine(bytes: 9_000, marks: true)
        XCTAssertEqual(try XCTUnwrap(first(&line) { _ in Look(reported: true, atPrompt: false, mode: .keys) }).0, .giveUp)
        line = FirstLine(bytes: 9_000, marks: true)
        let (step, time) = try XCTUnwrap(first(&line) { $0 < 30 ? Look(reported: true, atPrompt: false, mode: .keys) : prompt })
        XCTAssertEqual(step, .type)
        XCTAssertGreaterThan(time, 30)
    }

    func testWhatWasTypedMeanwhileIsClearedFirst() throws {
        var line = FirstLine(bytes: 9_000, marks: true)
        var typed = prompt
        typed.typed = true
        let (clear, cleared) = try XCTUnwrap(first(&line) { $0 < 1 ? starting : typed })
        XCTAssertEqual(clear, .clear)
        XCTAssertTrue(line.holdsKeys, "a key pressed now goes in after the line")
        // The ⌃C's new prompt.
        let (step, time) = try XCTUnwrap(first(&line, from: cleared + Self.every) { $0 < cleared + 0.2 ? Look(reported: true, atPrompt: false, mode: .lines) : prompt })
        XCTAssertEqual(step, .type)
        XCTAssertGreaterThanOrEqual(time, cleared + 0.2 + FirstLine.settlesAfterClear - 0.001)
        XCTAssertLessThan(time, cleared + 1)
    }

    func testKeysAreHeldOnlyAsTheLineGoesIn() {
        var line = FirstLine(bytes: 9_000, marks: true)
        XCTAssertEqual(line.look(Look(atPrompt: false, mode: .secret), at: 0), .wait)
        XCTAssertFalse(line.holdsKeys, "a password its startup files ask for is the person's to type")
        XCTAssertEqual(line.look(prompt, at: 1), .wait)
        XCTAssertTrue(line.holdsKeys)
        XCTAssertEqual(line.look(Look(reported: true, atPrompt: false, mode: .lines), at: 1.05), .wait)
        XCTAssertFalse(line.holdsKeys)
        // Without marks, what reads keys may be a question: its answer isn't held.
        line = FirstLine(bytes: 9_000, marks: false)
        XCTAssertEqual(line.look(Look(mode: .keys), at: 0), .wait)
        XCTAssertFalse(line.holdsKeys)
        XCTAssertEqual(line.look(Look(mode: .keys), at: FirstLine.limit), .giveUp)
        XCTAssertFalse(line.holdsKeys)
    }

    /// `confirm-close-surface = always`: whether it is at its prompt can't be asked.
    func testWhereThePromptCantBeAskedTheMarkIsEnough() throws {
        var line = FirstLine(bytes: 9_000, marks: true)
        let (step, time) = try XCTUnwrap(first(&line) { $0 < 1 ? Look(mode: .lines) : Look(reported: true, mode: .keys, alone: true) })
        XCTAssertEqual(step, .type)
        XCTAssertEqual(time, 1 + FirstLine.settlesUnmarked, accuracy: 0.11)
    }

    func testWhichShellsAreExpectedToSayWhereTheyAre() {
        XCTAssertTrue(FirstLine.marks(shell: "/bin/zsh", integration: "detect"))
        XCTAssertTrue(FirstLine.marks(shell: "/opt/homebrew/bin/bash", integration: nil))
        XCTAssertTrue(FirstLine.marks(shell: "/opt/homebrew/bin/fish", integration: "fish"))
        XCTAssertFalse(FirstLine.marks(shell: "/bin/bash", integration: "detect"), "macOS's own bash isn't integrated")
        XCTAssertFalse(FirstLine.marks(shell: "/bin/zsh", integration: "none"))
        XCTAssertFalse(FirstLine.marks(shell: "/bin/ksh", integration: "detect"))
        XCTAssertTrue(FirstLine.staysInLines(shell: "/bin/ksh", marks: false))
        XCTAssertFalse(FirstLine.staysInLines(shell: "/bin/bash", marks: false))
    }

    // MARK: The terminal

    /// Try Again types over nothing: words left at the prompt meanwhile go
    /// first, or the line would be run behind them.
    @MainActor
    func testTryAgainKnowsWhatWasTypedMeanwhile() {
        let pane = TerminalView()
        func again(_ keys: [UInt32], as line: String? = nil) -> TerminalView.Untyped? {
            pane.untyped = .init(line: "claude", runs: true, state: FirstLine(bytes: 6, marks: true), typed: true, gaveUp: true)
            for key in keys { pane.untyped?.noteKey(key) }
            pane.typeFirstLineAgain(as: line)
            return pane.untyped
        }
        XCTAssertEqual(again([0x0E])?.typed, true)
        XCTAssertEqual(again([0x0E, 0x24])?.typed, false, "answered: nothing is on the line")
        XCTAssertEqual(again([0x24, 0x0E])?.typed, true)
        XCTAssertEqual(again([0x24], as: "claude --more")?.line, "claude --more")
        XCTAssertEqual(again([0x24], as: "claude --more")?.state.bytes, 13, "the size guard measures the line typed now")
        let long = "claude " + String(repeating: "x", count: FirstLine.lineModeHolds)
        XCTAssertEqual(again([], as: long)?.state.bytes, long.utf8.count)
        XCTAssertEqual(again([])?.state.bytes, 6)
        XCTAssertEqual(pane.untyped?.gaveUp, false)
    }

    /// A pty of the test's own, in each of the modes.
    func testHowATerminalTakesKeys() throws {
        var controller: Int32 = -1
        var terminal: Int32 = -1
        var name = [CChar](repeating: 0, count: 128)
        XCTAssertEqual(openpty(&controller, &terminal, &name, nil, nil), 0)
        defer {
            close(controller)
            close(terminal)
        }
        let path = String(decoding: name.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
        func set(_ change: (inout termios) -> Void) {
            var mode = termios()
            tcgetattr(terminal, &mode)
            change(&mode)
            tcsetattr(terminal, TCSANOW, &mode)
        }
        set { $0.c_lflag |= tcflag_t(ICANON | ECHO) }
        XCTAssertEqual(TerminalView.mode(ofTerminal: path), .lines)
        set { $0.c_lflag &= ~tcflag_t(ECHO) }
        XCTAssertEqual(TerminalView.mode(ofTerminal: path), .secret)
        set { $0.c_lflag &= ~tcflag_t(ICANON) }
        XCTAssertEqual(TerminalView.mode(ofTerminal: path), .keys)
        set { $0.c_iflag &= ~tcflag_t(ICRNL) }
        XCTAssertEqual(TerminalView.mode(ofTerminal: path), .editing)
        XCTAssertNil(TerminalView.mode(ofTerminal: "/dev/null/../ttys000"))
        XCTAssertNil(TerminalView.mode(ofTerminal: "/etc/hosts"))
    }
}
