import AppKit
import Combine

/// The extensions' buttons in the browser's toolbar, for the page
/// showing: each one's icon and label, its badge, and a dot when it asks
/// for this site and nobody has answered yet. A press asks for the site
/// first, then does the extension's action (its popup from the button).
/// Empty — no width — when no extension runs.
@MainActor
package final class BrowserExtensionBar: NSStackView {
    package private(set) weak var workspace: BrowserWorkspace?
    /// Whether its buttons show in the toolbar (`browser.toolbarExtensions`);
    /// off, they are under ⋯ ▸ Extensions.
    package var allowed = true {
        didSet { if allowed != oldValue { isHidden = lastActions.isEmpty || !allowed } }
    }
    private weak var page: BrowserSession?
    private var buttons: [String: ExtensionActionButton] = [:]
    private var observer: AnyCancellable?
    private let extensions: BrowserExtensions
    private let tint: NSColor

    package init(extensions: BrowserExtensions = .shared, tint: NSColor) {
        self.extensions = extensions
        self.tint = tint
        super.init(frame: .zero)
        orientation = .horizontal
        spacing = 2
        identifier = NSUserInterfaceItemIdentifier("browserExtensionBar")
        setContentHuggingPriority(.required, for: .horizontal)
        observer = extensions.actionsChanged.receive(on: DispatchQueue.main).sink { [weak self] in self?.redraw() }
        extensions.register(self)
    }

    package required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// The page the column shows now.
    package func show(_ page: BrowserSession?, in workspace: BrowserWorkspace?) {
        self.page = page
        self.workspace = workspace
        extensions.shown(workspace)
        redraw()
    }

    package func button(for id: String) -> NSView? { buttons[id] }

    /// What the bar shows, for the scenario: each button's id, label, badge.
    package var shown: [BrowserExtensions.Action] { lastActions }
    private var lastActions: [BrowserExtensions.Action] = []

    private func redraw() {
        let actions = extensions.actions(for: page)
        guard actions != lastActions || actions.count != buttons.count else { return }
        lastActions = actions
        let ids = Set(actions.map(\.id))
        for (id, button) in buttons where !ids.contains(id) {
            button.removeFromSuperview()
            buttons[id] = nil
        }
        for action in actions {
            let button = buttons[action.id] ?? makeButton(action.id)
            button.update(action, tint: tint)
            if button.superview == nil { addArrangedSubview(button) }
        }
        isHidden = actions.isEmpty || !allowed
    }

    private func makeButton(_ id: String) -> ExtensionActionButton {
        let button = ExtensionActionButton(id: id)
        button.target = self
        button.action = #selector(pressed(_:))
        button.widthAnchor.constraint(equalToConstant: 24).isActive = true
        button.heightAnchor.constraint(equalToConstant: 24).isActive = true
        buttons[id] = button
        return button
    }

    @objc private func pressed(_ sender: ExtensionActionButton) { press(sender.extensionID) }

    /// The button's press (the scenario's too).
    /// `anchor`: where its popup points — ⋯ when the buttons aren't shown.
    package func press(_ id: String, anchor shown: NSView? = nil) {
        let page = self.page
        let anchor = shown ?? buttons[id]
        Task { await extensions.press(id, page: page, anchor: anchor) }
    }

    package override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil)
        guard let button = buttons.values.first(where: { $0.frame.contains(point) }) else { return nil }
        let menu = NSMenu()
        let options = NSMenuItem(title: "Options…", action: #selector(openOptions(_:)), keyEquivalent: "")
        options.target = self
        options.representedObject = button.extensionID
        menu.addItem(options)
        if let site = page?.url, let pattern = BrowserExtensionSites.pattern(for: site),
            extensions.store.record(button.extensionID)?.grants.contains(where: { $0.pattern == pattern }) == true
        {
            let revoke = NSMenuItem(title: "Don't Allow on \(site.host ?? "This Website")", action: #selector(revokeSite(_:)), keyEquivalent: "")
            revoke.target = self
            revoke.representedObject = button.extensionID
            menu.addItem(revoke)
        }
        return menu
    }

    @objc private func openOptions(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String else { return }
        extensions.openOptions(id)
    }

    @objc private func revokeSite(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String, let url = page?.url else { return }
        extensions.answer(id, .deny, for: url)
    }
}

/// One extension's button: its icon, its badge over the corner, a dot
/// when it waits to be allowed on this site.
@MainActor
final class ExtensionActionButton: NSButton {
    let extensionID: String
    private let badge = NSTextField(labelWithString: "")
    private let dot = NSView()

    init(id: String) {
        extensionID = id
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        isBordered = false
        imagePosition = .imageOnly
        imageScaling = .scaleProportionallyDown
        identifier = NSUserInterfaceItemIdentifier("browserExtensionAction-\(id)")
        badge.font = .systemFont(ofSize: 8, weight: .bold)
        badge.textColor = .white
        badge.wantsLayer = true
        badge.layer?.backgroundColor = NSColor.systemRed.cgColor
        badge.layer?.cornerRadius = 4
        badge.alignment = .center
        badge.identifier = NSUserInterfaceItemIdentifier("browserExtensionBadge-\(id)")
        badge.translatesAutoresizingMaskIntoConstraints = false
        dot.wantsLayer = true
        dot.layer?.backgroundColor = NSColor.systemOrange.cgColor
        dot.layer?.cornerRadius = 3
        dot.translatesAutoresizingMaskIntoConstraints = false
        addSubview(badge)
        addSubview(dot)
        NSLayoutConstraint.activate([
            badge.trailingAnchor.constraint(equalTo: trailingAnchor, constant: 2),
            badge.bottomAnchor.constraint(equalTo: bottomAnchor, constant: 1),
            badge.heightAnchor.constraint(equalToConstant: 10),
            badge.widthAnchor.constraint(greaterThanOrEqualToConstant: 10),
            dot.trailingAnchor.constraint(equalTo: trailingAnchor),
            dot.topAnchor.constraint(equalTo: topAnchor, constant: 1),
            dot.widthAnchor.constraint(equalToConstant: 6),
            dot.heightAnchor.constraint(equalToConstant: 6),
        ])
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func update(_ action: BrowserExtensions.Action, tint: NSColor) {
        image = action.icon ?? NSImage(systemSymbolName: "puzzlepiece.extension", accessibilityDescription: nil)
        contentTintColor = action.icon == nil ? tint : nil
        isEnabled = action.enabled || action.needsAccess
        badge.stringValue = action.badge
        badge.isHidden = action.badge.isEmpty
        dot.isHidden = !action.needsAccess
        let label = action.label.isEmpty ? "Extension" : action.label
        toolTip = action.needsAccess ? "\(label) — asks to read and change this site; press to answer" : label
        setAccessibilityLabel(action.badge.isEmpty ? label : "\(label), \(action.badge)")
    }
}
