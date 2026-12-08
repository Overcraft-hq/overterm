import XCTest

@testable import Overterm
@testable import OvertermCore

/// MCP-N10: the bridge's GET stream, over its real HTTP on loopback — a
/// session begun by `initialize`, the stream opened only with the pane's
/// own token on its own path, `notifications/tools/list_changed` sent when
/// a setting changes the pane's list and not when it doesn't, the stream
/// closed with its pane and with the server.
@MainActor
final class MCPListChangedTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-list-changed-\(UUID().uuidString)")
    private var settings: Settings!
    private var tokens: PaneTokens!
    private var server: BridgeServer!
    private var notifier: MCPListChanged!
    private var port: UInt16 = 0

    override func setUp() async throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        settings.set("browser.agentControl", .bool(true))
        settings.set("activity.agentAccess", .bool(false))
        self.settings = settings
        tokens = PaneTokens()
        _ = tokens.token(for: "pane-a")
        _ = tokens.token(for: "pane-b")
        server = BridgeServer(tokens: tokens) { tag, message in
            await BrowserMCP.handle(message, browser: { nil }, pane: tag, settings: settings)
        }
        let notifier = MCPListChanged(server: server, settings: settings) { pane in await BrowserMCP.listedTools(pane: pane, settings: settings) }
        server.streamOpened = { [weak notifier] _ in notifier?.recheck() }
        self.notifier = notifier
        let ready = expectation(description: "listening")
        nonisolated(unsafe) var found: UInt16 = 0
        server.start { listening in
            found = listening
            ready.fulfill()
        }
        await fulfillment(of: [ready], timeout: 5)
        port = found
    }

    override func tearDown() async throws {
        notifier?.stop()
        server?.stop()
        try? FileManager.default.removeItem(at: dir)
    }

    private func url(_ tag: String) -> URL { URL(string: "http://127.0.0.1:\(port)/mcp/\(tag)")! }

    private func request(_ method: String, _ tag: String, token: String?, session: String? = nil) -> URLRequest {
        var request = URLRequest(url: url(tag), timeoutInterval: 30)
        request.httpMethod = method
        request.setValue(method == "GET" ? "text/event-stream" : "application/json, text/event-stream", forHTTPHeaderField: "Accept")
        if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let session { request.setValue(session, forHTTPHeaderField: "Mcp-Session-Id") }
        return request
    }

    private func post(_ tag: String, _ body: [String: Any], session: String? = nil) async throws -> HTTPURLResponse {
        var request = request("POST", tag, token: tokens.token(for: tag), session: session)
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (_, response) = try await URLSession.shared.data(for: request)
        return try XCTUnwrap(response as? HTTPURLResponse)
    }

    /// A GET's status, the stream left closed.
    private func status(_ request: URLRequest) async throws -> Int {
        let (bytes, response) = try await URLSession.shared.bytes(for: request)
        bytes.task.cancel()
        return (response as? HTTPURLResponse)?.statusCode ?? 0
    }

    /// The `data:` lines a stream delivers, as they come, and whether it ended.
    private final class Stream: @unchecked Sendable {
        private let lock = NSLock()
        private var lines: [String] = []
        private var ended = false
        var task: Task<Void, Never>?
        var received: [String] { lock.withLock { lines } }
        var isEnded: Bool { lock.withLock { ended } }
        func add(_ line: String) { lock.withLock { lines.append(line) } }
        func end() { lock.withLock { ended = true } }
    }

    private func open(_ tag: String, session: String) async throws -> (Int, String?, Stream) {
        let (bytes, response) = try await URLSession.shared.bytes(for: request("GET", tag, token: tokens.token(for: tag), session: session))
        let http = response as? HTTPURLResponse
        let stream = Stream()
        stream.task = Task {
            do {
                for try await line in bytes.lines where line.hasPrefix("data:") { stream.add(String(line.dropFirst(5)).trimmingCharacters(in: .whitespaces)) }
            } catch {}
            stream.end()
        }
        return (http?.statusCode ?? 0, http?.value(forHTTPHeaderField: "Content-Type"), stream)
    }

    private func eventually(_ seconds: TimeInterval, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(nanoseconds: 50_000_000)
        }
        return condition()
    }

    /// `initialize`, then `tools/list`, in a session: its id.
    private func begin(_ tag: String) async throws -> String {
        let initialized = try await post(tag, ["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": "2025-06-18"]])
        let session = try XCTUnwrap(initialized.value(forHTTPHeaderField: "Mcp-Session-Id"), "initialize begins a session")
        XCTAssertTrue(session.unicodeScalars.allSatisfy { (0x21...0x7E).contains($0.value) }, "visible ASCII only")
        let listed = try await post(tag, ["jsonrpc": "2.0", "id": 2, "method": "tools/list"], session: session)
        XCTAssertEqual(listed.statusCode, 200)
        return session
    }

    func testInitializeSaysTheListChanges() async {
        let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "initialize"], browser: { nil }, settings: settings)
        let capabilities = (answer?["result"] as? [String: Any])?["capabilities"] as? [String: Any]
        XCTAssertEqual((capabilities?["tools"] as? [String: Any])?["listChanged"] as? Bool, true)
    }

    func testTheStreamOpensOnlyWithThePanesTokenOnItsPath() async throws {
        let session = try await begin("pane-a")
        let a = tokens.token(for: "pane-a")
        let b = tokens.token(for: "pane-b")
        var noToken = try await status(request("GET", "pane-a", token: nil, session: session))
        XCTAssertEqual(noToken, 401, "no token")
        noToken = try await status(request("GET", "pane-a", token: "wrong", session: session))
        XCTAssertEqual(noToken, 401, "a wrong token")
        let crossed = try await status(request("GET", "pane-a", token: b, session: session))
        XCTAssertEqual(crossed, 401, "pane B's token on A's path")
        let elsewhere = try await status(request("GET", "pane-b", token: b, session: session))
        XCTAssertEqual(elsewhere, 404, "A's session on B's path, B's token: not B's session")
        let none = try await status(request("GET", "pane-a", token: a, session: nil))
        XCTAssertEqual(none, 405, "no session: no stream offered")
        let unknown = try await status(request("GET", "pane-a", token: a, session: "not-a-session"))
        XCTAssertEqual(unknown, 404, "a session this server doesn't hold")
        XCTAssertEqual(server.openStreams(), 0, "none of those opened a stream")
        let (code, type, stream) = try await open("pane-a", session: session)
        defer { stream.task?.cancel() }
        XCTAssertEqual(code, 200)
        XCTAssertEqual(type, "text/event-stream")
        let opened = await eventually(5) { self.server.openStreams(pane: "pane-a") == 1 }
        XCTAssertTrue(opened)
        // A POST naming a session that isn't the pane's is a 404 too (MCP: start again).
        let stale = try await post("pane-a", ["jsonrpc": "2.0", "id": 3, "method": "ping"], session: "not-a-session")
        XCTAssertEqual(stale.statusCode, 404)
        let plain = try await post("pane-a", ["jsonrpc": "2.0", "id": 4, "method": "ping"])
        XCTAssertEqual(plain.statusCode, 200, "a request naming no session is served as before")
    }

    func testAGatingSettingSendsListChangedAndAnotherDoesnt() async throws {
        let session = try await begin("pane-a")
        let (_, _, stream) = try await open("pane-a", session: session)
        defer { stream.task?.cancel() }
        let opened = await eventually(5) { self.server.openStreams(pane: "pane-a") == 1 }
        XCTAssertTrue(opened)
        // A setting that doesn't touch the pane's tools: nothing said.
        settings.set("notifications.dockBadge", .bool(!settings.bool("notifications.dockBadge")))
        try await Task.sleep(nanoseconds: 800_000_000)
        XCTAssertEqual(stream.received, [], "the list didn't change")
        // Activity's tools come: told, once.
        settings.set("activity.agentAccess", .bool(true))
        let told = await eventually(5) { !stream.received.isEmpty }
        XCTAssertTrue(told, "list_changed sent")
        let message = try XCTUnwrap(stream.received.first.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] })
        XCTAssertEqual(message["method"] as? String, "notifications/tools/list_changed")
        XCTAssertEqual(message["jsonrpc"] as? String, "2.0")
        XCTAssertNil(message["id"], "a notification, not a request or a response")
        settings.set("notifications.dockBadge", .bool(!settings.bool("notifications.dockBadge")))
        try await Task.sleep(nanoseconds: 800_000_000)
        XCTAssertEqual(stream.received.count, 1, "the same new list isn't announced twice")
        // The agent reads the list again; then turned off, told again.
        _ = try await post("pane-a", ["jsonrpc": "2.0", "id": 5, "method": "tools/list"], session: session)
        settings.set("activity.agentAccess", .bool(false))
        let again = await eventually(5) { stream.received.count == 2 }
        XCTAssertTrue(again, "\(stream.received)")
    }

    func testAChangeBackBeforeTheAgentReadsSaysNothingMore() async throws {
        let session = try await begin("pane-a")
        let (_, _, stream) = try await open("pane-a", session: session)
        defer { stream.task?.cancel() }
        _ = await eventually(5) { self.server.openStreams(pane: "pane-a") == 1 }
        settings.set("activity.agentAccess", .bool(true))
        _ = await eventually(5) { stream.received.count == 1 }
        settings.set("activity.agentAccess", .bool(false))
        try await Task.sleep(nanoseconds: 800_000_000)
        XCTAssertEqual(stream.received.count, 1, "back to the list the agent has: nothing to tell")
    }

    func testAChangeWhileNoStreamWasOpenIsToldWhenOneOpens() async throws {
        let session = try await begin("pane-a")
        settings.set("activity.agentAccess", .bool(true))
        try await Task.sleep(nanoseconds: 300_000_000)
        let (_, _, stream) = try await open("pane-a", session: session)
        defer { stream.task?.cancel() }
        let told = await eventually(5) { stream.received.count == 1 }
        XCTAssertTrue(told)
    }

    func testOnlyThePaneWhoseListChangedIsTold() async throws {
        let a = try await begin("pane-a")
        let b = try await begin("pane-b")
        let (_, _, streamA) = try await open("pane-a", session: a)
        let (_, _, streamB) = try await open("pane-b", session: b)
        defer {
            streamA.task?.cancel()
            streamB.task?.cancel()
        }
        _ = await eventually(5) { self.server.openStreams() == 2 }
        // B's list read again under a list A doesn't have: only A is behind.
        settings.set("activity.agentAccess", .bool(true))
        _ = try await post("pane-b", ["jsonrpc": "2.0", "id": 6, "method": "tools/list"], session: b)
        let told = await eventually(5) { streamA.received.count == 1 }
        XCTAssertTrue(told)
        try await Task.sleep(nanoseconds: 500_000_000)
        // B may have been told before it read again; never after.
        let bCount = streamB.received.count
        settings.set("notifications.dockBadge", .bool(!settings.bool("notifications.dockBadge")))
        try await Task.sleep(nanoseconds: 800_000_000)
        XCTAssertEqual(streamB.received.count, bCount, "B has the list now")
    }

    func testStreamsCloseWithThePaneAndTheServer() async throws {
        let a = try await begin("pane-a")
        let b = try await begin("pane-b")
        let (_, _, streamA) = try await open("pane-a", session: a)
        let (_, _, streamB) = try await open("pane-b", session: b)
        defer {
            streamA.task?.cancel()
            streamB.task?.cancel()
        }
        _ = await eventually(5) { self.server.openStreams() == 2 }
        server.closePane("pane-a")
        let closed = await eventually(5) { streamA.isEnded }
        XCTAssertTrue(closed, "pane A's stream ends with it")
        XCTAssertEqual(server.openStreams(pane: "pane-a"), 0)
        XCTAssertFalse(streamB.isEnded, "B's goes on")
        let again = try await status(request("GET", "pane-a", token: tokens.token(for: "pane-a"), session: a))
        XCTAssertEqual(again, 404, "its session ended with it")
        server.stop()
        let stopped = await eventually(5) { streamB.isEnded }
        XCTAssertTrue(stopped, "every stream ends with the server")
        XCTAssertEqual(server.openStreams(), 0)
    }

    func testAClientThatGoesAwayLeavesNoStream() async throws {
        let session = try await begin("pane-a")
        let (_, _, stream) = try await open("pane-a", session: session)
        _ = await eventually(5) { self.server.openStreams(pane: "pane-a") == 1 }
        stream.task?.cancel()
        let gone = await eventually(5) { self.server.openStreams(pane: "pane-a") == 0 }
        XCTAssertTrue(gone, "the stream is dropped when its client closes it")
    }

    func testANewStreamReplacesTheSessionsOlderOne() async throws {
        let session = try await begin("pane-a")
        let (_, _, first) = try await open("pane-a", session: session)
        let (_, _, second) = try await open("pane-a", session: session)
        defer {
            first.task?.cancel()
            second.task?.cancel()
        }
        let replaced = await eventually(5) { first.isEnded }
        XCTAssertTrue(replaced, "one stream a session: no message goes out twice")
        XCTAssertEqual(server.openStreams(pane: "pane-a"), 1)
    }

    func testDeleteEndsTheSession() async throws {
        let session = try await begin("pane-a")
        let (_, _, stream) = try await open("pane-a", session: session)
        defer { stream.task?.cancel() }
        _ = await eventually(5) { self.server.openStreams(pane: "pane-a") == 1 }
        let (_, response) = try await URLSession.shared.data(for: request("DELETE", "pane-a", token: tokens.token(for: "pane-a"), session: session))
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
        let ended = await eventually(5) { stream.isEnded }
        XCTAssertTrue(ended)
        let after = try await post("pane-a", ["jsonrpc": "2.0", "id": 7, "method": "ping"], session: session)
        XCTAssertEqual(after.statusCode, 404, "an ended session is a 404")
    }

    func testAPaneKeepsABoundedNumberOfSessions() async throws {
        var ids: [String] = []
        for _ in 0..<(BridgeServer.sessionsPerPane + 2) { ids.append(try await begin("pane-a")) }
        let oldest = try await post("pane-a", ["jsonrpc": "2.0", "id": 8, "method": "ping"], session: ids[0])
        XCTAssertEqual(oldest.statusCode, 404, "the oldest dropped")
        let newest = try await post("pane-a", ["jsonrpc": "2.0", "id": 9, "method": "ping"], session: ids.last)
        XCTAssertEqual(newest.statusCode, 200)
    }

    func testTheEventIsOneServerSentMessage() throws {
        let text = String(decoding: BridgeServer.event(BridgeServer.listChanged), as: UTF8.self)
        XCTAssertTrue(text.hasPrefix("event: message\ndata: {"))
        XCTAssertTrue(text.contains("notifications/tools/list_changed"), "the method as written, slashes unescaped")
        XCTAssertTrue(text.hasSuffix("}\n\n"))
        XCTAssertEqual(text.components(separatedBy: "\n").count, 4, "one data line")
    }
}
