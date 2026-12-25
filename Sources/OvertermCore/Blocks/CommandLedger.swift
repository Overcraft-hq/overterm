import Foundation

/// One command a pane ran: what it was, which rows of the scrollback it
/// occupies, and how it went.
package struct CommandBlock: Identifiable, Equatable {
    package let id: Int
    package var command: String
    /// The first row of its output, counted from the oldest row libghostty
    /// still holds. Rows shift when the scrollback is trimmed; the ledger
    /// shifts them with it.
    package var startRow: UInt64
    /// Its last row, while it is running the newest row there is.
    package var endRow: UInt64
    /// Nil while it runs.
    package var exit: Int?
    package var seconds: Double?
    /// When `COMMAND_FINISHED` came: with `seconds`, when it ran — what
    /// tells Activity which command an ended process was (ACT-N6).
    package var finishedAt: Date?
    /// Its rows were cleared from the scrollback (`clear`, `\e[3J`, an
    /// agent redrawing its transcript): it stays in the list, but at no
    /// row — what now sits where it was is somebody else's text.
    package var lost = false

    package init(id: Int, command: String, startRow: UInt64, endRow: UInt64, exit: Int? = nil, seconds: Double? = nil, finishedAt: Date? = nil) {
        self.id = id
        self.command = command
        self.startRow = startRow
        self.endRow = endRow
        self.exit = exit
        self.seconds = seconds
        self.finishedAt = finishedAt
    }

    package var isRunning: Bool { exit == nil && seconds == nil }
    package var failed: Bool { (exit ?? 0) != 0 }
    package var rows: UInt64 { endRow > startRow ? endRow - startRow + 1 : 0 }

    /// Whether its rows are real — whether anything it printed scrolled.
    ///
    /// The scrollbar's `total` counts the scrollback plus the screen, and
    /// the screen is a fixed height — so it does not move at all until
    /// output starts falling off the top. A command whose output fits on
    /// screen therefore has no row of its own that anyone can name, and
    /// the only honest thing to do is say so: nothing that draws at a row
    /// draws for one of these, and reading its output takes the cheaper
    /// path (the visible screen rather than the whole scrollback).
    ///
    /// One row off at the boundary — a command that scrolled exactly one
    /// line reads as unlocated — which is a row nobody could see on a map
    /// anyway.
    /// A block whose rows were cleared (`lost`) is at no row either.
    package var isLocated: Bool { !lost && endRow > startRow }

    /// "exit 2 · 8.1 s", "4.2 s", "running" — what the block's row says
    /// about it after the command itself.
    package var detail: String {
        guard let seconds else { return "running" }
        let time = seconds < 10 ? String(format: "%.1f s", seconds) : "\(Int(seconds.rounded())) s"
        guard let exit, exit != 0 else { return time }
        return "exit \(exit) · \(time)"
    }
}

/// What a pane has run, and where it is in the scrollback.
///
/// libghostty exposes none of OSC 133 over its C API — no prompt marks, no
/// command boundaries — so this is assembled from the three things it does
/// push: the title the shell integration sets to the running command,
/// `COMMAND_FINISHED` with the exit code and duration, and the scrollbar.
/// The scrollbar's `total` is the clock: a command starts at the row that
/// does not exist yet and ends at the last one that does.
///
/// That means the ledger is exactly as good as shell integration. Without
/// it there are no titles and no finish events, and the ledger stays empty
/// — which is the right failure: nothing is drawn rather than drawn wrong.
///
/// Pure, and the reason it is: every interesting case here (a command
/// inside a command, a trimmed scrollback, a screen cleared) is a row
/// arithmetic bug waiting to be written, and none of them need a terminal
/// to reproduce.
package struct CommandLedger: Equatable {
    /// Beyond this the oldest blocks go. Ten screens of history is more
    /// than the scroll map can distinguish anyway.
    package static let limit = 200

    package private(set) var blocks: [CommandBlock] = []
    /// Rows libghostty holds, the viewport's top row, and its height.
    package private(set) var total: UInt64 = 0
    package private(set) var offset: UInt64 = 0
    package private(set) var rows: UInt64 = 0
    private var nextID = 0
    /// Closed because the prompt came back before its exit arrived; the
    /// exit still belongs to it.
    private var closedByPrompt: Int?

    package init(closedByPrompt: Int? = nil) {
        self.closedByPrompt = closedByPrompt
    }

    package var running: CommandBlock? { blocks.last.flatMap { $0.isRunning ? $0 : nil } }
    /// The newest finished block — what "copy the last output" means.
    package var lastFinished: CommandBlock? { blocks.last { !$0.isRunning } }
    package var failures: [CommandBlock] { blocks.filter(\.failed) }
    /// The failures anything row-based can actually point at.
    package var locatedFailures: [CommandBlock] { blocks.filter { $0.failed && $0.isLocated } }
    /// The failures framed on screen and walked by ⌥⌘↓: none while a
    /// command runs. A program running owns the screen — an agent's TUI
    /// redraws its output in place, a full-screen one has the alternate
    /// screen — so the rows recorded before it no longer say what is
    /// drawn, and frames drawn by them sat over the agent's own text,
    /// red. They come back at the prompt.
    package var framedFailures: [CommandBlock] { running == nil ? locatedFailures : [] }

    /// Where the viewport is. Also how the ledger learns that rows were
    /// dropped: `total` only ever grows until libghostty trims the
    /// scrollback, and everything recorded then slides down with it.
    ///
    /// A trim takes a page off the top of a full scrollback — a small part
    /// of it. A shrink to the screen alone, or by more than half, is the
    /// scrollback cleared instead (`clear`, `\e[3J`, Claude Code reprinting
    /// its transcript): slid down, the old blocks landed on the new text,
    /// and failures were framed over an agent's output.
    package mutating func scrolled(total: UInt64, offset: UInt64, rows: UInt64) {
        if total < self.total {
            let dropped = self.total - total
            if total <= rows || dropped > total { cleared() } else { shift(by: dropped) }
        }
        self.total = total
        self.offset = offset
        self.rows = rows
        // The newest block owns every row down to the end, running or
        // not: the scroll a command's last lines caused can arrive long
        // after its exit (the renderer recomputes the scrollbar on its own
        // cadence, and under load that is several frames). Freezing it at
        // the exit cut blocks off before their own output. It is frozen
        // instead by the next command starting.
        if let last = blocks.indices.last, total > 0, !blocks[last].lost {
            blocks[last].endRow = max(total - 1, blocks[last].endRow)
        }
    }

    /// Whether a title is the shell saying *where* it is rather than what
    /// it is running.
    ///
    /// Shell integration sets the title to the command while one runs and
    /// back to the directory at the prompt — so half of what arrives here
    /// is a path, and recording those as commands produced a block per
    /// prompt, each one stealing the rows of the command before it.
    ///
    /// `cd` survives this: the shell announces it as `cd …` first, and only
    /// afterwards shows the new directory.
    package static func isPrompt(_ title: String, cwd: String?) -> Bool {
        let title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        if title.isEmpty { return true }
        if let cwd {
            let home = NSHomeDirectory()
            let short = cwd.hasPrefix(home) ? "~" + cwd.dropFirst(home.count) : cwd
            if title == cwd || title == short || title == (cwd as NSString).lastPathComponent { return true }
            // Ghostty's own zsh integration titles a prompt `%(4~|…/%3~|%~)`:
            // four folders deep or more, `…/` and the last three. Taken for a
            // command, every prompt in a deep folder opened a block — and when
            // the scroll of the command before it arrived after the prompt's
            // title, that block took its rows (⇧⌘C copied the wrong output).
            if title.hasPrefix("…/"), short.hasSuffix(title.dropFirst()) || cwd.hasSuffix(title.dropFirst()) { return true }
        }
        // A bare path with no arguments is not something anybody ran.
        if title.hasPrefix("~") && !title.contains(" ") { return true }
        if title.hasPrefix("/") && !title.contains(" ") { return true }
        if title.hasPrefix("…/") && !title.contains(" ") { return true }
        // oh-my-zsh (and many prompts) title the window `user@host:path`
        // at every prompt — taken for a command, each prompt opened a block
        // that took the exit code and rows of the command before it.
        return isUserAtHost(title)
    }

    /// `user@host:path`, nothing else: a user, a host and a path, no spaces.
    /// `scp a user@host:path` has its command in front, so it isn't one.
    private static func isUserAtHost(_ title: String) -> Bool {
        guard !title.contains(" "), let at = title.firstIndex(of: "@"), at > title.startIndex,
            let colon = title[at...].firstIndex(of: ":")
        else { return false }
        let host = title[title.index(after: at)..<colon]
        let path = title[title.index(after: colon)...]
        return !host.isEmpty && (path.hasPrefix("~") || path.hasPrefix("/"))
    }

    /// The prompt is back: whatever was running has ended, and this is not
    /// a new command.
    ///
    /// Usually `COMMAND_FINISHED` has already arrived and this is a no-op.
    /// When it has not — the two come from different places and nothing
    /// orders them — the block is closed here and `finished` still fills
    /// in its exit code afterwards.
    package mutating func prompted() {
        guard let last = blocks.indices.last, blocks[last].isRunning else { return }
        blocks[last].seconds = 0
        closedByPrompt = blocks[last].id
    }

    /// The shell set its title: with shell integration that is the command
    /// it is about to run.
    ///
    /// Only when nothing is running. Shell integration titles a command
    /// at preexec, and only the prompt (`prompted`) or `COMMAND_FINISHED`
    /// ends it; a title that comes while it runs is the program's own —
    /// Claude Code retitles itself all the time ("✳ Working…", "✳ Port"),
    /// so does vim, so does a remote shell over ssh. Taken for new
    /// commands, each closed the running block and opened another mid-
    /// output, and the agent's exit then marked a block over its own text
    /// failed. The same title twice is the shell re-announcing, too.
    ///
    /// But a title that is the running command said in full is the shell
    /// still announcing it: a zsh whose own config titles at preexec too
    /// (oh-my-zsh's, cut at the first `>`, or at 100 characters with
    /// "...") sends that before Ghostty's whole line, and the history kept
    /// `echo hi >` for `echo hi > out.txt`. The longer one names it.
    package mutating func began(command: String) {
        let trimmed = command.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if let last = blocks.indices.last, blocks[last].isRunning {
            if Self.completes(blocks[last].command, with: trimmed) { blocks[last].command = trimmed }
            return
        }
        closedByPrompt = nil
        blocks.append(
            CommandBlock(id: nextID, command: trimmed, startRow: total, endRow: total, exit: nil, seconds: nil))
        nextID += 1
        if blocks.count > Self.limit { blocks.removeFirst(blocks.count - Self.limit) }
    }

    /// Whether `title` is `running` said in full: `running` a shorter
    /// start of it, less a trailing ellipsis. Pure.
    package nonisolated static func completes(_ running: String, with title: String) -> Bool {
        var start = Substring(running)
        for mark in ["...", "…"] where start.hasSuffix(mark) { start = start.dropLast(mark.count) }
        start = Substring(start.trimmingCharacters(in: .whitespaces))
        return !start.isEmpty && title.count > running.count && title.hasPrefix(start)
    }

    /// `COMMAND_FINISHED`. Without a title first there is no block to close
    /// — that happens when shell integration reports the exit of something
    /// it never announced, and inventing a block for it would put an
    /// unnamed frame on screen.
    package mutating func finished(exitCode: Int?, seconds: Double, at now: Date = Date()) {
        guard let last = blocks.indices.last, blocks[last].isRunning || blocks[last].id == closedByPrompt else {
            return
        }
        closedByPrompt = nil
        blocks[last].exit = exitCode ?? 0
        blocks[last].seconds = seconds
        blocks[last].finishedAt = now
        blocks[last].endRow = total > 0 ? max(total - 1, blocks[last].endRow) : blocks[last].startRow
    }

    /// The scrollback was trimmed by `dropped` rows: everything moves down,
    /// and whatever fell off the top goes.
    private mutating func shift(by dropped: UInt64) {
        blocks = blocks.compactMap { block in
            if block.lost { return block }
            guard block.endRow >= dropped else { return nil }
            var block = block
            block.startRow = block.startRow >= dropped ? block.startRow - dropped : 0
            block.endRow -= dropped
            return block
        }
    }

    /// The scrollback was cleared: no finished block's rows exist any
    /// more, so none is put on rows that now hold something else — each
    /// stays in the list, at no row. What is running owns whatever is
    /// there now: the screen it just redrew, and what it prints next.
    private mutating func cleared() {
        for index in blocks.indices {
            if blocks[index].isRunning {
                blocks[index].startRow = 0
                blocks[index].endRow = 0
            } else {
                blocks[index].lost = true
            }
        }
    }

    // MARK: Navigating

    /// The next framed failure after the viewport, wrapping — ⌥⌘↓. None
    /// while a command runs, as no frame is drawn then.
    package func nextFailure(after row: UInt64) -> CommandBlock? {
        framedFailures.first { $0.startRow > row } ?? framedFailures.first
    }

    /// How far to scroll to put `row` at the top of the viewport. Positive
    /// is down, which is what `scroll_page_lines:` wants.
    package func lines(toReach row: UInt64) -> Int {
        Int(clamping: Int64(bitPattern: row) - Int64(bitPattern: offset))
    }

    /// Where a block sits in the scroll map, as fractions of the whole
    /// scrollback. Nil when there is nothing to map yet.
    package func position(of block: CommandBlock) -> ClosedRange<Double>? {
        guard total > 0, block.isLocated else { return nil }
        let start = Double(block.startRow) / Double(total)
        let end = Double(min(block.endRow + 1, total)) / Double(total)
        return start...Swift.max(start, end)
    }

    /// The viewport's own place in it, for the map's thumb.
    package var viewport: ClosedRange<Double>? {
        guard total > 0, rows > 0 else { return nil }
        let start = Double(offset) / Double(total)
        let end = Double(min(offset + rows, total)) / Double(total)
        return start...Swift.max(start, end)
    }
}

extension CommandLedger {
    /// The row a point on the scroll map stands for, `fraction` of the
    /// way down it (TERM-U7).
    package func row(atFraction fraction: Double) -> UInt64 {
        guard total > 0 else { return 0 }
        let clamped = Swift.min(Swift.max(fraction, 0), 1)
        return Swift.min(UInt64((clamped * Double(total)).rounded(.down)), total - 1)
    }

    /// The deepest the viewport's top row can be: libghostty stops there.
    package var lastOffset: UInt64 { total > rows ? total - rows : 0 }

    /// The viewport's top row that puts `row` at the top, as far as the
    /// scrollback lets it — what a click on the map asks for.
    package func offset(top row: UInt64) -> UInt64 { Swift.min(row, lastOffset) }

    /// The viewport's top row that puts `row` in its middle — what a drag
    /// asks for: the thumb follows the pointer, as a scrollbar's does.
    package func offset(centredOn row: UInt64) -> UInt64 {
        Swift.min(row > rows / 2 ? row - rows / 2 : 0, lastOffset)
    }

    /// The command whose mark is nearest `fraction` of the way down the
    /// map, if one is within `tolerance` of it — what the pointer is on.
    package func block(nearFraction fraction: Double, tolerance: Double) -> CommandBlock? {
        var best: (block: CommandBlock, distance: Double)?
        for block in blocks {
            guard let position = position(of: block) else { continue }
            let distance = abs(position.lowerBound - fraction)
            guard distance <= tolerance, distance < best?.distance ?? .infinity else { continue }
            best = (block, distance)
        }
        return best?.block
    }
}

extension CommandBlock {
    /// What a mark on the scroll map says under the pointer: the command,
    /// then how it went — "make test — exit 2 · 8.1 s".
    package var mapLabel: String {
        let command = command.count > 120 ? String(command.prefix(119)) + "…" : command
        return "\(command) — \(detail)"
    }
}

extension CommandLedger {
    /// What the scroll map says to VoiceOver (A11Y-G6): how many commands
    /// the scrollback holds, how many failed, one still running — the map
    /// drawn as words. Counts as written, never by the locale.
    package var accessibilitySummary: String {
        guard !blocks.isEmpty else { return "No commands yet" }
        var parts = [blocks.count == 1 ? "1 command" : "\(blocks.count) commands"]
        let failed = failures.count
        parts.append(failed == 0 ? "none failed" : "\(failed) failed")
        if running != nil { parts.append("1 running") }
        return parts.joined(separator: ", ")
    }
}
