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
            conflictBar.show(current: currentConflict, hunks: conflictHunks, canMarkResolved: conflicted)
        }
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
}
