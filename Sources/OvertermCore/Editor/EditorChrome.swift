import AppKit

/// What the header's eye shows over the text — each said in its own words
/// (NOTE-U6): a Markdown file rendered, a note's reading view, a drawing's
/// canvas, a Bruno request's form, a data file's rows, an SVG drawn. Pure.
package enum PreviewKind: Sendable, Equatable {
    case markdown, note, drawing, canvas, base, request, table, image, model

    /// The eye's tooltip: what a press shows.
    package func title(showing: Bool) -> String {
        switch self {
        case .markdown: showing ? "Back to the Markdown" : "Preview Markdown"
        case .note: showing ? "Back to Editing the Note" : "Reading View"
        case .drawing: showing ? "The Drawing's Text" : "Show the Drawing"
        case .canvas: showing ? "The Canvas's Text" : "Show the Canvas"
        case .base: showing ? "The Base's YAML" : "Show the Base"
        case .request: showing ? "The .bru file's text" : "Back to the request"
        case .table: showing ? "The File's Text" : "Show as a Table"
        case .image: showing ? "The File's Text" : "Show the Image"
        case .model: showing ? "Open as Text" : "Show in 3D"
        }
    }
}

/// A note's three modes, as Obsidian has them (NOTE-U6): the Markdown as
/// written, Live Preview, and the reading view. Pure.
package enum NoteMode: Int, CaseIterable, Sendable {
    case source, live, reading

    package var label: String {
        switch self {
        case .source: "Source"
        case .live: "Live"
        case .reading: "Reading"
        }
    }

    package static let help = "How the note shows: its Markdown as written, Live Preview as you edit, or the reading view"

    /// The mode a note is in, from its two switches.
    package static func of(showsPreview: Bool, livePreview: Bool) -> NoteMode {
        showsPreview ? .reading : (livePreview ? .live : .source)
    }
}

/// The editor's header: a tab per open file (name, unsaved dot, ✕), then
/// zoom, open-in-app and close. AppKit: a SwiftUI header in this pane,
/// created while the pane was collapsed, never drew.
@MainActor
package final class EditorHeaderView: NSView {
    package struct Item: Equatable {
        package let name: String
        package let path: String
        package let dirty: Bool
        /// The checkout the file is in when it isn't the selected tab's
        /// (EDIT-G13): its folder's name, shown on the tab.
        package let elsewhere: String?

        package init(name: String, path: String, dirty: Bool, elsewhere: String? = nil) {
            self.name = name
            self.path = path
            self.dirty = dirty
            self.elsewhere = elsewhere
        }
    }

    /// The checkout `path` is in when it isn't `root`, the selected tab's
    /// (EDIT-G13): `fileRoot`'s folder name. Nil when it is in `root` (a
    /// submodule under it too), when no tab's checkout is known, or when
    /// the file is in no checkout at all. Pure.
    package nonisolated static func elsewhere(path: String, root: String?, fileRoot: String?) -> String? {
        guard let root, let fileRoot, fileRoot != root else { return nil }
        if path == root || path.hasPrefix(root + "/") { return nil }
        return (fileRoot as NSString).lastPathComponent
    }

    package var onSelect: ((Int) -> Void)?
    package var onCloseTab: ((Int) -> Void)?
    /// A tab's right-click menu (EDIT-U7), built when asked: its file's
    /// apps and whether its neighbours are saved change.
    package var tabMenu: ((Int) -> NSMenu?)?
    package var onZoom: (() -> Void)?
    package var onPreview: (() -> Void)?
    /// A note's mode picked in the header (NOTE-U6).
    package var onNoteMode: ((NoteMode) -> Void)?
    /// The ± toggle: the file against HEAD inline (EDIT-N2).
    package var onInlineDiff: (() -> Void)?
    package var onReveal: (() -> Void)?
    package var onClose: (() -> Void)?
    package var revealMenu: (() -> NSMenu?)? {
        didSet { reveal.menuProvider = revealMenu }
    }

    private var background: NSColor
    private var text: NSColor
    private var accent: NSColor
    private let tabs = NSStackView()
    private let scroll = NSScrollView()
    private let zoom = NSButton()
    private let preview = NSButton()
    private let inlineDiff = NSButton()
    /// A note's three modes — as written, Live Preview, reading — said and
    /// switched (NOTE-U6); collapsed to nothing for any other file.
    private let noteMode = NSSegmentedControl(
        labels: NoteMode.allCases.map(\.label), trackingMode: .selectOne, target: nil, action: nil)
    private var noteModeWidth: NSLayoutConstraint?
    private var noteModeGap: NSLayoutConstraint?
    private var inlineDiffShown: (available: Bool, showing: Bool) = (false, false)
    private let reveal = MenuButton()
    private let close = NSButton()
    /// The tabs as shown — the scenarios' read.
    package private(set) var items: [Item] = []
    private var active = -1
    private var zoomed = false
    private var previewShown: (available: Bool, showing: Bool, kind: PreviewKind) = (false, false, .markdown)
    /// Whether the eye shows, for checks.
    package var previewAvailable: Bool { previewShown.available }
    /// What the eye shows over the text, for checks.
    package var previewKind: PreviewKind { previewShown.kind }

    /// A command's key as bound now ("editor.toggleZoom" → "⇧⎋"); nil
    /// while unbound. The keybindings are the app's, above this module:
    /// the editor sets it (`EditorViewController`), and a key written into
    /// a tooltip would go wrong the moment its command was rebound.
    package static var boundKey: @MainActor (String) -> String? = { _ in nil }

    /// "Zoom Editor — ⇧⎋", or the title alone while the command has no key.
    package static func tip(_ title: String, command: String) -> String {
        boundKey(command).map { key in "\(title) — \(key)" } ?? title
    }

    package override func draw(_ dirtyRect: NSRect) {
        background.setFill()
        dirtyRect.intersection(bounds).fill()
        text.withAlphaComponent(0.08).setFill()
        NSRect(x: 0, y: 0, width: bounds.width, height: 1).fill()
    }

    nonisolated package override var isFlipped: Bool { true }

    package init(background: NSColor, text: NSColor, accent: NSColor) {
        self.background = background
        self.text = text
        self.accent = accent
        super.init(frame: .zero)
        // Views don't clip by default since macOS 14: a fill of the dirty
        // rect reached past this one and painted over the whole editor.
        clipsToBounds = true
        tabs.orientation = .horizontal
        tabs.spacing = 0
        tabs.alignment = .centerY
        tabs.translatesAutoresizingMaskIntoConstraints = false
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(tabs)
        scroll.documentView = document
        scroll.drawsBackground = false
        scroll.hasHorizontalScroller = false
        scroll.hasVerticalScroller = false
        scroll.horizontalScrollElasticity = .allowed
        scroll.verticalScrollElasticity = .none

        Self.style(
            preview, "eye", tip: Self.tip("Preview Markdown", command: "editor.markdownPreview"), color: text, target: self, action: #selector(togglePreview))
        preview.identifier = NSUserInterfaceItemIdentifier("markdownPreviewButton")
        preview.isHidden = true
        Self.style(
            inlineDiff, "plus.forwardslash.minus", tip: Self.tip("Show Inline Diff", command: "editor.inlineDiff"), color: text, target: self,
            action: #selector(toggleInlineDiff))
        inlineDiff.identifier = NSUserInterfaceItemIdentifier("inlineDiffButton")
        inlineDiff.isHidden = true
        noteMode.controlSize = .mini
        noteMode.font = .systemFont(ofSize: 10)
        noteMode.target = self
        noteMode.action = #selector(pickNoteMode)
        noteMode.identifier = NSUserInterfaceItemIdentifier("noteModeControl")
        noteMode.toolTip = NoteMode.help
        noteMode.setAccessibilityLabel("Note mode")
        noteMode.isHidden = true
        Self.style(
            zoom, "arrow.up.left.and.arrow.down.right", tip: Self.tip("Zoom Editor", command: "editor.toggleZoom"), color: text, target: self,
            action: #selector(zoomEditor))
        zoom.identifier = NSUserInterfaceItemIdentifier("zoomEditor")
        Self.style(reveal, "arrow.up.forward.app", tip: OpenWith.openTitle(nil), color: text, target: self, action: #selector(revealFile))
        reveal.identifier = NSUserInterfaceItemIdentifier("openExternally")
        Self.style(close, "xmark", tip: "Close Editor", color: text, target: self, action: #selector(closeEditor))
        close.identifier = NSUserInterfaceItemIdentifier("closeEditor")
        for view in [scroll, noteMode, inlineDiff, preview, zoom, reveal, close] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.topAnchor.constraint(equalTo: topAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -1),
            scroll.trailingAnchor.constraint(equalTo: noteMode.leadingAnchor, constant: -6),
            noteMode.centerYAnchor.constraint(equalTo: centerYAnchor),
            inlineDiff.trailingAnchor.constraint(equalTo: preview.leadingAnchor, constant: -2),
            inlineDiff.centerYAnchor.constraint(equalTo: centerYAnchor),
            inlineDiff.widthAnchor.constraint(equalToConstant: 22),
            preview.trailingAnchor.constraint(equalTo: zoom.leadingAnchor, constant: -2),
            preview.centerYAnchor.constraint(equalTo: centerYAnchor),
            preview.widthAnchor.constraint(equalToConstant: 22),
            document.topAnchor.constraint(equalTo: scroll.contentView.topAnchor),
            document.leadingAnchor.constraint(equalTo: scroll.contentView.leadingAnchor),
            document.heightAnchor.constraint(equalTo: scroll.contentView.heightAnchor),
            tabs.leadingAnchor.constraint(equalTo: document.leadingAnchor),
            tabs.trailingAnchor.constraint(equalTo: document.trailingAnchor),
            tabs.topAnchor.constraint(equalTo: document.topAnchor),
            tabs.bottomAnchor.constraint(equalTo: document.bottomAnchor),
            close.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            close.centerYAnchor.constraint(equalTo: centerYAnchor),
            close.widthAnchor.constraint(equalToConstant: 22),
            reveal.trailingAnchor.constraint(equalTo: close.leadingAnchor, constant: -2),
            reveal.centerYAnchor.constraint(equalTo: centerYAnchor),
            reveal.widthAnchor.constraint(equalToConstant: 22),
            zoom.trailingAnchor.constraint(equalTo: reveal.leadingAnchor, constant: -2),
            zoom.centerYAnchor.constraint(equalTo: centerYAnchor),
            zoom.widthAnchor.constraint(equalToConstant: 22),
        ])
        // The note's modes take no room until a note shows (`setNoteMode`).
        let modeWidth = noteMode.widthAnchor.constraint(equalToConstant: 0)
        let modeGap = noteMode.trailingAnchor.constraint(equalTo: inlineDiff.leadingAnchor, constant: 0)
        NSLayoutConstraint.activate([modeWidth, modeGap])
        noteModeWidth = modeWidth
        noteModeGap = modeGap
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// The terminal's theme changed while the pane was open
    /// (`EditorViewController.applyTerminalColors`).
    package func recolor(background: NSColor, text: NSColor, accent: NSColor) {
        self.background = background
        self.text = text
        self.accent = accent
        for button in [zoom, preview, inlineDiff, reveal as NSButton] {
            button.contentTintColor = text.withAlphaComponent(0.7)
        }
        close.contentTintColor = text.withAlphaComponent(0.7)
        setInlineDiff(available: inlineDiffShown.available, showing: inlineDiffShown.showing)
        // The tabs carry the colours they were built with.
        let (items, active) = (self.items, self.active)
        self.items = []
        update(items, active: active)
        needsDisplay = true
    }

    package func update(_ items: [Item], active: Int) {
        guard items != self.items || active != self.active else { return }
        // Two files of one name show their folder, as Zed does.
        let names = Dictionary(grouping: items, by: \.name)
        self.items = items
        self.active = active
        tabs.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for (i, item) in items.enumerated() {
            let folder = (names[item.name]?.count ?? 0) > 1 ? (item.path as NSString).deletingLastPathComponent.split(separator: "/").last.map(String.init) : nil
            // Another checkout's file says whose, over its folder (EDIT-G13).
            let tab = EditorTabView(
                item: item, folder: folder, isActive: i == active, text: text, accent: accent, background: background,
                select: { [weak self] in self?.onSelect?(i) }, close: { [weak self] in self?.onCloseTab?(i) },
                menu: { [weak self] in self?.tabMenu?(i) })
            tabs.addArrangedSubview(tab)
            tab.heightAnchor.constraint(equalTo: tabs.heightAnchor).isActive = true
        }
        // The active tab into view once laid out — not by forcing a layout
        // here, which may be called from inside one.
        if active >= 0, active < tabs.arrangedSubviews.count {
            let tab = tabs.arrangedSubviews[active]
            DispatchQueue.main.async { tab.scrollToVisible(tab.bounds) }
        }
    }

    /// The keybindings changed: every tooltip that names a key, again.
    package func keysChanged() {
        setZoomed(zoomed)
        setPreview(available: previewShown.available, showing: previewShown.showing, kind: previewShown.kind)
        setInlineDiff(available: inlineDiffShown.available, showing: inlineDiffShown.showing)
        // The tabs' unsaved dots name Save's key.
        let (items, active) = (self.items, self.active)
        self.items = []
        update(items, active: active)
    }

    package func setZoomed(_ zoomed: Bool) {
        self.zoomed = zoomed
        let symbol = zoomed ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right"
        zoom.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: 11, weight: .medium))
        zoom.toolTip = Self.tip(zoomed ? "Give the Terminal Back" : "Zoom Editor", command: "editor.toggleZoom")
        zoom.setAccessibilityLabel(zoom.toolTip)
    }

    /// "Open in Zed", or "Open With…" while no app is picked.
    package func setRevealTitle(_ tip: String) {
        reveal.toolTip = tip
        reveal.setAccessibilityLabel(tip)
    }

    @discardableResult
    package static func style<Button: NSButton>(
        _ button: Button, _ symbol: String, tip: String, color: NSColor, target: AnyObject, action: Selector, size: CGFloat = 11
    ) -> Button {
        button.image =
            NSImage(systemSymbolName: symbol, accessibilityDescription: tip)?
            .withSymbolConfiguration(.init(pointSize: size, weight: .medium)) ?? NSImage()
        button.imagePosition = .imageOnly
        button.title = ""
        button.target = target
        button.action = action
        button.isBordered = false
        button.contentTintColor = color.withAlphaComponent(0.7)
        button.toolTip = tip
        button.setAccessibilityLabel(tip)
        return button
    }

    /// Markdown files only: the eye shows it rendered, the brackets go back.
    /// The eye: Markdown rendered, a note's reading view, a drawing's
    /// canvas, or a Bruno request shown as one — and the way back to the
    /// text, each said in its own words (NOTE-U6).
    package func setPreview(available: Bool, showing: Bool, kind: PreviewKind = .markdown) {
        previewShown = (available, showing, kind)
        preview.isHidden = !available
        let symbol = showing ? "chevron.left.forwardslash.chevron.right" : (kind == .request ? "arrow.left.arrow.right" : "eye")
        preview.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: 11, weight: .medium))
        preview.toolTip = Self.tip(kind.title(showing: showing), command: "editor.markdownPreview")
        preview.setAccessibilityLabel(preview.toolTip)
    }

    /// The note's mode shown and picked; nil for a file that isn't a note.
    package func setNoteMode(_ mode: NoteMode?) {
        noteMode.isHidden = mode == nil
        if let mode { noteMode.selectedSegment = mode.rawValue }
        // Hidden, it takes no room: the tabs reach the buttons as before.
        noteModeWidth?.constant = mode == nil ? 0 : 150
        noteModeGap?.constant = mode == nil ? 0 : -6
        noteMode.setAccessibilityValue(mode?.label)
    }

    /// The mode shown, for checks: nil while the control is hidden.
    package var shownNoteMode: NoteMode? { noteMode.isHidden ? nil : NoteMode(rawValue: noteMode.selectedSegment) }

    @objc private func pickNoteMode() {
        guard let mode = NoteMode(rawValue: noteMode.selectedSegment) else { return }
        onNoteMode?(mode)
    }

    /// A file on disk: the ± shows it against HEAD inline, accented while it does.
    package func setInlineDiff(available: Bool, showing: Bool) {
        inlineDiffShown = (available, showing)
        inlineDiff.isHidden = !available
        inlineDiff.contentTintColor = showing ? accent : text.withAlphaComponent(0.7)
        inlineDiff.toolTip = Self.tip(showing ? "Hide Inline Diff" : "Show Inline Diff", command: "editor.inlineDiff")
        inlineDiff.setAccessibilityLabel(inlineDiff.toolTip)
        inlineDiff.setAccessibilityValue(showing ? "on" : "off")
    }

    package var inlineDiffToggle: (available: Bool, showing: Bool) { inlineDiffShown }

    @objc private func toggleInlineDiff() { onInlineDiff?() }
    @objc private func togglePreview() { onPreview?() }
    @objc private func zoomEditor() { onZoom?() }
    @objc private func revealFile() { onReveal?() }
    @objc private func closeEditor() { onClose?() }
}

private final class FlippedView: NSView {
    nonisolated override var isFlipped: Bool { true }
}

/// One file's tab: its name (and folder, when two share a name), a dot while
/// unsaved that turns into ✕ under the mouse. Middle-click closes it; a
/// right-click is its menu (EDIT-U7).
@MainActor
private final class EditorTabView: NSView {
    private let select: () -> Void
    private let close: () -> Void
    private let tabMenu: () -> NSMenu?
    private let isActive: Bool
    private let accent: NSColor
    private let text: NSColor
    private let closeButton = NSButton()
    private let dot = NSView()
    private let dirty: Bool
    private var hovering = false {
        didSet { updateMarks() }
    }

    init(
        item: EditorHeaderView.Item, folder: String?, isActive: Bool, text: NSColor, accent: NSColor, background: NSColor,
        select: @escaping () -> Void, close: @escaping () -> Void, menu: @escaping () -> NSMenu?
    ) {
        self.select = select
        self.close = close
        self.tabMenu = menu
        self.isActive = isActive
        self.accent = accent
        self.text = text
        dirty = item.dirty
        super.init(frame: .zero)
        // Views don't clip by default since macOS 14: a fill of the dirty
        // rect reached past this one and painted over the whole editor.
        clipsToBounds = true
        toolTip = item.elsewhere.map { "\(item.path)\nIn the checkout “\($0)”, not this tab's" } ?? item.path
        let title = NSTextField(labelWithString: item.name)
        title.font = .systemFont(ofSize: 12, weight: isActive ? .medium : .regular)
        title.textColor = text.withAlphaComponent(isActive ? 1 : 0.6)
        title.lineBreakMode = .byTruncatingMiddle
        let stack = NSStackView(views: [title])
        stack.spacing = 5
        if let elsewhere = item.elsewhere {
            let detail = NSTextField(labelWithString: elsewhere)
            detail.font = NSFontManager.shared.convert(.systemFont(ofSize: 11), toHaveTrait: .italicFontMask)
            detail.textColor = text.withAlphaComponent(0.45)
            detail.lineBreakMode = .byTruncatingTail
            detail.identifier = NSUserInterfaceItemIdentifier("editorTabCheckout")
            stack.addArrangedSubview(detail)
        } else if let folder {
            let detail = NSTextField(labelWithString: folder)
            detail.font = .systemFont(ofSize: 11)
            detail.textColor = text.withAlphaComponent(0.4)
            stack.addArrangedSubview(detail)
        }
        EditorHeaderView.style(closeButton, "xmark", tip: "Close \(item.name)", color: text, target: self, action: #selector(closeTab), size: 9)
        dot.wantsLayer = true
        dot.layer?.backgroundColor = text.withAlphaComponent(0.7).cgColor
        dot.layer?.cornerRadius = 3.5
        dot.toolTip = EditorHeaderView.tip("Unsaved", command: "file.save")
        for view in [stack, closeButton, dot] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 14),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
            closeButton.leadingAnchor.constraint(equalTo: stack.trailingAnchor, constant: 6),
            closeButton.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            closeButton.centerYAnchor.constraint(equalTo: centerYAnchor),
            closeButton.widthAnchor.constraint(equalToConstant: 16),
            dot.centerXAnchor.constraint(equalTo: closeButton.centerXAnchor),
            dot.centerYAnchor.constraint(equalTo: closeButton.centerYAnchor),
            dot.widthAnchor.constraint(equalToConstant: 7),
            dot.heightAnchor.constraint(equalToConstant: 7),
            widthAnchor.constraint(lessThanOrEqualToConstant: 260),
        ])
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
        setAccessibilityRole(.radioButton)
        setAccessibilityLabel(item.elsewhere.map { "\(item.name), in the checkout \($0)" } ?? item.name)
        identifier = NSUserInterfaceItemIdentifier("editorTab")
        updateMarks()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func updateMarks() {
        dot.isHidden = !dirty || hovering
        closeButton.isHidden = !(hovering || (isActive && !dirty))
    }

    override func draw(_ dirtyRect: NSRect) {
        if isActive {
            text.withAlphaComponent(0.06).setFill()
            bounds.fill()
            accent.setFill()
            NSRect(x: 0, y: 0, width: bounds.width, height: 1.5).fill()
        }
        text.withAlphaComponent(0.08).setFill()
        NSRect(x: bounds.maxX - 1, y: 6, width: 1, height: bounds.height - 12).fill()
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }
    override func mouseDown(with event: NSEvent) {
        // ⌃-click is the menu's, as a right-click is.
        if event.modifierFlags.contains(.control) { return super.mouseDown(with: event) }
        select()
    }
    override func otherMouseUp(with event: NSEvent) { if event.buttonNumber == 2 { close() } }
    override func menu(for event: NSEvent) -> NSMenu? { tabMenu() ?? super.menu(for: event) }
    @objc private func closeTab() { close() }
}

/// A button with a menu on right-click (NSView asks `menu(for:)`), built
/// when asked: Open With depends on the file and on the app in use.
package final class MenuButton: NSButton {
    package var menuProvider: (() -> NSMenu?)?

    package override func menu(for event: NSEvent) -> NSMenu? {
        menuProvider?() ?? super.menu(for: event)
    }
}

/// Under the header: where the file is (folders › file) and the symbol the
/// caret is in, as Zed's breadcrumbs. A click on it opens ⇧⌘O.
@MainActor
package final class EditorBreadcrumbView: NSView {
    private let label = NSTextField(labelWithString: "")
    private var background: NSColor
    private var text: NSColor
    package var onClick: (() -> Void)?

    package init(background: NSColor, text: NSColor) {
        self.background = background
        self.text = text
        super.init(frame: .zero)
        // Views don't clip by default since macOS 14: a fill of the dirty
        // rect reached past this one and painted over the whole editor.
        clipsToBounds = true
        label.font = .systemFont(ofSize: 11.5)
        label.lineBreakMode = .byTruncatingHead
        // Below the window's own hold on its size (500): a long path is
        // cut short, it never widens the window — past the screen's edge
        // in full screen, a drawing's canvas with it.
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 14),
            label.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -14),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func draw(_ dirtyRect: NSRect) {
        background.setFill()
        dirtyRect.intersection(bounds).fill()
    }

    /// The terminal's theme changed under the pane
    /// (`EditorViewController.applyTerminalColors`): the line is written
    /// again, since its colours are in the attributed string.
    package func recolor(background: NSColor, text: NSColor) {
        self.background = background
        self.text = text
        update(path: lastPath, symbol: lastSymbol, elsewhere: elsewhereShown)
        needsDisplay = true
    }

    private var lastPath: [String] = []
    private var lastSymbol: String?
    /// The other checkout the file showing is in (EDIT-G13) — the tests' read.
    package private(set) var elsewhereShown: String?

    /// `elsewhere`: the checkout the file is in when it isn't the selected
    /// tab's — said first, in a warning colour, so two copies of one file
    /// in two worktrees aren't taken for each other.
    package func update(path: [String], symbol: String?, elsewhere: String? = nil) {
        lastPath = path
        lastSymbol = symbol
        elsewhereShown = elsewhere
        let out = NSMutableAttributedString()
        let dim: [NSAttributedString.Key: Any] = [.foregroundColor: text.withAlphaComponent(0.5), .font: NSFont.systemFont(ofSize: 11.5)]
        let strong: [NSAttributedString.Key: Any] = [.foregroundColor: text.withAlphaComponent(0.85), .font: NSFont.systemFont(ofSize: 11.5)]
        if let elsewhere {
            out.append(
                NSAttributedString(
                    string: "Not this tab's checkout: \(elsewhere)  ·  ",
                    attributes: [.foregroundColor: NSColor.systemOrange, .font: NSFont.systemFont(ofSize: 11.5, weight: .medium)]))
        }
        toolTip = elsewhere.map { "This file is in the checkout “\($0)”, not in the selected tab's" }
        // A long path is cut in its middle then, never the mark at its head.
        label.lineBreakMode = elsewhere == nil ? .byTruncatingHead : .byTruncatingMiddle
        for (i, part) in path.enumerated() {
            if i > 0 { out.append(NSAttributedString(string: "  ›  ", attributes: dim)) }
            out.append(NSAttributedString(string: part, attributes: i == path.count - 1 ? strong : dim))
        }
        if let symbol {
            out.append(NSAttributedString(string: "  ›  ", attributes: dim))
            out.append(NSAttributedString(string: symbol, attributes: strong))
        }
        label.attributedStringValue = out
    }

    package override func mouseDown(with event: NSEvent) { onClick?() }
}

/// The bottom line: problems, vim's mode or command line, then the caret's
/// line and column, indentation, language and its server.
@MainActor
package final class EditorStatusBar: NSView {
    private let problems = NSButton()
    private let mode = NSTextField(labelWithString: "")
    private let position = NSTextField(labelWithString: "")
    private let indent = NSTextField(labelWithString: "")
    private let language = NSTextField(labelWithString: "")
    private let server = NSTextField(labelWithString: "")
    /// The file's line endings and, when not UTF-8, its encoding (EDIT-G9).
    private let ending = NSTextField(labelWithString: "")
    private let encoding = NSTextField(labelWithString: "")
    /// The caret line's blame (GIT-G7): who, when, what — a press opens the commit.
    private let blame = NSButton()
    private var background: NSColor
    private var text: NSColor
    package var onProblems: (() -> Void)?
    package var onBlame: (() -> Void)?

    package init(background: NSColor, text: NSColor) {
        self.background = background
        self.text = text
        super.init(frame: .zero)
        // Views don't clip by default since macOS 14: a fill of the dirty
        // rect reached past this one and painted over the whole editor.
        clipsToBounds = true
        problems.isBordered = false
        problems.target = self
        problems.action = #selector(showProblems)
        problems.toolTip = "Problems in This File"
        problems.identifier = NSUserInterfaceItemIdentifier("editorProblems")
        blame.isBordered = false
        blame.target = self
        blame.action = #selector(showBlame)
        blame.font = .systemFont(ofSize: 11)
        blame.lineBreakMode = .byTruncatingTail
        blame.isHidden = true
        blame.identifier = NSUserInterfaceItemIdentifier("editorBlame")
        blame.setAccessibilityIdentifier("editorBlame")
        blame.setContentCompressionResistancePriority(.defaultLow - 1, for: .horizontal)
        for label in [mode, position, indent, ending, encoding, language, server] {
            label.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
            label.textColor = text.withAlphaComponent(0.6)
            label.lineBreakMode = .byTruncatingTail
        }
        recolorLabels()
        mode.font = .monospacedSystemFont(ofSize: 11, weight: .semibold)
        position.identifier = NSUserInterfaceItemIdentifier("editorPosition")
        mode.identifier = NSUserInterfaceItemIdentifier("editorMode")
        let left = NSStackView(views: [problems, mode, blame])
        left.spacing = 14
        ending.identifier = NSUserInterfaceItemIdentifier("editorLineEnding")
        encoding.identifier = NSUserInterfaceItemIdentifier("editorEncoding")
        ending.isHidden = true
        encoding.isHidden = true
        let right = NSStackView(views: [position, indent, ending, encoding, language, server])
        right.spacing = 16
        for view in [left, right] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        mode.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        NSLayoutConstraint.activate([
            left.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            left.centerYAnchor.constraint(equalTo: centerYAnchor),
            right.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            right.centerYAnchor.constraint(equalTo: centerYAnchor),
            left.trailingAnchor.constraint(lessThanOrEqualTo: right.leadingAnchor, constant: -12),
        ])
        update(errors: 0, warnings: 0)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// The terminal's theme changed under the pane.
    package func recolor(background: NSColor, text: NSColor) {
        self.background = background
        self.text = text
        recolorLabels()
        needsDisplay = true
    }

    private func recolorLabels() {
        for label in [mode, position, indent, ending, language, server] {
            label.textColor = text.withAlphaComponent(0.6)
        }
        // Not UTF-8 is worth seeing: Latin-1 is read only.
        encoding.textColor = NSColor.systemOrange
        problems.contentTintColor = text.withAlphaComponent(0.7)
        blame.contentTintColor = text.withAlphaComponent(0.6)
        blame.attributedTitle = NSAttributedString(
            string: blame.title, attributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: text.withAlphaComponent(0.6)])
    }

    /// The caret line's blame, or nothing (no repository, an edited or new file).
    package func update(blame said: String?, help: String?) {
        guard said != (blame.isHidden ? nil : blame.title) || help != blame.toolTip else { return }
        blame.isHidden = said == nil
        blame.title = said ?? ""
        blame.attributedTitle = NSAttributedString(
            string: said ?? "", attributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: text.withAlphaComponent(0.6)])
        blame.toolTip = help
    }

    /// What the bar says of the caret line's blame now — the tests' read.
    package var blameShown: String? { blame.isHidden ? nil : blame.title }

    @objc private func showBlame() { onBlame?() }

    package override func draw(_ dirtyRect: NSRect) {
        background.setFill()
        dirtyRect.intersection(bounds).fill()
        text.withAlphaComponent(0.08).setFill()
        NSRect(x: 0, y: bounds.maxY - 1, width: bounds.width, height: 1).fill()
    }

    private var counts: (errors: Int, warnings: Int)?

    package func update(errors: Int, warnings: Int) {
        // Every caret move updates the bar: only a change reaches the button.
        if let counts, counts == (errors, warnings) { return }
        counts = (errors, warnings)
        let out = NSMutableAttributedString()
        let font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        func add(_ symbol: String, _ count: Int, _ color: NSColor) {
            let attachment = NSTextAttachment()
            attachment.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: 10, weight: .medium).applying(.init(paletteColors: [color])))
            out.append(NSAttributedString(attachment: attachment))
            out.append(NSAttributedString(string: " \(count)  ", attributes: [.font: font, .foregroundColor: text.withAlphaComponent(0.6)]))
        }
        add("xmark.circle", errors, errors > 0 ? NSColor.systemRed : text.withAlphaComponent(0.5))
        add("exclamationmark.triangle", warnings, warnings > 0 ? NSColor.systemYellow : text.withAlphaComponent(0.5))
        problems.attributedTitle = out
        problems.setAccessibilityLabel("\(errors) errors, \(warnings) warnings")
    }

    package func update(mode text: String) {
        if mode.stringValue != text { mode.stringValue = text }
        if mode.isHidden != text.isEmpty { mode.isHidden = text.isEmpty }
    }

    package func update(line: Int, column: Int, selected: Int, cursors: Int) {
        var value = "\(line):\(column)"
        if cursors > 1 {
            value += " (\(cursors) selections)"
        } else if selected > 0 {
            value += " (\(selected) selected)"
        }
        if position.stringValue != value { position.stringValue = value }
    }

    package func update(indent: String, language: String, server: String?) {
        if self.indent.stringValue != indent { self.indent.stringValue = indent }
        if self.language.stringValue != language { self.language.stringValue = language }
        if self.server.stringValue != server ?? "" {
            self.server.stringValue = server ?? ""
            self.server.isHidden = server == nil
            self.server.toolTip = server.map { "Language server: \($0)" }
        }
    }

    /// The line endings ("LF", "CRLF", "Mixed"; nil hides it) and the
    /// encoding — said only when it isn't UTF-8, with why when it is read
    /// only.
    package func update(ending: String?, encoding: String?, encodingHelp: String?) {
        if self.ending.stringValue != ending ?? "" {
            self.ending.stringValue = ending ?? ""
            self.ending.toolTip = ending == "Mixed" ? "Line endings: both LF and CRLF" : ending.map { "Line endings: \($0)" }
        }
        if self.ending.isHidden != (ending == nil) { self.ending.isHidden = ending == nil }
        if self.encoding.stringValue != encoding ?? "" { self.encoding.stringValue = encoding ?? "" }
        if self.encoding.isHidden != (encoding == nil) { self.encoding.isHidden = encoding == nil }
        if self.encoding.toolTip != encodingHelp { self.encoding.toolTip = encodingHelp }
    }

    /// What the bar says of the line endings and the encoding — the tests' read.
    package var endingShown: String? { ending.isHidden ? nil : ending.stringValue }
    package var encodingShown: String? { encoding.isHidden ? nil : encoding.stringValue }

    @objc private func showProblems() { onProblems?() }
}
