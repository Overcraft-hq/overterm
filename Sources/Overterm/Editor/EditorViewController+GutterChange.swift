import AppKit

/// A press on the gutter's git bar (EDIT-G10): the change there in a
/// popover — the lines the base had, Revert… (asked, one undoable edit, the
/// file not saved, nothing written to git) and Show in Changes. Read from
/// the base the gutter already holds; no git call of its own.
extension EditorViewController {
    /// Shows the change at `line` (0-based) from the gutter's `rect`; false
    /// when there is none there, so the press selects the line as before.
    @discardableResult
    package func showChange(atLine line: Int, from rect: NSRect) -> Bool {
        guard let buffer = active, let source = changeHunks(buffer), let index = InlineDiff.hunk(pressedAt: line, in: source.hunks) else {
            return false
        }
        let hunk = source.hunks[index]
        let said = InlineDiff.popover(hunk, index: index, count: source.hunks.count, against: source.baseName)
        changePopover?.close()
        let content = EditorChangePopoverController(
            title: said.title, body: said.body, removed: !hunk.removed.isEmpty, canRevert: !buffer.isReadOnly && textView.isEditable,
            canShowInChanges: onShowInChanges != nil && buffer.url != nil && !buffer.document.isVirtual, theme: theme)
        content.onRevert = { [weak self] in
            self?.changePopover?.close()
            self?.revertHunk(hunk)
        }
        content.onShowInChanges = { [weak self, weak buffer] in
            self?.changePopover?.close()
            if let url = buffer?.url { self?.onShowInChanges?(url) }
        }
        let popover = NSPopover()
        popover.behavior = .transient
        popover.contentViewController = content
        changePopover = popover
        popover.show(relativeTo: rect, of: gutter, preferredEdge: .maxX)
        return true
    }
}

/// The popover's content: the title, the base's lines (red, monospaced) or
/// that there were none, and the two buttons.
@MainActor
package final class EditorChangePopoverController: NSViewController {
    package var onRevert: (() -> Void)?
    package var onShowInChanges: (() -> Void)?
    private let titleText: String
    private let body: String
    private let removed: Bool
    private let canRevert: Bool
    private let canShowInChanges: Bool
    private let theme: EditorTheme

    package init(title: String, body: String, removed: Bool, canRevert: Bool, canShowInChanges: Bool, theme: EditorTheme) {
        titleText = title
        self.body = body
        self.removed = removed
        self.canRevert = canRevert
        self.canShowInChanges = canShowInChanges
        self.theme = theme
        super.init(nibName: nil, bundle: nil)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func loadView() {
        let title = NSTextField(labelWithString: titleText)
        title.font = .systemFont(ofSize: 11, weight: .semibold)
        title.textColor = .secondaryLabelColor
        let lines = NSTextField(wrappingLabelWithString: body)
        lines.font = removed ? .monospacedSystemFont(ofSize: 11.5, weight: .regular) : .systemFont(ofSize: 12)
        lines.textColor = removed ? theme.gitDeleted : .labelColor
        lines.preferredMaxLayoutWidth = 460
        lines.isSelectable = true
        lines.identifier = NSUserInterfaceItemIdentifier("editorChangeLines")
        let revert = NSButton(title: "Revert…", target: self, action: #selector(revertPressed))
        revert.isEnabled = canRevert
        revert.identifier = NSUserInterfaceItemIdentifier("editorChangeRevert")
        let show = NSButton(title: "Show in Changes", target: self, action: #selector(showPressed))
        show.isEnabled = canShowInChanges
        show.identifier = NSUserInterfaceItemIdentifier("editorChangeShowInChanges")
        for button in [revert, show] {
            button.controlSize = .small
            button.bezelStyle = .rounded
        }
        let buttons = NSStackView(views: [revert, show])
        buttons.spacing = 8
        let stack = NSStackView(views: [title, lines, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
        stack.setAccessibilityLabel(titleText)
        view = stack
    }

    @objc private func revertPressed() { onRevert?() }
    @objc private func showPressed() { onShowInChanges?() }
}
