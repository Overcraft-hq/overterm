import AppKit
import Combine

/// Saved passwords in the browser's chrome (R3): the key at the address
/// field's end on a page with a login form — its menu the site's saved
/// logins, a pick filling it — and the bar under the address that offers
/// to save (or update) a submitted login: Save, Never for This Site, Not Now.
@MainActor
package final class BrowserLoginControls: NSObject {
    package let keyButton = NSButton()
    package let saveBar: BrowserBackground
    private let saveLabel = NSTextField(labelWithString: "")
    package let saveButton = NSButton(title: "Save", target: nil, action: nil)
    package let neverButton = NSButton(title: "Never for This Site", target: nil, action: nil)
    package let notNowButton = NSButton(title: "Not Now", target: nil, action: nil)
    private var keyWidth: NSLayoutConstraint!
    private var barHeight: NSLayoutConstraint!
    private weak var session: BrowserSession?
    private var observers: [AnyCancellable] = []
    private let text: NSColor
    /// What a fill said that wasn't a fill — the scenario's.
    package private(set) var lastFill: BrowserLoginFill?
    package static let barHeight: CGFloat = 32

    package init(text: NSColor, background: NSColor) {
        self.text = text
        saveBar = BrowserBackground(color: background)
        super.init()
        EditorHeaderView.style(keyButton, "key.fill", tip: "Saved passwords for this site", color: text, target: self, action: #selector(keyPressed), size: 11)
        keyButton.identifier = NSUserInterfaceItemIdentifier("browserLoginKey")
        keyButton.setAccessibilityLabel("Saved passwords")
        keyButton.isHidden = true
        saveLabel.font = .systemFont(ofSize: 12)
        saveLabel.textColor = text
        saveLabel.lineBreakMode = .byTruncatingMiddle
        saveLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        saveLabel.setAccessibilityIdentifier("browserLoginQuestion")
        for (button, action, id) in [
            (saveButton, #selector(savePressed), "browserLoginSave"), (neverButton, #selector(neverPressed), "browserLoginNever"),
            (notNowButton, #selector(notNowPressed), "browserLoginNotNow"),
        ] {
            button.target = self
            button.action = action
            button.bezelStyle = .rounded
            button.controlSize = .small
            button.font = .systemFont(ofSize: 11)
            button.identifier = NSUserInterfaceItemIdentifier(id)
            button.setContentHuggingPriority(.required, for: .horizontal)
        }
        saveButton.keyEquivalent = ""
        saveBar.identifier = NSUserInterfaceItemIdentifier("browserLoginBar")
        saveBar.isHidden = true
        let icon = NSImageView(image: NSImage(systemSymbolName: "key.fill", accessibilityDescription: nil) ?? NSImage())
        icon.contentTintColor = text
        for view in [icon, saveLabel, saveButton, neverButton, notNowButton] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            saveBar.addSubview(view)
        }
        NSLayoutConstraint.activate([
            icon.leadingAnchor.constraint(equalTo: saveBar.leadingAnchor, constant: 10),
            icon.centerYAnchor.constraint(equalTo: saveBar.centerYAnchor),
            saveLabel.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 6),
            saveLabel.centerYAnchor.constraint(equalTo: saveBar.centerYAnchor),
            saveButton.leadingAnchor.constraint(greaterThanOrEqualTo: saveLabel.trailingAnchor, constant: 8),
            saveButton.centerYAnchor.constraint(equalTo: saveBar.centerYAnchor),
            neverButton.leadingAnchor.constraint(equalTo: saveButton.trailingAnchor, constant: 6),
            neverButton.centerYAnchor.constraint(equalTo: saveBar.centerYAnchor),
            notNowButton.leadingAnchor.constraint(equalTo: neverButton.trailingAnchor, constant: 6),
            notNowButton.trailingAnchor.constraint(equalTo: saveBar.trailingAnchor, constant: -10),
            notNowButton.centerYAnchor.constraint(equalTo: saveBar.centerYAnchor),
        ])
    }

    /// The key goes in the address field's well before `zoomLevel`, the
    /// address ending at it; the bar lies over the page's top edge. Answers
    /// the constraints to activate with the field's.
    package func install(in field: NSView, before zoomLevel: NSView, over page: NSView, root: NSView) -> [NSLayoutConstraint] {
        keyButton.translatesAutoresizingMaskIntoConstraints = false
        field.addSubview(keyButton)
        saveBar.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(saveBar)
        keyWidth = keyButton.widthAnchor.constraint(equalToConstant: 0)
        barHeight = saveBar.heightAnchor.constraint(equalToConstant: Self.barHeight)
        return [
            keyButton.trailingAnchor.constraint(equalTo: zoomLevel.leadingAnchor, constant: -2),
            keyButton.centerYAnchor.constraint(equalTo: field.centerYAnchor),
            keyWidth,
            saveBar.topAnchor.constraint(equalTo: page.topAnchor),
            saveBar.leadingAnchor.constraint(equalTo: page.leadingAnchor),
            saveBar.trailingAnchor.constraint(equalTo: page.trailingAnchor),
            barHeight,
        ]
    }

    /// The page showing now: the key and the bar follow it.
    package func show(_ session: BrowserSession?) {
        if self.session !== session { notice = nil }
        self.session = session
        observers = []
        if let session {
            session.$logins.combineLatest(session.$driving, session.$url).receive(on: DispatchQueue.main)
                .sink { [weak self] _, _, _ in self?.update() }
                .store(in: &observers)
            session.$url.dropFirst().receive(on: DispatchQueue.main)
                .sink { [weak self] _ in self?.notice = nil }
                .store(in: &observers)
        }
        Settings.shared.objectWillChange.receive(on: DispatchQueue.main)
            .sink { [weak self] _ in DispatchQueue.main.async { self?.update() } }
            .store(in: &observers)
        update()
    }

    /// Whether the key shows now — the scenario's.
    package var isKeyShown: Bool { !keyButton.isHidden }
    /// The bar's sentence while it shows — the scenario's.
    package var saveQuestion: String? { saveBar.isHidden ? nil : saveLabel.stringValue }

    private func update() {
        let page = session?.loginPolicyPage
        let showsKey = page.map { BrowserLoginPolicy.showsKey($0, hasForm: session?.logins.hasForm == true) } ?? false
        keyButton.isHidden = !showsKey
        keyWidth?.constant = showsKey ? 18 : 0
        let offer = (page?.passwordsOn == true && page?.agentOnPage == false) ? session?.logins.offer : nil
        saveBar.isHidden = offer == nil && notice == nil
        saveButton.isHidden = offer == nil
        neverButton.isHidden = offer == nil
        notNowButton.title = offer == nil ? "OK" : "Not Now"
        if let offer {
            saveLabel.stringValue = offer.question
            saveButton.title = offer.isUpdate ? "Update" : "Save"
        } else if let notice {
            saveLabel.stringValue = notice
        }
    }

    /// Why a pick wasn't filled, said on the bar until OK or another page.
    private var notice: String? {
        didSet { update() }
    }

    // MARK: The key's menu

    @objc private func keyPressed() {
        guard let session else { return }
        let menu = NSMenu()
        menu.autoenablesItems = false
        let offered = session.offeredLogins
        if offered.isEmpty {
            let none = NSMenuItem(title: "No saved passwords for \(BrowserLoginOrigin(url: session.url)?.shown ?? "this site")", action: nil, keyEquivalent: "")
            none.isEnabled = false
            menu.addItem(none)
        }
        var lastMatch: BrowserLoginSite.Match?
        for (login, match) in offered {
            if let lastMatch, lastMatch != match { menu.addItem(.separator()) }
            lastMatch = match
            let name = login.username.isEmpty ? "(no name)" : login.username
            let item = NSMenuItem(title: match == .exact ? name : "\(name) — \(login.origin.shown)", action: #selector(pickLogin(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = login.id
            menu.addItem(item)
        }
        menu.addItem(.separator())
        let manage = NSMenuItem(title: "Passwords…", action: #selector(managePasswords), keyEquivalent: "")
        manage.target = self
        menu.addItem(manage)
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: keyButton.bounds.maxY + 4), in: keyButton)
    }

    @objc private func pickLogin(_ item: NSMenuItem) {
        guard let id = item.representedObject as? UUID else { return }
        Task { @MainActor in await self.fill(id) }
    }

    /// The person's pick: unlocked (asking first), then filled.
    package func fill(_ id: UUID) async {
        guard let session else { return }
        let result = await session.fillLogin(id, picked: true)
        lastFill = result
        if case .refused(let why) = result { notice = why }
    }

    @objc private func managePasswords() { BrowserLogins.shared.openSettings() }

    // MARK: The save bar

    @objc private func savePressed() {
        guard let session else { return }
        if !session.answerLoginOffer(.save), !session.isPrivate { NSSound.beep() }
    }

    @objc private func neverPressed() { session?.answerLoginOffer(.never) }
    @objc private func notNowPressed() {
        if session?.logins.offer == nil {
            notice = nil
        } else {
            session?.answerLoginOffer(.notNow)
        }
    }
}
