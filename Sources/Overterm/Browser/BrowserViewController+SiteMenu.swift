import AppKit
import WebKit

/// The site menu (daily driver): the icon at the start of the address
/// field opens one menu for the page's site — its connection (https or
/// not, the certificate's owner), Camera, Microphone, Screen Sharing,
/// Notifications and, on macOS 27, Location (Ask / Allow / Block, per site
/// and profile), Shields, the site's zoom, Clear Site Data and Site
/// Settings…. What it changes is the person's alone: no agent reaches it.
extension BrowserViewController {
    /// The icon for the page showing: a lock for https, an open lock for
    /// plain http off this Mac, an info mark otherwise.
    func updateSiteButton(url: URL?) {
        let security = BrowserSiteSecurity(url: url, certificateOwner: nil, mixedContent: false)
        siteButton.image = NSImage(systemSymbolName: security.symbol, accessibilityDescription: security.title)?
            .withSymbolConfiguration(.init(pointSize: 10.5, weight: .medium))
        siteButton.toolTip = url == nil ? "Site settings" : "\(security.title) — site settings"
        siteButton.setAccessibilityLabel("Site settings: \(security.title)")
    }

    @objc func showSiteMenu(_ sender: NSButton) {
        siteMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: sender.bounds.height + 4), in: sender)
    }

    /// The page's security as the menu says it.
    package var siteSecurity: BrowserSiteSecurity {
        guard let session else { return BrowserSiteSecurity(url: nil, certificateOwner: nil, mixedContent: false) }
        return BrowserSiteSecurity(
            url: session.url, certificateOwner: session.webView.serverTrust.flatMap(BrowserSiteSecurity.owner(of:)),
            mixedContent: session.url?.scheme == "https" && !session.webView.hasOnlySecureContent)
    }

    /// The menu for the page showing.
    package func siteMenu() -> NSMenu {
        let menu = NSMenu(title: "Site")
        menu.autoenablesItems = false
        func add(_ title: String, enabled: Bool = true, id: String, state: NSControl.StateValue = .off, handler: @escaping () -> Void) {
            let item = ClosureMenuItem(title, enabled: enabled, state: state, handler: handler)
            item.identifier = NSUserInterfaceItemIdentifier(id)
            item.isEnabled = enabled
            menu.addItem(item)
        }
        let security = siteSecurity
        let header = NSMenuItem(title: security.title, action: nil, keyEquivalent: "")
        header.image = NSImage(systemSymbolName: security.symbol, accessibilityDescription: nil)
        header.isEnabled = false
        header.identifier = NSUserInterfaceItemIdentifier("browserSiteSecurity")
        menu.addItem(header)
        for line in security.details {
            let item = NSMenuItem(title: line, action: nil, keyEquivalent: "")
            item.isEnabled = false
            item.indentationLevel = 1
            menu.addItem(item)
        }

        let site = BrowserSitePermissions.site(of: session?.url)
        if let session, let site {
            menu.addItem(.separator())
            if session.isPrivate {
                let note = NSMenuItem(title: "A Private Page keeps no permission: it is asked each time.", action: nil, keyEquivalent: "")
                note.isEnabled = false
                menu.addItem(note)
            } else {
                for kind in BrowserSitePermissions.Kind.allCases where BrowserSiteSecurity.offers(kind) {
                    menu.addItem(permissionItem(kind, site: site, profile: session.profile))
                }
            }
        }

        // Shields — the Site Data menu has the same switch.
        if Settings.shared.browserShields, let url = session?.url, let shieldSite = BrowserShields.site(of: url) {
            menu.addItem(.separator())
            menu.addItem(shieldsItem(for: url, site: shieldSite))
        }

        // The site's zoom: Safari's levels, remembered per site.
        if let session, let zoomSite = BrowserZoom.site(of: session.url) {
            menu.addItem(.separator())
            let zoom = BrowserZoom.zoom(for: zoomSite)
            let parent = NSMenuItem(title: "Zoom for This Site — \(BrowserZoom.percent(zoom))", action: nil, keyEquivalent: "")
            parent.identifier = NSUserInterfaceItemIdentifier("browserSiteZoom")
            let levels = NSMenu(title: "Zoom")
            for level in BrowserZoom.levels {
                let item = ClosureMenuItem(BrowserZoom.percent(level), state: abs(level - zoom) < 0.001 ? .on : .off) { [weak self] in
                    self?.setSiteZoom(level)
                }
                levels.addItem(item)
            }
            parent.submenu = levels
            menu.addItem(parent)
        }

        menu.addItem(.separator())
        let host = session?.url.flatMap { $0.scheme == "http" || $0.scheme == "https" ? $0.host : nil }
        add(host.map { "Clear Site Data (\($0))" } ?? "Clear Site Data", enabled: host != nil, id: "browserSiteClearData") { [weak self] in
            self?.clearSiteData()
        }
        add("Site Settings…", id: "browserSiteSettings") { [weak self] in self?.onOpenSiteSettings?() }
        return menu
    }

    /// One permission's submenu: Ask, Allow, Block, the decision ticked.
    private func permissionItem(_ kind: BrowserSitePermissions.Kind, site: String, profile: String) -> NSMenuItem {
        let current = BrowserSitePermissionStore.shared.decision(kind, site: site, profile: profile)
        let parent = NSMenuItem(title: "\(kind.title): \(current.title)", action: nil, keyEquivalent: "")
        parent.identifier = NSUserInterfaceItemIdentifier("browserSitePermission-\(kind.rawValue)")
        if kind == .screen { parent.toolTip = BrowserSiteSecurity.screenNote }
        let choices = NSMenu(title: kind.title)
        for decision in BrowserSitePermissions.Decision.allCases {
            let item = ClosureMenuItem(decision.title, state: decision == current ? .on : .off) { [weak self] in
                BrowserSitePermissionStore.shared.set(decision, kind, site: site, profile: profile)
                // Screen sharing's wrapper is put in at load: the page again.
                if kind == .screen { self?.session?.reload() }
            }
            item.identifier = NSUserInterfaceItemIdentifier("browserSitePermission-\(kind.rawValue)-\(decision.rawValue)")
            choices.addItem(item)
        }
        parent.submenu = choices
        return parent
    }

    /// Shields for this site: on, off by the person, or never here.
    func shieldsItem(for url: URL, site: String) -> NSMenuItem {
        let settings = Settings.shared
        let off = AgentHosts.allows(site, in: settings.browserShieldsOff)
        let possible = BrowserShields.applies(to: url, enabled: true, siteOff: [], agentHosts: settings.browserAgentHosts)
        let shields = ClosureMenuItem("Shields for \(site)", enabled: possible, state: possible && !off ? .on : .off) { [weak self] in
            let settings = Settings.shared
            let nowOff = !AgentHosts.allows(site, in: settings.browserShieldsOff)
            settings.set("browser.shieldsOff", .list(BrowserShields.toggling(site, in: settings.browserShieldsOff, off: nowOff)))
            self?.session?.reload()
        }
        shields.isEnabled = possible
        shields.identifier = NSUserInterfaceItemIdentifier("browserSiteShields")
        if !possible { shields.toolTip = "Never on this Mac's servers, a tab's servers or the agents' hosts." }
        return shields
    }

    /// The site's zoom set from the menu, every page of the site at it.
    func setSiteZoom(_ zoom: Double) {
        guard let session, let site = BrowserZoom.site(of: session.url) else { return }
        BrowserZoom.remember(zoom, for: site)
        for page in workspace?.pages ?? [session] where BrowserZoom.site(of: page.url) == site { page.webView.pageZoom = CGFloat(zoom) }
        updateToolbarZoom()
    }
}

/// What the site menu says of a page's connection (pure but `owner(of:)`):
/// https or not, the certificate's owner when the page has one, mixed content.
package struct BrowserSiteSecurity: Equatable, Sendable {
    package var url: URL?
    package var certificateOwner: String?
    package var mixedContent: Bool

    package init(url: URL?, certificateOwner: String?, mixedContent: Bool) {
        self.url = url
        self.certificateOwner = certificateOwner
        self.mixedContent = mixedContent
    }

    package enum Kind: Equatable, Sendable { case secure, insecure, local, file, none }

    package var kind: Kind {
        guard let url, let scheme = url.scheme?.lowercased() else { return .none }
        if scheme == "file" { return .file }
        guard scheme == "http" || scheme == "https" else { return .none }
        let host = url.host?.lowercased() ?? ""
        if host == "localhost" || host == "127.0.0.1" || host == "::1" || host.hasSuffix(".localhost") { return scheme == "https" ? .secure : .local }
        return scheme == "https" ? .secure : .insecure
    }

    package var symbol: String {
        switch kind {
        case .secure: mixedContent ? "lock.trianglebadge.exclamationmark" : "lock.fill"
        case .insecure: "lock.open"
        case .local, .file, .none: "info.circle"
        }
    }

    package var title: String {
        switch kind {
        case .secure: mixedContent ? "Connection is secure, but some of the page isn't" : "Connection is secure"
        case .insecure: "Connection is not secure"
        case .local: "A server on this Mac"
        case .file: "A file on this Mac"
        case .none: "No site"
        }
    }

    /// The lines under the title.
    package var details: [String] {
        switch kind {
        case .secure:
            var lines = ["Sent encrypted over https."]
            if let certificateOwner, !certificateOwner.isEmpty { lines.append("Certificate issued to \(certificateOwner)") }
            if mixedContent { lines.append("Some of what it loads comes over plain http.") }
            return lines
        case .insecure: return ["What you send or see here can be read on the network. Don't type a password."]
        case .local: return ["Plain http, never leaving this Mac."]
        case .file, .none: return []
        }
    }

    /// The certificate's owner: its subject's summary (its common name).
    package static func owner(of trust: SecTrust) -> String? {
        guard let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate], let leaf = chain.first else { return nil }
        return SecCertificateCopySubjectSummary(leaf) as String?
    }

    /// Whether the menu offers a permission on this Mac: the location only
    /// where WebKit asks apps for it (macOS 27).
    package static func offers(_ kind: BrowserSitePermissions.Kind) -> Bool {
        guard kind == .location else { return true }
        if #available(macOS 27.0, *) { return true }
        return false
    }

    /// Screen sharing's tooltip: what Block does, and that WebKit decides the rest.
    package static let screenNote =
        "Block refuses the page's screen sharing. WebKit gives apps no question of their own for it, so Ask and Allow leave it to WebKit."
}
