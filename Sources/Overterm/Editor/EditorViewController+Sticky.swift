import AppKit

/// What the sticky headers last read and showed, so a scroll that changes
/// nothing does nothing.
package struct EditorStickyState {
    /// The blocks, and the text they were read from.
    var scopes: [StickyScroll.Scope] = []
    var scopesKey: Key?
    /// What is shown, and where.
    var shown = StickyScroll.Pinned()
    var shownKey: Shown?
    var limit = 0

    struct Key: Equatable {
        let buffer: ObjectIdentifier
        let version: Int
        /// The gutter's count of the lines the blocks were read with.
        let counted: Int
        let tabWidth: Int
    }

    struct Shown: Equatable {
        let key: Key
        let frame: NSRect
        let textX: CGFloat
        let gutter: CGFloat
        let rowHeight: CGFloat
    }
}

/// Sticky headers (EDIT-N10): the header lines of the blocks the top of
/// the text is inside stay over it while it scrolls. Which lines is
/// `StickyScroll`'s (pure, by indentation); this is when they are read
/// again, where the view over the text goes, and a press on one.
extension EditorViewController {
    /// Whether `buffer` gets them: code and data in a language the editor
    /// knows, as text. Not prose (Markdown, a note's Live Preview), not a
    /// file shown as something else (a preview, a request, a drawing), and
    /// not the editor embedded in a page, whose own bar lies over the text.
    package func stickyApplies(to buffer: EditorBuffer) -> Bool {
        guard Settings.shared.editorStickyScroll, !embedded else { return false }
        guard let language = buffer.language, language.id != "markdown" else { return false }
        guard !buffer.livePreview, !buffer.isNote, buffer.document.unavailable == nil else { return false }
        return !scrollView.isHidden && preview.isHidden && requestHost.isHidden && fileHost.isHidden
    }

    /// The blocks of the active buffer, read again only when its text changed.
    private func stickyScopes(of buffer: EditorBuffer) -> [StickyScroll.Scope] {
        let key = EditorStickyState.Key(buffer: ObjectIdentifier(buffer), version: buffer.version, counted: gutter.lineCounts, tabWidth: Settings.shared.editorTabSize)
        if sticky.scopesKey == key { return sticky.scopes }
        let text = textView.string as NSString
        let starts = gutter.lineStarts
        // The gutter's line starts are the text's as of its last count: one
        // edit behind, they wait for the count (the flush asks again).
        guard starts.count <= StickyScroll.maxLines, (starts.last ?? 0) <= text.length else { return [] }
        sticky.scopes = StickyScroll.scopes(in: text, lineStarts: starts, tabWidth: key.tabWidth, dashItems: buffer.language?.id == "yaml")
        sticky.scopesKey = key
        return sticky.scopes
    }

    /// Where the text showing starts, in the text view: under what the
    /// scroll view lays over the clip view's top — a find bar is a content
    /// inset there, the clip view's bounds reaching under it.
    package var stickyVisibleTop: CGFloat { scrollView.contentView.bounds.minY + scrollView.contentView.contentInsets.top }

    /// Scrolls so the text showing starts at `y` (the text view's).
    private func scrollSticky(toTop y: CGFloat) {
        let clip = scrollView.contentView
        let inset = clip.contentInsets.top
        clip.scroll(to: NSPoint(x: clip.bounds.minX, y: max(-inset, y - inset)))
        scrollView.reflectScrolledClipView(clip)
    }

    /// Scrolls line `line` to `rows` rows under the top. Far text is laid
    /// out only once it shows, its place a guess until then: asked again
    /// after the scroll, until it stays.
    private func scrollSticky(line: Int, rowsUnderTop rows: CGFloat) {
        let starts = gutter.lineStarts
        guard starts.indices.contains(line) else { return }
        for _ in 0..<3 {
            let y = textView.lineRect(at: starts[line]).minY - rows * lineHeight.height
            if abs(stickyVisibleTop - y) < 0.5 { break }
            scrollSticky(toTop: y)
        }
    }

    /// The viewport's top as a 0-based line and how far into it the text
    /// is scrolled, and the line's height.
    private func stickyTop() -> Double? {
        guard let layout = textView.layoutManager, let container = textView.textContainer else { return nil }
        let rowHeight = lineHeight.height
        guard rowHeight > 0 else { return nil }
        let visibleTop = stickyVisibleTop
        let origin = textView.textContainerOrigin
        let text = textView.string as NSString
        guard text.length > 0, visibleTop > origin.y else { return nil }
        let glyphs = layout.glyphRange(forBoundingRect: NSRect(x: 0, y: visibleTop - origin.y, width: 1, height: 1), in: container)
        guard glyphs.location != NSNotFound, glyphs.location < layout.numberOfGlyphs else { return nil }
        let character = layout.characterIndexForGlyph(at: glyphs.location)
        let starts = gutter.lineStarts
        let line = LineIndex.line(of: min(character, text.length), in: starts) - 1
        guard starts.indices.contains(line) else { return nil }
        // The line's first row: a wrapped line counts as scrolled past by
        // its first row alone.
        let rect = textView.lineRect(at: starts[line])
        let fraction = min(0.999, max(0, Double((visibleTop - rect.minY) / max(1, rect.height))))
        return Double(line) + fraction
    }

    /// Brings the pinned lines up to date with the scroll and the text.
    /// `force`: their colours or the layout may have changed under the
    /// same lines.
    package func updateSticky(force: Bool = false) {
        guard isViewLoaded, let header = stickyHeader else { return }
        guard let buffer = active, stickyApplies(to: buffer) else { return hideSticky() }
        let scopes = stickyScopes(of: buffer)
        let rowHeight = lineHeight.height
        guard !scopes.isEmpty, rowHeight > 0, let top = stickyTop() else { return hideSticky() }
        sticky.limit = StickyScroll.limit(rows: Int((scrollView.contentView.bounds.height - scrollView.contentView.contentInsets.top) / rowHeight))
        let pinned = StickyScroll.pinned(scopes: scopes, top: top, limit: sticky.limit)
        guard !pinned.lines.isEmpty, let key = sticky.scopesKey else { return hideSticky() }
        let offset = (CGFloat(pinned.lastOffset) * rowHeight).rounded()
        let height = EditorStickyHeaderView.height(rows: pinned.lines.count, lastOffset: offset, rowHeight: rowHeight)
        // Over the top of the text showing (under a find bar, which takes
        // the scroll view's own top), as wide as the scroll view: the gutter too.
        let topEdge = view.convert(NSPoint(x: 0, y: stickyVisibleTop), from: textView).y
        let frame = NSRect(x: scrollView.frame.minX, y: topEdge - height, width: scrollView.frame.width, height: height)
        let gutterWidth = scrollView.rulersVisible ? gutter.frame.maxX : 0
        let textX = view.convert(NSPoint(x: textView.textContainerOrigin.x + (textView.textContainer?.lineFragmentPadding ?? 0), y: 0), from: textView).x - frame.minX
        let shown = EditorStickyState.Shown(key: key, frame: frame, textX: textX, gutter: gutterWidth, rowHeight: rowHeight)
        if !force, !header.isHidden, sticky.shown == pinned, sticky.shownKey == shown { return }
        sticky.shown = pinned
        sticky.shownKey = shown
        let text = textView.string as NSString
        let starts = gutter.lineStarts
        var rows: [EditorStickyHeaderView.Row] = []
        var unpainted: [NSRange] = []
        for line in pinned.lines where starts.indices.contains(line) {
            let start = starts[line]
            var end = line + 1 < starts.count ? starts[line + 1] : text.length
            while end > start, text.character(at: end - 1) == 0x0A || text.character(at: end - 1) == 0x0D { end -= 1 }
            // A line longer than any pane is wide is cut: it is drawn whole.
            let range = NSRange(location: start, length: min(end - start, 600))
            guard NSMaxRange(range) <= buffer.storage.length else { continue }
            rows.append(.init(line: line, text: buffer.storage.attributedSubstring(from: range)))
            if range.length > 0, !buffer.painted.contains(integersIn: range.location..<NSMaxRange(range)) { unpainted.append(range) }
        }
        header.theme = theme
        header.numberFont = gutter.numberFont
        header.frame = frame
        header.show(rows, lastOffset: offset, rowHeight: rowHeight, gutterWidth: gutterWidth, textX: textX)
        header.isHidden = rows.isEmpty
        paintSticky(unpainted, in: buffer)
    }

    private func hideSticky() {
        guard let header = stickyHeader, !header.isHidden || sticky.shownKey != nil else { return }
        header.isHidden = true
        header.show([], lastOffset: 0, rowHeight: header.rowHeight, gutterWidth: 0, textX: 0)
        sticky.shown = StickyScroll.Pinned()
        sticky.shownKey = nil
    }

    /// A pinned line far above the screen was never coloured (only what is
    /// on screen is): its colours are asked for, and it is drawn again
    /// when they come (`paint` calls back).
    private func paintSticky(_ ranges: [NSRange], in buffer: EditorBuffer) {
        guard let syntax = buffer.syntax else { return }
        let version = buffer.version
        for range in ranges {
            syntax.highlights(in: range) { [weak self, weak buffer] parsed, spans in
                MainActor.assumeIsolated {
                    guard let self, let buffer, parsed == buffer.version, version == buffer.version else { return }
                    self.paintSpans(spans, over: range, in: buffer)
                }
            }
        }
    }

    /// A press on a pinned line: the text scrolls so the line shows just
    /// under the headers still pinned over it. The caret and the keyboard
    /// stay where they are.
    package func stickyPressed(line: Int) {
        guard let buffer = active, stickyApplies(to: buffer) else { return }
        let starts = gutter.lineStarts
        guard starts.indices.contains(line) else { return }
        recordPosition()
        let scopes = stickyScopes(of: buffer)
        let top = StickyScroll.top(revealing: line, scopes: scopes, limit: sticky.limit)
        scrollSticky(line: line, rowsUnderTop: CGFloat(Double(line) - top))
    }

    /// The caret moved (a key, a find, vim) and the text view scrolled it
    /// to the top row — under the pinned lines. The text moves down by
    /// what covers it. Only for a plain caret the text view itself put
    /// there: a scroll by hand may leave it under them.
    package func keepCaretClearOfSticky() {
        guard let header = stickyHeader, !header.isHidden, let buffer = active, stickyApplies(to: buffer) else { return }
        let selection = textView.selectedRange()
        guard selection.length == 0, textView.selectedRanges.count == 1 else { return }
        let visibleTop = stickyVisibleTop
        let rect = textView.lineRect(at: selection.location)
        let covered = visibleTop + header.frame.height
        guard rect.minY >= visibleTop - 0.5, rect.minY < covered - 0.5 else { return }
        let starts = gutter.lineStarts
        let line = LineIndex.line(of: min(selection.location, (textView.string as NSString).length), in: starts) - 1
        let top = StickyScroll.top(revealing: line, scopes: stickyScopes(of: buffer), limit: sticky.limit)
        let rows = CGFloat(Double(line) - top)
        guard rect.minY - rows * lineHeight.height < visibleTop else { return }
        scrollSticky(line: line, rowsUnderTop: rows)
    }
}
