import AppKit

/// The console area's Agent tab (BROW-N5): what agents did on the page
/// showing, oldest first, the newest at the bottom — a line a call, its
/// outcome coloured, refusals and failures with their reason. Text only;
/// the rows are `BrowserSession.agentActions`, already masked.
@MainActor
package final class BrowserAgentActionsPanel: NSScrollView {
    private let text = NSTextView()
    private let theme: EditorTheme
    /// The lines shown now — the scenario's.
    package private(set) var lines: [String] = []

    package init(theme: EditorTheme) {
        self.theme = theme
        super.init(frame: .zero)
        text.isEditable = false
        text.drawsBackground = true
        text.backgroundColor = theme.background
        text.textContainerInset = NSSize(width: 8, height: 6)
        text.isVerticallyResizable = true
        text.autoresizingMask = [.width]
        text.textContainer?.widthTracksTextView = true
        text.setAccessibilityLabel("What agents did on this page")
        identifier = NSUserInterfaceItemIdentifier("browserAgentActions")
        documentView = text
        hasVerticalScroller = true
        autohidesScrollers = true
        drawsBackground = true
        backgroundColor = theme.background
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// The page's actions drawn again (500 lines at most).
    package func show(_ actions: BrowserAgentActions) {
        let font = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
        let dim = theme.text.withAlphaComponent(0.5)
        let out = NSMutableAttributedString()
        func add(_ string: String, _ color: NSColor) { out.append(NSAttributedString(string: string, attributes: [.font: font, .foregroundColor: color])) }
        var shown: [String] = []
        if actions.rows.isEmpty {
            let empty = "Nothing yet: what an agent does on this page — navigate, click, type, evaluate… — is listed here."
            add(empty + "\n", dim)
            shown.append(empty)
        }
        if actions.dropped > 0, let first = actions.lines.first {
            add(first + "\n", dim)
            shown.append(first)
        }
        for row in actions.rows {
            add(BrowserAgentActions.time.string(from: row.at) + "  ", dim)
            add(row.action, theme.text)
            let color: NSColor =
                switch row.outcome {
                case .done: theme.text.withAlphaComponent(0.55)
                case .refused: theme.warning
                case .failed: theme.error
                }
            add("  — \(row.outcome.words)" + (row.outcome.reason.map { ": \($0)" } ?? "") + (row.permission.map { " (\($0))" } ?? ""), color)
            add(" · \(row.asker)\n", dim)
            shown.append(BrowserAgentActions.line(row))
        }
        lines = shown
        text.textStorage?.setAttributedString(out)
        text.scrollToEndOfDocument(nil)
    }
}
