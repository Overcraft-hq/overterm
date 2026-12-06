import AppKit
import SwiftUI

/// A text area for a body, a script, the tests, the docs or a response:
/// the editor's font and colours, tree-sitter's highlighting, nothing
/// typed substituted — quotes stay straight in JSON.
package struct APICodeView: NSViewRepresentable {
    @Binding package var text: String
    /// A grammar's name or alias: "json", "javascript", "markdown", "yaml".
    package var language: String?
    package var editable = true
    package var placeholder = ""
    /// Wraps long lines (prose, a long token); code otherwise scrolls sideways.
    package var wraps = false
    package var accessibilityIdentifier: String?
    /// What may finish the word at the caret, given the text before it — a
    /// GraphQL query's fields. Offered as a word is typed (⎋ too), nothing
    /// put in until one is picked.
    package var complete: ((String) -> [String])?
    /// ⌘F (Edit ▸ Find…) opens AppKit's find bar over it: a response's body.
    package var findable = false

    package func makeCoordinator() -> Coordinator { Coordinator(self) }

    package func makeNSView(context: Context) -> NSScrollView {
        let scroll = APITextView.scrollableTextView()
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        // The window's content runs under its title bar: left to adjust, the
        // scroll view took the title bar's height as an inset and hid the
        // first line under the tabs above it.
        scroll.automaticallyAdjustsContentInsets = false
        scroll.contentInsets = NSEdgeInsetsZero
        guard let textView = scroll.documentView as? NSTextView else { return scroll }
        let theme = EditorTheme(background: GhosttyRuntime.shared.backgroundColor)
        textView.delegate = context.coordinator
        textView.isRichText = false
        textView.importsGraphics = false
        textView.allowsUndo = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isContinuousSpellCheckingEnabled = false
        textView.isGrammarCheckingEnabled = false
        textView.isAutomaticLinkDetectionEnabled = false
        textView.smartInsertDeleteEnabled = false
        textView.font = EditorViewController.font
        textView.textColor = theme.text
        textView.backgroundColor = theme.background
        textView.insertionPointColor = theme.info
        textView.selectedTextAttributes = [.backgroundColor: theme.selection]
        textView.drawsBackground = true
        scroll.backgroundColor = theme.background
        scroll.drawsBackground = true
        textView.textContainerInset = NSSize(width: 6, height: 8)
        textView.isEditable = editable
        textView.isSelectable = true
        // The menu's Find… is performTextFinderAction up the responder chain:
        // the text view answers it once it uses the find bar, which the
        // scroll view holds.
        textView.usesFindBar = findable
        textView.isIncrementalSearchingEnabled = findable
        if let accessibilityIdentifier { textView.setAccessibilityIdentifier(accessibilityIdentifier) }
        context.coordinator.textView = textView
        context.coordinator.theme = theme
        applyWrap(textView, scroll: scroll)
        context.coordinator.show(text)
        return scroll
    }

    package func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.parent = self
        guard let textView = context.coordinator.textView else { return }
        textView.isEditable = editable
        applyWrap(textView, scroll: scroll)
        // The binding changed under it (another request, a reload): shown
        // anew. Typing reaches here too, with the text it already has.
        if textView.string != text { context.coordinator.show(text) }
    }

    private func applyWrap(_ textView: NSTextView, scroll: NSScrollView) {
        guard let container = textView.textContainer, container.widthTracksTextView != wraps else { return }
        if wraps {
            textView.isHorizontallyResizable = false
            textView.autoresizingMask = [.width]
            container.widthTracksTextView = true
            scroll.hasHorizontalScroller = false
        } else {
            container.widthTracksTextView = false
            container.containerSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
            textView.isHorizontallyResizable = true
            textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
            scroll.hasHorizontalScroller = true
        }
    }

    @MainActor
    package final class Coordinator: NSObject, NSTextViewDelegate {
        package var parent: APICodeView
        package weak var textView: NSTextView?
        package var theme: EditorTheme?
        private var syntax: SyntaxDocument?
        private var syntaxLanguage: String?
        private var version = 0
        private var pending: DispatchWorkItem?

        package init(_ parent: APICodeView) {
            self.parent = parent
        }

        package func show(_ text: String) {
            guard let textView else { return }
            let selection = textView.selectedRange()
            textView.string = text
            let length = (text as NSString).length
            // Only where it is typed in: a caret set in a read-only view
            // scrolled it, after layout, to keep the caret in sight — the
            // first column hidden.
            if parent.editable { textView.setSelectedRange(NSRange(location: min(selection.location, length), length: 0)) }
            // New text (another response, another request) starts at its
            // top-left, not where the last one was scrolled to.
            // After layout: made before the view is in its window, a scroll
            // now is undone when the text is laid out.
            if !parent.editable || selection.location == 0 {
                DispatchQueue.main.async { [weak textView] in
                    guard let textView, let clip = textView.enclosingScrollView?.contentView else { return }
                    clip.scroll(to: NSPoint(x: -clip.contentInsets.left, y: -clip.contentInsets.top))
                    textView.enclosingScrollView?.reflectScrolledClipView(clip)
                }
            }
            paint()
        }

        package func textDidChange(_ notification: Notification) {
            guard let textView else { return }
            parent.text = textView.string
            schedulePaint()
            offerCompletion(textView)
        }

        private var completing = false

        /// After a letter typed (not one a completion put in), the list.
        private func offerCompletion(_ textView: NSTextView) {
            guard parent.complete != nil, !completing, textView.selectedRange().length == 0 else { return }
            let caret = textView.selectedRange().location
            let text = textView.string as NSString
            guard caret > 0, let last = text.substring(with: NSRange(location: caret - 1, length: 1)).first, last.isLetter || last == "_" else { return }
            completing = true
            DispatchQueue.main.async { [weak self, weak textView] in
                MainActor.assumeIsolated {
                    textView?.complete(nil)
                    self?.completing = false
                }
            }
        }

        package func textView(
            _ textView: NSTextView, completions words: [String], forPartialWordRange charRange: NSRange,
            indexOfSelectedItem index: UnsafeMutablePointer<Int>?
        ) -> [String] {
            guard let complete = parent.complete else { return words }
            let before = (textView.string as NSString).substring(to: NSMaxRange(charRange))
            // Nothing picked at first: typing on doesn't take a guess.
            index?.pointee = -1
            return complete(before)
        }

        private func schedulePaint() {
            pending?.cancel()
            let work = DispatchWorkItem { [weak self] in MainActor.assumeIsolated { self?.paint() } }
            pending = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.12, execute: work)
        }

        /// Colours the text from a fresh parse: these are small (a body, a
        /// script); a response past the highlighter's limit stays plain.
        private func paint() {
            guard let textView, let storage = textView.textStorage, let theme else { return }
            let font = EditorViewController.font
            storage.beginEditing()
            storage.setAttributes([.font: font, .foregroundColor: theme.text], range: NSRange(location: 0, length: storage.length))
            storage.endEditing()
            guard let name = parent.language, storage.length > 0, storage.length <= SyntaxHighlighter.maxLength,
                let language = EditorLanguage.named(name)
            else { return }
            if syntaxLanguage != name {
                syntax = SyntaxDocument(language: language)
                syntaxLanguage = name
            }
            guard let syntax else { return }
            version += 1
            let version = self.version
            syntax.reset(EditorBuffer.utf16(storage.string as NSString), version: version)
            let range = NSRange(location: 0, length: storage.length)
            syntax.highlights(in: range) { [weak self] parsed, spans in
                MainActor.assumeIsolated {
                    guard let self, parsed == self.version, let textView = self.textView, let storage = textView.textStorage,
                        storage.length == range.length, let theme = self.theme
                    else { return }
                    storage.beginEditing()
                    for span in spans {
                        let clipped = NSIntersectionRange(span.range, range)
                        guard clipped.length > 0, let style = theme.style(for: span.capture) else { continue }
                        storage.addAttribute(.foregroundColor, value: style.color, range: clipped)
                    }
                    storage.endEditing()
                }
            }
        }
    }
}

/// The code view's text view. A live resize ending — the editor column
/// opening, a divider let go — makes NSTextView scroll its selection into
/// sight (viewDidEndLiveResize), which in a read-only view nobody had put
/// anywhere: the first column came up hidden. It stays where it was.
package final class APITextView: NSTextView {
    package override func viewDidEndLiveResize() {
        guard !isEditable, let clip = enclosingScrollView?.contentView else { return super.viewDidEndLiveResize() }
        let origin = clip.bounds.origin
        super.viewDidEndLiveResize()
        if clip.bounds.origin != origin {
            clip.scroll(to: origin)
            enclosingScrollView?.reflectScrolledClipView(clip)
        }
    }
}
