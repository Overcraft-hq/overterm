import CryptoKit
import Foundation
import WebKit

/// Where the browser keeps cookies and site storage (BROW-G8): one store
/// shared by every tab — today's, and the default — or one per checkout,
/// so two checkouts of the same app on the same address keep their own
/// sessions. Agents' browser use (BrowserMCP) acts on the tab's pages, so
/// it uses whichever store those pages do.
package enum BrowserIsolation: String, CaseIterable, Sendable {
    case shared
    case checkout
}

@MainActor
package enum BrowserDataStores {
    /// What isolated runs (E2E, a layout dump, unit tests) prefix their
    /// identifiers with, through `AppEnvironment`: never the user's.
    package static var namespace: String { AppEnvironment.browserDataStoreNamespace }

    /// Every store made this run, by identifier.
    private static var stores: [UUID: WKWebsiteDataStore] = [:]
    private static var sharedStore: WKWebsiteDataStore?
    /// Which checkout each of those is (the question names it).
    private static var owners: [ObjectIdentifier: String] = [:]

    /// The store every tab shares: WebKit's default for the user; an
    /// isolated run keeps none of theirs.
    package static var shared: WKWebsiteDataStore {
        if let sharedStore { return sharedStore }
        let store: WKWebsiteDataStore = AppEnvironment.isIsolated ? .nonPersistent() : .default()
        sharedStore = store
        return store
    }

    /// The store a page in a tab working in `checkout` uses.
    package static func store(forCheckout checkout: String?, isolation: BrowserIsolation) -> WKWebsiteDataStore {
        guard isolation == .checkout, let checkout, !checkout.isEmpty else { return shared }
        let id = identifier(forCheckout: checkout, namespace: namespace)
        if let store = stores[id] { return store }
        // An isolated run's stores are its own identifiers', and in memory:
        // nothing of a scenario stays on disk.
        let store: WKWebsiteDataStore = AppEnvironment.isIsolated ? .nonPersistent() : WKWebsiteDataStore(forIdentifier: id)
        stores[id] = store
        owners[ObjectIdentifier(store)] = checkout
        return store
    }

    /// The store of a page in `profile`: Default's is `defaultStore` (the
    /// shared one, or the tab's checkout's — as before profiles); another's
    /// its own identifier's. An isolated run's are in memory, one each.
    package static func store(profile: String, defaultStore: () -> WKWebsiteDataStore) -> WKWebsiteDataStore {
        guard profile != BrowserProfile.defaultID, let id = UUID(uuidString: profile) else { return defaultStore() }
        if let store = stores[id] { return store }
        let store: WKWebsiteDataStore = AppEnvironment.isIsolated ? .nonPersistent() : WKWebsiteDataStore(forIdentifier: id)
        stores[id] = store
        profiles[ObjectIdentifier(store)] = profile
        return store
    }

    /// Which profile each profile store is.
    private static var profiles: [ObjectIdentifier: String] = [:]

    /// The profile `store` is a profile store of; nil for Default's stores.
    package static func profile(of store: WKWebsiteDataStore) -> String? { profiles[ObjectIdentifier(store)] }

    /// Every store made this run: Default's shared and checkouts' and the profiles'.
    package static var everyStore: [WKWebsiteDataStore] { [shared] + stores.values.filter { $0 !== sharedStore } }

    /// A deleted profile's data gone: its store forgotten here, then
    /// removed from disk — never in an isolated run, whose are in memory.
    /// Its pages must be closed first (WebKit refuses a store in use).
    package static func removeProfileStore(_ profile: String) async -> Error? {
        guard let id = UUID(uuidString: profile) else { return nil }
        if let store = stores.removeValue(forKey: id) { profiles[ObjectIdentifier(store)] = nil }
        guard !AppEnvironment.isIsolated else { return nil }
        do {
            try await WKWebsiteDataStore.remove(forIdentifier: id)
            return nil
        } catch {
            return error
        }
    }

    /// The identifier of a checkout's store: a UUID made from the
    /// namespace and the checkout's path, the same every launch.
    package nonisolated static func identifier(forCheckout checkout: String, namespace: String) -> UUID {
        var bytes = Array(SHA256.hash(data: Data("overterm.browser\u{0}\(namespace)\u{0}\(checkout)".utf8)).prefix(16))
        bytes[6] = (bytes[6] & 0x0F) | 0x50  // a name-based UUID's version
        bytes[8] = (bytes[8] & 0x3F) | 0x80  // RFC 4122's variant
        return UUID(
            uuid: (
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
            ))
    }

    /// Whether WebKit's record named `displayName` (a site's registrable
    /// domain, "example.com", or "localhost") holds `host`'s data.
    package nonisolated static func record(_ displayName: String, holds host: String) -> Bool {
        let name = displayName.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "."))
        let host = host.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "."))
        guard !name.isEmpty, !host.isEmpty else { return false }
        return host == name || host.hasSuffix("." + name)
    }

    /// Removes everything `store` keeps for `host`'s site: cookies,
    /// storage, caches. Answers how many records went.
    @discardableResult
    package static func clearSite(_ host: String, in store: WKWebsiteDataStore) async -> Int {
        let types = WKWebsiteDataStore.allWebsiteDataTypes()
        let records = await store.dataRecords(ofTypes: types).filter { record($0.displayName, holds: host) }
        if !records.isEmpty { await store.removeData(ofTypes: types, for: records) }
        // Cookies by their own domain too: an address's (127.0.0.1) may be
        // filed under a record named otherwise.
        let cookies = await store.httpCookieStore.allCookies().filter { record($0.domain, holds: host) }
        for cookie in cookies { await store.httpCookieStore.deleteCookie(cookie) }
        return records.count + cookies.count
    }

    /// Every profile's store — Default's shared one, the checkouts' made
    /// this run, each other profile's — emptied: Clear All's "every profile".
    package static func clearEveryProfile(_ profiles: [BrowserProfile]) async {
        for profile in profiles where !profile.isDefault { _ = store(profile: profile.id, defaultStore: { shared }) }
        for store in everyStore { await clearAll(in: store) }
    }

    /// Removes everything `store` keeps, every site's.
    package static func clearAll(in store: WKWebsiteDataStore) async {
        await store.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast)
    }

    /// The question Clear All Browser Data asks first: `checkout` is the
    /// checkout whose store the tab's pages use, nil for the shared one.
    package nonisolated static func clearAllQuestion(checkout: String?, profile: String? = nil) -> (title: String, detail: String) {
        let whose: String
        if let profile {
            whose = "every site's cookies, storage and cache in the “\(profile)” profile. Other profiles keep theirs."
        } else if let checkout, !checkout.isEmpty {
            whose =
                "every site's cookies, storage and cache in this checkout's browser (\((checkout as NSString).lastPathComponent)). Other checkouts and the shared store keep theirs."
        } else {
            whose = "every site's cookies, storage and cache, in the store every tab's browser shares."
        }
        return ("Clear All Browser Data?", "This removes \(whose) You will be signed out of them. It can't be undone.")
    }

    /// The checkout `store` belongs to, if it is one of a checkout's.
    package static func checkout(of store: WKWebsiteDataStore) -> String? {
        owners[ObjectIdentifier(store)]
    }
}
