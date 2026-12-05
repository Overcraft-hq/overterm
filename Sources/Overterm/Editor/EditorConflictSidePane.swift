import AppKit

/// One side of the three-pane conflict resolver (GIT-N5): ours on the left
/// of the result, theirs on its right — the file as that side would leave
/// it, read only, each conflict's lines shaded, the one at the result's
/// caret stronger and scrolled to — and Accept, which takes this side for
/// that conflict in the result (one undoable edit).
@MainActor
package final class EditorConflictSidePane: NSView {
    package let side: ConflictSides.Side
    package var onAccept: (() -> Void)?

    private let title = NSTextField(labelWithString: "")
    private let accept: NSButton
    private let scroll = NSScrollView()
    package let textView: NSTextView
    private var theme: EditorTheme
    private var ranges: [NSRange] = []
    private var current: Int?

    package init(side: ConflictSides.Side, theme: EditorTheme) {
        self.side = side
        self.theme = theme
        accept = NSButton(title: side == .ours ? "Accept Ours" : "Accept Theirs", target: nil, action: nil)
        let container = NSTextContainer(size: NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = false
        container.lineFragmentPadding = 6
        let layout = NSLayoutManager()
        layout.allowsNonContiguousLayout = true
        let storage = NSTextStorage()
        storage.addLayoutManager(layout)
        layout.addTextContainer(container)
        textView = NSTextView(frame: .zero, textContainer: container)
        super.init(frame: .zero)
        setAccessibilityIdentifier(side == .ours ? "editor.conflictOurs" : "editor.conflictTheirs")
        clipsToBounds = true
        title.font = .systemFont(ofSize: 11.5, weight: .semibold)
        title.lineBreakMode = .byTruncatingTail
        title.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        accept.bezelStyle = .rounded
        accept.controlSize = .small
        accept.font = .systemFont(ofSize: 11)
        accept.target = self
        accept.action = #selector(acceptPressed)
        accept.toolTip = "Take this side for the conflict at the caret — Undo brings it back"
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = false
        textView.isHorizontallyResizable = true
        textView.isVerticallyResizable = true
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.textContainerInset = NSSize(width: 0, height: 4)
        textView.setAccessibilityLabel(side == .ours ? "Ours" : "Theirs")
        scroll.documentView = textView
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = true
        let bar = NSStackView(views: [title, accept])
        bar.orientation = .horizontal
        bar.spacing = 6
        for view in [bar, scroll] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: topAnchor, constant: 4),
            bar.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            bar.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -8),
            bar.heightAnchor.constraint(equalToConstant: 22),
            scroll.topAnchor.constraint(equalTo: bar.bottomAnchor, constant: 4),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        recolor(theme)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package func recolor(_ theme: EditorTheme) {
        self.theme = theme
        title.textColor = theme.text
        textView.backgroundColor = theme.background
        scroll.backgroundColor = theme.background
        needsDisplay = true
        shade()
    }

    package override func draw(_ dirtyRect: NSRect) {
        theme.background.setFill()
        dirtyRect.intersection(bounds).fill()
        theme.text.withAlphaComponent(0.1).setFill()
        let edge = side == .ours ? NSRect(x: bounds.maxX - 1, y: 0, width: 1, height: bounds.height) : NSRect(x: 0, y: 0, width: 1, height: bounds.height)
        edge.intersection(dirtyRect).fill()
    }

    /// The side's text and where each conflict's lines stand in it; `current`
    /// the conflict at the result's caret, scrolled to.
    package func show(text: String, ranges: [NSRange], current: Int?, label: String?, font: NSFont, accepting: Bool) {
        title.stringValue = ConflictSides.title(side, label: label)
        accept.isEnabled = accepting && current != nil
        if textView.string != text || textView.font != font {
            textView.textStorage?.setAttributedString(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: theme.text]))
            textView.sizeToFit()
        }
        let moved = current != self.current || ranges != self.ranges
        self.ranges = ranges
        self.current = current
        shade()
        if moved, let current, ranges.indices.contains(current) {
            textView.scrollRangeToVisible(ranges[current])
        }
    }

    private func shade() {
        guard let layout = textView.layoutManager else { return }
        let length = (textView.string as NSString).length
        layout.removeTemporaryAttribute(.backgroundColor, forCharacterRange: NSRange(location: 0, length: length))
        let color = side == .ours ? theme.gitAdded : theme.info
        for (index, range) in ranges.enumerated() {
            let clipped = NSIntersectionRange(range, NSRange(location: 0, length: length))
            guard clipped.length > 0 else { continue }
            layout.addTemporaryAttribute(
                .backgroundColor, value: color.withAlphaComponent(index == current ? 0.30 : 0.12), forCharacterRange: clipped)
        }
    }

    /// What the pane says (its title, the shaded conflicts), for checks.
    package var heading: String { title.stringValue }
    package var shadedRanges: [NSRange] { ranges }
    package var canAccept: Bool { accept.isEnabled }

    @objc private func acceptPressed() { onAccept?() }
}
