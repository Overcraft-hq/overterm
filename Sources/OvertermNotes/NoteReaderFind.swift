import AppKit
import WebKit

/// What Find… (or Find Next, Previous) asks of the reading view, by the
/// menu item's `NSTextFinder.Action` tag. Pure (NOTE-U12).
package enum NoteFindAction: Equatable {
    case show, next, previous, hide

    package init(tag: Int) {
        switch NSTextFinder.Action(rawValue: tag) {
        case .nextMatch: self = .next
        case .previousMatch: self = .previous
        case .hideFindInterface: self = .hide
        default: self = .show
        }
    }

    /// What the bar says of a search: nothing before one, "Not found"
    /// when the page has no match. WebKit's find says whether it found,
    /// not how many.
    package static func status(query: String, found: Bool?) -> String {
        guard !query.isEmpty, let found else { return "" }
        return found ? "" : "Not found"
    }
}

/// The reading view's find bar: a field, Previous and Next, Done — over
/// the page's top right, as the terminal's is over a pane. Return finds
/// the next match, ⇧Return the previous, Esc closes it.
package final class NoteFindBar: NSView, NSSearchFieldDelegate {
    package let field = NSSearchField()
    private let status = NSTextField(labelWithString: "")
    /// A search: the text, backwards or not.
    var onFind: ((String, Bool) -> Void)?
    var onClose: (() -> Void)?

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 7
        layer?.backgroundColor = NSColor.windowBackgroundColor.withAlphaComponent(0.96).cgColor
        layer?.borderWidth = 1
        layer?.borderColor = NSColor.separatorColor.cgColor
        field.placeholderString = "Find in Note"
        field.sendsSearchStringImmediately = true
        field.focusRingType = .none
        field.delegate = self
        field.setAccessibilityIdentifier("noteFindField")
        status.textColor = .secondaryLabelColor
        status.font = .systemFont(ofSize: 11)
        status.setAccessibilityIdentifier("noteFindStatus")
        let previous = Self.button("chevron.up", "Previous Match", #selector(findPrevious))
        let next = Self.button("chevron.down", "Next Match", #selector(findNext))
        let done = NSButton(title: "Done", target: nil, action: #selector(close))
        done.bezelStyle = .rounded
        done.controlSize = .small
        for button in [previous, next, done] { button.target = self }
        let stack = NSStackView(views: [field, status, previous, next, done])
        stack.orientation = .horizontal
        stack.spacing = 6
        stack.edgeInsets = NSEdgeInsets(top: 5, left: 8, bottom: 5, right: 8)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor), stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor), stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            field.widthAnchor.constraint(equalToConstant: 200),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Find in Note")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private static func button(_ symbol: String, _ label: String, _ action: Selector) -> NSButton {
        let button = NSButton(image: NSImage(systemSymbolName: symbol, accessibilityDescription: label) ?? NSImage(), target: nil, action: action)
        button.bezelStyle = .texturedRounded
        button.isBordered = false
        button.toolTip = label
        button.setAccessibilityLabel(label)
        return button
    }

    /// What the last search found, said beside the field.
    func say(found: Bool?) {
        status.stringValue = NoteFindAction.status(query: field.stringValue, found: found)
        status.isHidden = status.stringValue.isEmpty
    }

    @objc func findNext() { onFind?(field.stringValue, false) }
    @objc func findPrevious() { onFind?(field.stringValue, true) }
    @objc func close() { onClose?() }

    package func controlTextDidChange(_ notification: Notification) { onFind?(field.stringValue, false) }

    package func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            onFind?(field.stringValue, NSApp.currentEvent?.modifierFlags.contains(.shift) == true)
        case #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)):
            onFind?(field.stringValue, true)
        case #selector(NSResponder.cancelOperation(_:)):
            onClose?()
        default:
            return false
        }
        return true
    }
}

extension NoteReaderView {
    /// Find… on the page: the bar shown and given the keyboard, Next and
    /// Previous searched again, Done closing it.
    package func performFind(_ action: NoteFindAction) {
        switch action {
        case .show:
            let bar = findBar ?? makeFindBar()
            bar.isHidden = false
            window?.makeFirstResponder(bar.field)
            bar.field.currentEditor()?.selectAll(nil)
        case .next, .previous:
            guard let bar = findBar, !bar.isHidden, !bar.field.stringValue.isEmpty else { return performFind(.show) }
            find(bar.field.stringValue, backwards: action == .previous)
        case .hide:
            closeFind()
        }
    }

    /// The last search's answer: whether the page found it — for the bar
    /// and the E2E run.
    package var findFound: Bool? { findBar?.isHidden == false ? lastFindFound : nil }

    /// Searches the page — WebKit's own find, which marks and scrolls to
    /// the match, wrapping round.
    package func find(_ text: String, backwards: Bool) {
        guard !text.isEmpty else {
            lastFindFound = nil
            findBar?.say(found: nil)
            return
        }
        let configuration = WKFindConfiguration()
        configuration.backwards = backwards
        configuration.caseSensitive = false
        configuration.wraps = true
        findGeneration += 1
        let generation = findGeneration
        Task { @MainActor [weak self] in
            guard let self else { return }
            // WebKit's find throws when the page can't be searched: said as not found.
            let found = (try? await self.webView.find(text, configuration: configuration))?.matchFound ?? false
            // A later search's answer is the one said.
            guard generation == self.findGeneration else { return }
            self.lastFindFound = found
            self.findBar?.say(found: found)
        }
    }

    package func closeFind() {
        guard let bar = findBar, !bar.isHidden else { return }
        bar.isHidden = true
        lastFindFound = nil
        window?.makeFirstResponder(webView)
    }

    private func makeFindBar() -> NoteFindBar {
        let bar = NoteFindBar()
        bar.translatesAutoresizingMaskIntoConstraints = false
        addSubview(bar, positioned: .above, relativeTo: webView)
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            bar.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
        ])
        bar.onFind = { [weak self] text, backwards in self?.find(text, backwards: backwards) }
        bar.onClose = { [weak self] in self?.closeFind() }
        findBar = bar
        return bar
    }
}
