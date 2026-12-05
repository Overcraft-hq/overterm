import AppKit

/// Over a file with conflict markers (GIT-N5): which conflict the caret is
/// at, the step to the previous and next, Accept Ours / Theirs / Both on
/// it — each one undoable edit to the buffer — and, for a path git still
/// holds in conflict, Mark Resolved (saved, then staged).
@MainActor
package final class EditorConflictBar: NSView {
    package static let height: CGFloat = 30

    package var onPrevious: (() -> Void)?
    package var onNext: (() -> Void)?
    package var onAccept: ((ConflictHunk.Choice) -> Void)?
    package var onMarkResolved: (() -> Void)?
    /// Ours, the result and theirs side by side (GIT-N5), or the file alone again.
    package var onPanes: (() -> Void)?

    private let label = NSTextField(labelWithString: "")
    private let previous = NSButton(title: "‹", target: nil, action: nil)
    private let next = NSButton(title: "›", target: nil, action: nil)
    private let ours = NSButton(title: ConflictHunk.Choice.ours.title, target: nil, action: nil)
    private let theirs = NSButton(title: ConflictHunk.Choice.theirs.title, target: nil, action: nil)
    private let both = NSButton(title: ConflictHunk.Choice.both.title, target: nil, action: nil)
    private let resolved = NSButton(title: "Mark Resolved", target: nil, action: nil)
    private let panes = NSButton(title: "Three Panes", target: nil, action: nil)
    private var background: NSColor

    package init(theme: EditorTheme) {
        background = EditorPicker.blend(theme.background, theme.info, 0.16)
        super.init(frame: .zero)
        setAccessibilityIdentifier("editor.conflictBar")
        clipsToBounds = true
        label.font = .systemFont(ofSize: 12)
        label.textColor = theme.text
        label.lineBreakMode = .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        for button in [previous, next, ours, theirs, both, panes, resolved] {
            button.bezelStyle = .rounded
            button.controlSize = .small
            button.font = .systemFont(ofSize: 11.5)
            button.target = self
        }
        previous.toolTip = "Previous Conflict"
        next.toolTip = "Next Conflict"
        previous.action = #selector(previousPressed)
        next.action = #selector(nextPressed)
        ours.action = #selector(oursPressed)
        theirs.action = #selector(theirsPressed)
        both.action = #selector(bothPressed)
        resolved.action = #selector(resolvedPressed)
        panes.action = #selector(panesPressed)
        panes.setButtonType(.pushOnPushOff)
        panes.toolTip = "Ours, the result and theirs side by side"
        let stack = NSStackView(views: [label, previous, next, ours, theirs, both, panes, resolved])
        stack.orientation = .horizontal
        stack.spacing = 6
        stack.setCustomSpacing(10, after: label)
        stack.setCustomSpacing(10, after: next)
        stack.setCustomSpacing(10, after: both)
        stack.setCustomSpacing(10, after: panes)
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

    /// What the bar says: the conflict at the caret of how many, the
    /// sides' names; with none left, that it can be marked resolved.
    nonisolated package static func message(current: Int?, count: Int, ours: String?, theirs: String?) -> String {
        guard count > 0, let current else { return "No conflict markers left in this file." }
        var text = "Conflict \(current + 1) of \(count)"
        if let ours, !ours.isEmpty, let theirs, !theirs.isEmpty { text += " · ours \(ours), theirs \(theirs)" }
        return text
    }

    /// `canMarkResolved`: git holds the path in conflict. Mark Resolved is
    /// greyed while markers are left.
    package func show(current: Int?, hunks: [ConflictHunk], canMarkResolved: Bool, panesShown: Bool = false) {
        panes.isHidden = hunks.isEmpty
        panes.state = panesShown ? .on : .off
        let hunk = current.flatMap { hunks.indices.contains($0) ? hunks[$0] : nil }
        label.stringValue = Self.message(current: current, count: hunks.count, ours: hunk?.oursLabel, theirs: hunk?.theirsLabel)
        for button in [previous, next, ours, theirs, both] { button.isHidden = hunks.isEmpty }
        previous.isEnabled = hunks.count > 1
        next.isEnabled = hunks.count > 1
        resolved.isHidden = !canMarkResolved
        resolved.isEnabled = hunks.isEmpty
        resolved.toolTip =
            hunks.isEmpty
            ? "Save the file and stage it: git add"
            : (hunks.count == 1 ? "1 conflict is left in this file" : "\(hunks.count) conflicts are left in this file")
    }

    package var message: String { label.stringValue }
    package var canMarkResolved: Bool { !resolved.isHidden && resolved.isEnabled }

    package override func draw(_ dirtyRect: NSRect) {
        background.setFill()
        dirtyRect.intersection(bounds).fill()
    }

    @objc private func previousPressed() { onPrevious?() }
    @objc private func nextPressed() { onNext?() }
    @objc private func oursPressed() { onAccept?(.ours) }
    @objc private func theirsPressed() { onAccept?(.theirs) }
    @objc private func bothPressed() { onAccept?(.both) }
    @objc private func resolvedPressed() { onMarkResolved?() }
    @objc private func panesPressed() { onPanes?() }
}
