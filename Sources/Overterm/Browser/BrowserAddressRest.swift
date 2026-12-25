import AppKit

/// The compact address at rest (browser UX, Safari's compact tabs): the
/// page's site mark and its domain (`BrowserTabRow.domain`), centred, where
/// the address field is while nobody edits it — the page's title is its
/// tab's, never said twice. A click makes it the whole address to edit.
@MainActor
package final class BrowserAddressRest: NSView {
    package var onClick: (() -> Void)?
    private let mark = NSImageView()
    private let row = NSStackView()
    /// The site menu's button, standing in for the mark while it is here.
    private weak var hostedMark: NSView?
    private let label = NSTextField(labelWithString: "")
    private let theme: EditorTheme
    /// What it shows now — the scenario's.
    package private(set) var domain = ""

    package init(theme: EditorTheme) {
        self.theme = theme
        super.init(frame: .zero)
        identifier = NSUserInterfaceItemIdentifier("browserAddressRest")
        label.font = .systemFont(ofSize: 12, weight: .medium)
        label.textColor = theme.text
        label.alignment = .center
        // A narrow tab keeps the domain's end: `…github.com`.
        label.lineBreakMode = .byTruncatingHead
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        mark.imageScaling = .scaleProportionallyDown
        row.setViews([mark, label], in: .leading)
        row.orientation = .horizontal
        row.spacing = 5
        row.alignment = .centerY
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        let centred = row.centerXAnchor.constraint(equalTo: centerXAnchor)
        centred.priority = .defaultHigh
        NSLayoutConstraint.activate([
            centred, row.centerYAnchor.constraint(equalTo: centerYAnchor),
            row.leadingAnchor.constraint(greaterThanOrEqualTo: leadingAnchor),
            row.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor),
            mark.widthAnchor.constraint(equalToConstant: 12), mark.heightAnchor.constraint(equalToConstant: 12),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        clipsToBounds = true
    }

    package required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// `view` — the site menu's button — as the mark before the domain, so
    /// the rest has one mark and it opens the site's menu; nil gives it
    /// back (the caller puts it at the field's start).
    package func hostMark(_ view: NSView?) {
        if let view {
            guard hostedMark !== view else { return }
            view.removeFromSuperview()
            row.insertArrangedSubview(view, at: 0)
            hostedMark = view
            mark.isHidden = true
        } else if let hosted = hostedMark {
            row.removeArrangedSubview(hosted)
            hosted.removeFromSuperview()
            hostedMark = nil
            mark.isHidden = false
        }
    }

    /// The site button's place: where a click opens its menu, not the editor.
    package override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        if let hostedMark, let hit, hit === hostedMark || hit.isDescendant(of: hostedMark) { return hit }
        return hit == nil ? nil : self
    }

    /// `url`'s domain and mark: 🔒 for https, a warning for plain http off
    /// this Mac, a server's mark for a local one — `narrow`, the site's
    /// icon instead, the domain truncated at its start.
    package func show(url: URL?, title: String, narrow: Bool) {
        domain = BrowserTabRow.domain(of: url)
        label.stringValue = domain
        let security = Self.security(of: url)
        mark.image = NSImage(systemSymbolName: security.symbol, accessibilityDescription: security.said)?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .medium))
        mark.contentTintColor = theme.text.withAlphaComponent(security.symbol == "exclamationmark.triangle" ? 0.85 : 0.55)
        if narrow, let host = url?.host, !host.isEmpty {
            BrowserFavicons.image(host: host) { [weak self] image in if let image { self?.mark.image = image } }
        }
        toolTip = (url?.absoluteString ?? "") + "\n" + KeyHints.help("Click to edit the address", command: "browser.focusAddress")
        setAccessibilityLabel("Address, \(domain), \(security.said)")
        setAccessibilityValue(title)
        setAccessibilityHelp("Press to edit the address")
    }

    /// The mark before the domain, and what it says.
    package nonisolated static func security(of url: URL?) -> (symbol: String, said: String) {
        guard let url, let scheme = url.scheme?.lowercased() else { return ("globe", "no address") }
        let host = url.host?.lowercased() ?? ""
        let local = host == "localhost" || host.hasSuffix(".localhost") || host == "127.0.0.1" || host == "::1" || host.hasSuffix(".local")
        switch scheme {
        case "https": return ("lock", "secure")
        case "http" where local: return ("server.rack", "this Mac's server")
        case "http": return ("exclamationmark.triangle", "not secure")
        case "file": return ("doc", "a file")
        default: return ("globe", scheme)
        }
    }

    package override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    package override func mouseDown(with event: NSEvent) { onClick?() }
    package override func accessibilityPerformPress() -> Bool {
        onClick?()
        return true
    }
    package override func resetCursorRects() { addCursorRect(bounds, cursor: .iBeam) }
}
