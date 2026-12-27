import Foundation

/// The network log as text: Copy as cURL and what `browser_network` hands
/// an agent. Every credential-shaped thing is masked through `Secrets`
/// unless the person picks Copy with Credentials (asked first):
///
/// - headers named `Authorization`, `Proxy-Authorization`, `Cookie`,
///   `Set-Cookie` (and `Cookie2`/`Set-Cookie2`), or any name
///   `Secrets.isSecret` says is one (`X-Api-Key`, `X-Auth-Token`,
///   `X-CSRF-Token`…): the value whole;
/// - every other header value: its token shapes (`Secrets.maskTokens`) and
///   credential pairs (`Secrets.scrubCredentials`);
/// - an address: its password, the values of query and fragment
///   parameters whose names say secret, then token shapes and pairs;
/// - a body (Copy as cURL only — never an agent's): its credential pairs
///   and token shapes.
///
/// Pure.
package enum BrowserNetworkText {
    package static let credentialHeaders: Set<String> = [
        "authorization", "proxy-authorization", "cookie", "set-cookie", "cookie2", "set-cookie2",
    ]

    /// Whether `name`'s value is masked whole.
    package static func isCredentialHeader(_ name: String) -> Bool {
        credentialHeaders.contains(name.lowercased()) || Secrets.isSecret(name)
    }

    package static func maskedValue(_ value: String) -> String {
        Secrets.scrubCredentials(Secrets.maskTokens(in: value).text)
    }

    package static func masked(_ header: BrowserNetworkLog.Header) -> BrowserNetworkLog.Header {
        BrowserNetworkLog.Header(header.name, isCredentialHeader(header.name) ? Secrets.mask(header.value) : maskedValue(header.value))
    }

    /// `url` as text with what looks secret in it masked.
    package static func maskedURL(_ url: URL) -> String { maskedURL(url.absoluteString) }

    package static func maskedURL(_ text: String) -> String {
        var rest = Secrets.maskURL(text)
        var fragment: String?
        if let hash = rest.firstIndex(of: "#") {
            fragment = String(rest[rest.index(after: hash)...])
            rest = String(rest[..<hash])
        }
        var query: String?
        if let mark = rest.firstIndex(of: "?") {
            query = String(rest[rest.index(after: mark)...])
            rest = String(rest[..<mark])
        }
        var out = maskedValue(rest)
        if let query { out += "?" + maskedParameters(query) }
        if let fragment { out += "#" + maskedParameters(fragment) }
        return out
    }

    /// `a=1&token=xyz`: a value whose name says secret masked whole, the
    /// rest through the token shapes.
    package static func maskedParameters(_ text: String) -> String {
        text.split(separator: "&", omittingEmptySubsequences: false).map { pair -> String in
            guard let equals = pair.firstIndex(of: "=") else { return maskedValue(String(pair)) }
            let name = String(pair[..<equals])
            let value = String(pair[pair.index(after: equals)...])
            let decoded = name.removingPercentEncoding ?? name
            return name + "=" + (Secrets.isSecret(decoded) ? Secrets.mask(value) : maskedValue(value))
        }.joined(separator: "&")
    }

    // MARK: Copy as cURL

    /// The request as a `curl` command. Masked unless `withCredentials`.
    /// WebKit's own `Content-Length` is left to curl.
    package static func curl(_ request: BrowserNetworkLog.Request, withCredentials: Bool = false) -> String {
        var lines = ["curl " + quoted(withCredentials ? request.url.absoluteString : maskedURL(request.url))]
        let hasBody = request.bodySize != 0
        if request.method != "GET" || hasBody { lines.append("-X " + quoted(request.method)) }
        for header in request.requestHeaders where header.name.caseInsensitiveCompare("Content-Length") != .orderedSame {
            let shown = withCredentials ? header : masked(header)
            lines.append("-H " + quoted("\(shown.name): \(shown.value)"))
        }
        var notes: [String] = []
        if request.bodySize < 0 {
            notes.append("# The body was sent as a stream WebKit doesn't show: left out.")
        } else if hasBody {
            if let body = request.body, body.count == request.bodySize, let text = String(data: body, encoding: .utf8) {
                lines.append("--data-raw " + quoted(withCredentials ? text : maskedBody(text)))
            } else if request.body == nil {
                notes.append("# The body (\(request.bodySize) bytes) is no longer kept: left out.")
            } else if (request.body?.count ?? 0) < request.bodySize {
                notes.append("# The body (\(request.bodySize) bytes) was longer than the log keeps: left out.")
            } else {
                notes.append("# The body (\(request.bodySize) bytes) isn't text: left out.")
            }
        }
        return (notes + [lines.joined(separator: " \\\n  ")]).joined(separator: "\n")
    }

    package static func maskedBody(_ text: String) -> String { maskedValue(text) }

    /// `text` in single quotes for a shell, a quote inside closed and reopened.
    package static func quoted(_ text: String) -> String {
        "'" + text.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'"
    }

    // MARK: For agents

    /// How long it took, as a person reads it.
    package static func duration(_ request: BrowserNetworkLog.Request) -> String {
        guard let seconds = request.duration else { return "pending" }
        return seconds < 1 ? "\(Int((seconds * 1000).rounded())) ms" : String(format: "%.2f s", seconds)
    }

    /// A row's status: the code, the error, or still going.
    package static func status(_ request: BrowserNetworkLog.Request) -> String {
        if request.error != nil { return request.status.map { "\($0) failed" } ?? "failed" }
        if let status = request.status { return String(status) }
        return request.isFinished ? "—" : "pending"
    }

    /// `browser_network`'s list: the failed requests first, then the
    /// rest, each oldest first; the newest `limit` of each kept. Every
    /// address as `shown` gives it (an unlisted host's without its query),
    /// then masked; headers only with `id`'s detail, masked; bodies never.
    package static func agentList(
        _ log: BrowserNetworkLog, page: String, filter: BrowserNetworkFilter, limit: Int, shown: (URL) -> String
    ) -> String {
        let matching = filter.shown(log)
        let failed = matching.filter(\.isFailed)
        var head = "Network log of \(page): \(log.requests.count) request\(log.requests.count == 1 ? "" : "s"), \(log.failedCount) failed"
        if log.dropped > 0 { head += " (\(log.dropped) older let go; the log keeps \(BrowserNetworkLog.limit))" }
        head += ". Credentials masked; bodies never included. browser_network with an id gives one request's headers; browser_network_request its body (asked)."
        guard !matching.isEmpty else { return head + "\n\n(no requests" + (filter == BrowserNetworkFilter() ? ")" : " match)") }
        var out = head
        let rest = matching.filter { !$0.isFailed }
        if !failed.isEmpty {
            out += "\n\nFailed (\(failed.count)):\n" + failed.suffix(limit).map { line($0, shown: shown) }.joined(separator: "\n")
        }
        if !rest.isEmpty, !filter.failedOnly {
            out += "\n\n" + (failed.isEmpty ? "" : "Others (\(rest.count)):\n") + rest.suffix(limit).map { line($0, shown: shown) }.joined(separator: "\n")
        }
        return out
    }

    private static func line(_ request: BrowserNetworkLog.Request, shown: (URL) -> String) -> String {
        var line = "#\(request.id) \(request.method) \(status(request)) \(request.kind.rawValue) \(duration(request)) \(maskedURL(shown(request.url)))"
        if let error = request.error { line += " — \(maskedValue(error))" }
        if request.fromCache { line += " (cache)" }
        if let to = request.redirectedTo { line += " → \(maskedURL(shown(to)))" }
        return line
    }

    /// One request for an agent: its line, timing, headers masked, the
    /// body's size only.
    package static func agentDetail(_ request: BrowserNetworkLog.Request, shown: (URL) -> String, withBodyLine: Bool = true) -> String {
        var out = line(request, shown: shown)
        out += "\nStarted: \(ISO8601DateFormatter().string(from: request.started))"
        if let responded = request.responded { out += ", first byte after \(Int((responded.timeIntervalSince(request.started) * 1000).rounded())) ms" }
        if let mime = request.mimeType { out += "\nType: \(mime)" }
        func block(_ title: String, _ headers: [BrowserNetworkLog.Header]) -> String {
            guard !headers.isEmpty else { return "\n\(title): none seen" }
            return "\n\(title):\n" + headers.map(masked).map { "  \($0.name): \($0.value)" }.joined(separator: "\n")
        }
        out += block("Request headers", request.requestHeaders)
        out += block("Response headers", request.responseHeaders)
        if withBodyLine, request.bodySize != 0 {
            out += "\nRequest body: " + (request.bodySize < 0 ? "a stream" : "\(request.bodySize) bytes") + " (not included)"
        }
        return out
    }
}
