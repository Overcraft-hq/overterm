import AppKit

/// The split view the cards sit in: no divider at all, drawn or measured.
///
/// The gap between two cards is the window showing through, and each card
/// holds its own half of it (`CardColumn.gap`). A wide divider was the
/// obvious way to make that gap — one number, and a grab area for free —
/// but a divider is measured even for a collapsed item: with the editor,
/// the changes pane and the inbox all shut, the window lost 30 pt down its
/// right side, and a pane closed *between* two open ones doubled the gap
/// there. A card's own margin is only spent when the card is on screen.
///
/// A zero-width divider is still draggable: the controller widens it to a
/// grab band (`WideDividerSplitViewController`), which is what that class
/// did before the cards and does again.
package final class GapSplitView: NSSplitView {
    package override init(frame: NSRect) {
        super.init(frame: frame)
        // Columns side by side. NSSplitView's own default is horizontal;
        // NSSplitViewController's is not, and substituting the split view
        // loses that.
        isVertical = true
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    // Constants, and nonisolated: AppKit asks a view's ancestors these off
    // the main thread too (`CardColumn.isFlipped`).
    nonisolated package override var dividerThickness: CGFloat { 0 }
    nonisolated package override var dividerColor: NSColor { .clear }
    package override func drawDivider(in rect: NSRect) {}

    /// A press on the edge of a column with shut ones before it — the right
    /// card, past the shut editor, browser and Inbox — moved nothing: AppKit
    /// took it for the last of the dividers lying there, the shut Inbox's,
    /// and moving that one moves no column, so the right slot never resized
    /// (the changes, Docker's container, any of its panes). The divider
    /// that does move it is the one after the open column on its left
    /// (`movableDivider`): the press goes to that one, tracked here.
    package override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let columns = arrangedSubviews
        let collapsed = columns.map { isSubviewCollapsed($0) || $0.isHidden }
        let slop = CardColumn.gap / 2
        guard
            let column = columns.indices.first(where: { !collapsed[$0] && $0 > 0 && abs(columns[$0].frame.minX - point.x) <= slop }),
            let divider = Self.movableDivider(before: column, collapsed: collapsed)
        else { return super.mouseDown(with: event) }
        let origin = columns[divider].frame.maxX
        while let next = window?.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            setPosition(origin + convert(next.locationInWindow, from: nil).x - point.x, ofDividerAt: divider)
            if next.type == .leftMouseUp { break }
        }
    }

    /// The divider that moves the left edge of open column `column`, when
    /// AppKit's own press wouldn't: the one right after the open column
    /// before it, if shut columns lie between them. Nil when the column
    /// before is open (AppKit's press works) or there is none.
    package static func movableDivider(before column: Int, collapsed: [Bool]) -> Int? {
        guard column > 0, column < collapsed.count else { return nil }
        guard let open = collapsed[..<column].lastIndex(of: false), open < column - 1 else { return nil }
        return open
    }
}

/// One column of the window — the sidebar, the terminal, the editor, the
/// changes pane — drawn as a card: rounded, hairlined, clipping whatever
/// it contains, and on a light ground casting a shadow.
///
/// A wrapper rather than rounding each column's own view: the sidebar and
/// the changes pane are `NSHostingView`s whose layers SwiftUI owns, and the
/// shadow has to live on a layer that does *not* clip. `layout()` re-applies
/// everything each pass, so nothing a subview does to its own layer can
/// undo it.
package final class CardColumn: NSView {
    /// Settings ▸ Appearance ▸ Card corners (ChromeMetrics); 10 by default.
    package static var cornerRadius: CGFloat { ChromeMetrics.cardRadius }
    /// The window showing through between two cards. Each card keeps half
    /// of it on each side, so the gap is the same whoever its neighbour is
    /// — and a card that isn't on screen costs nothing (`GapSplitView`).
    /// Settings ▸ Appearance ▸ Space between cards; 10 by default.
    package static var gap: CGFloat { ChromeMetrics.cardGap }
    /// Half the gap, which is what one card keeps on each side.
    package static var margin: CGFloat { gap / 2 }

    /// Which of the theme's grounds a card is painted in. Held rather than
    /// the colour itself, so a card can be repainted when the terminal
    /// theme changes (`repaint`).
    package enum Fill {
        /// A panel: the sidebar, the changes pane, the inbox.
        case panel
        /// The terminal's own background: the terminal column, the editor.
        case terminal

        @MainActor package func color(_ theme: ChromeTheme) -> NSColor {
            switch self {
            case .panel: theme.cardNS
            case .terminal: theme.termNS
            }
        }
    }

    private let content: NSView
    private let ground = CALayer()
    private let fill: Fill
    private let theme: ChromeTheme

    package init(content: NSView, fill: Fill, theme: ChromeTheme) {
        self.content = content
        self.fill = fill
        self.theme = theme
        super.init(frame: .zero)
        wantsLayer = true
        ground.cornerRadius = Self.cornerRadius
        layer?.addSublayer(ground)
        repaint()

        content.wantsLayer = true
        content.translatesAutoresizingMaskIntoConstraints = false
        addSubview(content)
        NSLayoutConstraint.activate([
            content.topAnchor.constraint(equalTo: topAnchor),
            content.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Self.margin),
            content.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Self.margin),
            content.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// A card reaches into the title bar's unused lower band, and a view
    /// with no background there drags the window instead of being clicked.
    package override var mouseDownCanMoveWindow: Bool { false }

    // A wrapper has to be invisible to what it wraps. The columns it holds
    // are `NSHostingView`s, which are flipped and lay out from the top, and
    // whoever addresses a column (the layout dump, the E2E scenarios) now
    // reaches the card first — so the card reads top-down too, and hands on
    // the context menu it has none of.
    //
    // Nonisolated: AppKit asks it off the main thread too. A note printed to
    // PDF is drawn on WebKit's print thread, which walks the print view's
    // ancestors — this card among them — and a main-actor getter trapped in
    // Swift 6's isolation check there, taking the app down.
    nonisolated package override var isFlipped: Bool { true }

    /// A card starts under the tab strip, which is shorter than the title
    /// bar — so its top reaches into it, and AppKit would hand its SwiftUI
    /// content a 14 pt safe-area inset it must not have. The strip zeroes
    /// its own for the same reason (`TabStripHostingView`).
    package override var safeAreaInsets: NSEdgeInsets { NSEdgeInsetsZero }

    package override func menu(for event: NSEvent) -> NSMenu? {
        super.menu(for: event) ?? content.menu(for: event)
    }

    /// What the card is painted in now — the E2E run reads it to check a
    /// theme change reached the layers.
    package var groundColor: NSColor? { ground.backgroundColor.map { NSColor(cgColor: $0) ?? .clear } }

    /// Takes the colours the theme holds now — the terminal's theme can be
    /// changed while the window is open (Settings ▸ Themes).
    package func repaint() {
        ground.backgroundColor = fill.color(theme).cgColor
        // The hairline alone separates a card from a dark window; on a
        // light one it needs the lift too.
        ground.shadowOpacity = theme.isDark ? 0 : 0.10
        ground.shadowColor = NSColor.black.cgColor
        ground.shadowRadius = 6
        ground.shadowOffset = CGSize(width: 0, height: -2)
        needsLayout = true
    }

    /// The card itself, without the half-gaps either side.
    package var cardRect: NSRect { bounds.insetBy(dx: Self.margin, dy: 0) }

    package override func layout() {
        super.layout()
        ground.frame = cardRect
        window?.groundChanged()
        guard let layer = content.layer else { return }
        layer.cornerRadius = Self.cornerRadius
        layer.masksToBounds = true
        layer.borderWidth = 1
        layer.borderColor = theme.borderNS.cgColor
    }
}

/// Hosts a column's view controller inside a `CardColumn`, so the split
/// view's item measures the card and the controller keeps its own view.
package final class CardColumnController: NSViewController {
    private let child: NSViewController
    private let fill: CardColumn.Fill
    private let theme: ChromeTheme

    package init(_ child: NSViewController, fill: CardColumn.Fill, theme: ChromeTheme) {
        self.child = child
        self.fill = fill
        self.theme = theme
        super.init(nibName: nil, bundle: nil)
        addChild(child)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func loadView() {
        view = CardColumn(content: child.view, fill: fill, theme: theme)
    }
}
