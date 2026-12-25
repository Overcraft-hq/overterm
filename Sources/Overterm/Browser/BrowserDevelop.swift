import AppKit
import WebKit

/// View ▸ Develop's switches for one page (docs/design/browser/analysis.md,
/// Stage 7): Safari keeps them per tab and so does Overterm, per page, for
/// as long as the page lives. Nothing of them is saved.
package struct BrowserDevelopSettings: Equatable, Sendable {
    /// Develop ▸ User Agent: nil is WebKit's own.
    package var userAgent: String?
    /// Develop ▸ Disable JavaScript: the page's own scripts, through
    /// `WKWebpagePreferences.allowsContentJavaScript` at each navigation.
    /// Overterm's own (the console's hook, an agent's call) still run.
    package var javaScriptDisabled = false
    /// Develop ▸ Disable Images: a content rule list blocking every image load.
    package var imagesDisabled = false

    package init(userAgent: String? = nil, javaScriptDisabled: Bool = false, imagesDisabled: Bool = false) {
        self.userAgent = userAgent
        self.javaScriptDisabled = javaScriptDisabled
        self.imagesDisabled = imagesDisabled
    }
}

/// One row of Develop ▸ User Agent.
package struct BrowserUserAgent: Equatable, Sendable {
    /// Its command's id's last part (`browser.userAgent.<id>`): every menu
    /// item is a command, so each row can be bound to a key.
    package let id: String
    package let title: String
    package let value: String
}

/// Safari's Develop ▸ User Agent list, in Safari's order and groups. The
/// Safari rows carry the installed Safari's version, as Safari's own do;
/// the others' versions are kept here by hand — a server sniffing a family
/// reads them right, one sniffing a version may find them a release behind.
/// It sets no viewport, ratio or device, only what the page and its server
/// are told; Device Mode's device user agent is one of these rows.
package enum BrowserUserAgents {
    package static let chromeVersion = "143"
    package static let firefoxVersion = "146"
    package static let fallbackSafariVersion = "26.2"
    /// What iOS 26 and later freeze their version at in Safari's user agent.
    package static let frozenIOSVersion = "18_6"
    /// Other…'s longest: a header line, not a document.
    package static let maxLength = 1024

    /// The groups of the submenu, separators between them.
    package static func presets(safariVersion: String) -> [[BrowserUserAgent]] {
        let mac = "Macintosh; Intel Mac OS X 10_15_7"
        let windows = "Windows NT 10.0; Win64; x64"
        let webkit = "AppleWebKit/605.1.15 (KHTML, like Gecko)"
        let blink = "AppleWebKit/537.36 (KHTML, like Gecko)"
        let chrome = "Chrome/\(chromeVersion).0.0.0 Safari/537.36"
        return [
            [
                .init(id: "safariMac", title: "Safari — macOS", value: "Mozilla/5.0 (\(mac)) \(webkit) Version/\(safariVersion) Safari/605.1.15"),
                .init(
                    id: "safariIPhone", title: "Safari — iOS — iPhone",
                    value: "Mozilla/5.0 (iPhone; CPU iPhone OS \(frozenIOSVersion) like Mac OS X) \(webkit) Version/\(safariVersion) Mobile/15E148 Safari/604.1"
                ),
                .init(
                    id: "safariIPad", title: "Safari — iPadOS — iPad",
                    value: "Mozilla/5.0 (iPad; CPU OS \(frozenIOSVersion) like Mac OS X) \(webkit) Version/\(safariVersion) Mobile/15E148 Safari/604.1"),
            ],
            [
                .init(id: "edgeMac", title: "Microsoft Edge — macOS", value: "Mozilla/5.0 (\(mac)) \(blink) \(chrome) Edg/\(chromeVersion).0.0.0"),
                .init(id: "edgeWindows", title: "Microsoft Edge — Windows", value: "Mozilla/5.0 (\(windows)) \(blink) \(chrome) Edg/\(chromeVersion).0.0.0"),
            ],
            [
                .init(id: "chromeMac", title: "Google Chrome — macOS", value: "Mozilla/5.0 (\(mac)) \(blink) \(chrome)"),
                .init(id: "chromeWindows", title: "Google Chrome — Windows", value: "Mozilla/5.0 (\(windows)) \(blink) \(chrome)"),
            ],
            [
                .init(
                    id: "firefoxMac", title: "Firefox — macOS",
                    value: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:\(firefoxVersion).0) Gecko/20100101 Firefox/\(firefoxVersion).0"),
                .init(
                    id: "firefoxWindows", title: "Firefox — Windows", value: "Mozilla/5.0 (\(windows); rv:\(firefoxVersion).0) Gecko/20100101 Firefox/\(firefoxVersion).0"),
            ],
        ]
    }

    /// The row a page's user agent is: nil for WebKit's own (Default) and
    /// for one typed in Other….
    /// The rows' ids, Default's first: what `KeyCommands` lists.
    package static let ids = [
        "default", "safariMac", "safariIPhone", "safariIPad", "edgeMac", "edgeWindows", "chromeMac", "chromeWindows", "firefoxMac",
        "firefoxWindows",
    ]

    package static func preset(matching value: String?, safariVersion: String) -> BrowserUserAgent? {
        guard let value else { return nil }
        return presets(safariVersion: safariVersion).joined().first { $0.value == value }
    }

    /// Other…'s text as a user agent: trimmed; nil (Default) when empty;
    /// refused — `.failure` with why — when it could not be a header line.
    package static func custom(_ text: String) -> Result<String?, CustomError> {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return .success(nil) }
        if trimmed.count > maxLength { return .failure(.tooLong) }
        if trimmed.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) { return .failure(.controlCharacters) }
        return .success(trimmed)
    }

    package enum CustomError: Error, Equatable {
        case tooLong, controlCharacters

        package var message: String {
            switch self {
            case .tooLong: "A user agent is one header line: at most \(BrowserUserAgents.maxLength) characters."
            case .controlCharacters: "A user agent is one line, without tabs or line breaks."
            }
        }
    }

    /// `browser.userAgent`: what every page says it is when nothing — Develop
    /// ▸ User Agent, Device Mode — says otherwise.
    package enum Choice: String, CaseIterable, Sendable {
        /// Safari's, for this Mac's Safari: sites that refuse an "embedded
        /// web view" (Google's sign-in) see the browser they know.
        case safari
        /// WebKit's own, as a bare web view says it.
        case overterm
        /// The text in `browser.userAgentCustom`.
        case custom
    }

    /// What a new page's configuration appends to WebKit's own agent —
    /// `applicationNameForUserAgent`, as Safari builds its own: "Version/26.2
    /// Safari/605.1.15" after "… AppleWebKit/605.1.15 (KHTML, like Gecko)".
    package static func applicationName(_ choice: Choice, safariVersion: String) -> String? {
        choice == .safari ? "Version/\(safariVersion) Safari/605.1.15" : nil
    }

    /// The whole agent a page is given when nothing else says one: the
    /// custom text, if chosen and it reads as one header line; else nil
    /// (WebKit's own, with `applicationName`).
    package static func fallback(_ choice: Choice, custom text: String) -> String? {
        guard choice == .custom, case .success(let value) = custom(text) else { return nil }
        return value
    }

    /// The installed Safari's version ("26.2"), read once from its bundle;
    /// the fallback where Safari can't be found.
    @MainActor package static var installedSafariVersion: String {
        if let known = safariVersionRead { return known }
        let version =
            BrowserOpenIn.applicationURL(BrowserOpenIn.Target.safari.rawValue)
            .flatMap { Bundle(url: $0)?.infoDictionary?["CFBundleShortVersionString"] as? String }
            .flatMap { $0.isEmpty ? nil : $0 } ?? fallbackSafariVersion
        safariVersionRead = version
        return version
    }
    @MainActor private static var safariVersionRead: String?
}

/// Open in Safari, in Safari Technology Preview — the way out for what stays
/// Safari's (analysis 3.6, decision 10): Responsive Design Mode, feature
/// flags, Safari's extensions, a newer WebKit. Only the address goes over:
/// no cookie, no session, nothing of the page's state — the page opens
/// signed out there, in the person's own Safari profile.
@MainActor
package enum BrowserOpenIn {
    package enum Target: String, CaseIterable, Sendable {
        case safari = "com.apple.Safari"
        case technologyPreview = "com.apple.SafariTechnologyPreview"

        package var title: String {
            switch self {
            case .safari: "Open in Safari"
            case .technologyPreview: "Open in Safari Technology Preview"
            }
        }

        package var appName: String { self == .safari ? "Safari" : "Safari Technology Preview" }
    }

    /// What the menu item's tooltip and ⌘K say: the address only.
    package static func note(_ target: Target) -> String {
        "Only the address goes over: the page opens signed out in \(target.appName), in your own profile there."
    }

    /// Where an application is, by bundle identifier; a unit test's stand-in.
    package static var applicationURL: (String) -> URL? = { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) }

    /// The targets this Mac has: Technology Preview's row only when installed.
    package static func installed(_ lookup: (String) -> URL? = applicationURL) -> [Target] {
        Target.allCases.filter { lookup($0.rawValue) != nil }
    }

    /// Whether a page's address can be handed over: the web's and a file's;
    /// never `about:`, `data:` or `blob:`, which mean nothing in another app.
    package nonisolated static func canOpen(_ url: URL?) -> Bool {
        guard let scheme = url?.scheme?.lowercased() else { return false }
        return ["http", "https", "file"].contains(scheme)
    }

    /// What an isolated run would have opened (target, address): no test
    /// ever opens the person's Safari, nor runs `simctl` against their
    /// simulator ("simulator" is the target then).
    package private(set) static var recorded: [(target: String, url: URL)] = []

    /// Opens `url` in `target`; what went wrong, else nil.
    package static func open(_ url: URL, in target: Target) async -> String? {
        guard canOpen(url) else { return "\(url.scheme ?? "This") addresses can't be opened in another app." }
        if AppEnvironment.isIsolated {
            recorded.append((target.rawValue, url))
            return nil
        }
        guard let app = applicationURL(target.rawValue) else { return "\(target.appName) isn't installed." }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        do {
            _ = try await NSWorkspace.shared.open([url], withApplicationAt: app, configuration: configuration)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// Records an Open in Simulator an isolated run doesn't make.
    package static func recordSimulator(_ url: URL) { recorded.append(("simulator", url)) }
}

/// The cache types Develop ▸ Empty Caches removes, Safari's way: caches
/// only — cookies, storage and sign-ins stay.
package enum BrowserCaches {
    package static let types: Set<String> = [
        WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache, WKWebsiteDataTypeFetchCache,
        WKWebsiteDataTypeOfflineWebApplicationCache,
    ]

    /// The question asked first: `checkout` names a checkout's store, nil the shared one.
    package static func question(checkout: String?) -> (title: String, detail: String) {
        let whose =
            checkout.flatMap { $0.isEmpty ? nil : "this checkout's browser (\(($0 as NSString).lastPathComponent))" }
            ?? "the store every tab's browser shares"
        return ("Empty Caches?", "This empties every site's cache in \(whose). Cookies and site storage stay, so nobody is signed out.")
    }

    @MainActor package static func empty(_ store: WKWebsiteDataStore) async {
        await store.removeData(ofTypes: types, modifiedSince: .distantPast)
    }
}

/// Disable Images' rule list: one, compiled once, kept with Overterm's
/// support files (an isolated run's own folder).
@MainActor
package enum BrowserImageBlocking {
    package static let identifier = "overterm.develop.disableImages"
    package static let rules = #"[{"trigger":{"url-filter":".*","resource-type":["image"]},"action":{"type":"block"}}]"#
    private static var compiled: WKContentRuleList?

    package static func list() async throws -> WKContentRuleList {
        if let compiled { return compiled }
        let folder = AppEnvironment.supportDirectory.appendingPathComponent("WebKit/ContentRuleLists", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let store = WKContentRuleListStore(url: folder) else { throw BrowserError.script("No rule list store.") }
        guard let list = try await store.compileContentRuleList(forIdentifier: identifier, encodedContentRuleList: rules) else {
            throw BrowserError.script("The image rule didn't compile.")
        }
        compiled = list
        return list
    }
}

extension BrowserSession {
    /// WebKit asks this one rather than the plain policy call when both
    /// exist: Disable JavaScript is laid on the navigation's preferences,
    /// then the page's own policy decides as before.
    @objc(webView:decidePolicyForNavigationAction:preferences:decisionHandler:)
    package func webView(
        _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction, preferences: WKWebpagePreferences,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy, WKWebpagePreferences) -> Void
    ) {
        preferences.allowsContentJavaScript = !develop.javaScriptDisabled
        // Shields, decided by the site the page is going to.
        if navigationAction.targetFrame?.isMainFrame != false { applyShields(for: navigationAction.request.url) }
        self.webView(webView, decidePolicyFor: navigationAction, decisionHandler: { decisionHandler($0, preferences) })
    }

    /// Develop ▸ User Agent: nil is WebKit's own. The page loads again so
    /// its server hears it. Chosen here, it wins over Device Mode's device
    /// user agent, which turns off.
    package func setUserAgent(_ value: String?) {
        develop.userAgent = value
        if device?.deviceUserAgent == true { device?.deviceUserAgent = false }
        webView.customUserAgent = value
        reloadForDevelop()
    }

    package func setJavaScriptDisabled(_ disabled: Bool) {
        develop.javaScriptDisabled = disabled
        reloadForDevelop()
    }

    package func setImagesDisabled(_ disabled: Bool) async {
        develop.imagesDisabled = disabled
        let controller = webView.configuration.userContentController
        if let list = try? await BrowserImageBlocking.list() {
            if disabled { controller.add(list) } else { controller.remove(list) }
        }
        reloadForDevelop()
    }

    func reloadForDevelop() {
        if webView.url != nil { webView.reloadFromOrigin() }
    }

    /// Save as Web Archive: the page as Safari saves it.
    package func webArchive() async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            webView.createWebArchiveData { continuation.resume(with: $0) }
        }
    }

    /// Save as PDF: the whole page, not only what shows.
    package func pdf() async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            webView.createPDF(configuration: WKPDFConfiguration()) { continuation.resume(with: $0) }
        }
    }

    /// A file name for what the page is saved as: its title, else its host.
    package nonisolated static func saveName(title: String, url: URL?, extension ext: String) -> String {
        let base = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let name = (base.isEmpty ? url?.host ?? "Page" : base)
            .replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
        return "\(name.prefix(120)).\(ext)"
    }
}
