import Foundation

/// Which links Overterm's browser takes (Settings ▸ Browser ▸ Open links):
/// what you are building — localhost and the like — by default; the rest
/// of the web stays in your own browser, with your logins and extensions.
package enum BrowserLinks {
    package enum Policy: String, CaseIterable, Sendable {
        case local, all, none
    }

    /// Whether `url` opens in Overterm's browser under `policy`.
    package static func opensInside(_ url: URL, policy: Policy) -> Bool {
        guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return false }
        switch policy {
        case .all: return true
        case .none: return false
        case .local: return isLocal(url)
        }
    }

    /// A server on this machine or its network: what a dev server prints.
    package static func isLocal(_ url: URL) -> Bool {
        guard var host = url.host?.lowercased() else { return false }
        if host.hasPrefix("[") { host = String(host.dropFirst().dropLast()) }
        if ["localhost", "127.0.0.1", "0.0.0.0", "::1", "::"].contains(host) { return true }
        if host.hasSuffix(".localhost") || host.hasSuffix(".local") || host.hasSuffix(".test") { return true }
        // Private IPv4: 10/8, 172.16/12, 192.168/16, and loopback 127/8.
        let parts = host.split(separator: ".").compactMap { Int($0) }
        guard parts.count == 4, host.split(separator: ".").count == 4 else { return false }
        switch (parts[0], parts[1]) {
        case (10, _), (127, _), (192, 168): return true
        case (172, 16...31): return true
        default: return false
        }
    }

    /// What was typed in the address bar, as a URL: a URL as it is, a
    /// host[:port][/path] with http:// (https:// for a dotted public name),
    /// anything else a search.
    package static func url(fromTyped typed: String, engine: BrowserSearchEngine = .duckDuckGo) -> URL? {
        let text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return nil }
        if let url = URL(string: text), let scheme = url.scheme?.lowercased(), ["http", "https", "file", "about"].contains(scheme) {
            return url
        }
        // ":3000" — a port on this machine, as Tab Info lists them.
        if text.hasPrefix(":"), Int(text.dropFirst()) != nil { return URL(string: "http://localhost\(text)") }
        let looksLikeHost = !text.contains(" ") && (text.contains(".") || text.contains(":") || text.hasPrefix("localhost"))
        if looksLikeHost, let url = URL(string: "http://" + text), url.host != nil {
            let secure = !isLocal(url) && url.port == nil
            return URL(string: (secure ? "https://" : "http://") + text)
        }
        return engine.url(for: text)
    }

    /// Where a link opened from outside the browser — the terminal, Tab
    /// Info, a port — goes among a tab's pages (BROW-U5), so a docs link
    /// doesn't take the place of the app you were looking at.
    package enum Placement: Equatable, Sendable {
        /// Loaded in that page, which shows.
        case load(Int)
        /// That page is already at the address: it shows, as it is.
        case show(Int)
        /// A page of its own.
        case new
    }

    /// The page showing when it is on the link's site (or blank); else a
    /// page already on that site — as it is when at that very address —;
    /// else a new one. `pages` are each page's address, `active` the one
    /// showing. Pure.
    package static func placement(for url: URL, pages: [URL?], active: Int) -> Placement {
        if pages.indices.contains(active) {
            guard let shown = pages[active] else { return .load(active) }
            if sameSite(shown, url) { return .load(active) }
        }
        guard let index = pages.firstIndex(where: { $0.map { sameSite($0, url) } == true }) else { return .new }
        return pages[index] == url ? .show(index) : .load(index)
    }

    /// One scheme, host and port — the port a scheme implies when none is
    /// written. file: pages are one site.
    package static func sameSite(_ a: URL, _ b: URL) -> Bool {
        let schemeA = a.scheme?.lowercased(), schemeB = b.scheme?.lowercased()
        guard schemeA == schemeB else { return false }
        func port(_ url: URL, _ scheme: String?) -> Int? { url.port ?? (scheme == "https" ? 443 : scheme == "http" ? 80 : nil) }
        return a.host?.lowercased() == b.host?.lowercased() && port(a, schemeA) == port(b, schemeB)
    }
}

/// Where the address field searches what isn't an address
/// (`browser.searchEngine`). Pure.
package enum BrowserSearchEngine: String, CaseIterable, Sendable {
    case duckDuckGo = "duckduckgo"
    case google
    case bing
    case kagi
    case startpage
    case brave

    package var label: String {
        switch self {
        case .duckDuckGo: "DuckDuckGo"
        case .google: "Google"
        case .bing: "Bing"
        case .kagi: "Kagi"
        case .startpage: "Startpage"
        case .brave: "Brave Search"
        }
    }

    /// The search's address for `query`.
    package func url(for query: String) -> URL? {
        var allowed = CharacterSet.urlQueryAllowed
        allowed.remove(charactersIn: "&+=?#")
        let encoded = query.addingPercentEncoding(withAllowedCharacters: allowed) ?? query
        let base: String
        switch self {
        case .duckDuckGo: base = "https://duckduckgo.com/?q="
        case .google: base = "https://www.google.com/search?q="
        case .bing: base = "https://www.bing.com/search?q="
        case .kagi: base = "https://kagi.com/search?q="
        case .startpage: base = "https://www.startpage.com/do/search?q="
        case .brave: base = "https://search.brave.com/search?q="
        }
        return URL(string: base + encoded)
    }
}
