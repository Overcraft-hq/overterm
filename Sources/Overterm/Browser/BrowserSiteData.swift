import Foundation
import OvertermCore

/// What the console area's Storage tab shows (BROW-N7): the cookies the
/// page's store sends its host — HttpOnly ones too, the cookie store sees
/// them — and its origin's localStorage and sessionStorage. Each value is
/// kept in memory only while the tab shows, drawn masked until its row's
/// Show is pressed, never logged or written. Pure: the rows, what a row
/// says, and the questions Delete and Clear ask first.
@MainActor
package enum BrowserSiteData {
    /// The most keys read a storage, and a value's length kept.
    package nonisolated static let storageKeys = 1000
    package nonisolated static let valueKept = 100_000
    /// A shown value's length in its cell: the rest is counted.
    package nonisolated static let valueShown = 2000

    package enum Store: String, Sendable, CaseIterable {
        case cookie, local, session

        /// The row's first column.
        package var title: String {
            switch self {
            case .cookie: return "Cookie"
            case .local: return "localStorage"
            case .session: return "sessionStorage"
            }
        }

        package var storage: BrowserAgentTools.StorageKind? {
            switch self {
            case .cookie: return nil
            case .local: return .local
            case .session: return .session
            }
        }
    }

    package struct Row: Equatable, Identifiable, Sendable {
        package var store: Store
        package var name: String
        package var value: String
        /// A cookie's own: where it goes, and its flags.
        package var domain = ""
        package var path = ""
        package var httpOnly = false
        package var secure = false
        package var sameSite: String?
        package var expires: Date?

        package init(
            store: Store, name: String, value: String, domain: String = "", path: String = "", httpOnly: Bool = false, secure: Bool = false, sameSite: String? = nil,
            expires: Date? = nil
        ) {
            self.store = store
            self.name = name
            self.value = value
            self.domain = domain
            self.path = path
            self.httpOnly = httpOnly
            self.secure = secure
            self.sameSite = sameSite
            self.expires = expires
        }

        /// A cookie is its name, domain and path; a stored value its key.
        package var id: String { [store.rawValue, name, domain, path].joined(separator: "\u{0}") }
    }

    /// One read of a page's site data.
    package struct Snapshot: Equatable, Sendable {
        /// Scheme, host and port: whose storage it is.
        package var origin: String
        /// The host its cookies go to (cookies know no port).
        package var host: String
        package var rows: [Row]
        /// What couldn't be read, said under the rows.
        package var notes: [String]

        package init(origin: String, host: String, rows: [Row], notes: [String] = []) {
            self.origin = origin
            self.host = host
            self.rows = rows
            self.notes = notes
        }

        package func count(_ store: Store) -> Int { rows.filter { $0.store == store }.count }
    }

    /// Whether a cookie filed under `domain` goes to `host`: the host
    /// itself or a parent domain's — the rule the eraser clears by.
    package nonisolated static func cookie(domain: String, goesTo host: String) -> Bool {
        BrowserDataStores.record(domain, holds: host)
    }

    /// The rows in order: cookies, then localStorage, then sessionStorage,
    /// each by name.
    package static func rows(cookies: [Row], storages: [BrowserAgentTools.Storage]) -> [Row] {
        var rows = cookies.sorted { ($0.name, $0.domain, $0.path) < ($1.name, $1.domain, $1.path) }
        for storage in storages {
            let store: Store = storage.kind == .local ? .local : .session
            rows += storage.items.map { Row(store: store, name: $0.key, value: $0.value ?? "") }.sorted { $0.name < $1.name }
        }
        return rows
    }

    /// What a storage that couldn't be read, or was read in part, says.
    package static func notes(storages: [BrowserAgentTools.Storage]) -> [String] {
        storages.compactMap { storage in
            if let error = storage.error { return "\(storage.kind.name) couldn't be read (\(error))." }
            if storage.count > storage.items.count { return "\(storage.kind.name): the first \(storage.items.count) of \(storage.count) keys." }
            return nil
        }
    }

    /// A row's value as drawn: masked (`Secrets.mask`) until shown, then
    /// itself, a long one cut and counted. An empty one says so either way.
    package nonisolated static func shownValue(_ row: Row, revealed: Bool) -> String {
        guard !row.value.isEmpty else { return "(empty)" }
        guard revealed else { return Secrets.mask(row.value) }
        return row.value.count > valueShown ? String(row.value.prefix(valueShown)) + "… (\(row.value.count) characters)" : row.value
    }

    /// A row's last column: a cookie's domain, path and flags — HttpOnly
    /// said first —, a stored value's length.
    package nonisolated static func details(_ row: Row, now: Date = Date()) -> String {
        guard row.store == .cookie else { return "\(row.value.count) characters" }
        var parts = [row.domain + row.path]
        if row.httpOnly { parts.append("HttpOnly") }
        if row.secure { parts.append("Secure") }
        if let sameSite = row.sameSite, !sameSite.isEmpty { parts.append("SameSite=\(sameSite)") }
        if let expires = row.expires {
            parts.append(expires < now ? "expired" : "expires \(ISO8601DateFormatter().string(from: expires))")
        } else {
            parts.append("session")
        }
        return parts.joined(separator: " · ")
    }

    /// The line over the rows.
    package static func summary(_ snapshot: Snapshot) -> String {
        func counted(_ count: Int, _ what: String) -> String { "\(count) \(what)" }
        let cookies = snapshot.count(.cookie)
        return "\(snapshot.origin) — \(cookies) cookie\(cookies == 1 ? "" : "s") · \(counted(snapshot.count(.local), "in localStorage")) · \(counted(snapshot.count(.session), "in sessionStorage"))"
    }

    /// Said in place of the rows when a page has none to show.
    package nonisolated static let noOrigin = "This page has no web origin: no cookies or storage go with it."
    package nonisolated static let suspended = "The page is suspended: its storage is read once it loads again."

    /// The question before a row is deleted. Its value is never in it.
    package static func deleteQuestion(_ row: Row, origin: String) -> WriteConfirmation {
        switch row.store {
        case .cookie:
            return WriteConfirmation(
                title: "Delete this cookie?", scope: origin,
                detail:
                    "“\(row.name)” (\(row.domain)\(row.path)\(row.httpOnly ? ", HttpOnly" : "")) is removed from this page's cookie store. If it signs you in, you are signed out. It can't be undone.",
                button: "Delete", destroys: true)
        case .local, .session:
            return WriteConfirmation(
                title: "Delete this stored value?", scope: origin,
                detail: "“\(row.name)” is removed from \(row.store.title) on \(origin). It can't be undone.", button: "Delete", destroys: true)
        }
    }

    /// The question before Clear: what goes, counted, and whose.
    package static func clearQuestion(_ snapshot: Snapshot) -> WriteConfirmation {
        let cookies = snapshot.count(.cookie)
        return WriteConfirmation(
            title: "Clear this site's cookies and storage?", scope: snapshot.origin,
            detail:
                "This removes the \(cookies) cookie\(cookies == 1 ? "" : "s") sent to \(snapshot.host) — HttpOnly ones too, on any port — and everything in localStorage and sessionStorage on \(snapshot.origin). You may be signed out. It can't be undone.",
            button: "Clear", destroys: true)
    }
}
