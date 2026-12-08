import Foundation

/// The pane's own door to Overterm's MCP bridge: its address
/// (`OVERTERM_MCP_URL`) and its token (`OVERTERM_MCP_TOKEN`), from the
/// environment Overterm gave the pane — nothing else is read, nothing is
/// written. The token goes only into the request's Authorization header,
/// only to this Mac's loopback; it is never printed, never in argv.
package struct CLIBridge: Sendable {
    package static let urlVariable = "OVERTERM_MCP_URL"
    package static let tokenVariable = "OVERTERM_MCP_TOKEN"
    /// What a call says of itself in `params._meta`: the bridge reads it
    /// to name the caller "the overterm command" in its asks and its log.
    package static let callerKey = "overterm/caller"
    package static let callerValue = "cli"

    package let url: URL
    package let token: String

    package init(url: URL, token: String) {
        self.url = url
        self.token = token
    }

    /// The pane's bridge, or why there is none (exit 2).
    package static func from(environment: [String: String]) -> Result<CLIBridge, CLIFailure> {
        let token = environment[tokenVariable] ?? ""
        let address = environment[urlVariable] ?? ""
        if token.isEmpty && address.isEmpty {
            return .failure(
                CLIFailure(
                    "overterm: run this inside an Overterm pane — it reaches that pane's tools through OVERTERM_MCP_URL and OVERTERM_MCP_TOKEN, which only Overterm's panes have.",
                    code: 2))
        }
        if address.isEmpty || token.isEmpty {
            return .failure(
                CLIFailure(
                    "overterm: this pane has no Overterm tools now. Agents get them while one of Settings' agent tools is on (Browser, Notes, Docker…); open a new tab after turning one on.",
                    code: 2))
        }
        guard let url = URL(string: address), isLoopback(url) else {
            return .failure(CLIFailure("overterm: \(urlVariable) is not this Mac's Overterm; the pane's token is sent only to 127.0.0.1.", code: 2))
        }
        return .success(CLIBridge(url: url, token: token))
    }

    /// http to this Mac alone, at a pane's path (`/mcp/<tag>`).
    package static func isLoopback(_ url: URL) -> Bool {
        guard url.scheme == "http", let host = url.host, ["127.0.0.1", "localhost", "::1"].contains(host) else { return false }
        return url.path.hasPrefix("/mcp/")
    }
}

/// What ends a run early: its sentence and exit code.
package struct CLIFailure: Error, Equatable, Sendable {
    package let message: String
    package let code: Int32
    package init(_ message: String, code: Int32) {
        self.message = message
        self.code = code
    }
}

/// One POST to the bridge: the body, its status and its answer's bytes.
package protocol CLITransport: Sendable {
    func post(_ body: Data, to bridge: CLIBridge) async throws -> (status: Int, body: Data)
}

/// URLSession, ephemeral (nothing kept on disk), no proxy: the bridge is
/// on this Mac. Long enough for a call the person is asked about
/// (`MCPApprovals.timeout`, ten minutes).
package struct URLSessionTransport: CLITransport {
    package static let timeout: TimeInterval = 15 * 60

    package init() {}

    package func post(_ body: Data, to bridge: CLIBridge) async throws -> (status: Int, body: Data) {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.connectionProxyDictionary = [:]
        configuration.timeoutIntervalForRequest = Self.timeout
        configuration.timeoutIntervalForResource = Self.timeout
        configuration.urlCache = nil
        let session = URLSession(configuration: configuration)
        defer { session.finishTasksAndInvalidate() }
        var request = URLRequest(url: bridge.url, timeoutInterval: Self.timeout)
        request.httpMethod = "POST"
        request.httpBody = body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json, text/event-stream", forHTTPHeaderField: "Accept")
        request.setValue("overterm-cli", forHTTPHeaderField: "User-Agent")
        request.setValue("Bearer \(bridge.token)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: request)
        return ((response as? HTTPURLResponse)?.statusCode ?? 0, data)
    }
}

/// JSON-RPC to the bridge, a message at a time — no session: the bridge
/// serves a request naming none as it always has.
package struct CLIClient: Sendable {
    package let bridge: CLIBridge
    package let transport: CLITransport

    package init(bridge: CLIBridge, transport: CLITransport) {
        self.bridge = bridge
        self.transport = transport
    }

    /// `method`'s result, the call tagged as the CLI's.
    package func send(_ method: String, _ params: [String: Any] = [:]) async throws(CLIFailure) -> [String: Any] {
        var params = params
        params["_meta"] = [CLIBridge.callerKey: CLIBridge.callerValue]
        let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": method, "params": params]
        guard let body = try? JSONSerialization.data(withJSONObject: message) else {
            throw CLIFailure("overterm: the arguments aren't JSON.", code: 2)
        }
        let status: Int
        let data: Data
        do {
            (status, data) = try await transport.post(body, to: bridge)
        } catch {
            throw CLIFailure("overterm: Overterm isn't answering at \(Self.shown(bridge.url)) — it quit, or Settings turned the agents' tools off since this pane opened.", code: 3)
        }
        switch status {
        case 200: break
        case 401, 404:
            throw CLIFailure("overterm: Overterm refused this pane's token — the pane outlived the Overterm that opened it. Run it in a new tab.", code: 3)
        default:
            throw CLIFailure("overterm: the bridge answered HTTP \(status).", code: 3)
        }
        guard let answer = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
            throw CLIFailure("overterm: the bridge's answer isn't JSON-RPC.", code: 3)
        }
        if let error = answer["error"] as? [String: Any] {
            let text = error["message"] as? String ?? "The call failed."
            // -32602: the call was wrong (an argument, the tool's name).
            throw CLIFailure(text, code: (error["code"] as? Int) == -32602 ? 2 : 3)
        }
        return answer["result"] as? [String: Any] ?? [:]
    }

    /// An address said without its path's pane tag: where, not whose.
    static func shown(_ url: URL) -> String { "\(url.host ?? "?"):\(url.port.map(String.init) ?? "?")" }
}
