#if E2E
import AppKit

/// MCP-N10, run inside the `browser` scenario: the app's own bridge, over
/// real HTTP as an agent in the pane reaches it — `initialize` says the
/// list changes and begins a session, the GET stream opens only with the
/// pane's token on its path, a setting that doesn't touch the pane's tools
/// says nothing, one that does sends `notifications/tools/list_changed`,
/// and closing the stream leaves none open.
extension E2ERunner {
    private final class ListChangedStream: @unchecked Sendable {
        private let lock = NSLock()
        private var lines: [String] = []
        var task: Task<Void, Never>?
        var received: [String] { lock.withLock { lines } }
        func add(_ line: String) { lock.withLock { lines.append(line) } }
    }

    func mcpListChangedChecks(tab: Tab, port: UInt16) async {
        let tag = tab.terminal.processTag
        let endpoint = URL(string: "http://127.0.0.1:\(port)/mcp/\(tag)")!
        func request(_ method: String, token: String = BrowserBridge.shared.token(forPane: tag), session: String?) -> URLRequest {
            var request = URLRequest(url: endpoint, timeoutInterval: 30)
            request.httpMethod = method
            request.setValue(method == "GET" ? "text/event-stream" : "application/json, text/event-stream", forHTTPHeaderField: "Accept")
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
            if let session { request.setValue(session, forHTTPHeaderField: "Mcp-Session-Id") }
            return request
        }
        func post(_ body: [String: Any], session: String?) async -> (HTTPURLResponse?, [String: Any]?) {
            var request = request("POST", session: session)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try? JSONSerialization.data(withJSONObject: body)
            guard let (data, response) = try? await URLSession.shared.data(for: request) else { return (nil, nil) }
            return (response as? HTTPURLResponse, try? JSONSerialization.jsonObject(with: data) as? [String: Any])
        }
        let (initialized, answer) = await post(["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": "2025-06-18"]], session: nil)
        let session = initialized?.value(forHTTPHeaderField: "Mcp-Session-Id")
        let capabilities = (answer?["result"] as? [String: Any])?["capabilities"] as? [String: Any]
        check(
            "initialize begins a session and says the tool list changes",
            session != nil && (capabilities?["tools"] as? [String: Any])?["listChanged"] as? Bool == true, "\(capabilities ?? [:])")
        guard let session else { return }
        let (listed, _) = await post(["jsonrpc": "2.0", "id": 2, "method": "tools/list"], session: session)
        check("its tools/list answers", listed?.statusCode == 200)

        func status(_ request: URLRequest) async -> Int {
            guard let (bytes, response) = try? await URLSession.shared.bytes(for: request) else { return 0 }
            bytes.task.cancel()
            return (response as? HTTPURLResponse)?.statusCode ?? 0
        }
        let other = app.store.tabs.first { $0 !== tab }?.terminal.processTag
        let crossed = await status(request("GET", token: other.map { BrowserBridge.shared.token(forPane: $0) } ?? "wrong", session: session))
        check("another pane's token opens no stream on this path", crossed == 401, "\(crossed)")
        let bare = await status(request("GET", session: nil))
        check("a GET naming no session is offered none", bare == 405, "\(bare)")

        guard let (bytes, response) = try? await URLSession.shared.bytes(for: request("GET", session: session)) else { return check("the stream opens", false) }
        let http = response as? HTTPURLResponse
        check(
            "the pane's own token, in its session, opens the stream",
            http?.statusCode == 200 && http?.value(forHTTPHeaderField: "Content-Type") == "text/event-stream", "\(http?.statusCode ?? 0)")
        let stream = ListChangedStream()
        stream.task = Task {
            do { for try await line in bytes.lines where line.hasPrefix("data:") { stream.add(String(line.dropFirst(5))) } } catch {}
        }
        // A setting that gives this pane nothing new: nothing said.
        let quiet = "notifications.dockBadge"
        let quietWasSet = Settings.shared.isSet(quiet)
        let quietWas = Settings.shared.value(quiet)
        Settings.shared.set(quiet, .bool(!Settings.shared.bool(quiet)))
        await pause(1)
        check("a setting that leaves the pane's tools alone says nothing", stream.received.isEmpty, "\(stream.received)")
        Settings.shared.set(quiet, quietWasSet ? quietWas : nil)
        // The API client's switch: the pane's list changes, and its agent is told.
        let apiKey = "api.agentControl"
        let apiWasSet = Settings.shared.isSet(apiKey)
        let apiWas = Settings.shared.value(apiKey)
        Settings.shared.set(apiKey, .bool(!Settings.shared.bool(apiKey)))
        let told = await eventually(5) { stream.received.contains { $0.contains("notifications/tools/list_changed") } }
        check("a setting that changes the pane's tools sends tools/list_changed", told && stream.received.count == 1, "\(stream.received)")
        stream.task?.cancel()
        Settings.shared.set(apiKey, apiWasSet ? apiWas : nil)
        let (deleted, _) = await post(["jsonrpc": "2.0", "id": 3, "method": "ping"], session: nil)
        check("a request naming no session is still served", deleted?.statusCode == 200)
        _ = try? await URLSession.shared.data(for: request("DELETE", session: session))
        let (ended, _) = await post(["jsonrpc": "2.0", "id": 4, "method": "ping"], session: session)
        check("a session ended by DELETE is a 404", ended?.statusCode == 404, "\(ended?.statusCode ?? 0)")
    }
}
#endif
