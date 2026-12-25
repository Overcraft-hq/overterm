import AppKit

/// A buffer shown against a base inline (EDIT-N2): what it is compared
/// with, the base's text once read, and the hunks for the buffer's
/// `version` they were cut from.
package struct InlineDiffState {
    package var base: InlineDiff.Base
    /// The base's text; nil while it is read, or when it can't be (`failure`).
    package var baseText: String?
    /// The base as the bar names it: "HEAD", "origin/main's merge base 1a2b3c4".
    package var baseName: String
    package var failure: String?
    package var hunks: [InlineDiffHunk] = []
    package var version = -1

    package init(base: InlineDiff.Base) {
        self.base = base
        baseName = base == .head ? "HEAD" : "the branch's base"
    }
}

/// The editor's inline diff (EDIT-N2), Zed's and VS Code's: the header's ±
/// shows the file against HEAD or the branch's merge base inside the text —
/// the base's removed lines in a gap the layout leaves above the line after
/// them (drawn, never in the buffer: it stays the file), the new lines
/// shaded, the gutter's bars beside both. Recounted a moment after each
/// edit with the gutter's `LineDiff`; ‹ › step through the changes; Revert
/// Hunk asks, then puts the change at the caret back as one undoable edit.
/// The base is read with `git show` through `Git.run`, once per turn-on or
/// base picked, and again when the file is reloaded.
extension EditorViewController {
    /// The header's ± (and `editor.inlineDiff`): on against HEAD, or off.
    package func toggleInlineDiff() {
        guard let buffer = active, canShowInlineDiff(buffer) else { return NSSound.beep() }
        buffer.inlineDiffOffered = false
        if buffer.inlineDiff != nil {
            buffer.inlineDiff = nil
            showInlineDiff()
        } else {
            buffer.inlineDiff = InlineDiffState(base: .head)
            readInlineBase(buffer)
        }
        updateInlineDiffBar()
    }

    /// The bar's Done (or the offer's Dismiss).
    package func closeInlineDiffBar() {
        guard let buffer = active else { return }
        if buffer.inlineDiffOffered {
            buffer.inlineDiffOffered = false
            updateInlineDiffBar()
        } else if buffer.inlineDiff != nil {
            toggleInlineDiff()
        }
    }

    /// HEAD or the branch's base, read again.
    package func setInlineDiffBase(_ base: InlineDiff.Base) {
        guard let buffer = active, buffer.inlineDiff?.base != base else { return }
        buffer.inlineDiff = InlineDiffState(base: base)
        showInlineDiff()
        readInlineBase(buffer)
        updateInlineDiffBar()
    }

    /// A file on disk with its text shown: not a pane's output, a
    /// comparison, or a file that couldn't be read.
    func canShowInlineDiff(_ buffer: EditorBuffer) -> Bool {
        buffer.url != nil && !buffer.document.isVirtual && buffer.document.unavailable == nil && buffer.resourcePart == nil
    }

    /// The base's text for the file, by `git show` in its folder.
    func readInlineBase(_ buffer: EditorBuffer) {
        guard let url = buffer.url, let base = buffer.inlineDiff?.base else { return }
        let folder = url.deletingLastPathComponent()
        let path = "./" + url.lastPathComponent
        Task { @MainActor [weak self, weak buffer] in
            let read = await Self.readInlineBase(base, path: path, in: folder)
            guard let self, let buffer, buffer.inlineDiff?.base == base else { return }
            buffer.inlineDiff?.baseName = read.name
            buffer.inlineDiff?.failure = read.failure
            buffer.inlineDiff?.baseText = read.text
            if read.text != nil { self.computeInlineDiff(buffer) } else if buffer === self.active { self.updateInlineDiffBar() }
        }
    }

    /// What `base` has at `path` (relative to `folder`): its text — empty
    /// for a file it doesn't have —, its name, or why there is none.
    nonisolated static func readInlineBase(_ base: InlineDiff.Base, path: String, in folder: URL) async -> (
        text: String?, name: String, failure: String?
    ) {
        guard (try? await Git.run(["rev-parse", "--show-toplevel"], in: folder)) != nil else {
            return (nil, "HEAD", "Not in a git repository.")
        }
        guard let head = try? await Git.run(["rev-parse", "--verify", "-q", "HEAD"], in: folder),
            !head.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else { return (nil, "HEAD", "No commit yet to compare with.") }
        var commit = "HEAD"
        var name = "HEAD"
        if base == .mergeBase {
            let root = ((try? await Git.run(["rev-parse", "--show-toplevel"], in: folder)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            guard let comparison = await DiffModel.branchComparison(in: URL(fileURLWithPath: root)) else {
                return (nil, "the branch's base", "No base branch to compare with: this is the base branch, or it has none.")
            }
            commit = comparison.mergeBase
            name = "\(comparison.base)'s merge base \(comparison.mergeBase.prefix(7))"
        }
        // A file the commit doesn't have: every line is new.
        let text = (try? await Git.run(["show", "\(commit):\(path)"], in: folder, timeout: 10, outputLimit: 16 * 1024 * 1024)) ?? ""
        return (text, name, nil)
    }

    /// An edit: the hunks recounted a moment later.
    func scheduleInlineDiff(_ buffer: EditorBuffer) {
        guard buffer.inlineDiff?.baseText != nil else { return }
        pendingInlineDiff?.cancel()
        let work = DispatchWorkItem { [weak self, weak buffer] in
            MainActor.assumeIsolated {
                guard let self, let buffer else { return }
                self.computeInlineDiff(buffer)
            }
        }
        pendingInlineDiff = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3, execute: work)
    }

    /// The hunks for the text now, cut off the main thread.
    func computeInlineDiff(_ buffer: EditorBuffer) {
        guard let base = buffer.inlineDiff?.baseText else { return }
        let current = buffer.storage.string
        let version = buffer.version
        Task.detached(priority: .userInitiated) {
            let hunks = InlineDiff.hunks(base: base, current: current)
            await MainActor.run { [weak self] in
                guard let self, buffer.version == version, buffer.inlineDiff?.baseText == base else { return }
                buffer.inlineDiff?.hunks = hunks
                buffer.inlineDiff?.version = version
                if buffer === self.active {
                    self.showInlineDiff()
                    self.updateInlineDiffBar()
                }
            }
        }
    }

    /// The hunks for exactly the text now — counted here if the last
    /// count was of an older one (Revert Hunk acts on what is shown now).
    func currentInlineHunks(_ buffer: EditorBuffer) -> [InlineDiffHunk] {
        guard var state = buffer.inlineDiff, let base = state.baseText else { return [] }
        if state.version != buffer.version {
            state.hunks = InlineDiff.hunks(base: base, current: buffer.storage.string)
            state.version = buffer.version
            buffer.inlineDiff = state
        }
        return state.hunks
    }

    /// The active buffer's hunks laid into the text view: the gaps, the shades.
    package func showInlineDiff() {
        guard isViewLoaded else { return }
        var blocks: [CodeTextView.InlineDiffBlock] = []
        if let buffer = active, let state = buffer.inlineDiff, state.baseText != nil, state.version == buffer.version {
            let text = buffer.storage.string as NSString
            let starts = LineIndex.starts(of: text)
            blocks = state.hunks.map { hunk in
                let start = InlineDiff.offset(ofLine: hunk.lines.lowerBound, starts: starts, length: text.length)
                let end = InlineDiff.offset(ofLine: hunk.lines.upperBound, starts: starts, length: text.length)
                return .init(anchor: start, removed: hunk.removed, added: NSRange(location: start, length: end - start))
            }
        }
        guard blocks != textView.inlineDiff else { return }
        textView.inlineDiff = blocks
        if let layout = textView.layoutManager {
            layout.invalidateLayout(forCharacterRange: NSRange(location: 0, length: (textView.string as NSString).length), actualCharacterRange: nil)
        }
        textView.sizeToFit()
        textView.needsDisplay = true
        gutter.needsDisplay = true
    }

    private var caretLine: Int {
        let text = textView.string as NSString
        return LineIndex.line(of: min(textView.selectedRange().location, text.length), in: LineIndex.starts(of: text)) - 1
    }

    /// The change the bar acts on: at the caret, else the next below.
    package var currentInlineHunk: Int? {
        guard let buffer = active, buffer.inlineDiff != nil else { return nil }
        return InlineDiff.current(atLine: caretLine, in: buffer.inlineDiff?.hunks ?? [])
    }

    package func updateInlineDiffBar() {
        guard isViewLoaded else { return }
        let buffer = active
        // A 3D file drawn has no lines to compare: only its text does.
        let isDrawn = buffer.map { if $0.showsPreview, case .model = $0.fileKind { true } else { false } } ?? false
        let available = !isDrawn && (buffer.map(canShowInlineDiff) ?? false)
        header.setInlineDiff(available: available, showing: available && buffer?.inlineDiff != nil)
        var show = false
        if let buffer, available, let state = buffer.inlineDiff {
            show = true
            let message: String
            if let failure = state.failure {
                message = failure
            } else if state.baseText == nil {
                message = "Reading \(state.baseName)…"
            } else {
                message = InlineDiff.message(current: currentInlineHunk, count: state.hunks.count, against: state.baseName)
            }
            inlineDiffBar.show(
                message: message, base: state.base, count: state.failure == nil ? state.hunks.count : 0,
                canRevert: !buffer.isReadOnly && state.baseText != nil)
        } else if let buffer, available, buffer.inlineDiffOffered {
            show = true
            inlineDiffBar.offer(name: buffer.name)
        }
        guard inlineDiffBar.isHidden == show else { return }
        inlineDiffBar.isHidden = !show
        inlineDiffBarHeight.constant = show ? EditorInlineDiffBar.height : 0
    }

    /// What Next/Previous Change and Revert Hunk act on: the inline diff's
    /// hunks while it shows, else the gutter's against HEAD (EDIT-G10) —
    /// the base the gutter already read, no second git call. Nil: nothing
    /// to compare with (no commit has the file, or the gutter is off).
    package func changeHunks(_ buffer: EditorBuffer) -> (hunks: [InlineDiffHunk], base: String, baseName: String)? {
        if let state = buffer.inlineDiff, let base = state.baseText { return (currentInlineHunks(buffer), base, state.baseName) }
        guard buffer.inlineDiff == nil, let base = buffer.gitBase else { return nil }
        return (InlineDiff.hunks(base: base, current: buffer.storage.string), base, InlineDiff.Base.head.title)
    }

    /// The caret to the previous or next change, round the file.
    package func stepInlineDiff(forward: Bool) {
        guard let buffer = active, let hunks = changeHunks(buffer)?.hunks else { return NSSound.beep() }
        guard let index = InlineDiff.step(fromLine: caretLine, forward: forward, in: hunks) else { return NSSound.beep() }
        let text = textView.string as NSString
        let starts = LineIndex.starts(of: text)
        let start = InlineDiff.offset(ofLine: hunks[index].lines.lowerBound, starts: starts, length: text.length)
        reveal(NSRange(location: start, length: 0), flash: false)
        updateInlineDiffBar()
    }

    /// Revert Hunk: asked, then the change at the caret put back as the
    /// base has it — one edit, ⌘Z brings it back. The file isn't saved.
    package func revertInlineHunk() {
        guard let buffer = active, let hunks = changeHunks(buffer)?.hunks,
            let index = InlineDiff.current(atLine: caretLine, in: hunks)
        else { return NSSound.beep() }
        revertHunk(hunks[index])
    }

    /// `hunk` reverted, asked first: Revert Hunk's, and the gutter's
    /// popover's (EDIT-G10).
    package func revertHunk(_ hunk: InlineDiffHunk) {
        guard let buffer = active, !buffer.isReadOnly, textView.isEditable, let source = changeHunks(buffer) else { return NSSound.beep() }
        let base = source.base
        let version = buffer.version
        let question = InlineDiff.revertQuestion(hunk, against: source.baseName)
        let ask = askInlineRevert ?? { [weak self] title, detail, answer in self?.askRevertSheet(title: title, detail: detail, answer: answer) }
        ask(question.title, question.detail) { [weak self, weak buffer] yes in
            guard yes, let self, let buffer, buffer === self.active, buffer.version == version,
                let edit = InlineDiff.revert(hunk, base: base, in: self.textView.string as NSString)
            else { return }
            self.textView.breakUndoCoalescing()
            self.apply(edit)
            self.textView.breakUndoCoalescing()
            _ = self.currentInlineHunks(buffer)
            self.showInlineDiff()
            self.updateInlineDiffBar()
        }
    }

    private func askRevertSheet(title: String, detail: String, answer: @escaping (Bool) -> Void) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.addButton(withTitle: "Revert")
        alert.addButton(withTitle: "Cancel")
        if let window = view.window {
            alert.beginSheetModal(for: window) { answer($0 == .alertFirstButtonReturn) }
        } else {
            answer(alert.runModal() == .alertFirstButtonReturn)
        }
    }
}
