import Foundation

/// `browser_network_request` (Stage 9; docs/design/browser/analysis.md,
/// 6.1 and 6.3): one request of the page's network log — its line, timing
/// and headers as `browser_network`'s detail gives them, masked, and its
/// request body. A body is asked once a run per host through
/// `MCPApprovals` (`BrowserBodyGate`), every time on a tab pinned to
/// production, and then masked: a value whose name looks secret whole,
/// token shapes and credential pairs anywhere. Response bodies are not
/// recorded: WebKit's resource-load delegate carries none.
extension BrowserNetworkText {
    /// The most of a body an agent reads.
    package static let agentBodyLimit = 16 * 1024

    /// What can be said of a request's body before anything is asked.
    package enum BodyState: Equatable, Sendable {
        case none
        case stream
        /// Let go past the log's body budget.
        case notKept
        case notText
        /// The text the log kept, and whether it is all of it.
        case text(String, whole: Bool)
    }

    package static func bodyState(_ request: BrowserNetworkLog.Request) -> BodyState {
        if request.bodySize == 0 { return .none }
        if request.bodySize < 0 { return .stream }
        guard let body = request.body else { return .notKept }
        guard let text = String(data: body, encoding: .utf8) else { return .notText }
        return .text(text, whole: body.count >= request.bodySize)
    }

    /// The request body's line when it isn't given: why.
    package static func bodyLine(_ state: BodyState, size: Int) -> String {
        switch state {
        case .none: "Request body: none"
        case .stream: "Request body: sent as a stream WebKit doesn't show"
        case .notKept: "Request body: \(size) bytes, no longer kept (the log keeps the newest bodies)"
        case .notText: "Request body: \(size) bytes, not text: not included"
        case .text: "Request body: \(size) bytes (not included)"
        }
    }

    /// Said under every request's detail.
    package static let responseBodyLine =
        "Response body: not recorded — WebKit's network log carries no response bodies."

    /// A body as an agent reads it: JSON with every value whose key looks
    /// secret masked whole and the rest's strings through the token shapes;
    /// a form's parameters the same; any other text through the token
    /// shapes and credential pairs. At most `agentBodyLimit` characters.
    package static func agentBody(_ text: String, contentType: String?) -> String {
        var out: String
        let type = contentType?.lowercased() ?? ""
        if let data = text.data(using: .utf8), let json = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]),
            json is [String: Any] || json is [Any]
        {
            let masked = maskedJSON(json)
            out =
                (try? JSONSerialization.data(withJSONObject: masked, options: [.sortedKeys, .withoutEscapingSlashes, .fragmentsAllowed]))
                .flatMap { String(data: $0, encoding: .utf8) } ?? maskedValue(text)
        } else if type.contains("x-www-form-urlencoded") || looksLikeForm(text) {
            out = maskedParameters(text)
        } else {
            out = maskedValue(text)
        }
        out = Secrets.maskURLs(in: out)
        if out.count > agentBodyLimit { out = String(out.prefix(agentBodyLimit)) + "… (\(out.count) characters; the first \(agentBodyLimit) shown)" }
        return out
    }

    /// `a=1&b=2`, nothing else: no spaces, no line breaks, every pair named.
    private static func looksLikeForm(_ text: String) -> Bool {
        guard text.contains("="), !text.contains(where: { $0 == " " || $0 == "\n" || $0 == "{" || $0 == "<" }) else { return false }
        return text.split(separator: "&").allSatisfy { $0.contains("=") && !$0.hasPrefix("=") }
    }

    private static func maskedJSON(_ value: Any, secret: Bool = false) -> Any {
        if secret {
            // Under a secret key: nothing of it, whatever its shape.
            if let text = value as? String { return text.isEmpty ? text : Secrets.mask(text) }
            if value is NSNull { return value }
            return Secrets.mask("x")
        }
        if let object = value as? [String: Any] {
            var out: [String: Any] = [:]
            for (key, inner) in object { out[key] = maskedJSON(inner, secret: Secrets.isSecret(key) || Secrets.namesPassword(key)) }
            return out
        }
        if let array = value as? [Any] { return array.map { maskedJSON($0) } }
        if let text = value as? String { return maskedValue(text) }
        return value
    }

    /// One request for an agent with its body: `agentDetail`'s lines, the
    /// body as `agentBody` gives it, or the line that says why not.
    package static func agentRequest(_ request: BrowserNetworkLog.Request, shown: (URL) -> String, body: String?) -> String {
        var lines = agentDetail(request, shown: shown, withBodyLine: false)
        if let body {
            let state = bodyState(request)
            var head = "Request body (\(request.bodySize) bytes"
            if case .text(_, let whole) = state, !whole { head += "; the log kept the first \(request.body?.count ?? 0)" }
            head += ", masked where it looks secret):"
            lines += "\n" + head + "\n" + body
        } else {
            lines += "\n" + bodyLine(bodyState(request), size: request.bodySize)
        }
        return lines + "\n" + responseBodyLine
    }
}

/// This run's answers about agents reading the bodies of requests sent to
/// a host (`browser_network_request`) — through `MCPApprovals`, the sheet
/// on the asking pane's window or the Inbox's card, naming its tab and
/// agent. Allowed, it holds for the host until Overterm quits; declined, it
/// refuses without asking again; on a tab pinned to production it is asked
/// every time (analysis 6.3).
@MainActor
package final class BrowserBodyGate {
    package static let shared = BrowserBodyGate()

    /// Each host's answer this run.
    package private(set) var answers: [String: Bool] = [:]
    /// How a question is asked: `MCPApprovals` (nil: declined), a test's stand-in.
    package var ask: @MainActor (WriteConfirmation) async throws -> String? = { try await MCPApprovals.shared.ask($0) }

    package init() {}

    /// Forgets this run's answers (a scenario's start, a test's).
    package func reset() { answers = [:] }

    /// A request's host as the gate keys it: name and port.
    package static func key(of url: URL) -> String {
        let host = url.host?.lowercased() ?? url.absoluteString
        return url.port.map { "\(host):\($0)" } ?? host
    }

    /// Asks before a body sent to `url`'s host is read, when it must be;
    /// throws a tool result the agent reads when the person says no (or
    /// said so earlier this run).
    package func check(_ request: BrowserNetworkLog.Request, page: String, production: Bool) async throws {
        let host = Self.key(of: request.url)
        if !production, let answer = answers[host] {
            if answer { return }
            throw BrowserMCP.ToolError.result(message: Self.declined(host))
        }
        let allowed = try await ask(Self.question(request, host: host, page: page, production: production)) != nil
        if !production { answers[host] = allowed }
        if !allowed { throw BrowserMCP.ToolError.result(message: Self.declined(host)) }
    }

    package static func question(_ request: BrowserNetworkLog.Request, host: String, page: String, production: Bool) -> WriteConfirmation {
        WriteConfirmation(
            title: "Let the agent read request bodies sent to \(host)?", scope: host, production: production,
            detail:
                "It wants the body of \(request.method) \(BrowserNetworkText.maskedURL(request.url.path)) (\(request.bodySize) bytes), sent by \(page). Bodies often hold passwords and tokens; values whose name looks secret, and token-shaped text, are masked."
                + (production
                    ? " This tab is pinned to production: asked every time."
                    : " Allowed, it isn't asked again for \(host) until Overterm quits."),
            button: "Allow Reading", cancel: "Don't Allow")
    }

    package static func declined(_ host: String) -> String {
        "The person didn't allow reading the bodies of requests sent to \(host) this session: nothing was read. Its headers stay readable with browser_network_request and body: false."
    }
}

extension BrowserMCP {
    /// `browser_network_request`: one request of its own tab's page, on a
    /// host the agent may read; its body only once `BrowserBodyGate` says
    /// so — and, sent to a host the agent may not use, once that host is
    /// allowed too (P11).
    static func networkRequest(_ arguments: [String: Any], _ call: AgentCall) async throws -> String {
        let browser = call.browser
        guard let id = arguments["id"] as? Int else { throw ToolError(message: "browser_network_request needs “id”: a request's #id from browser_network.") }
        let index = arguments["tab"] as? Int
        if let index, browser.url(ofTab: index) == nil, browser.networkLog(ofTab: index) == nil { throw BrowserError.noTab(index) }
        guard let reading = browser.networkLog(ofTab: index) else { return "No page open: nothing has been requested." }
        if let url = reading.url { try await call.gate.check(url, list: call.hosts, doing: "read the page's network log") }
        guard reading.available else { return BrowserNetworkRecorder.unavailableText }
        func shown(_ url: URL) -> String { call.gate.allows(url, list: call.hosts) ? url.absoluteString : AgentHosts.shown(url) }
        let page = reading.url.map { BrowserNetworkText.maskedURL(shown($0)) } ?? "about:blank"
        guard let request = reading.log.requests.first(where: { $0.id == id }) else {
            throw ToolError.result(message: "No request #\(id) in the log of \(page) — browser_network lists them.")
        }
        let wantsBody = arguments["body"] as? Bool ?? true
        guard wantsBody, case .text(let text, _) = BrowserNetworkText.bodyState(request) else {
            return BrowserNetworkText.agentRequest(request, shown: shown, body: nil)
        }
        try await call.gate.check(request.url, list: call.hosts, doing: "read the body of a request the page sent there")
        try await BrowserBodyGate.shared.check(request, page: page, production: browser.isProductionPinned)
        let body = BrowserNetworkText.agentBody(text, contentType: request.requestHeader("Content-Type"))
        return BrowserNetworkText.agentRequest(request, shown: shown, body: body)
    }
}
