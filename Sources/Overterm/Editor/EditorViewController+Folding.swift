import AppKit

/// Code folding (EDIT-N10), Zed's way: a range collapses to its header
/// line and a "⋯", its other lines laid out as nothing (`EditorFolds`,
/// read by `EditorLineHeight`) — the buffer's text never changes. What
/// folds is `CodeFolding`'s: tree-sitter, then a language server's
/// ranges, then the indentation. A caret, a find or a jump into a fold
/// unfolds it; so does an edit inside it.
extension EditorViewController {
    /// Whether `buffer` folds: its text is what shows — not a preview, a
    /// request, a file's view — and it is not a note's Live Preview, whose
    /// headings fold their own way.
    package func foldingApplies(to buffer: EditorBuffer) -> Bool {
        guard buffer.document.unavailable == nil, !buffer.livePreview else { return false }
        return !scrollView.isHidden && preview.isHidden && requestHost.isHidden && fileHost.isHidden
    }

    // MARK: What folds

    /// The ranges `buffer` can fold now, then `done` on the main queue —
    /// at once when they were read for this text.
    package func withFoldRanges(_ buffer: EditorBuffer, _ done: @escaping @MainActor ([FoldRange]) -> Void) {
        if let cached = buffer.foldRanges, cached.version == buffer.version { return done(cached.ranges) }
        requestServerFolds(buffer)
        // The tree hears of the edits so far first: the ranges are this text's.
        buffer.flushEdits()
        let tabWidth = Settings.shared.editorTabSize
        guard let syntax = buffer.syntax else {
            let ranges = mergedFolds(buffer, tree: nil, tabWidth: tabWidth)
            buffer.foldRanges = (buffer.version, ranges)
            return done(ranges)
        }
        syntax.foldRanges { [weak self, weak buffer] version, tree in
            MainActor.assumeIsolated {
                guard let self, let buffer else { return }
                let ranges = self.mergedFolds(buffer, tree: tree, tabWidth: tabWidth)
                if version == buffer.version { buffer.foldRanges = (version, ranges) }
                done(ranges)
            }
        }
    }

    private func mergedFolds(_ buffer: EditorBuffer, tree: [FoldRange]?, tabWidth: Int) -> [FoldRange] {
        let text = buffer.storage.string as NSString
        let server = buffer.serverFoldRanges.flatMap { $0.version == buffer.version ? $0.ranges : nil } ?? []
        return CodeFolding.merge(tree: tree, server: server) {
            CodeFolding.indentation(in: text, lineStarts: LineIndex.starts(of: text), tabWidth: tabWidth)
        }
    }

    /// The server's ranges for this text, where it offers them: asked once
    /// a version, merged in when they come.
    private func requestServerFolds(_ buffer: EditorBuffer) {
        guard buffer.serverOpen, buffer.serverFoldsAsked != buffer.version, let url = buffer.url, let server = server(for: buffer),
            server.capabilities?.foldingRange == true
        else { return }
        buffer.serverFoldsAsked = buffer.version
        flushServerChange(buffer)
        let version = buffer.version
        Task { [weak self, weak buffer] in
            let raw = (try? await server.foldingRanges(url)) ?? []
            guard let self, let buffer, buffer.version == version, !raw.isEmpty else { return }
            let text = buffer.storage.string as NSString
            buffer.serverFoldRanges = (
                version,
                CodeFolding.serverRanges(
                    raw.map { (start: $0.startLine, end: $0.endLine) }, in: text, lineStarts: LineIndex.starts(of: text),
                    tabWidth: Settings.shared.editorTabSize)
            )
            buffer.foldRanges = nil
            if buffer === self.active, self.gutter.hovering { self.refreshGutterFolds() }
        }
    }

    /// The gutter's chevrons, for the text now: asked while the pointer is
    /// over the gutter, and after each edit while it stays.
    package func refreshGutterFolds() {
        guard let buffer = active, foldingApplies(to: buffer) else {
            gutter.foldable = []
            return
        }
        withFoldRanges(buffer) { [weak self, weak buffer] ranges in
            guard let self, let buffer, buffer === self.active else { return }
            self.gutter.foldable = ranges
        }
    }

    // MARK: Folding and unfolding

    /// Whether `range` is folded in `buffer`.
    private func isFolded(_ range: FoldRange, in buffer: EditorBuffer, lineStarts: [Int]) -> Bool {
        guard let hidden = CodeFolding.hiddenRange(of: range, lineStarts: lineStarts, length: buffer.storage.length) else { return false }
        return buffer.folds.folds.contains(hidden)
    }

    /// Folds `ranges` of `buffer`: a caret inside one goes to the end of
    /// its outermost header line first, never left hidden.
    package func fold(_ ranges: [FoldRange], in buffer: EditorBuffer) {
        let text = buffer.storage.string as NSString
        let starts = LineIndex.starts(of: text)
        let hidden = ranges.compactMap { CodeFolding.hiddenRange(of: $0, lineStarts: starts, length: text.length) }
            .filter { !buffer.folds.folds.contains($0) }
        guard !hidden.isEmpty else { return }
        if buffer === active {
            let selections = textView.selectedRanges.map(\.rangeValue)
            var moved = false
            let kept = selections.map { selection -> NSRange in
                let around = hidden.filter { Self.isInside(selection, $0) }
                guard let outer = around.min(by: { $0.location < $1.location }) else { return selection }
                moved = true
                return NSRange(location: outer.location - 1, length: 0)
            }
            if moved {
                var unique: [NSRange] = []
                for range in kept where !unique.contains(range) { unique.append(range) }
                textView.selectedRanges = unique.map { NSValue(range: $0) }
            }
        }
        for range in hidden { buffer.folds.add(range) }
        buffer.relayout(hidden)
        foldsChanged()
    }

    /// Unfolds the folds hiding `hidden` (their characters).
    package func unfold(_ hidden: [NSRange], in buffer: EditorBuffer) {
        guard !hidden.isEmpty else { return }
        buffer.folds.remove(hidden)
        buffer.relayout(hidden)
        foldsChanged()
    }

    private func foldsChanged() {
        textView.needsDisplay = true
        gutter.needsDisplay = true
        updateSticky(force: true)
    }

    /// Whether a selection's caret or either end is inside `fold` — a place no one can see.
    private static func isInside(_ selection: NSRange, _ fold: NSRange) -> Bool {
        let start = selection.location >= fold.location && selection.location < NSMaxRange(fold)
        let end = selection.length > 0 && NSMaxRange(selection) > fold.location && NSMaxRange(selection) < NSMaxRange(fold)
        return start || end
    }

    /// The selection moved into a fold — a find, Go to Definition, a
    /// problem, a key: that fold and any around it open, and the selection
    /// is scrolled to once they have.
    package func revealFoldsAtSelection() {
        guard let buffer = active, !buffer.folds.isEmpty else { return }
        let selections = textView.selectedRanges.map(\.rangeValue)
        let inside = buffer.folds.folds.filter { fold in selections.contains { Self.isInside($0, fold) } }
        guard !inside.isEmpty else { return }
        unfold(inside, in: buffer)
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.active === buffer else { return }
                self.textView.scrollRangeToVisible(self.textView.selectedRange())
            }
        }
    }

    /// The carets' lines, 0-based.
    private var caretLines: [Int] {
        let text = textView.string as NSString
        let starts = LineIndex.starts(of: text)
        var lines: [Int] = []
        for selection in textView.selectedRanges.map(\.rangeValue) {
            let line = LineIndex.line(of: min(selection.location, text.length), in: starts) - 1
            if !lines.contains(line) { lines.append(line) }
        }
        return lines
    }

    /// The folds whose header is `line` (0-based).
    private func folds(headedBy line: Int, in buffer: EditorBuffer, lineStarts: [Int]) -> [NSRange] {
        guard line + 1 < lineStarts.count else { return [] }
        let start = lineStarts[line + 1]
        return buffer.folds.folds.filter { $0.location == start }
    }

    /// Fold (⌥⌘[): the innermost range around each caret's line not
    /// folded yet — on a folded header, the one around it.
    package func foldAtCarets() {
        guard let buffer = active, foldingApplies(to: buffer) else { return }
        let lines = caretLines
        withFoldRanges(buffer) { [weak self, weak buffer] ranges in
            guard let self, let buffer, buffer === self.active else { return }
            let starts = LineIndex.starts(of: buffer.storage.string as NSString)
            let open = ranges.filter { !self.isFolded($0, in: buffer, lineStarts: starts) }
            let chosen = lines.compactMap { CodeFolding.innermost(containing: $0, in: open) }
            if chosen.isEmpty { NSSound.beep() }
            self.fold(chosen, in: buffer)
        }
    }

    /// Unfold (⌥⌘]): the folds headed by the carets' lines.
    package func unfoldAtCarets() {
        guard let buffer = active else { return }
        let starts = LineIndex.starts(of: buffer.storage.string as NSString)
        let headed = caretLines.flatMap { folds(headedBy: $0, in: buffer, lineStarts: starts) }
        if headed.isEmpty { NSSound.beep() }
        unfold(headed, in: buffer)
    }

    /// vim's `za`: unfold the caret's folded header, else fold around it.
    package func toggleFoldAtCarets() {
        guard let buffer = active else { return }
        let starts = LineIndex.starts(of: buffer.storage.string as NSString)
        let headed = caretLines.flatMap { folds(headedBy: $0, in: buffer, lineStarts: starts) }
        if headed.isEmpty { foldAtCarets() } else { unfold(headed, in: buffer) }
    }

    /// A press on the gutter's chevron at `line`: its fold opens, or the range it heads folds.
    package func toggleFold(atLine line: Int) {
        guard let buffer = active, foldingApplies(to: buffer) else { return }
        let starts = LineIndex.starts(of: buffer.storage.string as NSString)
        let headed = folds(headedBy: line, in: buffer, lineStarts: starts)
        if !headed.isEmpty { return unfold(headed, in: buffer) }
        withFoldRanges(buffer) { [weak self, weak buffer] ranges in
            guard let self, let buffer, buffer === self.active, let range = ranges.first(where: { $0.start == line }) else { return }
            self.fold([range], in: buffer)
        }
    }

    /// Fold All, or Fold Level N: every range, or those N deep, but the
    /// ones around a caret.
    package func foldAll(level: Int? = nil) {
        guard let buffer = active, foldingApplies(to: buffer) else { return }
        let lines = caretLines
        withFoldRanges(buffer) { [weak self, weak buffer] ranges in
            guard let self, let buffer, buffer === self.active else { return }
            var chosen = ranges
            if let level {
                let levels = CodeFolding.levels(of: ranges)
                chosen = zip(ranges, levels).filter { $0.1 == level && !lines.contains(where: $0.0.contains(line:)) }.map(\.0)
            }
            self.fold(chosen, in: buffer)
        }
    }

    /// Unfold All.
    package func unfoldAll() {
        guard let buffer = active else { return }
        unfold(buffer.folds.folds, in: buffer)
    }

    /// A click on a fold's "⋯".
    package func codeTextView(_ view: CodeTextView, unfold fold: NSRange) {
        guard let buffer = active else { return }
        unfold([fold], in: buffer)
        // The caret where the fold was: at its header's end.
        textView.setSelectedRange(NSRange(location: max(0, fold.location - 1), length: 0))
    }

    /// vim's z commands.
    package func fold(_ request: VimFold) {
        switch request {
        case .toggle: toggleFoldAtCarets()
        case .close: foldAtCarets()
        case .open: unfoldAtCarets()
        case .closeAll: foldAll()
        case .openAll: unfoldAll()
        }
    }

    /// The lines a person sees: the text's, less the folded — a scenario's.
    package var shownLineCount: Int {
        let text = textView.string as NSString
        let starts = LineIndex.starts(of: text)
        let rows = FoldedRows(runs: textView.folds?.hidden ?? [], lineStarts: starts)
        return starts.count - rows.hidden.reduce(0) { $0 + $1.count }
    }
}
