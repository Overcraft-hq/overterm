import AppKit

/// Resolving a merge's conflicts in the file itself (GIT-N5): the
/// markers read from the buffer's text, each conflict's lines shaded, the
/// bar over the file — Accept Ours / Theirs / Both as one undoable edit,
/// the previous and next conflict, Mark Resolved once none is left.
extension EditorViewController {
    /// The active buffer's markers read again, its shades and the bar.
    package func updateConflicts() {
        guard isViewLoaded else { return }
        let text = textView.string as NSString
        let hunks = active?.document.unavailable == nil ? ConflictHunks.parse(text) : []
        if hunks != conflictHunks { conflictHunks = hunks }
        var shades: [CodeTextView.ConflictShade] = []
        for hunk in hunks {
            shades += hunk.markers.map { .init(range: $0, part: .marker) }
            shades.append(.init(range: hunk.ours, part: .ours))
            if let base = hunk.base { shades.append(.init(range: base, part: .base)) }
            shades.append(.init(range: hunk.theirs, part: .theirs))
        }
        textView.conflictShades = shades.filter { $0.range.length > 0 }
        updateConflictBar()
    }

    /// Whether git holds the active file in conflict.
    package var activeIsConflicted: Bool {
        guard let url = active?.url, active?.document.isVirtual == false else { return false }
        return isConflicted?(url) ?? false
    }

    /// The conflict the bar acts on: at the caret, else the next below it.
    package var currentConflict: Int? {
        ConflictHunks.current(at: textView.selectedRange().location, in: conflictHunks)
    }

    package func updateConflictBar() {
        guard isViewLoaded else { return }
        let conflicted = activeIsConflicted
        let show = !conflictHunks.isEmpty || conflicted
        if show {
            conflictBar.show(current: currentConflict, hunks: conflictHunks, canMarkResolved: conflicted, panesShown: active?.showsConflictPanes == true)
        }
        updateConflictPanes()
        guard conflictBar.isHidden == show else { return }
        conflictBar.isHidden = !show
        conflictBarHeight.constant = show ? EditorConflictBar.height : 0
    }

    /// The caret to the previous or next conflict, round the file.
    package func stepConflict(forward: Bool) {
        guard let index = ConflictHunks.step(from: textView.selectedRange().location, forward: forward, in: conflictHunks) else {
            return NSSound.beep()
        }
        showConflict(index)
    }

    private func showConflict(_ index: Int) {
        let hunk = conflictHunks[index]
        let caret = NSRange(location: hunk.range.location, length: 0)
        textView.setSelectedRange(caret)
        reveal(hunk.range, flash: false)
        updateConflictBar()
    }

    /// The conflict at the caret replaced by `choice`'s lines — one edit,
    /// undone by ⌘Z — then the caret on to the next one left.
    package func acceptConflict(_ choice: ConflictHunk.Choice) {
        guard let buffer = active, !buffer.isReadOnly, let index = currentConflict else { return NSSound.beep() }
        let hunk = conflictHunks[index]
        textView.breakUndoCoalescing()
        apply(ConflictHunks.resolve(hunk, choice, in: textView.string as NSString))
        textView.breakUndoCoalescing()
        updateConflicts()
        if let next = currentConflict { showConflict(next) }
    }

    /// Saved, then staged — what `git add` says of a conflict. Refused
    /// while markers are left; a save that doesn't finish (it asks first)
    /// stages nothing.
    package func markConflictResolved() {
        guard let buffer = active, let url = buffer.url, activeIsConflicted, conflictHunks.isEmpty else { return NSSound.beep() }
        if buffer.document.isDirty { save(buffer, overwriting: false, formatted: true) }
        guard !buffer.document.isDirty else { return }
        onMarkConflictResolved?(url)
    }

    // MARK: Three panes

    /// The bar's Three Panes (and `editor.conflictPanes`): ours on the left
    /// of the result, theirs on its right — or the file alone again.
    package func toggleConflictPanes() {
        guard let buffer = active, buffer.showsConflictPanes || !conflictHunks.isEmpty else { return NSSound.beep() }
        buffer.showsConflictPanes.toggle()
        updateConflictBar()
    }

    /// The sides laid out beside the text while the buffer asks and has
    /// conflicts left — with none, the file alone again; each side's text
    /// cut from the buffer once a version, the conflict at the caret shaded
    /// and scrolled to in both.
    package func updateConflictPanes() {
        guard isViewLoaded, let oursPane, let theirsPane else { return }
        guard let buffer = active else { return setConflictPanes(shown: false) }
        if buffer.showsConflictPanes, conflictHunks.isEmpty {
            // Every conflict taken: the result is the file.
            buffer.showsConflictPanes = false
        }
        let shown = buffer.showsConflictPanes && !conflictHunks.isEmpty
        setConflictPanes(shown: shown)
        guard shown else { return }
        let sides: (ours: (text: String, ranges: [NSRange]), theirs: (text: String, ranges: [NSRange]))
        if let cache = conflictSidesCache, cache.version == buffer.version {
            sides = (cache.ours, cache.theirs)
        } else {
            let text = textView.string as NSString
            sides = (ConflictSides.text(.ours, of: text, hunks: conflictHunks), ConflictSides.text(.theirs, of: text, hunks: conflictHunks))
            conflictSidesCache = (buffer.version, sides.ours, sides.theirs)
        }
        let current = currentConflict
        let first = current.flatMap { conflictHunks.indices.contains($0) ? conflictHunks[$0] : nil } ?? conflictHunks.first
        let font = textView.font ?? Self.font
        let accepting = !buffer.isReadOnly
        oursPane.show(text: sides.ours.text, ranges: sides.ours.ranges, current: current, label: first?.oursLabel, font: font, accepting: accepting)
        theirsPane.show(
            text: sides.theirs.text, ranges: sides.theirs.ranges, current: current, label: first?.theirsLabel, font: font, accepting: accepting)
    }

    private func setConflictPanes(shown: Bool) {
        guard oursPane.isHidden == shown else { return }
        oursPane.isHidden = !shown
        theirsPane.isHidden = !shown
        if shown {
            NSLayoutConstraint.deactivate(singlePaneConstraints)
            NSLayoutConstraint.activate(threePaneConstraints)
        } else {
            NSLayoutConstraint.deactivate(threePaneConstraints)
            NSLayoutConstraint.activate(singlePaneConstraints)
            conflictSidesCache = nil
        }
    }

    /// Whether the three panes are on screen.
    package var showsConflictPanes: Bool { oursPane?.isHidden == false }
}
