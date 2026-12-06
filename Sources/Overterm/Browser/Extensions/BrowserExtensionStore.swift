import CryptoKit
import Foundation
import Security

/// One web extension the person added (Settings ▸ Browser ▸ Extensions):
/// where it is, whether it runs, and what they granted it. Kept in
/// `browser-extensions.json` under Overterm's support folder; the
/// extension's own storage is WebKit's, keyed by `id` (the context's
/// fixed `uniqueIdentifier`, so `storage.local` lasts across launches).
package struct BrowserExtensionRecord: Codable, Equatable, Identifiable, Sendable {
    /// The context's `uniqueIdentifier` and its `webkit-extension://` host.
    package var id: String
    /// The folder WebKit loads: the person's own for an unpacked folder,
    /// or the copy a `.zip` was opened into under the support folder.
    package var path: String
    /// Where a `.zip` came from; nil for a folder loaded in place.
    package var archive: String?
    /// Its name when added, for the list when the folder is gone.
    package var name: String
    package var enabled: Bool
    /// The API permissions the person turned it on with (`storage`,
    /// `tabs`…). One its manifest asks for later is not granted until they
    /// turn it on again.
    package var permissions: [String]
    /// The sites it may read and change.
    package var grants: [BrowserSiteGrant]
    /// The sites the person said no to: never asked about again.
    package var denied: [String]
    /// Whether it runs in a Private Page (off, as Safari's are).
    package var inPrivatePages: Bool
    package var added: Date

    package init(
        id: String, path: String, archive: String? = nil, name: String, enabled: Bool = false, permissions: [String] = [],
        grants: [BrowserSiteGrant] = [], denied: [String] = [], inPrivatePages: Bool = false, added: Date = Date()
    ) {
        self.id = id
        self.path = path
        self.archive = archive
        self.name = name
        self.enabled = enabled
        self.permissions = permissions
        self.grants = grants
        self.denied = denied
        self.inPrivatePages = inPrivatePages
        self.added = added
    }

    /// What the seal covers: everything that decides what it may run and
    /// read. Its name and when it was added change nothing.
    package var sealed: String {
        let grants = self.grants.map { "\($0.pattern)@\($0.until.map { String(Int($0.timeIntervalSince1970)) } ?? "always")" }.sorted()
        return [
            id, path, enabled ? "on" : "off", permissions.sorted().joined(separator: ","), grants.joined(separator: ","),
            denied.sorted().joined(separator: ","), inPrivatePages ? "private" : "",
        ].joined(separator: "\u{0}")
    }

    package var digest: String {
        SHA256.hash(data: Data(sealed.utf8)).map { String(format: "%02x", $0) }.joined()
    }
}

/// A site an extension may read and change: a match pattern
/// (`*://example.com/*`, or `<all_urls>` for every site), until a time —
/// "for one day" — or always.
package struct BrowserSiteGrant: Codable, Equatable, Hashable, Sendable {
    package var pattern: String
    package var until: Date?

    package init(pattern: String, until: Date? = nil) {
        self.pattern = pattern
        self.until = until
    }

    package func isLive(at now: Date) -> Bool { until.map { $0 > now } ?? true }
}

/// What the person answers when an extension first needs a site.
package enum BrowserSiteChoice: String, CaseIterable, Sendable {
    case oneDay, always, deny
}

/// Where an agent can't reach to turn an extension on: the digest of
/// each record as Overterm last wrote it. Any process of the user's can
/// write the store's file; only Overterm reads its keychain item without
/// asking. A record that doesn't match — added, turned on or granted a
/// site outside Overterm — is held off until the person turns it on in
/// Settings.
@MainActor
package protocol BrowserExtensionSeal: AnyObject {
    func digests() -> [String: String]
    func setDigests(_ digests: [String: String])
}

/// The login keychain: one item.
@MainActor
package final class KeychainExtensionSeal: BrowserExtensionSeal {
    package static let service = "\(AppEnvironment.bundleIdentifier).browser-extensions"
    private let account = "seal"

    package init() {}

    package func digests() -> [String: String] {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: Self.service, kSecAttrAccount as String: account,
            kSecReturnData as String: true, kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return [:] }
        return (try? JSONDecoder().decode([String: String].self, from: data)) ?? [:]
    }

    package func setDigests(_ digests: [String: String]) {
        let match: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: Self.service, kSecAttrAccount as String: account]
        SecItemDelete(match as CFDictionary)
        guard !digests.isEmpty, let data = try? JSONEncoder().encode(digests) else { return }
        var item = match
        item[kSecValueData as String] = data
        item[kSecAttrLabel as String] = "Overterm web extensions"
        SecItemAdd(item as CFDictionary, nil)
    }
}

/// For isolated runs and tests: nothing reaches the user's keychain.
@MainActor
package final class MemoryExtensionSeal: BrowserExtensionSeal {
    private var kept: [String: String] = [:]
    package init() {}
    package func digests() -> [String: String] { kept }
    package func setDigests(_ digests: [String: String]) { kept = digests }
}

/// The list of added extensions, on disk, sealed.
@MainActor
package final class BrowserExtensionStore {
    package let file: URL
    private let seal: BrowserExtensionSeal
    package private(set) var records: [BrowserExtensionRecord] = []
    /// Records whose file entry differs from what Overterm wrote: kept off,
    /// their grants unused, until the person turns them on again.
    package private(set) var held: Set<String> = []

    package init(file: URL, seal: BrowserExtensionSeal) {
        self.file = file
        self.seal = seal
        read()
    }

    package static var defaultFile: URL { AppEnvironment.supportDirectory.appendingPathComponent("browser-extensions.json") }

    /// Where a `.zip` is opened, and where an isolated run keeps WebKit's
    /// storage for its extensions.
    package static var folder: URL { AppEnvironment.supportDirectory.appendingPathComponent("BrowserExtensions", isDirectory: true) }

    package func read() {
        guard let data = try? Data(contentsOf: file) else {
            records = []
            held = []
            return
        }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        records = (try? decoder.decode([BrowserExtensionRecord].self, from: data)) ?? []
        held = Self.held(records, sealed: seal.digests())
    }

    /// The records that run: on, and as Overterm wrote them.
    package var running: [BrowserExtensionRecord] { records.filter { $0.enabled && !held.contains($0.id) } }

    package func record(_ id: String) -> BrowserExtensionRecord? { records.first { $0.id == id } }

    /// Changes one record (or adds it) as the person did, and seals it.
    package func update(_ record: BrowserExtensionRecord) {
        if let index = records.firstIndex(where: { $0.id == record.id }) { records[index] = record } else { records.append(record) }
        held.remove(record.id)
        write()
    }

    package func remove(_ id: String) {
        records.removeAll { $0.id == id }
        held.remove(id)
        write()
    }

    private func write() {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        if let data = try? encoder.encode(records) { try? data.write(to: file, options: .atomic) }
        // A held record stays held: its digest is not what the file says.
        var digests = seal.digests()
        for record in records where !held.contains(record.id) { digests[record.id] = record.digest }
        for id in Array(digests.keys) where !records.contains(where: { $0.id == id }) { digests[id] = nil }
        seal.setDigests(digests)
    }

    /// Which records differ from their seal (or have none).
    package nonisolated static func held(_ records: [BrowserExtensionRecord], sealed: [String: String]) -> Set<String> {
        Set(records.filter { sealed[$0.id] != $0.digest }.map(\.id))
    }
}

/// The pure rules about sites: which pattern a page's site is granted
/// by, and what an extension needs there.
package enum BrowserExtensionSites {
    package enum Access: Equatable, Sendable {
        /// Its manifest asks for nothing here.
        case notRequested
        /// Granted, for a day or always.
        case granted
        /// The person said no for this site.
        case denied
        /// It asks for this site and nobody has answered: the toolbar's
        /// button says so, and asks when pressed.
        case ask
    }

    /// The pattern a grant for `url`'s site is kept as: any scheme, its host.
    package static func pattern(for url: URL) -> String? {
        guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https", let host = url.host?.lowercased(), !host.isEmpty
        else { return nil }
        return "*://\(host)/*"
    }

    /// The site a denial is kept as: the host.
    package static func site(of url: URL) -> String? { url.host?.lowercased() }

    package static func access(_ record: BrowserExtensionRecord, requested: [String], url: URL, now: Date = Date()) -> Access {
        guard requested.contains(where: { matches($0, url) }) else { return .notRequested }
        if record.grants.contains(where: { $0.isLive(at: now) && matches($0.pattern, url) }) { return .granted }
        if let site = site(of: url), record.denied.contains(site) { return .denied }
        return .ask
    }

    /// The grant an answer makes for `url`'s site; nil for a denial or a
    /// page no extension may be granted (a file, about:blank).
    package static func grant(_ choice: BrowserSiteChoice, for url: URL, now: Date = Date()) -> BrowserSiteGrant? {
        guard let pattern = pattern(for: url) else { return nil }
        switch choice {
        case .oneDay: return BrowserSiteGrant(pattern: pattern, until: now.addingTimeInterval(24 * 60 * 60))
        case .always: return BrowserSiteGrant(pattern: pattern)
        case .deny: return nil
        }
    }

    /// `record` once the person answered for `url`'s site.
    package static func answering(_ record: BrowserExtensionRecord, _ choice: BrowserSiteChoice, for url: URL, now: Date = Date())
        -> BrowserExtensionRecord
    {
        var record = record
        guard let site = site(of: url), let pattern = pattern(for: url) else { return record }
        record.grants.removeAll { $0.pattern == pattern }
        record.denied.removeAll { $0 == site }
        if let grant = grant(choice, for: url, now: now) { record.grants.append(grant) } else { record.denied.append(site) }
        return record
    }

    /// Grants past their day, gone.
    package static func pruned(_ record: BrowserExtensionRecord, now: Date = Date()) -> BrowserExtensionRecord {
        var record = record
        record.grants.removeAll { !$0.isLive(at: now) }
        return record
    }

    /// Whether a match pattern (`<all_urls>`, `*://*/*`,
    /// `https://*.example.com/path*`) covers `url`. A host names any port.
    package static func matches(_ pattern: String, _ url: URL) -> Bool {
        guard let scheme = url.scheme?.lowercased(), let host = url.host?.lowercased() else { return false }
        let web = scheme == "http" || scheme == "https"
        if pattern == "<all_urls>" { return web || scheme == "file" || scheme == "ws" || scheme == "wss" }
        guard let split = pattern.range(of: "://") else { return false }
        let wanted = pattern[..<split.lowerBound].lowercased()
        let rest = pattern[split.upperBound...]
        let slash = rest.firstIndex(of: "/") ?? rest.endIndex
        var hostPattern = String(rest[..<slash]).lowercased()
        let pathPattern = slash == rest.endIndex ? "/*" : String(rest[slash...])
        if wanted == "*" { guard web else { return false } } else if wanted != scheme { return false }
        if let colon = hostPattern.lastIndex(of: ":"), !hostPattern.hasSuffix("]") { hostPattern = String(hostPattern[..<colon]) }
        let hostMatches: Bool
        if hostPattern == "*" {
            hostMatches = true
        } else if hostPattern.hasPrefix("*.") {
            let base = String(hostPattern.dropFirst(2))
            hostMatches = host == base || host.hasSuffix("." + base)
        } else {
            hostMatches = host == hostPattern
        }
        guard hostMatches else { return false }
        let path = url.path.isEmpty ? "/" : url.path
        return glob(pathPattern, path + (url.query.map { "?" + $0 } ?? ""))
    }

    /// `*` for any run of characters; nothing else is special.
    private static func glob(_ pattern: String, _ text: String) -> Bool {
        let parts = pattern.components(separatedBy: "*")
        guard parts.count > 1 else { return pattern == text }
        var rest = Substring(text)
        guard rest.hasPrefix(parts[0]) else { return false }
        rest = rest.dropFirst(parts[0].count)
        for (index, part) in parts.enumerated().dropFirst() {
            if index == parts.count - 1 { return part.isEmpty || rest.hasSuffix(part) }
            guard !part.isEmpty else { continue }
            guard let found = rest.range(of: part) else { return false }
            rest = rest[found.upperBound...]
        }
        return true
    }
}

/// What a folder's `manifest.json` says, read before WebKit is asked:
/// for the list, the question when it is added, and the permissions'
/// words. Never a reason to trust it: WebKit loads the extension.
package struct BrowserExtensionManifest: Equatable, Sendable {
    package var name: String
    package var version: String
    package var description: String
    package var manifestVersion: Int
    package var permissions: [String]
    /// Host permissions and content scripts' matches together: the sites
    /// it would read and change.
    package var sites: [String]
    package var hasAction: Bool
    package var hasPopup: Bool
    package var hasOptions: Bool
    package var hasDevtools: Bool
    package var hasBackground: Bool

    /// Reads `manifest.json` in `folder`; nil with why when it can't be.
    package static func read(folder: URL) -> Result<BrowserExtensionManifest, BrowserExtensionError> {
        let file = folder.appendingPathComponent("manifest.json")
        guard let data = try? Data(contentsOf: file) else { return .failure(.noManifest(folder.path)) }
        return parse(data)
    }

    package static func parse(_ data: Data) -> Result<BrowserExtensionManifest, BrowserExtensionError> {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return .failure(.badManifest("not JSON")) }
        guard let version = json["manifest_version"] as? Int, version == 2 || version == 3 else {
            return .failure(.badManifest("manifest_version must be 2 or 3"))
        }
        guard let name = json["name"] as? String, !name.isEmpty else { return .failure(.badManifest("no name")) }
        var permissions: [String] = []
        var sites: [String] = []
        func sort(_ value: Any?) {
            for item in value as? [String] ?? [] {
                if item == "<all_urls>" || item.contains("://") { sites.append(item) } else { permissions.append(item) }
            }
        }
        sort(json["permissions"])
        sort(json["host_permissions"])
        for script in json["content_scripts"] as? [[String: Any]] ?? [] { sites.append(contentsOf: script["matches"] as? [String] ?? []) }
        let action = (json["action"] ?? json["browser_action"] ?? json["page_action"]) as? [String: Any]
        var unique: [String] = []
        for site in sites where !unique.contains(site) { unique.append(site) }
        return .success(
            BrowserExtensionManifest(
                name: name, version: json["version"] as? String ?? "", description: json["description"] as? String ?? "",
                manifestVersion: version, permissions: Array(Set(permissions)).sorted(), sites: unique, hasAction: action != nil,
                hasPopup: (action?["default_popup"] as? String).map { !$0.isEmpty } ?? false,
                hasOptions: json["options_ui"] != nil || json["options_page"] != nil, hasDevtools: json["devtools_page"] != nil,
                hasBackground: json["background"] != nil))
    }

    /// The sites in words: "every website", or the hosts.
    package var sitesSummary: String {
        if sites.contains(where: { $0 == "<all_urls>" || $0.hasPrefix("*://*/") || $0.contains("://*/") }) { return "every website" }
        let hosts = sites.compactMap { site -> String? in
            guard let split = site.range(of: "://") else { return nil }
            return String(site[split.upperBound...].prefix { $0 != "/" })
        }
        var unique: [String] = []
        for host in hosts where !unique.contains(host) { unique.append(host) }
        return unique.isEmpty ? "no website" : unique.joined(separator: ", ")
    }
}

package enum BrowserExtensionError: Error, Equatable, LocalizedError {
    case noManifest(String)
    case badManifest(String)
    case unzip(String)
    case alreadyAdded(String)
    case unavailable

    package var errorDescription: String? {
        switch self {
        case .noManifest(let path): "No manifest.json in \(path). Pick the extension's folder (the one holding manifest.json) or its .zip."
        case .badManifest(let why): "Its manifest.json can't be read: \(why)."
        case .unzip(let why): "The .zip can't be opened: \(why)."
        case .alreadyAdded(let name): "\(name) is already in the list."
        case .unavailable: "Web extensions need macOS 15.4 or later."
        }
    }
}
