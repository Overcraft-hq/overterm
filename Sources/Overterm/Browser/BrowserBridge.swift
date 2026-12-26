import Foundation
import Network

/// The browser's door for agents: an MCP server on 127.0.0.1 (a random
/// port — nothing off this machine), at one path per pane,
/// `/mcp/<the pane's tag>`, so an agent reaches its own tab's tools and no
/// other's. Each pane has a token of its own (`PaneTokens`), good only at
/// its own path, and kept out of every file: the config files sit in one
/// folder any of the user's processes can list, so a token written there
/// let an agent in worktree A read B's and call B's tools — the window's
/// confirmation then naming B's checkout (analysis D-15).
///
/// A pane learns its address from `OVERTERM_MCP_CONFIG`, a Claude Code
/// MCP config file written for it, and its token from
/// `OVERTERM_MCP_TOKEN`, in that pane's environment only: the file's header
/// is `Bearer ${OVERTERM_MCP_TOKEN}`, which Claude Code expands. Overterm
/// starts `claude` with `--mcp-config "$OVERTERM_MCP_CONFIG"`, and Codex,
/// opencode and Gemini CLI with the pane's `OVERTERM_MCP_URL` and the
/// token by name, each the way it takes a server for one launch
/// (`AgentLaunch`); pi has no MCP. What is left: another of the user's processes,
/// not sandboxed, can read a process's environment (KERN_PROCARGS2) — the
/// confirmations name the asking tab and agent for that (`MCPAsker`).
@MainActor
package final class BrowserBridge {
    package static let shared = BrowserBridge()
    package nonisolated static let configVariable = "OVERTERM_MCP_CONFIG"
    /// The pane's token: in its environment, never in a file.
    package nonisolated static let tokenVariable = "OVERTERM_MCP_TOKEN"
    /// The pane's own URL: for the agents that take a server on their
    /// command line or as a substitution (Codex, opencode, Gemini CLI —
    /// `AgentLaunch`). Not a secret: the token is.
    package nonisolated static let urlVariable = "OVERTERM_MCP_URL"

    /// The browser of the tab a pane is in — the window answers.
    package var resolve: ((String) -> AgentBrowser?)?
    /// The API client of the checkout a pane's tab is in — the window answers.
    package var resolveAPI: ((String) -> AnyObject?)?

    /// Agents get the browser, the API client, the notes, the databases,
    /// Docker, Kubernetes, Terraform, Activity, git and GitHub — any of them: the server serves
    /// whenever `BrowserMCP.offered` would list a tool.
    private var wanted: Bool { Self.wanted(in: .shared) }

    /// Agents' hooks are taken (ERA-G2, `agents.hooks`): the server
    /// listens for them even when no tool is offered.
    private var hooksWanted: Bool { Settings.shared.agentHooks }

    /// The server listens: for tools, for hooks, or both.
    private var listens: Bool { wanted || hooksWanted }

    /// A pane made now reports its agent's hooks (`AgentHooks`).
    package var takesHooks: Bool { port != nil && hooksWanted }

    /// Where each window hears a pane's hook: the first that holds the
    /// pane answers true (`TerminalWindowController+AgentHooks`).
    package var hookReceivers: [ObjectIdentifier: (String, AgentHooks.Event) -> Bool] = [:]

    package static func wanted(in settings: Settings) -> Bool {
        settings.browserAgentControl || settings.simulatorAgentAccess || settings.apiAgentControl || settings.notesAgentAccess || settings.databaseAgentAccess
            || settings.dockerAgentAccess || settings.kubernetesAgentAccess || settings.terraformAgentAccess || settings.activityAgentAccess
            || settings.diskAgentAccess || settings.gitAgentAccess || settings.agentCoordination || settings.agentOpensInFront
            || settings.agentStartsTasks
    }

    private var server: BridgeServer?
    private var listChanged: MCPListChanged?
    package private(set) var port: UInt16?
    /// Every pane's token, read by the server on its own queue.
    package let tokens = PaneTokens()

    /// The token that opens `tag`'s tools, and only them.
    package func token(forPane tag: String) -> String { tokens.token(for: tag) }

    private var configDirectory: URL { AppEnvironment.supportDirectory.appendingPathComponent("mcp", isDirectory: true) }

    /// Serving, as Settings ▸ Browser asks.
    package var isServing: Bool { port != nil && wanted }

    /// Starts listening (once); the config files of an earlier run go.
    package func start() {
        guard server == nil, listens else { return }
        try? FileManager.default.removeItem(at: configDirectory)
        let server = BridgeServer(tokens: tokens) { [weak self] tag, message in
            await self?.handle(tag: tag, message: message)
        }
        server.hook = { [weak self] tag, event in self?.receiveHook(tag: tag, event: event) }
        // A setting that changes a pane's tools reaches its running agent (MCP-N10).
        let listChanged = MCPListChanged(server: server, settings: .shared) { pane in await BrowserMCP.listedTools(pane: pane) }
        server.streamOpened = { [weak listChanged] _ in listChanged?.recheck() }
        self.listChanged = listChanged
        self.server = server
        server.start { [weak self] port in
            MainActor.assumeIsolated { self?.port = port }
        }
    }

    /// Serving exactly while Settings gives agents something.
    package func update() {
        if listens { start() } else { stop() }
    }

    /// A pane's hook: to the window that holds the pane.
    package func receiveHook(tag: String, event: AgentHooks.Event) {
        for receiver in hookReceivers.values where receiver(tag, event) { return }
    }

    package func stop() {
        listChanged?.stop()
        listChanged = nil
        server?.stop()
        server = nil
        port = nil
    }

    private func handle(tag: String, message: [String: Any]) async -> [String: Any]? {
        await BrowserMCP.handle(message, browser: { [weak self] in self?.resolve?(tag) }, api: { [weak self] in self?.resolveAPI?(tag) }, pane: tag)
    }

    /// What a new pane's environment gets — its config file's path and its
    /// token — or nil when agents don't get the bridge.
    package func environment(forPane tag: String) -> [String: String]? {
        guard let port else { return nil }
        var environment: [String: String] = [:]
        if let path = configPath(forPane: tag) {
            environment[Self.configVariable] = path
            environment[Self.urlVariable] = Self.url(port: port, tag: tag)
        }
        if hooksWanted { environment[AgentHooks.urlVariable] = Self.hookURL(port: port, tag: tag) }
        guard !environment.isEmpty else { return nil }
        environment[Self.tokenVariable] = tokens.token(for: tag)
        return environment
    }

    /// A pane's hook address: its own path beside its MCP one.
    package nonisolated static func hookURL(port: UInt16, tag: String) -> String { "http://127.0.0.1:\(port)/hook/\(tag)" }

    /// A pane's Claude Code config: its path, and the token by name only —
    /// Claude Code expands `${OVERTERM_MCP_TOKEN}` in a header from the
    /// environment it was started in, the pane's.
    package nonisolated static func config(port: UInt16, tag: String) -> [String: Any] {
        [
            "mcpServers": [
                "overterm-browser": [
                    "type": "http",
                    "url": url(port: port, tag: tag),
                    "headers": ["Authorization": "Bearer ${\(tokenVariable)}"],
                ]
            ]
        ]
    }

    /// A pane's address: its own path.
    package nonisolated static func url(port: UInt16, tag: String) -> String { "http://127.0.0.1:\(port)/mcp/\(tag)" }

    /// The config file for a new pane — written now, while the server is
    /// up — or nil when agents don't get the browser.
    package func configPath(forPane tag: String) -> String? {
        guard isServing, let port else { return nil }
        let config = Self.config(port: port, tag: tag)
        do {
            try FileManager.default.createDirectory(at: configDirectory, withIntermediateDirectories: true)
            let file = configDirectory.appendingPathComponent("\(tag).json")
            let data = try JSONSerialization.data(withJSONObject: config, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
            try data.write(to: file, options: .atomic)
            // No secret in it, but where this pane's tools are: the user's alone.
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
            return file.path
        } catch {
            return nil
        }
    }

    /// The pane is gone: its file, and its token with it — its sessions' streams too.
    package func removeConfig(forPane tag: String) {
        tokens.revoke(tag)
        server?.closePane(tag)
        try? FileManager.default.removeItem(at: configDirectory.appendingPathComponent("\(tag).json"))
    }
}

/// A random token per pane, bound to its tag: a token opens its own pane's
/// path and no other (analysis D-15). Made when a pane's config is written
/// (or first asked for), dropped when the pane closes.
package final class PaneTokens: @unchecked Sendable {
    private let lock = NSLock()
    private var byTag: [String: String] = [:]

    /// `tag`'s token, made now if it has none.
    package func token(for tag: String) -> String {
        lock.lock()
        defer { lock.unlock() }
        if let token = byTag[tag] { return token }
        // The system's generator: arc4random, cryptographically secure.
        var random = SystemRandomNumberGenerator()
        let token = (0..<32).map { _ in UInt8.random(in: .min ... .max, using: &random) }.map { String(format: "%02x", $0) }.joined()
        byTag[tag] = token
        return token
    }

    package func revoke(_ tag: String) {
        lock.lock()
        defer { lock.unlock() }
        byTag[tag] = nil
    }

    /// Whether `header` (the request's Authorization) is `tag`'s own bearer token.
    package func authorizes(_ header: String?, tag: String) -> Bool {
        lock.lock()
        let expected = byTag[tag]
        lock.unlock()
        guard let expected, let header, header.hasPrefix("Bearer ") else { return false }
        return Self.equal(Array(header.utf8.dropFirst(7)), Array(expected.utf8))
    }

    /// Compared in time that doesn't depend on where they differ.
    private static func equal(_ a: [UInt8], _ b: [UInt8]) -> Bool {
        guard a.count == b.count else { return false }
        var difference: UInt8 = 0
        for (x, y) in zip(a, b) { difference |= x ^ y }
        return difference == 0
    }
}

/// HTTP/1.1 on a Network.framework listener, just enough for MCP's
/// streamable HTTP (2025-06-18): POST a JSON-RPC message, get JSON back
/// (202 for a notification); GET opens a server-sent stream in a session,
/// which carries only `notifications/tools/list_changed` (MCP-N10). One
/// request per connection; a stream holds its connection until either side
/// closes it.
///
/// Sessions: `initialize`'s answer carries an `Mcp-Session-Id`, the pane's
/// alone. A request naming one this server doesn't hold for that pane is a
/// 404 (the client starts again), one naming none is served as before —
/// the session only says which list an agent last read and where to tell
/// it. A GET without one is a 405: no stream to offer. A session has one
/// stream, its newest, so no message goes out twice; a pane holds at most
/// `sessionsPerPane`, the oldest dropped. Streams close with their pane
/// (`closePane`), with the server (`stop`, at quit too), and when the
/// client goes; a comment every `keepAliveInterval` keeps an idle one from
/// a client's body timeout (Node's fetch: 300 s between chunks).
package final class BridgeServer: @unchecked Sendable {
    package typealias Handler = @MainActor (String, [String: Any]) async -> [String: Any]?
    private let tokens: PaneTokens
    private let handler: Handler
    /// A pane's hook, read (`AgentHooks.parse`): set before `start`.
    package var hook: (@MainActor (String, AgentHooks.Event) -> Void)?
    /// A session's stream opened on `pane`: its list is looked at again
    /// (`MCPListChanged`). Set before `start`.
    package var streamOpened: (@MainActor (String) -> Void)?
    private let queue = DispatchQueue(label: "overterm.browser-bridge")
    private var listener: NWListener?

    package static let sessionsPerPane = 8
    package static let keepAliveInterval: TimeInterval = 30
    /// The notification a stream carries.
    package static var listChanged: [String: Any] { ["jsonrpc": "2.0", "method": "notifications/tools/list_changed"] }

    /// One MCP session: its pane, the list it last read and was last told
    /// of, its stream. Read and written on `queue` only.
    private struct Session {
        let pane: String
        let made: UInt64
        var listed: Data?
        var announced: Data?
        var stream: NWConnection?
    }
    private var sessions: [String: Session] = [:]
    private var made: UInt64 = 0
    private var keepAlive: DispatchSourceTimer?

    package init(tokens: PaneTokens, handler: @escaping Handler) {
        self.tokens = tokens
        self.handler = handler
    }

    package func start(ready: @escaping @Sendable (UInt16) -> Void) {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: .any)
        parameters.allowLocalEndpointReuse = true
        guard let listener = try? NWListener(using: parameters) else { return }
        self.listener = listener
        listener.stateUpdateHandler = { [weak listener] state in
            if case .ready = state, let port = listener?.port?.rawValue {
                DispatchQueue.main.async { ready(port) }
            }
        }
        listener.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
        listener.start(queue: queue)
    }

    package func stop() {
        listener?.cancel()
        listener = nil
        queue.sync {
            keepAlive?.cancel()
            keepAlive = nil
            for session in sessions.values { session.stream?.cancel() }
            sessions = [:]
        }
    }

    /// `pane` is gone: its sessions, and their streams.
    package func closePane(_ pane: String) {
        queue.async {
            for (id, session) in self.sessions where session.pane == pane {
                session.stream?.cancel()
                self.sessions[id] = nil
            }
        }
    }

    /// The panes with a stream open now.
    package func streamingPanes() -> Set<String> {
        queue.sync { Set(sessions.values.filter { $0.stream != nil }.map(\.pane)) }
    }

    /// How many streams are open (the tests').
    package func openStreams(pane: String? = nil) -> Int {
        queue.sync { sessions.values.filter { $0.stream != nil && (pane == nil || $0.pane == pane) }.count }
    }

    /// `pane`'s list is `tools` now (`fingerprint`): each of its sessions
    /// whose agent last read another, with a stream open, is told — once
    /// for each new list, never for one it already has.
    package func announce(pane: String, tools: Data) {
        queue.async {
            for (id, session) in self.sessions where session.pane == pane {
                guard let listed = session.listed, let stream = session.stream else { continue }
                if listed == tools {
                    // Back to what the agent has: nothing to say, and a later change is new again.
                    self.sessions[id]?.announced = nil
                    continue
                }
                guard session.announced != tools else { continue }
                self.sessions[id]?.announced = tools
                self.send(Self.event(Self.listChanged), on: stream, session: id)
            }
        }
    }

    /// A tool list as compared: its JSON, keys sorted.
    package nonisolated static func fingerprint(_ tools: Any?) -> Data? {
        guard let tools, JSONSerialization.isValidJSONObject(tools) else { return nil }
        return try? JSONSerialization.data(withJSONObject: tools, options: [.sortedKeys])
    }

    /// One server-sent event of a JSON-RPC message.
    package nonisolated static func event(_ message: [String: Any]) -> Data {
        let json = (try? JSONSerialization.data(withJSONObject: message, options: [.sortedKeys, .withoutEscapingSlashes])) ?? Data("{}".utf8)
        var data = Data("event: message\ndata: ".utf8)
        data.append(json)
        data.append(Data("\n\n".utf8))
        return data
    }

    private func accept(_ connection: NWConnection) {
        connection.start(queue: queue)
        receive(connection, buffer: Data())
    }

    /// Reads until the headers and a Content-Length body are in.
    private func receive(_ connection: NWConnection, buffer: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 20) { [weak self] data, _, complete, error in
            guard let self else { return connection.cancel() }
            var buffer = buffer
            if let data { buffer.append(data) }
            if buffer.count > 16 << 20 { return self.respond(connection, status: 413, body: nil) }
            switch HTTPRequest.parse(buffer) {
            case .incomplete:
                if complete || error != nil { return connection.cancel() }
                self.receive(connection, buffer: buffer)
            case .invalid:
                self.respond(connection, status: 400, body: nil)
            case .complete(let request):
                self.serve(request, on: connection)
            }
        }
    }

    package enum Route: Equatable {
        /// The pane whose tools the request may reach.
        case pane(String)
        /// A pane's agent's hook (`AgentHooks`), its token checked as the tools' is.
        case hook(String)
        case refused(status: Int)
    }

    /// Which pane a request is for, if its token is that pane's: any other
    /// token — another pane's included — is a 401, before anything is read.
    package static func route(_ request: HTTPRequest, tokens: PaneTokens) -> Route {
        let parts = request.path.split(separator: "?", omittingEmptySubsequences: false)[0].split(separator: "/")
        guard parts.count == 2, parts[0] == "mcp" || parts[0] == "hook" else { return .refused(status: 404) }
        let tag = String(parts[1])
        guard tokens.authorizes(request.headers["authorization"], tag: tag) else { return .refused(status: 401) }
        return parts[0] == "hook" ? .hook(tag) : .pane(tag)
    }

    private func serve(_ request: HTTPRequest, on connection: NWConnection) {
        let tag: String
        switch Self.route(request, tokens: tokens) {
        case .refused(let status): return respond(connection, status: status, body: nil)
        case .pane(let pane): tag = pane
        case .hook(let pane):
            guard request.method == "POST" else { return respond(connection, status: 405, body: nil) }
            // Read here, told on the main actor; the hook waits for nothing.
            if let event = AgentHooks.parse(request.body), let hook {
                Task { @MainActor in hook(pane, event) }
            }
            return respond(connection, status: 202, body: nil)
        }
        // The session named, if any: this pane's, or a 404 (MCP's rule for one ended).
        let named = request.headers["mcp-session-id"]
        let known = named.map { sessions[$0]?.pane == tag } ?? false
        switch request.method {
        case "POST": break
        case "GET":
            // No session, no stream to offer: 405, as before (MCP allows it).
            guard let named else { return respond(connection, status: 405, body: nil) }
            guard known else { return respond(connection, status: 404, body: nil) }
            return openStream(connection, session: named, pane: tag)
        case "DELETE":
            if let named {
                guard known else { return respond(connection, status: 404, body: nil) }
                sessions[named]?.stream?.cancel()
                sessions[named] = nil
            }
            return respond(connection, status: 200, body: nil)
        default: return respond(connection, status: 405, body: nil)
        }
        guard let parsed = try? JSONSerialization.jsonObject(with: request.body) as? [String: Any] else {
            let error: [String: Any] = ["jsonrpc": "2.0", "id": NSNull(), "error": ["code": -32700, "message": "Parse error"]]
            return respond(connection, status: 400, body: try? JSONSerialization.data(withJSONObject: error))
        }
        let method = parsed["method"] as? String
        // `initialize` begins a session; anything else naming one this pane doesn't hold is a 404.
        var session: String? = nil
        if method == "initialize" {
            session = newSession(pane: tag)
        } else if let named {
            guard known else { return respond(connection, status: 404, body: nil) }
            session = named
        }
        let handler = self.handler
        // A JSON object, read on this queue and then only on the main actor.
        nonisolated(unsafe) let message = parsed
        Task { @MainActor [weak self] in
            let answer = await handler(tag, message)
            let body = answer.flatMap { try? JSONSerialization.data(withJSONObject: $0) }
            // What this session's agent now holds, to compare a later list with.
            let listed = method == "tools/list" ? Self.fingerprint((answer?["result"] as? [String: Any])?["tools"]) : nil
            self?.queue.async {
                guard let self else { return }
                if let session, let listed, self.sessions[session] != nil {
                    self.sessions[session]?.listed = listed
                    self.sessions[session]?.announced = nil
                }
                let headers = method == "initialize" ? session.map { ["Mcp-Session-Id": $0] } ?? [:] : [:]
                self.respond(connection, status: body == nil ? 202 : 200, body: body, headers: headers)
            }
        }
    }

    /// A new session for `pane`: random, visible ASCII (MCP's rule); the
    /// pane's oldest dropped past `sessionsPerPane`.
    private func newSession(pane: String) -> String {
        let mine = sessions.filter { $0.value.pane == pane }.sorted { $0.value.made < $1.value.made }
        for (id, session) in mine.prefix(max(0, mine.count - Self.sessionsPerPane + 1)) {
            session.stream?.cancel()
            sessions[id] = nil
        }
        var random = SystemRandomNumberGenerator()
        let id = (0..<16).map { _ in String(format: "%02x", UInt8.random(in: .min ... .max, using: &random)) }.joined()
        made += 1
        sessions[id] = Session(pane: pane, made: made)
        return id
    }

    /// The session's stream: headers now, then only events — its older one closed.
    private func openStream(_ connection: NWConnection, session id: String, pane: String) {
        sessions[id]?.stream?.cancel()
        sessions[id]?.stream = connection
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nMcp-Session-Id: \(id)\r\nConnection: close\r\n\r\n"
        // A comment at once: the client hears the stream is up (a sniffing one waits for body bytes).
        send(Data((head + ": open\n\n").utf8), on: connection, session: id)
        connection.stateUpdateHandler = { [weak self, weak connection] state in
            switch state {
            case .failed, .cancelled:
                guard let self, let connection else { return }
                self.queue.async { self.dropStream(connection, session: id) }
            default: break
            }
        }
        watch(connection, session: id)
        startKeepAlive()
        if let opened = streamOpened { Task { @MainActor in opened(pane) } }
    }

    /// Reads what the client sends on a stream (nothing, by the rules) to
    /// hear it go: an end or an error drops the stream.
    private func watch(_ connection: NWConnection, session id: String) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 64 << 10) { [weak self] _, _, complete, error in
            guard let self else { return connection.cancel() }
            if complete || error != nil { return self.dropStream(connection, session: id) }
            self.watch(connection, session: id)
        }
    }

    private func send(_ data: Data, on connection: NWConnection, session id: String) {
        connection.send(
            content: data,
            completion: .contentProcessed { [weak self] error in
                guard error != nil, let self else { return }
                self.queue.async { self.dropStream(connection, session: id) }
            })
    }

    /// A stream ended: the session stays (its agent may open another).
    private func dropStream(_ connection: NWConnection, session id: String) {
        connection.cancel()
        guard sessions[id]?.stream === connection else { return }
        sessions[id]?.stream = nil
    }

    /// A comment on every open stream every `keepAliveInterval`, while any is open.
    private func startKeepAlive() {
        guard keepAlive == nil else { return }
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now() + Self.keepAliveInterval, repeating: Self.keepAliveInterval)
        timer.setEventHandler { [weak self] in
            guard let self else { return }
            let open = self.sessions.compactMap { id, session in session.stream.map { (id, $0) } }
            guard !open.isEmpty else {
                self.keepAlive?.cancel()
                self.keepAlive = nil
                return
            }
            for (id, stream) in open { self.send(Data(": keep-alive\n\n".utf8), on: stream, session: id) }
        }
        keepAlive = timer
        timer.resume()
    }

    private func respond(_ connection: NWConnection, status: Int, body: Data?, headers: [String: String] = [:]) {
        let reason = [200: "OK", 202: "Accepted", 400: "Bad Request", 401: "Unauthorized", 404: "Not Found", 405: "Method Not Allowed", 413: "Too Large"][status] ?? "Error"
        var head = "HTTP/1.1 \(status) \(reason)\r\nContent-Length: \(body?.count ?? 0)\r\nConnection: close\r\n"
        if body != nil { head += "Content-Type: application/json\r\n" }
        for (name, value) in headers.sorted(by: { $0.key < $1.key }) { head += "\(name): \(value)\r\n" }
        var data = Data((head + "\r\n").utf8)
        if let body { data.append(body) }
        connection.send(content: data, completion: .contentProcessed { _ in connection.cancel() })
    }
}

/// One HTTP request, from the bytes received so far.
package struct HTTPRequest: Equatable, Sendable {
    package let method: String
    package let path: String
    /// Lowercased names.
    package let headers: [String: String]
    package let body: Data

    package init(method: String, path: String, headers: [String: String], body: Data) {
        self.method = method
        self.path = path
        self.headers = headers
        self.body = body
    }

    package enum Parsed: Equatable {
        case incomplete, invalid
        case complete(HTTPRequest)
    }

    package static func parse(_ data: Data) -> Parsed {
        guard let end = data.range(of: Data("\r\n\r\n".utf8)) else { return data.count > 64 * 1024 ? .invalid : .incomplete }
        guard let head = String(data: data[data.startIndex..<end.lowerBound], encoding: .utf8) else { return .invalid }
        let lines = head.components(separatedBy: "\r\n")
        let start = lines[0].split(separator: " ")
        guard start.count >= 2 else { return .invalid }
        var headers: [String: String] = [:]
        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            headers[line[..<colon].lowercased()] = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
        }
        let length = Int(headers["content-length"] ?? "0") ?? -1
        guard length >= 0 else { return .invalid }
        let bodyStart = end.upperBound
        guard data.count - (bodyStart - data.startIndex) >= length else { return .incomplete }
        let body = data[bodyStart..<(bodyStart + length)]
        return .complete(HTTPRequest(method: String(start[0]), path: String(start[1]), headers: headers, body: Data(body)))
    }
}
