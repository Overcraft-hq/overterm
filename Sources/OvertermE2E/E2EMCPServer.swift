#if E2E
import Foundation
import Network

/// MCP servers of the tests' own, nothing leaving the machine: a stdio one
/// (a shell script answering a line a request) and a Streamable HTTP one —
/// a session id given at `initialize` and asked for after, a tool's answer
/// sent as an event stream. Both have one tool (`echo`), one resource
/// (`file:///readme`) and one prompt (`greet`).
///
/// The stdio one asks of its client when its tool is called with a word
/// (API-G14): `roots`, `elicit`, `elicit-url`, `sample`, `elicit-cancel` (asked, then
/// cancelled), `log` (a log message and progress). The HTTP one, `oauth`
/// set, is a protected resource with its own authorization server on the
/// same port — metadata, dynamic registration, an authorize endpoint that
/// approves at once (no page, no person), PKCE checked at the token
/// endpoint, refresh tokens rotated.
package final class E2EMCPServer: @unchecked Sendable {
    /// The stdio server, as a script to run with /bin/sh.
    package static let script = #"""
        while IFS= read -r line; do
          id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
          method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
          [ -z "$id" ] && continue
          case "$method" in
            initialize) r='{"protocolVersion":"2025-06-18","capabilities":{"tools":{},"resources":{},"prompts":{},"logging":{}},"serverInfo":{"name":"fake-stdio","version":"1.0"},"instructions":"A test server."}';;
            tools/list) r='{"tools":[{"name":"echo","description":"Says it back","inputSchema":{"type":"object","properties":{"text":{"type":"string"},"times":{"type":"integer"}},"required":["text"]},"annotations":{"readOnlyHint":true}}]}';;
            tools/call)
              text=$(printf '%s' "$line" | sed -n 's/.*"text":"\([^"]*\)".*/\1/p')
              # "changed": its tool list said changed first; "roots": the client asked for its roots.
              if [ "$text" = "changed" ]; then echo '{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}'; fi
              if [ "$text" = "roots" ]; then
                echo '{"jsonrpc":"2.0","id":900,"method":"roots/list"}'
                IFS= read -r answer
                text="roots $(printf '%s' "$answer" | sed -n 's/.*"uri":"\([^"]*\)".*/\1/p')"
              fi
              if [ "$text" = "elicit" ]; then
                echo '{"jsonrpc":"2.0","id":901,"method":"elicitation/create","params":{"message":"Who is asking?","requestedSchema":{"type":"object","properties":{"name":{"type":"string","title":"Name","minLength":2},"age":{"type":"integer","minimum":0},"team":{"type":"string","enum":["dev","ops"],"default":"dev"}},"required":["name"]}}}'
                IFS= read -r answer
                action=$(printf '%s' "$answer" | sed -n 's/.*"action":"\([a-z]*\)".*/\1/p')
                name=$(printf '%s' "$answer" | sed -n 's/.*"name":"\([^"]*\)".*/\1/p')
                age=$(printf '%s' "$answer" | sed -n 's/.*"age":\([0-9]*\).*/\1/p')
                text="elicit $action $name $age"
              fi
              if [ "$text" = "sample" ]; then
                echo '{"jsonrpc":"2.0","id":902,"method":"sampling/createMessage","params":{"messages":[{"role":"user","content":{"type":"text","text":"Say hello"}}],"systemPrompt":"Be brief.","modelPreferences":{"hints":[{"name":"claude"}]},"maxTokens":50}}'
                IFS= read -r answer
                case "$answer" in
                  *'"error"'*) text="sample refused $(printf '%s' "$answer" | sed -n 's/.*"code":\(-*[0-9]*\).*/\1/p')";;
                  *) text="sample $(printf '%s' "$answer" | sed -n 's/.*"text":"\([^"]*\)".*/\1/p') by $(printf '%s' "$answer" | sed -n 's/.*"model":"\([^"]*\)".*/\1/p') as $(printf '%s' "$answer" | sed -n 's/.*"role":"\([^"]*\)".*/\1/p')";;
                esac
              fi
              if [ "$text" = "elicit-url" ]; then
                echo '{"jsonrpc":"2.0","id":904,"method":"elicitation/create","params":{"mode":"url","elicitationId":"e1","url":"https://example.invalid/key","message":"Set a key"}}'
                IFS= read -r answer
                text="elicit-url $(printf '%s' "$answer" | sed -n 's/.*"code":\(-*[0-9]*\).*/\1/p')"
              fi
              if [ "$text" = "elicit-cancel" ]; then
                echo '{"jsonrpc":"2.0","id":903,"method":"elicitation/create","params":{"message":"Never mind","requestedSchema":{"type":"object","properties":{}}}}'
                echo '{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":903,"reason":"no longer needed"}}'
                text="cancelled"
              fi
              if [ "$text" = "log" ]; then
                token=$(printf '%s' "$line" | sed -n 's/.*"progressToken":\([0-9]*\).*/\1/p')
                echo '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"warning","logger":"fake","data":"disk nearly full"}}'
                echo "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{\"progressToken\":$token,\"progress\":1,\"total\":2,\"message\":\"half way\"}}"
              fi
              r="{\"content\":[{\"type\":\"text\",\"text\":\"echo: $text\"}]}";;
            resources/list) r='{"resources":[{"uri":"file:///readme","name":"readme","mimeType":"text/plain"}]}';;
            resources/templates/list) r='{"resourceTemplates":[{"uriTemplate":"file:///{name}","name":"a file"}]}';;
            resources/read) r='{"contents":[{"uri":"file:///readme","text":"hello from a resource"}]}';;
            prompts/list) r='{"prompts":[{"name":"greet","description":"Says hello","arguments":[{"name":"who","required":true}]}]}';;
            prompts/get) r='{"messages":[{"role":"user","content":{"type":"text","text":"Hello there"}}]}';;
            ping|logging/setLevel) r='{}';;
            *) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32601,\"message\":\"no such method: $method\"}}"; continue;;
          esac
          echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$r}"
          echo "handled $method" >&2
        done
        """#

    /// Writes the script where a config can name it.
    package static func writeScript(in folder: URL) -> URL {
        let file = folder.appendingPathComponent("fake-mcp.sh")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? script.write(to: file, atomically: true, encoding: .utf8)
        return file
    }

    // MARK: Streamable HTTP

    private let queue = DispatchQueue(label: "overterm.e2e-mcp")
    private var listener: NWListener?
    package private(set) var port: UInt16 = 0
    package static let sessionID = "test-session-1"
    /// A token it wants as `Authorization: Bearer …`, if set.
    package var token: String?
    /// A protected resource (MCP authorization): tokens its own
    /// authorization server issued, nothing else.
    package var oauth = false
    /// How long an access token it issues lives.
    package var accessLife = 3600
    /// Dynamic registration offered; without it a client ID is typed
    /// (`preregistered`).
    package var registers = true
    package static let preregistered = "typed-client"
    /// What its authorization server saw, for the tests to check.
    package struct Seen: Sendable {
        package var registrations: [JSONValue] = []
        package var authorizations: [[String: String]] = []
        package var tokenRequests: [[String: String]] = []
        package var refused401 = 0
    }
    private let lock = NSLock()
    private var seenState = Seen()
    private var clients: [String: String] = [:]
    private var codes: [String: (client: String, redirect: String, challenge: String, resource: String)] = [:]
    private var accessTokens: [String: Date] = [:]
    private var refreshTokens: Set<String> = []
    package var seen: Seen { lock.withLock { seenState } }
    package var issuer: String { "http://127.0.0.1:\(port)/auth" }

    package var url: String { "http://127.0.0.1:\(port)/mcp" }

    package func start() throws {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: .any)
        let listener = try NWListener(using: parameters)
        let ready = DispatchSemaphore(value: 0)
        listener.stateUpdateHandler = { state in
            if case .ready = state { ready.signal() }
            if case .failed = state { ready.signal() }
        }
        listener.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
        listener.start(queue: queue)
        _ = ready.wait(timeout: .now() + 5)
        guard let port = listener.port?.rawValue else { throw URLError(.cannotConnectToHost) }
        self.listener = listener
        self.port = port
    }

    package func stop() {
        listener?.cancel()
        listener = nil
    }

    private func accept(_ connection: NWConnection) {
        connection.start(queue: queue)
        receive(connection, buffer: Data())
    }

    private func receive(_ connection: NWConnection, buffer: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 20) { [weak self] data, _, complete, error in
            guard let self else { return connection.cancel() }
            var buffer = buffer
            if let data { buffer.append(data) }
            switch HTTPRequest.parse(buffer) {
            case .incomplete:
                if complete || error != nil { return connection.cancel() }
                self.receive(connection, buffer: buffer)
            case .invalid:
                self.respond(connection, 400, [:], Data())
            case .complete(let request):
                self.answer(request, on: connection)
            }
        }
    }

    private func respond(_ connection: NWConnection, _ status: Int, _ headers: [String: String], _ body: Data) {
        var head = "HTTP/1.1 \(status) \(HTTPURLResponse.localizedString(forStatusCode: status))\r\n"
        for (name, value) in headers { head += "\(name): \(value)\r\n" }
        head += "Content-Length: \(body.count)\r\nConnection: close\r\n\r\n"
        var out = Data(head.utf8)
        out.append(body)
        connection.send(content: out, completion: .contentProcessed { _ in connection.cancel() })
    }

    private func json(_ connection: NWConnection, _ status: Int, _ object: Any) {
        respond(connection, status, ["Content-Type": "application/json", "Cache-Control": "no-store"], (try? JSONSerialization.data(withJSONObject: object)) ?? Data())
    }

    private static func form(_ body: Data) -> [String: String] {
        var out: [String: String] = [:]
        for pair in String(decoding: body, as: UTF8.self).split(separator: "&") {
            let parts = pair.split(separator: "=", maxSplits: 1).map { String($0).replacingOccurrences(of: "+", with: " ").removingPercentEncoding ?? String($0) }
            if parts.count == 2 { out[parts[0]] = parts[1] }
        }
        return out
    }

    /// The authorization server's and the protected resource's own paths;
    /// false when the request is the MCP endpoint's.
    private func authorizationServer(_ request: HTTPRequest, on connection: NWConnection) -> Bool {
        let parts = URLComponents(string: "http://127.0.0.1" + request.path)
        let path = parts?.path ?? request.path
        var query: [String: String] = [:]
        for item in parts?.queryItems ?? [] { query[item.name] = item.value ?? "" }
        let base = "http://127.0.0.1:\(port)"
        switch (request.method, path) {
        case ("GET", "/.well-known/oauth-protected-resource/mcp"):
            json(connection, 200, ["resource": url, "authorization_servers": [issuer], "scopes_supported": ["mcp:tools"]])
        case ("GET", "/.well-known/oauth-authorization-server/auth"):
            var metadata: [String: Any] = [
                "issuer": issuer, "authorization_endpoint": base + "/auth/authorize", "token_endpoint": base + "/auth/token",
                "code_challenge_methods_supported": ["S256"], "response_types_supported": ["code"],
                "grant_types_supported": ["authorization_code", "refresh_token"], "authorization_response_iss_parameter_supported": true,
            ]
            if registers { metadata["registration_endpoint"] = base + "/auth/register" }
            json(connection, 200, metadata)
        case ("POST", "/auth/register"):
            let body = (try? JSONSerialization.jsonObject(with: request.body)) as? [String: Any] ?? [:]
            let redirect = (body["redirect_uris"] as? [String])?.first ?? ""
            let id = "client-\(UUID().uuidString.prefix(8))"
            lock.withLock {
                seenState.registrations.append(JSONValue(foundation: body))
                clients[id] = redirect
            }
            json(connection, 201, ["client_id": id, "redirect_uris": [redirect], "token_endpoint_auth_method": "none"])
        case ("GET", "/auth/authorize"):
            // Approves at once: the redirect, with the code, the state and the issuer.
            lock.withLock { seenState.authorizations.append(query) }
            let client = query["client_id"] ?? ""
            let known = lock.withLock { clients[client] }
            let redirect = query["redirect_uri"] ?? ""
            guard query["response_type"] == "code", query["code_challenge_method"] == "S256", let challenge = query["code_challenge"],
                known == redirect || (client == Self.preregistered && redirect.hasPrefix("http://127.0.0.1:")),
                var back = URLComponents(string: redirect)
            else { json(connection, 400, ["error": "invalid_request"]); return true }
            let code = UUID().uuidString
            lock.withLock { codes[code] = (client, redirect, challenge, query["resource"] ?? "") }
            back.queryItems = [URLQueryItem(name: "code", value: code), URLQueryItem(name: "state", value: query["state"]), URLQueryItem(name: "iss", value: issuer)]
            respond(connection, 302, ["Location": back.string ?? redirect], Data())
        case ("POST", "/auth/token"):
            let form = Self.form(request.body)
            lock.withLock { seenState.tokenRequests.append(form) }
            func issue() {
                let access = "at-\(UUID().uuidString)"
                let refresh = "rt-\(UUID().uuidString)"
                lock.withLock {
                    accessTokens[access] = Date().addingTimeInterval(TimeInterval(accessLife))
                    refreshTokens.insert(refresh)
                }
                json(connection, 200, ["access_token": access, "token_type": "Bearer", "expires_in": accessLife, "refresh_token": refresh, "scope": "mcp:tools"])
            }
            switch form["grant_type"] {
            case "authorization_code":
                let grant = lock.withLock { codes.removeValue(forKey: form["code"] ?? "") }
                guard let grant, grant.client == form["client_id"], grant.redirect == form["redirect_uri"], grant.resource == form["resource"],
                    let verifier = form["code_verifier"], MCPOAuth.challenge(for: verifier) == grant.challenge
                else { json(connection, 400, ["error": "invalid_grant"]); return true }
                issue()
            case "refresh_token":
                // Rotated: the old one is spent.
                let known = lock.withLock { refreshTokens.remove(form["refresh_token"] ?? "") != nil }
                guard known else { json(connection, 400, ["error": "invalid_grant"]); return true }
                issue()
            default:
                json(connection, 400, ["error": "unsupported_grant_type"])
            }
        default:
            return false
        }
        return true
    }

    private func authorized(_ request: HTTPRequest) -> Bool {
        let header = request.headers["authorization"] ?? ""
        guard header.hasPrefix("Bearer ") else { return false }
        let token = String(header.dropFirst(7))
        return lock.withLock { accessTokens[token].map { $0 > Date() } ?? false }
    }

    private func answer(_ request: HTTPRequest, on connection: NWConnection) {
        if oauth {
            if authorizationServer(request, on: connection) { return }
            guard authorized(request) else {
                lock.withLock { seenState.refused401 += 1 }
                let challenge = "Bearer resource_metadata=\"http://127.0.0.1:\(port)/.well-known/oauth-protected-resource/mcp\", scope=\"mcp:tools\""
                return respond(connection, 401, ["WWW-Authenticate": challenge], Data("unauthorized".utf8))
            }
        }
        if let token, request.headers["authorization"] != "Bearer \(token)" { return respond(connection, 401, [:], Data("unauthorized".utf8)) }
        if request.method == "DELETE" { return respond(connection, 200, [:], Data()) }
        guard request.method == "POST", let message = try? JSONSerialization.jsonObject(with: request.body) as? [String: Any],
            let method = message["method"] as? String
        else { return respond(connection, 400, [:], Data("bad request".utf8)) }
        guard let id = message["id"] else { return respond(connection, 202, [:], Data()) }
        if method != "initialize", request.headers["mcp-session-id"] != Self.sessionID {
            return respond(connection, 400, [:], Data("no session".utf8))
        }
        func reply(_ result: Any) -> Data {
            (try? JSONSerialization.data(withJSONObject: ["jsonrpc": "2.0", "id": id, "result": result])) ?? Data()
        }
        let params = message["params"] as? [String: Any] ?? [:]
        switch method {
        case "initialize":
            let result: [String: Any] = [
                "protocolVersion": "2025-06-18", "capabilities": ["tools": [:]], "serverInfo": ["name": "fake-http", "version": "2.0"],
            ]
            respond(connection, 200, ["Content-Type": "application/json", "Mcp-Session-Id": Self.sessionID], reply(result))
        case "tools/list":
            let tools: [[String: Any]] = [
                [
                    "name": "add", "description": "Adds two numbers",
                    "inputSchema": ["type": "object", "properties": ["a": ["type": "number"], "b": ["type": "number"]]],
                ]
            ]
            respond(connection, 200, ["Content-Type": "application/json"], reply(["tools": tools]))
        case "tools/call":
            // As an event stream: a progress notification first, then the reply.
            let arguments = params["arguments"] as? [String: Any] ?? [:]
            let sum = ((arguments["a"] as? Double) ?? 0) + ((arguments["b"] as? Double) ?? 0)
            let note = #"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}"#
            let result = String(decoding: reply(["content": [["type": "text", "text": "\(sum)"]], "structuredContent": ["sum": sum]]), as: UTF8.self)
            let body = "event: message\ndata: \(note)\n\nevent: message\ndata: \(result)\n\n"
            respond(connection, 200, ["Content-Type": "text/event-stream"], Data(body.utf8))
        default:
            let error = ["jsonrpc": "2.0", "id": id, "error": ["code": -32601, "message": "no such method: \(method)"]] as [String: Any]
            respond(connection, 200, ["Content-Type": "application/json"], (try? JSONSerialization.data(withJSONObject: error)) ?? Data())
        }
    }
}
#endif
