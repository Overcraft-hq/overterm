import AppKit

/// What ⌘L hands an agent from the editor: the file's path in the
/// checkout, the lines, the text and a problem marked on it (EDIT-N1).
package struct EditorAsk {
    package let text: String
    package let subject: String
    /// The checkout the file is in, else its folder: where a new agent tab opens.
    package let folder: URL?
    /// The question already typed in the sheet: "Fix these problems."
    package var message = ""
    /// Whether the sheet shows the text whole, as a brief (EDIT-N9's problems).
    package var showsBrief = false
}

extension EditorViewController {
    /// Nil without a selection — ⌘L then means what it did before.
    package func askAboutSelection() -> EditorAsk? {
        guard isViewLoaded else { return nil }
        return ask(about: textView.selectedRange(), problem: nil)
    }

    /// A problem's hover's Ask an Agent: the problem's text — its line when
    /// it marks a place, not a stretch — with the problem itself.
    package func askAbout(_ diagnostic: EditorDiagnostic) -> EditorAsk? {
        guard isViewLoaded else { return nil }
        let string = textView.string as NSString
        guard diagnostic.range.location <= string.length else { return nil }
        let range =
            diagnostic.range.length > 0 && NSMaxRange(diagnostic.range) <= string.length
            ? diagnostic.range : string.lineRange(for: NSRange(location: diagnostic.range.location, length: 0))
        return ask(about: range, problem: diagnostic)
    }

    /// `range` of the active file for an agent; `problem` nil: the worst one marked there.
    private func ask(about range: NSRange, problem: EditorDiagnostic?) -> EditorAsk? {
        guard let buffer = active, let url = buffer.url, buffer.document.unavailable == nil else { return nil }
        let string = textView.string as NSString
        guard NSMaxRange(range) <= string.length else { return nil }
        let selected = string.substring(with: range)
        // A selection needs text; a problem stands on its own, even on a blank line.
        if problem == nil, selected.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return nil }
        let starts = LineIndex.starts(of: string)
        let first = LineIndex.line(of: range.location, in: starts)
        let last = range.length > 0 ? LineIndex.line(of: NSMaxRange(range) - 1, in: starts) : first
        let virtual = buffer.document.isVirtual
        let root = virtual ? nil : workspaceRoot?() ?? Self.gitRoot(of: url)
        let path: String
        if virtual {
            path = buffer.name
        } else if let root, let relative = FileTreeMarks.relative(url.standardizedFileURL.path, to: root.standardizedFileURL.path) {
            path = relative
        } else {
            path = url.path
        }
        // The one asked about, else the worst the selection touches.
        let marked =
            problem
            ?? buffer.diagnostics
            .filter { NSIntersectionRange($0.range, range).length > 0 || NSLocationInRange($0.range.location, range) }
            .min { $0.severity < $1.severity }
        let said = marked.map { EditorAskSelection.Problem(severity: Self.severityName($0.severity), message: $0.message, source: $0.source) }
        let text = EditorAskSelection.text(
            path: path, first: first, last: last, selection: selected, language: buffer.language?.id, problem: said,
            scrub: EditorAskSelection.scrubs(fileName: buffer.name, isVirtual: virtual))
        return EditorAsk(
            text: text, subject: EditorAskSelection.subject(path: path, first: first, last: last),
            folder: root ?? (virtual ? nil : url.deletingLastPathComponent()))
    }

    package static func severityName(_ severity: EditorDiagnostic.Severity) -> String {
        switch severity {
        case .error: "error"
        case .warning: "warning"
        case .info: "info"
        case .hint: "hint"
        }
    }

    /// The selection as Search Terminal & Files' query (EDIT-U4): one line
    /// of it, else nil.
    package var searchNeedle: String? {
        guard isViewLoaded, let textView else { return nil }
        let range = textView.selectedRange()
        let string = textView.string as NSString
        guard range.length > 0, NSMaxRange(range) <= string.length else { return nil }
        return SpotlightModel.needle(fromSelection: string.substring(with: range))
    }

    /// Whether the editor's text has the window's keyboard.
    package var hasKeyboard: Bool {
        guard isViewLoaded, let textView else { return false }
        return textView.window?.firstResponder === textView
    }
}
