import Foundation

/// An MCP client, as the spec has one: JSON-RPC 2.0 over a server's
/// transport — a process's stdin and stdout, Streamable HTTP, or the 2024
/// SSE transport — `initialize` first, then what the inspector asks:
/// tools, resources, prompts, a tool called.
///
/// Every message either way is handed to `onTraffic` as it goes, and a
/// process's stderr too: the inspector's log.
package actor MCPClient {
    package struct Failure: LocalizedError, Equatable {
        package let message: String
        /// A 401's `WWW-Authenticate`, read: the server wants a sign-in.
        package var challenge: MCPAuthChallenge?
        package var errorDescription: String? { message }

        package init(message: String, challenge: MCPAuthChallenge? = nil) {
            self.message = message
            self.challenge = challenge
        }
    }

    package enum Direction: String, Sendable { case sent, received, stderr, note }

    /// The protocol version asked for; the server answers with the one it
    /// speaks (2025-06-18 servers answer with theirs, and are spoken to so).
    package static let protocolVersion = "2025-11-25"

    /// What the client answers when the server asks: only these are
    /// advertised in `initialize` (API-G14).
    package struct Answers: OptionSet, Sendable {
        package let rawValue: Int
        package init(rawValue: Int) { self.rawValue = rawValue }
        /// `roots/list`, from the list the person keeps (empty by default).
        package static let roots = Answers(rawValue: 1)
        /// `sampling/createMessage`, a reply written by hand — no model is called.
        package static let sampling = Answers(rawValue: 2)
        /// `elicitation/create`, form mode: the schema as a form.
        package static let elicitation = Answers(rawValue: 4)
    }

    /// The client capabilities `initialize` declares for `answers`: roots
    /// with `listChanged` (the list is edited while connected), sampling
    /// without tools or context, elicitation's form mode only.
    package static func capabilities(_ answers: Answers) -> JSONValue {
        var out: [String: JSONValue] = [:]
        if answers.contains(.roots) { out["roots"] = ["listChanged": true] }
        if answers.contains(.sampling) { out["sampling"] = [:] }
        if answers.contains(.elicitation) { out["elicitation"] = ["form": [:]] }
        return .object(out)
    }

    /// A folder the server may work in (`roots/list`).
    package struct Root: Equatable, Hashable, Sendable {
        package var uri: String
        package var name: String?
        package init(uri: String, name: String? = nil) {
            self.uri = uri
            self.name = name
        }
        package init(folder: URL) { self.init(uri: folder.standardizedFileURL.absoluteString, name: folder.lastPathComponent) }
        package var json: JSONValue {
            var out: [String: JSONValue] = ["uri": .string(uri)]
            if let name, !name.isEmpty { out["name"] = .string(name) }
            return .object(out)
        }
    }

    /// What the server did that isn't a reply: a request of its own, the
    /// end of one, a notification.
    package enum Event: Sendable, Equatable {
        /// A request: `answered` when the client answered it itself (ping,
        /// roots, a refusal), nil when it waits for the person.
        case request(id: JSONValue, method: String, params: JSONValue, answered: JSONValue?)
        /// A request still waiting ended: cancelled by the server, or timed out here.
        case ended(id: JSONValue, reason: String)
        case notification(method: String, params: JSONValue)
    }

    package let config: MCPServerConfig
    private let environment: [String: String]
    private let onTraffic: @Sendable (Direction, String) -> Void
    private var nextID = 1
    private var pending: [Int: CheckedContinuation<JSONValue, Error>] = [:]
    package private(set) var serverInfo: JSONValue = .null
    package private(set) var capabilities: JSONValue = .null
    package private(set) var negotiatedVersion = ""
    package private(set) var instructions: String?

    // stdio
    private var process: Process?
    private var stdin: FileHandle?
    private var buffer = Data()
    // HTTP
    private let session: URLSession
    private var sessionID: String?
    /// The 2024 transport's endpoint, from its stream's first event.
    private var endpoint: URL?
    private var stream: Task<Void, Never>?

    /// What the client answers, and so advertises.
    package let answers: Answers
    /// The folders the server is told it may work in when it asks
    /// (`roots/list`): the person's list — empty unless they add one, never
    /// the home folder by default.
    private var roots: [Root]
    /// Told a list's kind — "tools", "resources", "prompts" — when the
    /// server says it changed.
    private let onListChanged: (@Sendable (String) -> Void)?
    private let onEvent: (@Sendable (Event) -> Void)?
    /// A server's OAuth tokens, for an HTTP server that signs in.
    private let auth: MCPOAuthSession?
    /// The server's requests waiting for the person, and when each gives up.
    private var incoming: [JSONValue: (method: String, expiry: Task<Void, Never>)] = [:]
    /// How long a request of the server's waits for the person before it is
    /// answered as timed out — unless the server cancels it first
    /// (`notifications/cancelled`, the lifecycle's timeouts).
    package let incomingTimeout: TimeInterval
    /// The last progress a request of ours was told of: a request making
    /// progress, or waiting on the person, isn't timed out.
    private var lastProgress = Date.distantPast
    private var nextProgressToken = 1

    package init(
        _ config: MCPServerConfig, environment: [String: String], answers: Answers = [], roots: [Root] = [], auth: MCPOAuthSession? = nil,
        incomingTimeout: TimeInterval = 300, onTraffic: @escaping @Sendable (Direction, String) -> Void,
        onListChanged: (@Sendable (String) -> Void)? = nil, onEvent: (@Sendable (Event) -> Void)? = nil
    ) {
        self.config = config
        self.environment = environment
        self.answers = answers
        self.roots = roots
        self.auth = auth
        self.incomingTimeout = incomingTimeout
        self.onListChanged = onListChanged
        self.onEvent = onEvent
        self.onTraffic = onTraffic
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 120
        session = URLSession(configuration: configuration)
    }

    // MARK: Connecting

    package func connect() async throws {
        switch config.transport {
        case .stdio(let command, let args, let env): try start(command, args, env)
        case .sse(let url, let headers): try await openStream(url, headers)
        case .http: break
        }
        let result = try await request(
            "initialize",
            [
                "protocolVersion": .string(Self.protocolVersion), "capabilities": Self.capabilities(answers),
                "clientInfo": ["name": "Overterm", "version": .string(Self.appVersion)],
            ])
        serverInfo = result["serverInfo"]
        capabilities = result["capabilities"]
        negotiatedVersion = result["protocolVersion"].string ?? ""
        instructions = result["instructions"].string
        try await notify("notifications/initialized")
    }

    package nonisolated static var appVersion: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev" }

    package func close() {
        for (_, waiting) in incoming { waiting.expiry.cancel() }
        incoming = [:]
        stream?.cancel()
        stream = nil
        if let process, process.isRunning { process.terminate() }
        process = nil
        try? stdin?.close()
        stdin = nil
        fail(Failure(message: "Disconnected."))
        if case .http(let url, let headers) = config.transport, let sessionID, let target = URL(string: url) {
            // The spec's way to end a session: DELETE with its id.
            var request = URLRequest(url: target)
            request.httpMethod = "DELETE"
            for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
            request.setValue(sessionID, forHTTPHeaderField: "Mcp-Session-Id")
            let session = session
            let auth = auth
            Task {
                if let header = await auth?.authorization(), request.value(forHTTPHeaderField: "Authorization") == nil {
                    request.setValue(header, forHTTPHeaderField: "Authorization")
                }
                _ = try? await session.data(for: request)
            }
        }
        sessionID = nil
    }

    /// How long a request waits for its reply.
    package static let timeout: TimeInterval = 60

    /// The longest a request of ours waits, however long the server is
    /// busy asking the person or saying it progresses.
    package static let longestWait: TimeInterval = 30 * 60

    private func expire(_ id: Int, _ method: String, started: Date) {
        guard pending[id] != nil else { return }
        // Waiting on the person (the server asked something), or told of
        // progress lately: the timer starts again.
        let busy = !incoming.isEmpty || Date().timeIntervalSince(lastProgress) < Self.timeout
        if busy, Date().timeIntervalSince(started) < Self.longestWait {
            Task {
                try? await Task.sleep(for: .seconds(Self.timeout))
                self.expire(id, method, started: started)
            }
            return
        }
        pending.removeValue(forKey: id)?.resume(throwing: Failure(message: "No answer to \(method) in \(Int(Date().timeIntervalSince(started))) s."))
        // The spec's way to stop waiting: tell the server.
        Task { try? await self.notify("notifications/cancelled", ["requestId": .int(id), "reason": "Timed out in the inspector."]) }
    }

    private func fail(_ error: Error) {
        let waiting = pending
        pending = [:]
        for (_, continuation) in waiting { continuation.resume(throwing: error) }
    }

    // MARK: Messages

    /// A request, and its result — or the server's error.
    package func request(_ method: String, _ params: JSONValue? = nil) async throws -> JSONValue {
        let id = nextID
        nextID += 1
        var message: [String: JSONValue] = ["jsonrpc": "2.0", "id": .int(id), "method": .string(method)]
        if let params { message["params"] = params }
        let data = try JSONValue.object(message).encoded()
        onTraffic(.sent, String(decoding: data, as: UTF8.self))
        let started = Date()
        let reply: JSONValue = try await withCheckedThrowingContinuation { continuation in
            pending[id] = continuation
            Task { await self.deliver(data, id: id) }
            // A server that never answers ends the wait, not the inspector.
            Task {
                try? await Task.sleep(for: .seconds(Self.timeout))
                await self.expire(id, method, started: started)
            }
        }
        if let error = reply["error"].object {
            let code = error["code"]?.int.map { " (\($0))" } ?? ""
            throw Failure(message: (error["message"]?.string ?? "The server refused it.") + code)
        }
        return reply["result"]
    }

    package func notify(_ method: String, _ params: JSONValue? = nil) async throws {
        var message: [String: JSONValue] = ["jsonrpc": "2.0", "method": .string(method)]
        if let params { message["params"] = params }
        let data = try JSONValue.object(message).encoded()
        onTraffic(.sent, String(decoding: data, as: UTF8.self))
        try await send(data, id: nil)
    }

    private func deliver(_ data: Data, id: Int) async {
        do {
            try await send(data, id: id)
        } catch {
            pending.removeValue(forKey: id)?.resume(throwing: error)
        }
    }

    /// Writes a message; its reply comes through `received`.
    private func send(_ data: Data, id: Int?) async throws {
        switch config.transport {
        case .stdio:
            guard let stdin else { throw Failure(message: "The server isn't running.") }
            try stdin.write(contentsOf: data + Data("\n".utf8))
        case .http(let url, let headers):
            try await post(data, to: URL(string: url), headers: headers, id: id)
        case .sse(_, let headers):
            guard let endpoint else { throw Failure(message: "The server's stream named no endpoint.") }
            var request = URLRequest(url: endpoint)
            request.httpMethod = "POST"
            request.httpBody = data
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
            await authorize(&request, headers: headers)
            let (_, response) = try await session.data(for: request)
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            if status == 401 { throw Self.refused(response) }
            if status >= 400 { throw Failure(message: "The server answered \(status).") }
        }
    }

    /// One message from the server: a reply to a request of ours, else a
    /// notification or a request of its own (logged; pings answered).
    private func received(_ data: Data) {
        onTraffic(.received, String(decoding: data, as: UTF8.self))
        guard let message = try? JSONDecoder().decode(JSONValue.self, from: data) else { return }
        if case .array(let batch) = message {
            for item in batch { if let encoded = try? item.encoded() { received(encoded) } }
            return
        }
        if let id = message["id"].int, message["method"] == .null {
            pending.removeValue(forKey: id)?.resume(returning: message)
            return
        }
        if let method = message["method"].string, message["id"] == .null {
            notified(method, message["params"])
            return
        }
        if let method = message["method"].string, message["id"] != .null {
            asked(method, id: message["id"], params: message["params"])
        }
    }

    /// A notification: a list it says changed is read again; a request of
    /// its own it cancelled stops waiting; the rest — log messages,
    /// progress — told to the inspector.
    private func notified(_ method: String, _ params: JSONValue) {
        let prefix = "notifications/"
        let suffix = "/list_changed"
        if method.hasPrefix(prefix), method.hasSuffix(suffix), method.count > prefix.count + suffix.count {
            onListChanged?(String(method.dropFirst(prefix.count).dropLast(suffix.count)))
        }
        if method == "notifications/progress" { lastProgress = Date() }
        if method == "notifications/cancelled", case let id = params["requestId"], id != .null, let waiting = incoming.removeValue(forKey: id) {
            waiting.expiry.cancel()
            let reason = params["reason"].string.map { "Cancelled by the server: \($0)" } ?? "Cancelled by the server."
            onEvent?(.ended(id: id, reason: reason))
        }
        onEvent?(.notification(method: method, params: params))
    }

    /// The server asks something of us: a ping and the roots are answered
    /// here; sampling and elicitation wait for the person — until they
    /// answer, the server cancels, or `incomingTimeout` passes; the rest
    /// refused.
    private func asked(_ method: String, id: JSONValue, params: JSONValue) {
        var answered: JSONValue?
        var refusal: (code: Int, message: String)?
        switch method {
        case "ping":
            answered = [:]
        case "roots/list" where answers.contains(.roots):
            answered = ["roots": .array(roots.map(\.json))]
        case "sampling/createMessage" where answers.contains(.sampling):
            if params["tools"] != .null {
                // Tools in sampling are a capability of their own, not offered.
                refusal = (-32602, "Overterm's inspector doesn't take tools in sampling (sampling.tools isn't offered).")
            }
        case "elicitation/create" where answers.contains(.elicitation):
            if let mode = params["mode"].string, mode != "form" {
                refusal = (-32602, "Overterm's inspector answers form elicitation only; “\(mode)” isn't offered.")
            }
        default:
            refusal = (-32601, "Overterm's inspector doesn't answer \(method).")
        }
        if let refusal {
            reply(id, error: refusal.code, message: refusal.message)
            onEvent?(.request(id: id, method: method, params: params, answered: ["error": ["code": .int(refusal.code), "message": .string(refusal.message)]]))
            return
        }
        if let answered {
            reply(id, result: answered)
            onEvent?(.request(id: id, method: method, params: params, answered: answered))
            return
        }
        // Waits for the person.
        let timeout = incomingTimeout
        let expiry = Task {
            try? await Task.sleep(for: .seconds(timeout))
            guard !Task.isCancelled else { return }
            self.timedOut(id)
        }
        incoming[id]?.expiry.cancel()
        incoming[id] = (method, expiry)
        onEvent?(.request(id: id, method: method, params: params, answered: nil))
    }

    private func timedOut(_ id: JSONValue) {
        guard let waiting = incoming.removeValue(forKey: id) else { return }
        // Elicitation's "dismissed without a choice"; anything else an error.
        if waiting.method == "elicitation/create" {
            reply(id, result: ["action": "cancel"])
        } else {
            reply(id, error: -32001, message: "Nobody answered in \(Int(incomingTimeout)) s.")
        }
        onEvent?(.ended(id: id, reason: "Timed out: nobody answered in \(Int(incomingTimeout)) s."))
    }

    /// The person's answer to a request of the server's. False when it no
    /// longer waits (answered, cancelled, timed out).
    @discardableResult
    package func answer(_ id: JSONValue, result: JSONValue) -> Bool {
        guard let waiting = incoming.removeValue(forKey: id) else { return false }
        waiting.expiry.cancel()
        reply(id, result: result)
        return true
    }

    /// …or their refusal: sampling's "user rejected" is -1.
    @discardableResult
    package func refuse(_ id: JSONValue, code: Int, message: String) -> Bool {
        guard let waiting = incoming.removeValue(forKey: id) else { return false }
        waiting.expiry.cancel()
        reply(id, error: code, message: message)
        return true
    }

    /// The server's requests still waiting for the person.
    package var waiting: [JSONValue] { Array(incoming.keys) }

    private func reply(_ id: JSONValue, result: JSONValue) {
        write(["jsonrpc": "2.0", "id": id, "result": result])
    }

    private func reply(_ id: JSONValue, error code: Int, message: String) {
        write(["jsonrpc": "2.0", "id": id, "error": ["code": .int(code), "message": .string(message)]])
    }

    private func write(_ message: JSONValue) {
        guard let data = try? message.encoded() else { return }
        onTraffic(.sent, String(decoding: data, as: UTF8.self))
        Task { try? await self.send(data, id: nil) }
    }

    /// The roots changed: kept, and the server told when it was offered them.
    package func setRoots(_ roots: [Root]) async {
        guard roots != self.roots else { return }
        self.roots = roots
        guard answers.contains(.roots), !negotiatedVersion.isEmpty else { return }
        try? await notify("notifications/roots/list_changed")
    }

    // MARK: stdio

    /// Every server process started, so quitting ends them — a child isn't
    /// ended with its parent, and an `npx` server left behind keeps its port.
    nonisolated(unsafe) private static var running: [ObjectIdentifier: Process] = [:]
    private static let lock = NSLock()

    package static func terminateAll() {
        let all = lock.withLock { Array(running.values) }
        for process in all where process.isRunning { process.terminate() }
    }

    private func start(_ command: String, _ args: [String], _ env: [String: String]) throws {
        let process = Process()
        // The user's PATH: npx, uvx and docker are rarely on launchd's.
        var environment = self.environment
        for (key, value) in env { environment[key] = value }
        if command.contains("/") {
            process.executableURL = URL(fileURLWithPath: (command as NSString).expandingTildeInPath)
            process.arguments = args
        } else {
            process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
            process.arguments = [command] + args
        }
        process.environment = environment
        if let directory = config.directory { process.currentDirectoryURL = URL(fileURLWithPath: directory) }
        let input = Pipe()
        let output = Pipe()
        let errors = Pipe()
        process.standardInput = input
        process.standardOutput = output
        process.standardError = errors
        output.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let chunk = handle.availableData
            guard let self else { return }
            Task { await self.read(chunk) }
        }
        let traffic = onTraffic
        errors.fileHandleForReading.readabilityHandler = { handle in
            let chunk = handle.availableData
            guard !chunk.isEmpty else { return }
            traffic(.stderr, String(decoding: chunk, as: UTF8.self).trimmingCharacters(in: .newlines))
        }
        process.terminationHandler = { [weak self] finished in
            _ = MCPClient.lock.withLock { MCPClient.running.removeValue(forKey: ObjectIdentifier(finished)) }
            let status = finished.terminationStatus
            output.fileHandleForReading.readabilityHandler = nil
            errors.fileHandleForReading.readabilityHandler = nil
            Task { await self?.ended(status) }
        }
        do {
            try process.run()
        } catch {
            throw Failure(message: "Couldn't start \(command): \(error.localizedDescription)")
        }
        self.process = process
        Self.lock.withLock { Self.running[ObjectIdentifier(process)] = process }
        stdin = input.fileHandleForWriting
    }

    private func read(_ chunk: Data) {
        guard !chunk.isEmpty else { return }
        buffer.append(chunk)
        while let newline = buffer.firstIndex(of: 0x0A) {
            let line = buffer[buffer.startIndex..<newline]
            buffer.removeSubrange(buffer.startIndex...newline)
            let trimmed = line.drop { $0 == 0x20 || $0 == 0x0D }
            if trimmed.first == UInt8(ascii: "{") || trimmed.first == UInt8(ascii: "[") {
                received(Data(trimmed))
            } else if !trimmed.isEmpty {
                // Not JSON: a server logging to stdout — shown, not read.
                onTraffic(.stderr, String(decoding: trimmed, as: UTF8.self))
            }
        }
    }

    private func ended(_ status: Int32) {
        process = nil
        onTraffic(.note, "The server exited (\(status)).")
        fail(Failure(message: "The server exited (\(status)) — its log says why."))
    }

    // MARK: Streamable HTTP

    /// The sign-in's token, when the server has one and its headers name
    /// no `Authorization` of their own (a static header wins).
    private func authorize(_ request: inout URLRequest, headers: [String: String]) async {
        guard let auth, !headers.keys.contains(where: { $0.lowercased() == "authorization" }) else { return }
        if let header = await auth.authorization() { request.setValue(header, forHTTPHeaderField: "Authorization") }
    }

    /// A 401: the challenge read, for a sign-in.
    private static func refused(_ response: URLResponse) -> Failure {
        let header = (response as? HTTPURLResponse)?.value(forHTTPHeaderField: "WWW-Authenticate")
        return Failure(
            message: "The server wants you signed in (401) — Sign In, or give it an Authorization header.",
            challenge: MCPAuthChallenge.parse(header) ?? MCPAuthChallenge())
    }

    private func post(_ data: Data, to url: URL?, headers: [String: String], id: Int?, retried: Bool = false) async throws {
        guard let url else { throw Failure(message: "The server's URL isn't valid.") }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.httpBody = data
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json, text/event-stream", forHTTPHeaderField: "Accept")
        if !negotiatedVersion.isEmpty { request.setValue(negotiatedVersion, forHTTPHeaderField: "MCP-Protocol-Version") }
        if let sessionID { request.setValue(sessionID, forHTTPHeaderField: "Mcp-Session-Id") }
        for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
        await authorize(&request, headers: headers)
        let (bytes, response) = try await session.bytes(for: request)
        guard let http = response as? HTTPURLResponse else { throw Failure(message: "No HTTP answer.") }
        if http.statusCode == 401, !retried, request.value(forHTTPHeaderField: "Authorization") != nil, let auth, await auth.refreshAfterRefusal() {
            // Refused with a token: refreshed once, and sent again.
            return try await post(data, to: url, headers: headers, id: id, retried: true)
        }
        if http.statusCode == 401 { throw Self.refused(http) }
        if let id = http.value(forHTTPHeaderField: "Mcp-Session-Id") { sessionID = id }
        if http.statusCode == 202 || id == nil { return }
        if http.statusCode == 403 {
            let challenge = MCPAuthChallenge.parse(http.value(forHTTPHeaderField: "WWW-Authenticate"))
            let scope = challenge?.error == "insufficient_scope" ? " — it wants the scope \(challenge?.scope ?? "?")" : ""
            throw Failure(message: "The server refused the credentials (403)\(scope).", challenge: challenge?.error == "insufficient_scope" ? challenge : nil)
        }
        if http.statusCode >= 400 {
            var text = ""
            for try await line in bytes.lines {
                text += line + "\n"
                if text.count > 500 { break }
            }
            throw Failure(message: "The server answered \(http.statusCode): \(text.trimmingCharacters(in: .whitespacesAndNewlines))")
        }
        let type = http.value(forHTTPHeaderField: "Content-Type") ?? ""
        if type.contains("text/event-stream") {
            // Events until the reply to this request.
            var event = ""
            for try await line in SSELines(bytes) {
                if line.hasPrefix("data:") {
                    event += line.dropFirst(5).trimmingCharacters(in: .whitespaces)
                } else if line.isEmpty, !event.isEmpty {
                    received(Data(event.utf8))
                    event = ""
                    if let id, pending[id] == nil { return }
                }
            }
            if !event.isEmpty { received(Data(event.utf8)) }
        } else {
            var body = Data()
            for try await byte in bytes { body.append(byte) }
            received(body)
        }
    }

    // MARK: The 2024 SSE transport

    private func openStream(_ address: String, _ headers: [String: String]) async throws {
        guard let url = URL(string: address) else { throw Failure(message: "The server's URL isn't valid.") }
        var request = URLRequest(url: url)
        request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
        await authorize(&request, headers: headers)
        let (bytes, response) = try await session.bytes(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        if status == 401 { throw Self.refused(response) }
        guard status < 400 else { throw Failure(message: "The server's stream answered \(status).") }
        let ready = AsyncStream<URL?>.makeStream()
        stream = Task { [weak self] in
            var name = ""
            var data = ""
            do {
                for try await line in SSELines(bytes) {
                    if line.hasPrefix("event:") {
                        name = line.dropFirst(6).trimmingCharacters(in: .whitespaces)
                    } else if line.hasPrefix("data:") {
                        data += line.dropFirst(5).trimmingCharacters(in: .whitespaces)
                    } else if line.isEmpty {
                        if name == "endpoint" {
                            ready.continuation.yield(URL(string: data, relativeTo: url)?.absoluteURL)
                        } else if !data.isEmpty {
                            await self?.received(Data(data.utf8))
                        }
                        name = ""
                        data = ""
                    }
                }
            } catch {}
            ready.continuation.yield(nil)
            await self?.fail(Failure(message: "The server closed its stream."))
        }
        for await found in ready.stream {
            guard let found else { throw Failure(message: "The server's stream ended before naming its endpoint.") }
            endpoint = found
            return
        }
    }

    // MARK: What the inspector asks

    /// Every page of a list: tools, resources, resource templates, prompts.
    package func list(_ method: String, key: String) async throws -> [JSONValue] {
        var items: [JSONValue] = []
        var cursor: String?
        repeat {
            let result = try await request(method, cursor.map { ["cursor": .string($0)] } ?? nil)
            items += result[key].array ?? []
            cursor = result["nextCursor"].string
        } while cursor != nil && items.count < 10_000
        return items
    }

    /// A tool called with a progress token, so a server that reports
    /// progress can (`notifications/progress`).
    package func callTool(_ name: String, arguments: JSONValue) async throws -> JSONValue {
        let token = nextProgressToken
        nextProgressToken += 1
        return try await request("tools/call", ["name": .string(name), "arguments": arguments, "_meta": ["progressToken": .int(token)]])
    }

    package func readResource(_ uri: String) async throws -> JSONValue {
        try await request("resources/read", ["uri": .string(uri)])
    }

    package func getPrompt(_ name: String, arguments: [String: String]) async throws -> JSONValue {
        try await request("prompts/get", ["name": .string(name), "arguments": .object(arguments.mapValues(JSONValue.string))])
    }

    package func ping() async throws {
        _ = try await request("ping")
    }
}

/// An event stream's lines, the empty ones too: they end an event, and
/// `AsyncBytes.lines` drops them — two events read as one, a reply never
/// matched, and the call waited for ever.
package struct SSELines: AsyncSequence {
    package typealias Element = String
    package let bytes: URLSession.AsyncBytes

    package init(_ bytes: URLSession.AsyncBytes) { self.bytes = bytes }

    package struct AsyncIterator: AsyncIteratorProtocol {
        package var bytes: URLSession.AsyncBytes.AsyncIterator
        package var done = false

        package mutating func next() async throws -> String? {
            guard !done else { return nil }
            var line = Data()
            while let byte = try await bytes.next() {
                if byte == 0x0A {
                    if line.last == 0x0D { line.removeLast() }
                    return String(decoding: line, as: UTF8.self)
                }
                line.append(byte)
            }
            done = true
            return line.isEmpty ? nil : String(decoding: line, as: UTF8.self)
        }
    }

    package func makeAsyncIterator() -> AsyncIterator { AsyncIterator(bytes: bytes.makeAsyncIterator()) }
}
