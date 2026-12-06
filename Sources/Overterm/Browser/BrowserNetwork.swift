import Foundation

/// One request a page made with `fetch` or `XMLHttpRequest` (BROW-G6):
/// its method, address, status and time — never a body, a cookie or a
/// header. The address is masked as it is taken (`BrowserNetwork.masked`).
package struct BrowserRequest: Equatable, Identifiable, Sendable {
    package let id: Int
    package let method: String
    package let url: String
    /// The HTTP status; 0 when no answer came (refused, CORS, offline).
    package let status: Int
    package let milliseconds: Int
    /// What the page heard instead of an answer.
    package let error: String
    /// A `no-cors` fetch's answer: its status is hidden from the page, not a failure.
    package let opaque: Bool
    /// Stopped by the page itself (`abort()`): not a failure.
    package let aborted: Bool
    package let time: Date

    package init(
        id: Int, method: String, url: String, status: Int, milliseconds: Int, error: String = "", opaque: Bool = false, aborted: Bool = false,
        time: Date = Date()
    ) {
        self.id = id
        self.method = method
        self.url = url
        self.status = status
        self.milliseconds = milliseconds
        self.error = error
        self.opaque = opaque
        self.aborted = aborted
        self.time = time
    }

    /// A 4xx or 5xx, or no answer at all.
    package var failed: Bool {
        if aborted || opaque { return false }
        return status >= 400 || status == 0
    }

    /// `GET http://localhost:3000/api/items → 500 (12 ms)`.
    package var line: String {
        let outcome =
            aborted ? "aborted" : opaque ? "opaque" : status == 0 ? "failed" + (error.isEmpty ? "" : ": \(error)") : String(status)
        return "\(method) \(url) → \(outcome) (\(milliseconds) ms)"
    }
}

/// The page's requests as the console and agents read them. Pure.
package enum BrowserNetwork {
    /// The newest requests a page keeps.
    package static let limit = 300
    /// The most an agent's `browser_network` lists.
    package static let toolLimit = 200

    /// A request from the page's script (`kind: network`); nil when it isn't one.
    package static func request(from body: [String: Any], id: Int, time: Date = Date()) -> BrowserRequest? {
        guard body["kind"] as? String == "network", let url = body["url"] as? String else { return nil }
        let method = (body["method"] as? String ?? "GET").uppercased().prefix(12)
        return BrowserRequest(
            id: id, method: String(method), url: masked(url), status: (body["status"] as? NSNumber)?.intValue ?? 0,
            milliseconds: max(0, (body["ms"] as? NSNumber)?.intValue ?? 0), error: String((body["error"] as? String ?? "").prefix(200)),
            opaque: body["opaque"] as? Bool ?? false, aborted: body["aborted"] as? Bool ?? false, time: time)
    }

    /// Query names whose value is a secret though `Secrets.isSecret` doesn't say so.
    private static let secretQueryNames: Set<String> = ["CODE", "SIG", "SIGNATURE", "NONCE", "JWT"]

    /// An address with no credentials or fragment, and each query value
    /// whose name says secret — or that holds a token's shape — masked.
    package static func masked(_ text: String) -> String {
        let capped = String(text.prefix(2000))
        guard var components = URLComponents(string: capped) else { return Secrets.maskTokens(in: capped).text }
        components.user = nil
        components.password = nil
        components.fragment = nil
        let items = components.percentEncodedQueryItems
        components.percentEncodedQuery = nil
        var out = components.string ?? capped
        if let items, !items.isEmpty {
            let query = items.map { item -> String in
                guard let value = item.value else { return item.name }
                let name = item.name.removingPercentEncoding ?? item.name
                let secret = Secrets.isSecret(name) || secretQueryNames.contains(name.uppercased())
                return "\(item.name)=\(secret && !value.isEmpty ? Secrets.mask(value) : value)"
            }
            out += "?" + query.joined(separator: "&")
        }
        return Secrets.maskTokens(in: out).text
    }

    /// The requests as text, oldest first: only failures when `errorsOnly`,
    /// the newest `limit`.
    package static func text(_ requests: [BrowserRequest], errorsOnly: Bool, limit: Int) -> String {
        let shown = requests.filter { !errorsOnly || $0.failed }.suffix(max(1, min(limit, toolLimit)))
        return shown.map(\.line).joined(separator: "\n")
    }
}
