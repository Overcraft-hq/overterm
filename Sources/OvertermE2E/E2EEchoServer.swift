#if E2E
import Foundation
import Network
import Security

/// An HTTP server on 127.0.0.1 that answers with what it was sent, for the
/// API client's tests and its E2E scenario — nothing leaves the machine.
///
/// - `/status/<code>`: that status.
/// - `/redirect`: 302 to `/echo`, or to `?to=`.
/// - `/cookie/set?name=value`: sets the cookie; `/cookie/get`: the Cookie header back.
/// - `/events?n=&gap=&open`: an event stream, written as it goes.
/// - `/openapi.json`: a small OpenAPI document describing this server.
/// - `/basic-auth`, `/basic-auth-saved`: 401 with a Basic challenge (realms
///   "Overterm test" and "Overterm saved") unless `ada:lovelace` (`ada:babbage`) is sent.
/// - `/download`: a CSV as an attachment, `report.csv`.
/// - over TLS when made with an identity (a self-signed one: the browser's
///   certificate page).
/// - a path a scenario `serve`d: its bytes, as its media type.
/// - anything else: 200 and `{method, path, query, headers, body}` as JSON.
package final class E2EEchoServer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "overterm.e2e-echo")
    private var listener: NWListener?
    package private(set) var port: UInt16 = 0
    private let lock = NSLock()
    private var connected = 0
    /// How many connections it has taken: a test's "nothing was asked".
    package var connections: Int { lock.withLock { connected } }
    private var served: [String: (type: String, body: Data)] = [:]
    private let identity: SecIdentity?
    private let asksClientCertificate: Bool
    private var clientCertificates = 0
    /// How many handshakes sent a client certificate (a server made with
    /// `asksClientCertificate`): any is taken, none refuses the handshake.
    package var clientCertificatesSeen: Int { lock.withLock { clientCertificates } }

    /// `identity`: TLS with it — `https://` — else plain HTTP.
    /// `asksClientCertificate`: the handshake requires one of the client.
    package init(identity: SecIdentity? = nil, asksClientCertificate: Bool = false) {
        self.identity = identity
        self.asksClientCertificate = asksClientCertificate
    }

    /// `body` answered at `path` as `type` from now on: an image, a PDF, bytes.
    package func serve(_ path: String, type: String, body: Data) {
        lock.withLock { served[path] = (type, body) }
    }

    /// Starts listening and waits until it does.
    package func start() throws {
        let parameters: NWParameters
        if let identity, let secIdentity = sec_identity_create(identity) {
            let tls = NWProtocolTLS.Options()
            sec_protocol_options_set_local_identity(tls.securityProtocolOptions, secIdentity)
            if asksClientCertificate {
                sec_protocol_options_set_peer_authentication_required(tls.securityProtocolOptions, true)
                sec_protocol_options_set_verify_block(
                    tls.securityProtocolOptions,
                    { [weak self] _, trust, complete in
                        let chain = SecTrustCopyCertificateChain(sec_trust_copy_ref(trust).takeRetainedValue()) as? [SecCertificate]
                        let sent = chain?.isEmpty == false
                        if sent, let self { self.lock.withLock { self.clientCertificates += 1 } }
                        complete(sent)
                    }, queue)
            }
            parameters = NWParameters(tls: tls)
        } else {
            parameters = .tcp
        }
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

    package var baseURL: String { "\(identity == nil ? "http" : "https")://127.0.0.1:\(port)" }

    private func accept(_ connection: NWConnection) {
        lock.withLock { connected += 1 }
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
                self.respond(connection, status: 400, headers: [:], body: Data())
            case .complete(let request):
                self.answer(request, on: connection)
            }
        }
    }

    private func answer(_ request: HTTPRequest, on connection: NWConnection) {
        let components = URLComponents(string: "http://x" + request.path)
        let path = components?.path ?? request.path
        let query = Dictionary((components?.queryItems ?? []).map { ($0.name, $0.value ?? "") }, uniquingKeysWith: { $1 })
        if let file = lock.withLock({ served[path] }) {
            return respond(connection, status: 200, headers: ["Content-Type": file.type], body: file.body)
        }
        if path.hasPrefix("/status/"), let code = Int(path.dropFirst(8)) {
            return respond(connection, status: code, headers: ["Content-Type": "application/json"], body: Data("{\"status\":\(code)}".utf8))
        }
        switch path {
        case "/redirect":
            // `?to=`: where it sends the page — another host, for the browser's agent guard.
            return respond(connection, status: 302, headers: ["Location": query["to"] ?? "/echo"], body: Data())
        case "/cookie/set":
            let cookie = query.first.map { "\($0.key)=\($0.value); Path=/" } ?? ""
            return respond(connection, status: 200, headers: ["Set-Cookie": cookie, "Content-Type": "text/plain"], body: Data("set".utf8))
        case "/cookie/get":
            return respond(
                connection, status: 200, headers: ["Content-Type": "text/plain"], body: Data((request.headers["cookie"] ?? "").utf8))
        case "/events":
            // An event stream: `n` events `gap` ms apart, then closed — or left open with `open`.
            return stream(connection, count: Int(query["n"] ?? "") ?? 3, gap: Int(query["gap"] ?? "") ?? 50, keepOpen: query["open"] != nil)
        case "/basic-auth", "/basic-auth-saved":
            // Each realm its own password: a client that sends the first
            // one again unasked (same host, same folder) is refused here.
            let expected = "Basic " + Data("ada:\(path == "/basic-auth" ? "lovelace" : "babbage")".utf8).base64EncodedString()
            guard request.headers["authorization"] == expected else {
                let realm = path == "/basic-auth" ? "Overterm test" : "Overterm saved"
                return respond(
                    connection, status: 401, headers: ["WWW-Authenticate": "Basic realm=\"\(realm)\"", "Content-Type": "text/html"],
                    body: Data("<html><head><title>Unauthorized</title></head><body>No.</body></html>".utf8))
            }
            return respond(
                connection, status: 200, headers: ["Content-Type": "text/html"],
                body: Data("<html><head><title>Signed in</title></head><body>Signed in as ada</body></html>".utf8))
        case "/download":
            return respond(
                connection, status: 200,
                headers: ["Content-Type": "text/csv", "Content-Disposition": "attachment; filename=\"report.csv\""],
                body: Data("a,b\n1,2\n".utf8))
        case "/openapi.json":
            return respond(connection, status: 200, headers: ["Content-Type": "application/json"], body: Data(Self.openAPI.utf8))
        case "/graphql":
            // Introspection answers the schema; any other query, a user.
            let isIntrospection = String(decoding: request.body, as: UTF8.self).contains("__schema")
            let answer = isIntrospection ? Self.graphQLSchema : #"{"data":{"user":{"name":"Ada","posts":[{"title":"Hello"}]}}}"#
            return respond(connection, status: 200, headers: ["Content-Type": "application/json"], body: Data(answer.utf8))
        default:
            let echo: [String: Any] = [
                "method": request.method, "path": path, "query": query, "headers": request.headers,
                "body": String(decoding: request.body, as: UTF8.self),
            ]
            let body = (try? JSONSerialization.data(withJSONObject: echo, options: [.sortedKeys])) ?? Data()
            respond(connection, status: 200, headers: ["Content-Type": "application/json", "X-Echo": "1"], body: body)
        }
    }

    /// A `text/event-stream` answer, written as it goes: no length, a
    /// comment first, then `event: tick` events numbered from 0, CRLF line
    /// ends on every other one.
    private func stream(_ connection: NWConnection, count: Int, gap: Int, keepOpen: Bool) {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n: hello\n\n"
        let queue = queue
        @Sendable func next(_ index: Int) {
            guard index < count else {
                if !keepOpen { connection.send(content: nil, isComplete: true, completion: .contentProcessed { _ in connection.cancel() }) }
                return
            }
            queue.asyncAfter(deadline: .now() + .milliseconds(gap)) {
                let end = index % 2 == 0 ? "\n" : "\r\n"
                let event = "event: tick\(end)id: \(index)\(end)data: {\"n\":\(index)}\(end)\(end)"
                connection.send(content: Data(event.utf8), completion: .contentProcessed { _ in next(index + 1) })
            }
        }
        connection.send(content: Data(head.utf8), completion: .contentProcessed { _ in next(0) })
    }

    private func respond(_ connection: NWConnection, status: Int, headers: [String: String], body: Data) {
        var head = "HTTP/1.1 \(status) \(HTTPURLResponse.localizedString(forStatusCode: status))\r\n"
        for (name, value) in headers { head += "\(name): \(value)\r\n" }
        head += "Content-Length: \(body.count)\r\nConnection: close\r\n\r\n"
        var data = Data(head.utf8)
        data.append(body)
        connection.send(content: data, completion: .contentProcessed { _ in connection.cancel() })
    }

    /// A small schema, as a server's introspection answers: Query.user(id)
    /// → User { name, posts → [Post!]! }, Mutation.rename, a Role enum.
    package static let graphQLSchema: String = {
        func named(_ kind: String, _ name: String) -> [String: Any] { ["kind": kind, "name": name, "ofType": NSNull()] }
        func nonNull(_ inner: [String: Any]) -> [String: Any] { ["kind": "NON_NULL", "name": NSNull(), "ofType": inner] }
        func list(_ inner: [String: Any]) -> [String: Any] { ["kind": "LIST", "name": NSNull(), "ofType": inner] }
        func field(_ name: String, _ type: [String: Any], args: [[String: Any]] = [], description: String? = nil) -> [String: Any] {
            ["name": name, "type": type, "args": args, "description": description ?? NSNull(), "isDeprecated": false, "deprecationReason": NSNull()]
        }
        func argument(_ name: String, _ type: [String: Any]) -> [String: Any] {
            ["name": name, "type": type, "description": NSNull(), "defaultValue": NSNull()]
        }
        func object(_ name: String, _ fields: [[String: Any]], description: String? = nil) -> [String: Any] {
            [
                "kind": "OBJECT", "name": name, "description": description ?? NSNull(), "fields": fields, "inputFields": NSNull(),
                "interfaces": [], "enumValues": NSNull(), "possibleTypes": NSNull(),
            ]
        }
        let id = nonNull(named("SCALAR", "ID"))
        let string = named("SCALAR", "String")
        let types: [[String: Any]] = [
            object("Query", [field("user", named("OBJECT", "User"), args: [argument("id", id)], description: "One user, by id"), field("users", nonNull(list(nonNull(named("OBJECT", "User")))))]),
            object("Mutation", [field("rename", named("OBJECT", "User"), args: [argument("id", id), argument("name", nonNull(string))])]),
            object("User", [field("id", id), field("name", string), field("role", named("ENUM", "Role")), field("posts", nonNull(list(nonNull(named("OBJECT", "Post")))))]),
            object("Post", [field("title", string), field("author", named("OBJECT", "User"))]),
            [
                "kind": "ENUM", "name": "Role", "description": NSNull(), "fields": NSNull(), "inputFields": NSNull(), "interfaces": NSNull(),
                "enumValues": [["name": "ADMIN"], ["name": "MEMBER"]], "possibleTypes": NSNull(),
            ],
            ["kind": "SCALAR", "name": "ID", "description": NSNull(), "fields": NSNull(), "inputFields": NSNull(), "interfaces": NSNull(), "enumValues": NSNull(), "possibleTypes": NSNull()],
            ["kind": "SCALAR", "name": "String", "description": NSNull(), "fields": NSNull(), "inputFields": NSNull(), "interfaces": NSNull(), "enumValues": NSNull(), "possibleTypes": NSNull()],
            object("__Schema", []),
        ]
        let schema: [String: Any] = [
            "data": [
                "__schema": [
                    "queryType": ["name": "Query"], "mutationType": ["name": "Mutation"], "subscriptionType": NSNull(), "types": types,
                ]
            ]
        ]
        // Sorted: Tests/Answers records this text, and it must be the same in every run.
        return String(decoding: (try? JSONSerialization.data(withJSONObject: schema, options: .sortedKeys)) ?? Data(), as: UTF8.self)
    }()

    package static let openAPI = """
        {
          "openapi": "3.0.3",
          "info": {"title": "Echo", "version": "1.0"},
          "servers": [{"url": "/"}],
          "paths": {
            "/users": {
              "get": {"summary": "List users", "tags": ["Users"], "parameters": [{"name": "page", "in": "query", "schema": {"type": "integer"}}]},
              "post": {"summary": "Create user", "tags": ["Users"],
                "requestBody": {"content": {"application/json": {"example": {"name": "Ada"}}}}}
            },
            "/users/{id}": {
              "get": {"operationId": "getUser", "tags": ["Users"], "parameters": [{"name": "id", "in": "path", "required": true}]}
            },
            "/health": {"get": {"summary": "Health"}}
          }
        }
        """
}
#endif
