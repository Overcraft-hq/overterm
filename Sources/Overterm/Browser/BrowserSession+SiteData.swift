import AppKit
import WebKit

/// The world the Storage tab's scripts run in (BROW-N7): the app's own,
/// so a page that replaced `localStorage` or `Storage.prototype` in its
/// world changes nothing of what is read or removed here.
@MainActor
package enum BrowserSiteDataWorld {
    package static let world = WKContentWorld.world(name: "overterm-site-data")

    /// Both storages emptied; what couldn't be is said.
    static let clear = #"""
        const out = {};
        for (const [name, get] of [['local', () => window.localStorage], ['session', () => window.sessionStorage]]) {
          try { get().clear(); } catch (e) { out[name] = String(e.message || e); }
        }
        return JSON.stringify(out);
        """#
}

/// A page's site data for the person (`BrowserSiteData`): read, a row
/// deleted, the origin cleared. Called only by the Storage tab while it
/// shows; no value read here is logged or kept by the session.
extension BrowserSession {
    /// The page's web origin and host, nil for a page without one.
    package var siteOrigin: (origin: String, host: String)? {
        guard let url = webView.url ?? url, let origin = BrowserAgentTools.origin(of: url), let host = url.host?.lowercased() else { return nil }
        return (origin, host)
    }

    /// The cookies of this page's store that go to `host`, any path.
    private func siteCookies(_ host: String) async -> [HTTPCookie] {
        await webView.configuration.websiteDataStore.httpCookieStore.allCookies().filter { BrowserSiteData.cookie(domain: $0.domain, goesTo: host) }
    }

    /// The page's cookies and both storages now; nil without a web origin.
    package func siteData() async -> BrowserSiteData.Snapshot? {
        guard let site = siteOrigin else { return nil }
        let cookies = await siteCookies(site.host).map { cookie in
            BrowserSiteData.Row(
                store: .cookie, name: cookie.name, value: cookie.value, domain: cookie.domain, path: cookie.path, httpOnly: cookie.isHTTPOnly, secure: cookie.isSecure,
                sameSite: cookie.sameSitePolicy?.rawValue, expires: cookie.expiresDate)
        }
        var storages: [BrowserAgentTools.Storage] = []
        var notes: [String] = []
        if isSuspended {
            notes.append(BrowserSiteData.suspended)
        } else {
            do {
                let text = try await pageScript(
                    BrowserAgentScripts.storage, arguments: ["values": true, "limit": BrowserSiteData.storageKeys, "valueLimit": BrowserSiteData.valueKept],
                    in: BrowserSiteDataWorld.world)
                guard let data = text?.data(using: .utf8), let answer = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                    throw BrowserError.script("the page didn't answer")
                }
                storages = Self.storages(from: answer)
                notes = BrowserSiteData.notes(storages: storages)
            } catch {
                notes.append("localStorage and sessionStorage couldn't be read: \(dialogs.isEmpty ? "the page didn't answer" : "the page waits on a dialog").")
            }
        }
        // The page left for another site while it was read: not this one's.
        guard siteOrigin?.origin == site.origin else { return nil }
        return BrowserSiteData.Snapshot(origin: site.origin, host: site.host, rows: BrowserSiteData.rows(cookies: cookies, storages: storages), notes: notes)
    }

    /// Removes one row: a cookie from the page's store, a key from its storage.
    package func deleteSiteData(_ row: BrowserSiteData.Row) async throws {
        guard let kind = row.store.storage else {
            let store = webView.configuration.websiteDataStore.httpCookieStore
            for cookie in await store.allCookies() where cookie.name == row.name && cookie.domain == row.domain && cookie.path == row.path {
                await store.deleteCookie(cookie)
            }
            return
        }
        let text = try await pageScript(
            BrowserAgentScripts.setStorage, arguments: ["kind": kind.rawValue, "key": row.name, "value": "", "remove": true], in: BrowserSiteDataWorld.world)
        if let data = text?.data(using: .utf8), let answer = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let error = answer["error"] as? String {
            throw BrowserError.script("\(kind.name) couldn't be changed: \(error)")
        }
    }

    /// Removes the cookies sent to the page's host and empties both
    /// storages of its origin. Nothing when the page is no longer on `origin`.
    package func clearSiteData(origin: String) async throws {
        guard let site = siteOrigin, site.origin == origin else { return }
        let store = webView.configuration.websiteDataStore.httpCookieStore
        for cookie in await siteCookies(site.host) { await store.deleteCookie(cookie) }
        guard !isSuspended, siteOrigin?.origin == origin else { return }
        let text = try await pageScript(BrowserSiteDataWorld.clear, in: BrowserSiteDataWorld.world)
        if let data = text?.data(using: .utf8), let answer = try? JSONSerialization.jsonObject(with: data) as? [String: String], let error = answer.values.first {
            throw BrowserError.script("Storage couldn't be cleared: \(error)")
        }
    }
}
