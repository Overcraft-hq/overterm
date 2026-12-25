import Foundation
import WebKit

/// Shields (browser, daily driver): EasyList and EasyPrivacy as WebKit
/// content rule lists — bundled by `Scripts/fetch-content-rules.sh`, raw
/// deflated in `Resources/content-rules`, compiled once into a rule list
/// store and kept there (an isolated run's own folder). On by default
/// (`browser.shields`), never on this Mac's own or its network's servers,
/// the tab's servers or `browser.agentHosts`, nor a site the person turned
/// them off for (`browser.shieldsOff`). Not uBlock Origin: network rules
/// WebKit can say exactly and generic element hiding — no scriptlets, no
/// site-specific cosmetics — and WebKit says nothing of what it blocked.
@MainActor
package enum BrowserShields {
    /// Whether a page on `url` gets the lists. Pure.
    package nonisolated static func applies(to url: URL?, enabled: Bool, siteOff: [String], agentHosts: [String]) -> Bool {
        guard enabled, let url, let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https", let host = AgentHosts.host(of: url)
        else { return false }
        if BrowserLinks.isLocal(url) { return false }
        // The agents' hosts as named — never "*", which would turn Shields off everywhere.
        if AgentHosts.allows(host, in: agentHosts.filter { $0 != "*" }) { return false }
        return !AgentHosts.allows(host, in: siteOff)
    }

    /// A site's entry in `browser.shieldsOff`: its host, lowercased.
    package nonisolated static func site(of url: URL?) -> String? { url.flatMap(AgentHosts.host(of:)) }

    /// `browser.shieldsOff` with `site` turned off or on again.
    package nonisolated static func toggling(_ site: String, in list: [String], off: Bool) -> [String] {
        let rest = list.filter { $0.caseInsensitiveCompare(site) != .orderedSame }
        return off ? rest + [site] : rest
    }

    /// The bundled lists' folder: the app's, or — run from the package (a
    /// test) — the checkout's.
    package static var folder: URL? {
        if let bundled = Bundle.main.resourceURL?.appendingPathComponent("content-rules"), FileManager.default.fileExists(atPath: bundled.path) {
            return bundled
        }
        let checkout = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("Resources/content-rules")
        return FileManager.default.fileExists(atPath: checkout.path) ? checkout : nil
    }

    /// Each bundled list's JSON, in order.
    package nonisolated static func encodedLists(in folder: URL) -> [(name: String, json: String)] {
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []).filter { $0.hasSuffix(".json.deflate") }
            .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
        return names.compactMap { name in
            guard let data = try? Data(contentsOf: folder.appendingPathComponent(name)),
                let json = try? (data as NSData).decompressed(using: .zlib) as Data, let text = String(data: json, encoding: .utf8)
            else { return nil }
            return (String(name.dropLast(".json.deflate".count)), text)
        }
    }

    /// The compiled lists, once they are; empty until then, or when none compiled.
    package private(set) static var lists: [WKContentRuleList] = []
    private static var loading: Task<[WKContentRuleList], Never>?

    /// The lists, compiled the first time and looked up after — by an
    /// identifier carrying the bundle's commit, so a new pin compiles anew.
    @discardableResult
    package static func load() async -> [WKContentRuleList] {
        if !lists.isEmpty { return lists }
        if let loading { return await loading.value }
        let task = Task { @MainActor () -> [WKContentRuleList] in
            guard let folder, let store = ruleStore else { return [] }
            let commit = (try? String(contentsOf: folder.appendingPathComponent("COMMIT"), encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
            let pin = String((commit ?? "unpinned").prefix(12))
            var compiled: [WKContentRuleList] = []
            let encoded = await Task.detached { encodedLists(in: folder) }.value
            for (name, json) in encoded {
                let identifier = "overterm.shields.\(pin).\(name)"
                if let found = try? await store.contentRuleList(forIdentifier: identifier) {
                    compiled.append(found)
                } else if let made = try? await store.compileContentRuleList(forIdentifier: identifier, encodedContentRuleList: json) {
                    compiled.append(made)
                }
            }
            lists = compiled
            return compiled
        }
        loading = task
        let result = await task.value
        loading = nil
        return result
    }

    /// Overterm's own rule list store: in the support folder, an isolated run's own.
    private static var ruleStore: WKContentRuleListStore? {
        let folder = AppEnvironment.supportDirectory.appendingPathComponent("WebKit/ContentRuleLists", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return WKContentRuleListStore(url: folder)
    }
}

extension BrowserSession {
    /// The lists on the page for a navigation to `url`, or taken off — as
    /// `BrowserShields.applies` says now. Lists not compiled yet come with
    /// the next navigation once they are.
    func applyShields(for url: URL?) {
        let settings = Settings.shared
        let wanted = BrowserShields.applies(
            to: url, enabled: settings.browserShields, siteOff: settings.browserShieldsOff, agentHosts: settings.browserAgentHosts)
        let lists = BrowserShields.lists
        if lists.isEmpty, wanted { Task { await BrowserShields.load() } }
        guard wanted != shieldsOn || (wanted && !lists.isEmpty && !shieldsAttached) else { return }
        let controller = webView.configuration.userContentController
        if wanted, !lists.isEmpty {
            lists.forEach(controller.add)
            shieldsAttached = true
        } else if !wanted, shieldsAttached {
            lists.forEach(controller.remove)
            shieldsAttached = false
        }
        shieldsOn = wanted
    }
}
