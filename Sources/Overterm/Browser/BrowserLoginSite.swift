import Foundation

/// Where a saved login belongs: a page's scheme, host and port, as its
/// security origin says them. Pure.
package struct BrowserLoginOrigin: Hashable, Codable, Sendable {
    package let scheme: String
    package let host: String
    /// Nil: the scheme's own (80, 443).
    package let port: Int?

    package init?(scheme: String, host: String, port: Int?) {
        let scheme = scheme.lowercased()
        var host = host.lowercased()
        if host.hasSuffix(".") { host.removeLast() }
        guard scheme == "http" || scheme == "https", !host.isEmpty, !host.contains("/") else { return nil }
        self.scheme = scheme
        self.host = host
        let standard = scheme == "https" ? 443 : 80
        self.port = port == nil || port == 0 || port == standard ? nil : port
    }

    /// A page's address: http and https only, never a file, data or about page.
    package init?(url: URL?) {
        guard let url, let scheme = url.scheme, let host = url.host else { return nil }
        self.init(scheme: scheme, host: host, port: url.port)
    }

    package var effectivePort: Int { port ?? (scheme == "https" ? 443 : 80) }
    package var isSecure: Bool { scheme == "https" }

    /// `example.com`, `localhost:3000` — what the bar and the list say.
    package var shown: String {
        let bare = host.contains(":") ? "[\(host)]" : host
        return port.map { "\(bare):\($0)" } ?? bare
    }

    /// The index's and the never-save list's key: `https://example.com:8443`.
    package var key: String { "\(scheme)://\(shown)" }

    package init?(key: String) { self.init(url: URL(string: key)) }
}

/// Which saved logins a page may be offered (browser daily driver, R3):
/// the exact host first, then the same site's other hosts — its registrable
/// domain, "eTLD+1" — never another site's, never a https login on an http
/// page, never a host that is an address or a bare name across hosts. Pure.
package enum BrowserLoginSite {
    package enum Match: Int, Comparable, Sendable {
        /// The same host (and port): the login's own page.
        case exact = 0
        /// Another host of the same registrable domain (`accounts.example.com`
        /// for a login on `example.com`), both on their scheme's own port.
        case sameSite = 1

        package static func < (a: Match, b: Match) -> Bool { a.rawValue < b.rawValue }
    }

    /// How `login` fits a page at `page`, or nil when it mustn't be offered there.
    package static func match(login: BrowserLoginOrigin, page: BrowserLoginOrigin) -> Match? {
        // A https login is never offered to, nor filled into, an http page.
        if login.isSecure && !page.isSecure { return nil }
        if login.host == page.host {
            if login.port == nil && page.port == nil { return .exact }
            return login.effectivePort == page.effectivePort ? .exact : nil
        }
        guard login.port == nil, page.port == nil, let site = registrableDomain(login.host), site == registrableDomain(page.host) else { return nil }
        return .sameSite
    }

    /// Whether a frame may be filled with `login`: the frame is the main
    /// frame or of the main frame's own origin, and the login fits it.
    package static func mayFill(login: BrowserLoginOrigin, frame: BrowserLoginOrigin, main: BrowserLoginOrigin) -> Bool {
        frame == main && match(login: login, page: frame) != nil
    }

    /// A host's registrable domain — `example.co.uk` for `www.example.co.uk`
    /// — by the Public Suffix List (`BrowserPublicSuffixes`), or nil where
    /// only the exact host may match: an IP address, a bare name,
    /// `localhost` and names under it, a public suffix itself (each tenant
    /// of a hosting service is its own), or no list at all.
    package static func registrableDomain(_ host: String, suffixes: BrowserPublicSuffixes = .bundled) -> String? {
        let host = host.lowercased()
        if host.contains(":") || isIPv4(host) || suffixes.isEmpty { return nil }
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        guard labels.count >= 2, !labels.contains(where: \.isEmpty) else { return nil }
        if let last = labels.last, localSuffixes.contains(String(last)) { return nil }
        return suffixes.registrableDomain(host)
    }

    private static func isIPv4(_ host: String) -> Bool {
        let parts = host.split(separator: ".")
        return parts.count == 4 && parts.allSatisfy { Int($0).map { (0...255).contains($0) } ?? false }
    }

    /// Names that are each machine's own: never matched across hosts.
    private static let localSuffixes: Set<String> = ["localhost", "local", "test", "internal", "lan", "home", "invalid", "example"]
}

/// Whether a page may save or fill now (R3): never while an agent drives
/// it or has a call in flight on it, never with passwords off; a Private
/// Page never saves, and is filled only on the person's own pick. Pure.
package enum BrowserLoginPolicy {
    package struct Page: Equatable, Sendable {
        package var passwordsOn: Bool
        package var isPrivate: Bool
        /// An agent drives it, its band lingers, or a call of one is in flight on it.
        package var agentOnPage: Bool
        /// An agent ran its own script in the document's world (`taints`):
        /// a listener of its may be waiting for what is filled.
        package var agentScript: Bool

        package init(passwordsOn: Bool, isPrivate: Bool, agentOnPage: Bool, agentScript: Bool = false) {
            self.passwordsOn = passwordsOn
            self.isPrivate = isPrivate
            self.agentOnPage = agentOnPage
            self.agentScript = agentScript
        }
    }

    /// The save bar may be offered for a submitted login.
    package static func mayOfferSave(_ page: Page, neverSaved: Bool) -> Bool {
        page.passwordsOn && !page.isPrivate && !page.agentOnPage && !neverSaved
    }

    /// A login may be filled: `picked` when the person chose it from the key's menu.
    package static func mayFill(_ page: Page, picked: Bool) -> Bool {
        page.passwordsOn && !page.agentOnPage && !page.agentScript && (picked || !page.isPrivate)
    }

    /// The key in the address field shows.
    package static func showsKey(_ page: Page, hasForm: Bool) -> Bool { page.passwordsOn && hasForm && !page.agentOnPage }

    /// What autofill on load fills, if anything: only with the setting on,
    /// the store already unlocked (a load never asks for Touch ID), and one
    /// login offered — the page's own host's.
    package static func autofill(_ page: Page, setting: Bool, unlocked: Bool, offered: [(id: UUID, match: BrowserLoginSite.Match)]) -> UUID? {
        guard setting, unlocked, mayFill(page, picked: false), offered.count == 1, let only = offered.first, only.match == .exact else { return nil }
        return only.id
    }

    /// The agent tools refused on a page a saved password was filled into,
    /// until another document shows (a back or forward to it keeps the
    /// hold): what reads the page's fields, its log and its requests.
    package static let refusedAfterFill: Set<String> = [
        "browser_evaluate", "browser_console", "browser_network", "browser_network_request", "browser_snapshot",
    ]

    package static let refusalAfterFill =
        "The person filled a saved password into this page: it can't be read, nor its console or requests, until the page loads another page."

    /// Whether an agent's call runs script of its own in the page's world:
    /// an evaluate, a stored value the page may run, a javascript: address.
    /// The document it acts on is never filled afterwards.
    package static func taints(tool: String, arguments: [String: Any]) -> Bool {
        switch tool {
        case "browser_evaluate", "browser_storage_set": return true
        case "browser_navigate", "browser_tab_new":
            let url = (arguments["url"] as? String ?? "").trimmingCharacters(in: .whitespaces).lowercased()
            return url.hasPrefix("javascript:")
        default: return false
        }
    }
}
