import AppKit

/// Over a file shown against a base inline (EDIT-N2): which change the
/// caret is at, against HEAD or the branch's base, the step to the
/// previous and next, Revert Hunk (asked, one undoable edit) and Done. Or,
/// for a file another program rewrote while it had no edits, the offer to
/// see it so.
@MainActor
package final class EditorInlineDiffBar: NSView {
    package static let height: CGFloat = 30

    package var onBase: ((InlineDiff.Base) -> Void)?
    package var onPrevious: (() -> Void)?
    package var onNext: (() -> Void)?
    package var onRevert: (() -> Void)?
    package var onDone: (() -> Void)?
    package var onShow: (() -> Void)?

    private let label = NSTextField(labelWithString: "")
    private let base = NSSegmentedControl(
        labels: InlineDiff.Base.allCases.map(\.title), trackingMode: .selectOne, target: nil, action: nil)
    private let previous = NSButton(title: "‹", target: nil, action: nil)
    private let next = NSButton(title: "›", target: nil, action: nil)
    private let revert = NSButton(title: "Revert Hunk", target: nil, action: nil)
    private let show = NSButton(title: "Show Inline Diff", target: nil, action: nil)
    private let done = NSButton(title: "Done", target: nil, action: nil)
    private var background: NSColor

    package init(theme: EditorTheme) {
        background = EditorPicker.blend(theme.background, theme.gitAdded, 0.10)
        super.init(frame: .zero)
        setAccessibilityIdentifier("editor.inlineDiffBar")
        clipsToBounds = true
        label.font = .systemFont(ofSize: 12)
        label.textColor = theme.text
        label.lineBreakMode = .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        base.controlSize = .small
        base.font = .systemFont(ofSize: 11)
        base.target = self
        base.action = #selector(basePicked)
        base.setToolTip("The last commit", forSegment: 0)
        base.setToolTip("Where this branch left its base branch: everything the branch changed", forSegment: 1)
        for button in [previous, next, revert, show, done] {
            button.bezelStyle = .rounded
            button.controlSize = .small
            button.font = .systemFont(ofSize: 11.5)
            button.target = self
        }
        previous.toolTip = "Previous Change"
        next.toolTip = "Next Change"
        revert.toolTip = "Put the change at the caret back as the base has it — asked first, Undo brings it back"
        previous.action = #selector(previousPressed)
        next.action = #selector(nextPressed)
        revert.action = #selector(revertPressed)
        show.action = #selector(showPressed)
        done.action = #selector(donePressed)
        let stack = NSStackView(views: [label, base, previous, next, revert, show, done])
        stack.orientation = .horizontal
        stack.spacing = 6
        stack.setCustomSpacing(10, after: label)
        stack.setCustomSpacing(10, after: base)
        stack.setCustomSpacing(10, after: next)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -12),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// The diff on: what it is against, the change at the caret, whether
    /// one can be reverted (not in a read-only tab, not while reading).
    package func show(message: String, base: InlineDiff.Base, count: Int, canRevert: Bool) {
        label.stringValue = message
        self.base.isHidden = false
        self.base.selectedSegment = InlineDiff.Base.allCases.firstIndex(of: base) ?? 0
        for button in [previous, next, revert] { button.isHidden = count == 0 }
        previous.isEnabled = count > 1
        next.isEnabled = count > 1
        revert.isEnabled = canRevert
        show.isHidden = true
        done.isHidden = false
        done.title = "Done"
    }

    /// A clean file rewritten on disk: the offer, and its ✕.
    package func offer(name: String) {
        label.stringValue = "“\(name)” changed on disk."
        base.isHidden = true
        for button in [previous, next, revert] { button.isHidden = true }
        show.isHidden = false
        done.isHidden = false
        done.title = "Dismiss"
    }

    package var message: String { label.stringValue }
    package var isOffer: Bool { !show.isHidden }
    package var canRevert: Bool { !revert.isHidden && revert.isEnabled }

    package override func draw(_ dirtyRect: NSRect) {
        background.setFill()
        dirtyRect.intersection(bounds).fill()
    }

    @objc private func basePicked() {
        let cases = InlineDiff.Base.allCases
        guard cases.indices.contains(base.selectedSegment) else { return }
        onBase?(cases[base.selectedSegment])
    }
    @objc private func previousPressed() { onPrevious?() }
    @objc private func nextPressed() { onNext?() }
    @objc private func revertPressed() { onRevert?() }
    @objc private func showPressed() { onShow?() }
    @objc private func donePressed() { onDone?() }
}
