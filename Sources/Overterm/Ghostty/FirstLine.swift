import Darwin
import Foundation
import GhosttyKit

/// The first line of a new pane — an agent's command, a task's setup, what
/// a tab was opened to run — and when it is typed: once the shell waits for
/// a line. A terminal nobody reads keys from yet is in line mode, where
/// macOS holds 1,024 bytes and drops what comes after, the Return too; an
/// agent's command with what is denied it is several times that, and typed
/// as its shell started it never ran. Pure: what the pane looks like, look
/// by look, and what to do then.
package struct FirstLine: Equatable, Sendable {
    /// How the pane's terminal takes what is typed.
    package enum Mode: Equatable, Sendable {
        /// Line by line: nobody reads keys yet, or a program reads lines.
        case lines
        /// The same with nothing echoed: a password is asked for.
        case secret
        /// Key by key: a shell editing its line, a program that reads keys.
        case keys
        /// Key by key with nothing echoed and Return left as it is: how bash
        /// edits its line — and never how its `read` asks for a key.
        case editing
    }

    /// A pane as it is now.
    package struct Look: Equatable, Sendable {
        /// The shell has said its folder: its integration is loaded, and its
        /// startup files are behind it.
        package var reported = false
        /// The cursor is at its prompt; nil where Ghostty's config
        /// (`confirm-close-surface`) keeps that from being asked.
        package var atPrompt: Bool? = nil
        /// Nil where it couldn't be read.
        package var mode: Mode? = nil
        /// The pane's shell is in front, and nothing it started with it.
        package var alone = false
        /// The person typed here since the pane was made, or since the last `.clear`.
        package var typed = false

        package init(reported: Bool = false, atPrompt: Bool? = nil, mode: Mode? = nil, alone: Bool = false, typed: Bool = false) {
            self.reported = reported
            self.atPrompt = atPrompt
            self.mode = mode
            self.alone = alone
            self.typed = typed
        }
    }

    package enum Step: Equatable, Sendable {
        case wait
        /// What the person typed is on the prompt's line, or a question of
        /// the shell's they began is open: ⌃C first, which leaves it on the
        /// screen and runs none of it. Only at the shell's own prompt: anywhere
        /// else it would stop what runs.
        case clear
        case type
        /// Into a terminal in line mode, what was typed of a line erased first (⌃U).
        case typeOver
        /// No prompt came: said in the pane, and nothing typed.
        case giveUp
    }

    /// What a terminal in line mode takes, its newline counted (macOS's
    /// MAX_CANON): one byte more, and no line arrives at all.
    package static let lineModeHolds = 1_024
    package static let limit: TimeInterval = 60
    /// At its prompt this long: two looks, the terminal having heard what the shell wrote with it.
    package static let settles: TimeInterval = 0.05
    /// After a ⌃C, which some shells need a moment for.
    package static let settlesAfterClear: TimeInterval = 0.4
    /// Keys read for this long by a shell that says nothing of itself and
    /// isn't seen editing its line either — and by one that should have said
    /// so (tmux started in `.zshrc`): a question of its startup files reads a
    /// key too, and is answered before that, or not at all.
    package static let settlesUnmarked: TimeInterval = 1
    package static let settlesUnmarkedThough: TimeInterval = 5
    /// A shell that never leaves line mode (ksh, `unsetopt zle`): a line it
    /// can hold is typed after this, as every line once was.
    package static let settlesInLineMode: TimeInterval = 3

    /// The line's bytes, without its Return.
    package let bytes: Int
    /// The shell is one whose integration Ghostty loads: it is expected to say where it is.
    package let marks: Bool
    /// The shell may never edit its line itself (ksh). bash does, so in line
    /// mode it still starts, and a question of its startup files isn't answered.
    package let staysInLines: Bool
    private var began: TimeInterval?
    private var readySince: TimeInterval?
    private var plainSince: TimeInterval?
    private var clearedAt: TimeInterval?
    /// The shell is at its prompt and its line is about to be typed: the
    /// person's keys wait behind it (`TerminalView.Untyped.held`), a moment.
    package private(set) var holdsKeys = false

    package init(bytes: Int, marks: Bool, staysInLines: Bool = false) {
        self.bytes = bytes
        self.marks = marks
        self.staysInLines = staysInLines
    }

    /// From the start: its minute begins anew.
    package var again: FirstLine { FirstLine(bytes: bytes, marks: marks, staysInLines: staysInLines) }

    /// From the start, for another line: its size is the new one's.
    package func again(bytes: Int) -> FirstLine { FirstLine(bytes: bytes, marks: marks, staysInLines: staysInLines) }

    package mutating func look(_ look: Look, at now: TimeInterval) -> Step {
        let start = began ?? now
        began = start
        // While the shell makes its new prompt too.
        holdsKeys = clearedAt.map { now - $0 < 2 * Self.settlesAfterClear } ?? false
        guard now - start < Self.limit else {
            holdsKeys = false
            return .giveUp
        }
        let keys = look.mode == .keys || look.mode == .editing
        // Its startup files behind it and nothing else in front: the prompt, where that can't be asked.
        let atPrompt = look.reported && (look.atPrompt ?? look.alone)
        let isPrompt = atPrompt || (!marks && !look.reported && look.mode == .editing && look.alone)
        if keys ? atPrompt || !look.reported : look.mode == nil && atPrompt {
            plainSince = nil
            let since = readySince ?? now
            readySince = since
            // Where the shell says nothing of itself, a question may be what reads the keys.
            if isPrompt && look.atPrompt != nil { holdsKeys = true }
            guard now - since >= steady(look, isPrompt: isPrompt) else { return .wait }
            guard look.typed else { return .type }
            // A program may be what reads them: its keys, and no ⌃C to it.
            guard isPrompt else { return .wait }
            readySince = nil
            clearedAt = now
            holdsKeys = true
            return .clear
        }
        readySince = nil
        guard look.mode == .lines, atPrompt || (staysInLines && !look.reported), bytes + 1 <= Self.lineModeHolds else {
            plainSince = nil
            return .wait
        }
        let since = plainSince ?? now
        plainSince = since
        return now - since >= Self.settlesInLineMode ? .typeOver : .wait
    }

    private func steady(_ look: Look, isPrompt: Bool) -> TimeInterval {
        if !look.reported, !isPrompt { return marks ? Self.settlesUnmarkedThough : Self.settlesUnmarked }
        // Not said to be at its prompt, or whether keys are read: a program the person started looks the same at first.
        if look.reported, look.atPrompt == nil || look.mode == nil { return Self.settlesUnmarked }
        return clearedAt != nil ? Self.settlesAfterClear : Self.settles
    }

    /// Whether Ghostty loads its integration into `shell` (a path), as its
    /// `shell-integration = detect` does: not into the bash macOS brings.
    package static func marks(shell: String, integration: String?) -> Bool {
        if integration == "none" { return false }
        switch (shell as NSString).lastPathComponent {
        case "zsh", "fish", "elvish", "nu": return true
        case "bash": return shell != "/bin/bash"
        default: return false
        }
    }

    /// Whether `shell`, which says nothing of itself, may take its lines from a terminal in line mode.
    package static func staysInLines(shell: String, marks: Bool) -> Bool {
        !marks && !["bash", "zsh"].contains((shell as NSString).lastPathComponent)
    }

    // MARK: Words

    package static let notTyped = "Not typed: no prompt in a minute"

    package static func help(_ line: String) -> String {
        let shown = line.count > 120 ? line.prefix(119) + "…" : line[...]
        return
            "Overterm types “\(shown)” here once the shell waits for a command. It showed no prompt for a minute: its startup files may be waiting for an answer, or another program is in front. Try Again types it as soon as there is a prompt."
    }
}

extension TerminalView {
    /// The pane's first line until it is typed (`FirstLine`).
    package struct Untyped {
        package let line: String
        /// Return follows it; else it is left at the prompt for the person.
        let runs: Bool
        var state: FirstLine
        var typed = false
        /// Keys the person pressed as the line was about to go in: typed after it.
        var held: [(event: ghostty_input_key_s, text: String?)] = []
        /// No prompt came: it waits for Try Again.
        package internal(set) var gaveUp = false

        /// A key went in. Once it was given up the person is at the prompt, or
        /// answers what kept it: a Return leaves nothing on that line.
        mutating func noteKey(_ keycode: UInt32) {
            typed = !(gaveUp && [0x24, 0x4C].contains(keycode))  // kVK_Return, kVK_ANSI_KeypadEnter
        }
    }

    package static let firstLineLooksEvery: Duration = .milliseconds(50)

    /// Types `text` once the shell waits for a line; a newline at its end is
    /// Return. One place for every pane's.
    func typeOnceReady(_ text: String) {
        let runs = text.hasSuffix("\n")
        let line = runs ? String(text.dropLast()) : text
        guard !line.isEmpty, surface != nil else { return }
        let marks = FirstLine.marks(shell: Self.paneShell, integration: GhosttyRuntime.shared.configWord("shell-integration"))
        untyped = Untyped(
            line: line, runs: runs,
            state: FirstLine(bytes: line.utf8.count, marks: marks, staysInLines: FirstLine.staysInLines(shell: Self.paneShell, marks: marks)))
        watchForPrompt()
    }

    /// Try Again on a pane whose first line wasn't typed. `line`: as it
    /// would be made now, where that is another.
    package func typeFirstLineAgain(as line: String? = nil) {
        guard let held = untyped, held.gaveUp else { return }
        // What is typed of a line there by now goes first, as at the start.
        let line = line ?? held.line
        untyped = Untyped(line: line, runs: held.runs, state: held.state.again(bytes: line.utf8.count), typed: held.typed)
        onFirstLine?()
        watchForPrompt()
    }

    /// Not wanted any more.
    package func forgetFirstLine() {
        guard untyped != nil else { return }
        promptWatch?.cancel()
        promptWatch = nil
        untyped = nil
        onFirstLine?()
    }

    private func watchForPrompt() {
        promptWatch?.cancel()
        promptWatch = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                guard let self, self.lookForPrompt() else { return }
                try? await Task.sleep(for: Self.firstLineLooksEvery)
            }
        }
    }

    /// One look; false when there is nothing more to look for.
    private func lookForPrompt() -> Bool {
        guard var waiting = untyped, let surface, !processExited else { return false }
        // Stopped by Suspend Tab: nothing happens in it, and its minute starts again.
        if isSuspended {
            untyped?.state = waiting.state.again
            return true
        }
        // Any other value answers the same whatever the pane does.
        let known = GhosttyRuntime.shared.configWord("confirm-close-surface") == "true"
        var look = FirstLine.Look(
            reported: shellReported, atPrompt: known ? !needsConfirmClose : nil, mode: terminalName.flatMap(Self.mode), typed: waiting.typed)
        // Asked only where the shell doesn't say it is at its prompt.
        if look.reported ? look.atPrompt == nil : look.mode == .editing { look.alone = shellIsAlone }
        let step = waiting.state.look(look, at: ProcessInfo.processInfo.systemUptime)
        switch step {
        case .wait:
            untyped = waiting
            if !waiting.state.holdsKeys { releaseHeldKeys() }
            return true
        case .clear:
            waiting.typed = false
            untyped = waiting
            Self.press(surface, keycode: 0x08, mods: GHOSTTY_MODS_CTRL, codepoint: 0x63)  // kVK_ANSI_C
            return true
        case .type, .typeOver:
            // Straight to the surface: a pane locked against typing is locked for what comes after.
            untyped = nil
            if step == .typeOver, waiting.typed { Self.press(surface, keycode: 0x20, mods: GHOSTTY_MODS_CTRL, codepoint: 0x75) }  // kVK_ANSI_U
            waiting.line.withCString { ghostty_surface_text(surface, $0, UInt(waiting.line.utf8.count)) }
            if waiting.runs { Self.press(surface, keycode: 0x24, mods: GHOSTTY_MODS_NONE, codepoint: 0x0D) }  // kVK_Return
            for key in waiting.held { deliver(key.event, text: key.text) }
            onFirstLine?()
            return false
        case .giveUp:
            waiting.gaveUp = true
            untyped = waiting
            releaseHeldKeys()
            onFirstLine?()
            return false
        }
    }

    /// The keys held for a line that isn't typed yet after all, where they were going.
    private func releaseHeldKeys() {
        guard let held = untyped?.held, !held.isEmpty else { return }
        untyped?.held = []
        for key in held { deliver(key.event, text: key.text) }
    }

    /// The shell a pane starts, as libghostty picks it: `$SHELL` where a
    /// terminal started the app, else the account's.
    static var paneShell: String {
        let environment = ProcessInfo.processInfo.environment
        if environment["TERM_PROGRAM"]?.isEmpty == false, let shell = environment["SHELL"], !shell.isEmpty { return shell }
        return Scrollback.loginShell
    }

    /// The pane's shell is in front and nothing it started with it: one read of
    /// the foreground group (`PROC_PGRP_ONLY`), microseconds.
    private var shellIsAlone: Bool {
        let kernel = LiveActivityKernel()
        guard let group = foregroundGroup, let members = kernel.groupMembers(group, limit: 2), members.count == 1 else { return false }
        return kernel.name(of: members[0]) == (Self.paneShell as NSString).lastPathComponent
    }

    /// How the terminal at `path` takes keys. Opened for the look alone —
    /// held open, the pane would never hear that its shell went.
    package nonisolated static func mode(ofTerminal path: String) -> FirstLine.Mode? {
        guard device(ofTerminal: path) != nil else { return nil }
        let terminal = open(path, O_RDONLY | O_NOCTTY | O_NONBLOCK | O_CLOEXEC)
        guard terminal >= 0 else { return nil }
        defer { Darwin.close(terminal) }
        var mode = termios()
        guard tcgetattr(terminal, &mode) == 0 else { return nil }
        let echoes = mode.c_lflag & tcflag_t(ECHO) != 0
        if mode.c_lflag & tcflag_t(ICANON) == 0 { return echoes || mode.c_iflag & tcflag_t(ICRNL) != 0 ? .keys : .editing }
        return echoes ? .lines : .secret
    }
}
