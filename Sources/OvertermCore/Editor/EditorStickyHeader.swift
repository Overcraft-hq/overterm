import AppKit

/// Sticky headers (EDIT-N10), the view: the header lines of the blocks the
/// top of the editor is inside, drawn over the top of the text — its own
/// font and colours, the gutter's numbers beside them. A press on a line
/// goes to it; the view never takes the keyboard.
@MainActor
package final class EditorStickyHeaderView: NSView {
    /// One pinned line: its 0-based number and its text as the editor colours it.
    package struct Row {
        package let line: Int
        package let text: NSAttributedString

        package init(line: Int, text: NSAttributedString) {
            self.line = line
            self.text = text
        }
    }

    package private(set) var rows: [Row] = []
    /// How far the last row is pushed up by its block's end (0 down to
    /// minus a row), in points.
    package private(set) var lastOffset: CGFloat = 0
    package private(set) var rowHeight: CGFloat = 16
    /// Where the gutter ends and where the text starts, in this view.
    package private(set) var gutterWidth: CGFloat = 0
    package private(set) var textX: CGFloat = 0
    package var numberFont = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
    package var theme = EditorTheme(dark: true, background: .black) {
        didSet { needsDisplay = true }
    }
    /// A press on a pinned line (0-based).
    package var onPress: ((Int) -> Void)?
    /// The scroll view under it: a scroll over the pinned lines scrolls the text.
    package weak var scrolled: NSScrollView?

    package override init(frame: NSRect) {
        super.init(frame: frame)
        // Views don't clip by default since macOS 14: the last line, pushed
        // up by the next block, would draw over the bar above the text.
        clipsToBounds = true
        setAccessibilityIdentifier("editorStickyHeader")
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override var isFlipped: Bool { true }
    package override var acceptsFirstResponder: Bool { false }
    package override var mouseDownCanMoveWindow: Bool { false }
    package override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// The lines shown, 0-based — a scenario's.
    package var lines: [Int] { rows.map(\.line) }

    /// How tall the rows are together.
    package static func height(rows: Int, lastOffset: CGFloat, rowHeight: CGFloat) -> CGFloat {
        rows == 0 ? 0 : max(0, CGFloat(rows) * rowHeight + lastOffset)
    }

    package func show(_ rows: [Row], lastOffset: CGFloat, rowHeight: CGFloat, gutterWidth: CGFloat, textX: CGFloat) {
        self.rows = rows
        self.lastOffset = lastOffset
        self.rowHeight = rowHeight
        self.gutterWidth = gutterWidth
        self.textX = textX
        needsDisplay = true
    }

    /// The rect of row `index`: the last one sits higher by `lastOffset`,
    /// under the rows before it.
    package func rect(ofRow index: Int) -> NSRect {
        let y = CGFloat(index) * rowHeight + (index == rows.count - 1 ? lastOffset : 0)
        return NSRect(x: 0, y: y, width: bounds.width, height: rowHeight)
    }

    /// The row a point is on: an earlier row covers the pushed one.
    package func row(at point: NSPoint) -> Int? {
        for index in rows.indices where rect(ofRow: index).contains(point) { return index }
        return nil
    }

    package override func draw(_ dirtyRect: NSRect) {
        theme.background.setFill()
        dirtyRect.intersection(bounds).fill()
        guard !rows.isEmpty else { return }
        // The pushed row first, the rows over it after.
        let order = [rows.count - 1] + Array(0..<rows.count - 1)
        for index in order {
            let row = rows[index]
            let rect = rect(ofRow: index).intersection(bounds)
            guard rect.height > 0 else { continue }
            let full = self.rect(ofRow: index)
            NSGraphicsContext.saveGraphicsState()
            NSBezierPath(rect: rect).addClip()
            theme.background.setFill()
            rect.fill()
            // The text, cut where the gutter ends: it moves sideways with the code.
            NSGraphicsContext.saveGraphicsState()
            NSBezierPath(rect: NSRect(x: gutterWidth, y: rect.minY, width: max(0, bounds.width - gutterWidth), height: rect.height)).addClip()
            let size = row.text.size()
            row.text.draw(at: NSPoint(x: textX, y: full.minY + ((rowHeight - size.height) / 2).rounded()))
            NSGraphicsContext.restoreGraphicsState()
            if gutterWidth > 0 {
                let label = String(row.line + 1) as NSString
                let attributes: [NSAttributedString.Key: Any] = [.font: numberFont, .foregroundColor: theme.lineNumber]
                let labelSize = label.size(withAttributes: attributes)
                label.draw(
                    at: NSPoint(x: gutterWidth - labelSize.width - EditorGutter.numberTrailing, y: full.minY + (rowHeight - labelSize.height) / 2), withAttributes: attributes)
            }
            NSGraphicsContext.restoreGraphicsState()
        }
        // A hairline under the pinned lines, where the scrolling text begins.
        theme.text.withAlphaComponent(theme.isDark ? 0.16 : 0.2).setFill()
        NSRect(x: 0, y: bounds.maxY - 1, width: bounds.width, height: 1).intersection(dirtyRect).fill()
    }

    package override func mouseDown(with event: NSEvent) {
        guard let index = row(at: convert(event.locationInWindow, from: nil)) else { return }
        onPress?(rows[index].line)
    }

    package override func scrollWheel(with event: NSEvent) {
        if let scrolled { scrolled.scrollWheel(with: event) } else { super.scrollWheel(with: event) }
    }

    package override func resetCursorRects() {
        addCursorRect(bounds, cursor: .pointingHand)
    }
}
