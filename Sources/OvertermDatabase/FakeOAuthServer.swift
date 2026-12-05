#if E2E
import Foundation
import Network

/// An OAuth 2 token endpoint on 127.0.0.1 for the tests and the database
/// scenario: the client credentials grant, Basic auth checked against
/// `clientID`/`secret`, a token Kafka's unsecured validator takes (a JWT
/// with `alg: none`, `sub` the client ID) living `life` seconds. Every
/// request's form and headers are kept (`seen`).
package final class FakeOAuthServer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "overterm.fake-oauth")
    private var listener: NWListener?
    private let lock = NSLock()
    private var requests: [(headers: [String: String], form: String)] = []
    package private(set) var port: UInt16 = 0
    package let clientID: String
    package let secret: String
    package var life: Int

    package init(clientID: String, secret: String, life: Int = 3600) {
        self.clientID = clientID
        self.secret = secret
        self.life = life
    }

    package var url: String { "http://127.0.0.1:\(port)/oauth2/token" }
    package var seen: [(headers: [String: String], form: String)] { lock.withLock { requests } }

    /// An unsigned JWT as Kafka's `OAuthBearerUnsecuredJws` reads one.
    package static func unsecuredJWT(subject: String, life: Int, now: Date = Date()) -> String {
        func part(_ object: [String: Any]) -> String {
            let data = (try? JSONSerialization.data(withJSONObject: object, options: .sortedKeys)) ?? Data()
            return data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
                .replacingOccurrences(of: "=", with: "")
        }
        let issued = Int(now.timeIntervalSince1970)
        return part(["alg": "none"]) + "." + part(["sub": subject, "iat": issued, "exp": issued + life]) + "."
    }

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
                self.respond(connection, 400, ["error": "invalid_request"])
            case .complete(let request):
                let (status, body) = self.answer(request)
                self.respond(connection, status, body)
            }
        }
    }

    private func respond(_ connection: NWConnection, _ status: Int, _ body: [String: Any]) {
        let data = (try? JSONSerialization.data(withJSONObject: body)) ?? Data()
        var head = "HTTP/1.1 \(status) \(HTTPURLResponse.localizedString(forStatusCode: status))\r\n"
        head += "Content-Type: application/json\r\nContent-Length: \(data.count)\r\nConnection: close\r\n\r\n"
        var out = Data(head.utf8)
        out.append(data)
        connection.send(content: out, completion: .contentProcessed { _ in connection.cancel() })
    }

    private func answer(_ request: HTTPRequest) -> (Int, [String: Any]) {
        let form = String(decoding: request.body, as: UTF8.self)
        lock.withLock { requests.append((request.headers, form)) }
        guard request.method == "POST", form.split(separator: "&").contains("grant_type=client_credentials") else {
            return (400, ["error": "unsupported_grant_type"])
        }
        let expected = "Basic " + Data("\(clientID):\(secret)".utf8).base64EncodedString()
        guard request.headers["authorization"] == expected else {
            return (401, ["error": "invalid_client", "error_description": "Client authentication failed"])
        }
        let life = lock.withLock { self.life }
        return (200, ["access_token": Self.unsecuredJWT(subject: clientID, life: life), "token_type": "Bearer", "expires_in": life])
    }
}
#endif
