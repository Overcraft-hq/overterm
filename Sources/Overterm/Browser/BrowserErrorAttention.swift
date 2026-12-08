import Foundation
import OvertermCore

/// Which of a page's problems are news for its tab (BROW-N3), pure: an
/// uncaught error or an unhandled rejection — never a plain
/// `console.error`, which a dev page writes all day —, a failed request,
/// and the page's own load failing outright, each said once a page load however often it comes back (a
/// timer's throw, a poll's 500). A new document starts over.
package struct BrowserErrorAttention: Equatable, Sendable {
    /// Distinct problems remembered for a load; past it nothing more is news.
    package static let limit = 100

    private var said: Set<String> = []

    package init() {}

    /// A new document: its problems are news again.
    package mutating func pageLoaded() { said = [] }

    /// An uncaught error's message: what to say of it, nil when this load
    /// already said it.
    package mutating func uncaught(_ message: String) -> String? {
        let line = Self.firstLine(message)
        let signature = Self.signature(line)
        guard isNews("error " + signature) else { return nil }
        return "Page error: " + Self.said(signature)
    }

    /// A failed request: what to say of it, nil when this load already
    /// said one of the same method, path and status.
    package mutating func failed(method: String, path: String, status: String) -> String? {
        let path = path.isEmpty ? "/" : path
        guard isNews("request \(method) \(path) \(status)") else { return nil }
        return "Request failed: \(method) \(path) \(status)"
    }

    /// The page's own load failed outright (its server is gone, its
    /// certificate refused): what to say of it, nil when this load already
    /// said it.
    package mutating func loadFailed(address: URL?, reason: String) -> String? {
        let place = address.map(Self.place) ?? "the page"
        guard isNews("load " + place) else { return nil }
        return "Page didn't load: \(place) — " + Self.said(Self.firstLine(reason))
    }

    /// An address as a note names it: host, port and path — no scheme's
    /// credentials, no query.
    static func place(_ url: URL) -> String {
        guard let host = url.host else { return url.isFileURL ? url.lastPathComponent : "the page" }
        return host + (url.port.map { ":\($0)" } ?? "") + (url.path == "/" ? "" : url.path)
    }

    private mutating func isNews(_ key: String) -> Bool {
        guard said.count < Self.limit else { return false }
        return said.insert(key).inserted
    }

    static func firstLine(_ message: String) -> String {
        String(message.split(separator: "\n", omittingEmptySubsequences: true).first ?? "")
    }

    /// The line without what changes between two throws of the same error:
    /// an address's query (a dev server's `?t=1733650000000`).
    static func signature(_ line: String) -> String {
        line.replacingOccurrences(of: #"\?[^\s):]*"#, with: "", options: .regularExpression)
    }

    /// An error's line as a tab's note carries it: its addresses' queries
    /// already out (`signature`), credentials and token shapes masked
    /// (`Secrets`), 120 characters.
    static func said(_ signature: String) -> String {
        String(Secrets.maskTokens(in: Secrets.scrubCredentials(Secrets.maskURLs(in: signature))).text.prefix(120))
    }

    /// What a tab's mark says: the newest problem, and how many its pages
    /// have had since the tab was last looked at.
    package static func note(_ newest: String, unseen: Int) -> String {
        unseen > 1 ? "\(newest) — \(unseen) page problems since you looked" : newest
    }
}
