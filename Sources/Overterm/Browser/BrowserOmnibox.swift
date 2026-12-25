import AppKit
import Combine

/// The address field's suggestions (browser, daily driver), pure: in a
/// fixed order — the browser's own open pages ("Switch to Page"), this
/// checkout's servers, Saved, history ranked by frecency, then a search —
/// each matched on the words of its title and address.
package enum BrowserOmnibox {
    package enum Kind: Equatable, Sendable {
        /// One of the browser's pages, at its index.
        case page(Int)
        case server
        case saved
        /// A history entry, by its id (⇧⌫ deletes it).
        case history(Int64)
        case search
    }

    package struct Row: Equatable, Sendable, Identifiable {
        package var kind: Kind
        package var title: String
        package var url: URL
        /// What the row says in grey: the address, or "Switch to Page".
        package var detail: String
        package var id: String { "\(kind)-\(url.absoluteString)" }
        package var host: String { url.host?.lowercased() ?? "" }
    }

    package struct Page: Equatable, Sendable {
        package var title: String
        package var url: URL?

        package init(title: String, url: URL?) {
            self.title = title
            self.url = url
        }
    }

    /// The rows for `typed`, `limit` a section at most (history twice that).
    package static func rows(
        typed: String, pages: [Page], servers: [BrowserPanel.Server], saved: [BrowserAddressBook.Entry], history: [BrowserHistory.Entry],
        search: URL?, engine: String, limit: Int = 3
    ) -> [Row] {
        let words = BrowserHistory.words(typed)
        guard !words.isEmpty else { return [] }
        func matches(_ title: String, _ url: String) -> Bool {
            BrowserHistory.matches(BrowserHistory.Entry(url: url, title: title, lastVisit: .distantPast), words: words)
        }
        var rows: [Row] = []
        var seen: Set<String> = []
        func add(_ row: Row) {
            guard seen.insert(BrowserHistory.bare(row.url.absoluteString)).inserted else { return }
            rows.append(row)
        }
        for (index, page) in pages.enumerated().prefix(50) {
            guard let url = page.url, matches(page.title, url.absoluteString), rows.count < limit else { continue }
            add(Row(kind: .page(index), title: page.title.isEmpty ? BrowserPanel.display(url) : page.title, url: url, detail: "Switch to Page"))
        }
        var count = 0
        for server in servers where count < limit && matches(server.named.name, server.url.absoluteString) {
            add(Row(kind: .server, title: server.named.name, url: server.url, detail: BrowserPanel.display(server.url)))
            count += 1
        }
        count = 0
        for entry in saved where count < limit {
            guard let url = URL(string: entry.url), matches(entry.title, entry.url) else { continue }
            add(Row(kind: .saved, title: entry.title.isEmpty ? BrowserPanel.display(url) : entry.title, url: url, detail: BrowserPanel.display(url)))
            count += 1
        }
        count = 0
        for entry in history where count < limit * 2 {
            guard let url = URL(string: entry.url) else { continue }
            let before = rows.count
            add(Row(kind: .history(entry.id), title: entry.title.isEmpty ? BrowserPanel.display(url) : entry.title, url: url, detail: BrowserPanel.display(url)))
            if rows.count > before { count += 1 }
        }
        if let search, !BrowserStartView.looksLikeAddress(typed) || rows.isEmpty {
            rows.append(Row(kind: .search, title: "Search \(engine) for “\(typed.trimmingCharacters(in: .whitespaces))”", url: search, detail: ""))
        }
        return rows
    }
}

/// The suggestions under the address field: a borderless panel that never
/// takes the keyboard — the field keeps it; ↑↓ pick, ↩ opens, a click opens.
///
/// Drawn in the chrome's own colours, opaque, its appearance the theme's: a
/// child window takes none of its parent's appearance, so a system material
/// here came out in the system's light or dark while the text was the
/// theme's — pale text on a light grey box. It follows a theme picked in
/// Settings ▸ Themes as the rest of the chrome does.
@MainActor
package final class BrowserOmniboxPanel {
    /// What the panel draws with, from the chrome (pure but for reading it).
    package struct Colors: Equatable {
        package var isDark: Bool
        /// Opaque: the window's ground, what the palette floats on too.
        package var background: NSColor
        /// The 1 px edge.
        package var border: NSColor
        package var text: NSColor
        /// The grey line — 4.5:1 at least (7:1 at high contrast) on the
        /// background and on the picked row.
        package var detail: NSColor
        /// The picked row, opaque: the accent over the background.
        package var highlight: NSColor

        @MainActor package init(_ chrome: ChromeTheme) {
            let dark = chrome.isDark
            let ground = Self.rgb(chrome.stripNS)
            let picked = Self.rgb(chrome.accentNS).over(ground, alpha: dark ? 0.34 : 0.22)
            let grounds = [ground, picked]
            let floor = ChromeContrast.floors(high: chrome.highContrast).secondary
            let fg = Self.rgb(chrome.textNS)
            let title = ChromeContrast.floored(fg, alpha: 1, on: grounds, floor: floor, dark: dark)
            let dim = ChromeContrast.floored(fg, alpha: 0.62, on: grounds, floor: floor, dark: dark)
            isDark = dark
            background = Self.ns(ground, 1)
            border = (dark ? NSColor.white : .black).withAlphaComponent(chrome.highContrast ? 0.4 : (dark ? 0.16 : 0.14))
            text = Self.ns(title.color, title.alpha)
            detail = Self.ns(dim.color, dim.alpha)
            highlight = Self.ns(picked, 1)
        }

        package var appearance: NSAppearance? { NSAppearance(named: isDark ? .darkAqua : .aqua) }

        package static func rgb(_ color: NSColor) -> ChromeContrast.RGB {
            let c = color.usingColorSpace(.sRGB) ?? color
            return ChromeContrast.RGB(Double(c.redComponent), Double(c.greenComponent), Double(c.blueComponent))
        }

        private static func ns(_ color: ChromeContrast.RGB, _ alpha: Double) -> NSColor {
            NSColor(srgbRed: CGFloat(color.red), green: CGFloat(color.green), blue: CGFloat(color.blue), alpha: CGFloat(alpha))
        }
    }

    private final class Panel: NSPanel {
        override var canBecomeKey: Bool { false }
        override var canBecomeMain: Bool { false }
    }

    private final class RowView: NSView {
        let index: Int
        let pick: (Int) -> Void
        init(index: Int, pick: @escaping (Int) -> Void) {
            self.index = index
            self.pick = pick
            super.init(frame: .zero)
        }
        required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
        override func mouseDown(with event: NSEvent) { pick(index) }
    }

    private let panel: Panel
    private let box = NSView()
    private let stack = NSStackView()
    package private(set) var rows: [BrowserOmnibox.Row] = []
    package private(set) var selected = -1
    package var onPick: ((BrowserOmnibox.Row) -> Void)?
    private let chrome: ChromeTheme
    /// The colours drawn now — the scenario's and the field's selection.
    package private(set) var colors: Colors
    private var themeObserver: AnyCancellable?

    package init(chrome: ChromeTheme) {
        self.chrome = chrome
        colors = Colors(chrome)
        panel = Panel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isFloatingPanel = true
        panel.hasShadow = true
        panel.backgroundColor = .clear
        panel.isOpaque = false
        box.wantsLayer = true
        box.layer?.cornerRadius = 8
        box.layer?.cornerCurve = .continuous
        box.layer?.borderWidth = 1
        box.layer?.masksToBounds = true
        stack.orientation = .vertical
        stack.spacing = 0
        stack.alignment = .leading
        stack.translatesAutoresizingMaskIntoConstraints = false
        box.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: box.leadingAnchor), stack.trailingAnchor.constraint(equalTo: box.trailingAnchor),
            stack.topAnchor.constraint(equalTo: box.topAnchor, constant: 4),
        ])
        panel.contentView = box
        panel.setAccessibilityIdentifier("browserOmnibox")
        restyle()
        // `objectWillChange` comes before the colours change: read them a turn later.
        themeObserver = chrome.objectWillChange.receive(on: DispatchQueue.main).sink { [weak self] _ in self?.restyle() }
    }

    /// The colours read again from the chrome, and drawn.
    private func restyle() {
        colors = Colors(chrome)
        panel.appearance = colors.appearance
        box.appearance = colors.appearance
        box.layer?.backgroundColor = colors.background.cgColor
        box.layer?.borderColor = colors.border.cgColor
        if isShown { redraw() }
    }

    /// Up under the field (what was shown, not hidden since — a window
    /// macOS hasn't put on screen yet counts as shown).
    package private(set) var isShown = false

    /// Shown under `field` with `rows`, none picked; hidden with none.
    package func show(_ rows: [BrowserOmnibox.Row], under field: NSView) {
        self.rows = rows
        selected = -1
        guard !rows.isEmpty, let window = field.window else { return hide() }
        redraw()
        let rowHeight: CGFloat = 40
        let width = max(field.bounds.width, 380)
        let height = CGFloat(rows.count) * rowHeight + 8
        let origin = window.convertPoint(toScreen: field.convert(NSPoint(x: 0, y: field.isFlipped ? field.bounds.height : 0), to: nil))
        panel.setFrame(NSRect(x: origin.x, y: origin.y - height - 4, width: width, height: height), display: true)
        if panel.parent == nil { window.addChildWindow(panel, ordered: .above) }
        panel.orderFront(nil)
        isShown = true
    }

    package func hide() {
        panel.parent?.removeChildWindow(panel)
        panel.orderOut(nil)
        selected = -1
        isShown = false
    }

    /// ↑ ↓: the picked row moves; past the ends nothing is picked.
    package func move(_ step: Int) {
        guard !rows.isEmpty else { return }
        selected = max(-1, min(rows.count - 1, selected + step))
        redraw()
    }

    package var pickedRow: BrowserOmnibox.Row? { rows.indices.contains(selected) ? rows[selected] : nil }

    /// A row gone (⇧⌫ deleted its history entry).
    package func remove(at index: Int) {
        guard rows.indices.contains(index) else { return }
        rows.remove(at: index)
        selected = min(selected, rows.count - 1)
        if rows.isEmpty { hide() } else { redraw() }
    }

    private func redraw() {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for (index, row) in rows.enumerated() {
            let view = RowView(index: index) { [weak self] picked in
                guard let self, self.rows.indices.contains(picked) else { return }
                self.onPick?(self.rows[picked])
            }
            view.wantsLayer = true
            view.layer?.backgroundColor = index == selected ? colors.highlight.cgColor : NSColor.clear.cgColor
            view.layer?.cornerRadius = 5
            let icon = NSImageView()
            icon.image = NSImage(systemSymbolName: Self.symbol(row.kind), accessibilityDescription: nil)
            icon.contentTintColor = colors.detail
            if !row.host.isEmpty, row.kind != .search {
                BrowserFavicons.image(host: row.host) { [weak icon] image in if let image { icon?.image = image } }
            }
            let title = NSTextField(labelWithString: row.title)
            title.font = .systemFont(ofSize: 12.5)
            title.textColor = colors.text
            title.lineBreakMode = .byTruncatingTail
            let detail = NSTextField(labelWithString: row.detail)
            detail.font = .systemFont(ofSize: 11)
            detail.textColor = colors.detail
            detail.lineBreakMode = .byTruncatingMiddle
            for subview in [icon, title, detail] as [NSView] {
                subview.translatesAutoresizingMaskIntoConstraints = false
                view.addSubview(subview)
            }
            view.translatesAutoresizingMaskIntoConstraints = false
            view.setAccessibilityElement(true)
            view.setAccessibilityRole(.button)
            view.setAccessibilityLabel("\(row.title), \(row.detail)")
            view.setAccessibilityIdentifier("browserOmnibox-\(index)")
            NSLayoutConstraint.activate([
                view.heightAnchor.constraint(equalToConstant: 40),
                icon.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 10), icon.centerYAnchor.constraint(equalTo: view.centerYAnchor),
                icon.widthAnchor.constraint(equalToConstant: 16), icon.heightAnchor.constraint(equalToConstant: 16),
                title.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 8),
                title.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -10),
                title.topAnchor.constraint(equalTo: view.topAnchor, constant: 4),
                detail.leadingAnchor.constraint(equalTo: title.leadingAnchor),
                detail.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -10),
                detail.topAnchor.constraint(equalTo: title.bottomAnchor, constant: 1),
            ])
            stack.addArrangedSubview(view)
            view.leadingAnchor.constraint(equalTo: stack.leadingAnchor, constant: 4).isActive = true
            view.trailingAnchor.constraint(equalTo: stack.trailingAnchor, constant: -4).isActive = true
        }
    }

    private static func symbol(_ kind: BrowserOmnibox.Kind) -> String {
        switch kind {
        case .page: "square.on.square"
        case .server: "network"
        case .saved: BrowserPanel.savedSymbol
        case .history: "clock"
        case .search: "magnifyingglass"
        }
    }
}
