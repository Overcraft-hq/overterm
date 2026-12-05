#if E2E
import Foundation
import Network

/// A Schema Registry as Confluent's REST API answers, on 127.0.0.1, for the
/// tests and the database scenario: schemas by id, subjects' versions (a
/// schema's references), the subject list. `user`/`password` make it want
/// Basic auth; every request's path and headers are kept (`seen`).
package final class FakeSchemaRegistry: @unchecked Sendable {
    package struct Schema: Sendable {
        package var type: String?
        package var text: String
        package var references: [(name: String, subject: String, version: Int)] = []

        package init(type: String? = nil, text: String, references: [(name: String, subject: String, version: Int)] = []) {
            self.type = type
            self.text = text
            self.references = references
        }
    }

    private let queue = DispatchQueue(label: "overterm.fake-schema-registry")
    private var listener: NWListener?
    private let lock = NSLock()
    private var byID: [Int32: Schema] = [:]
    private var bySubject: [String: Schema] = [:]
    private var requests: [(path: String, headers: [String: String])] = []
    package private(set) var port: UInt16 = 0
    package var user: String?
    package var password: String?

    package init() {}

    package var url: String { "http://127.0.0.1:\(port)" }
    package var seen: [(path: String, headers: [String: String])] { lock.withLock { requests } }

    package func add(_ id: Int32, _ schema: Schema, subject: String? = nil, version: Int = 1) {
        lock.withLock {
            byID[id] = schema
            if let subject { bySubject["\(subject)@\(version)"] = schema }
        }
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
                self.respond(connection, 400, ["error_code": 400, "message": "bad request"])
            case .complete(let request):
                let (status, body) = self.answer(request)
                self.respond(connection, status, body)
            }
        }
    }

    private func respond(_ connection: NWConnection, _ status: Int, _ body: Any) {
        let data = (try? JSONSerialization.data(withJSONObject: body)) ?? Data()
        var head = "HTTP/1.1 \(status) \(HTTPURLResponse.localizedString(forStatusCode: status))\r\n"
        head += "Content-Type: application/vnd.schemaregistry.v1+json\r\nContent-Length: \(data.count)\r\nConnection: close\r\n\r\n"
        var out = Data(head.utf8)
        out.append(data)
        connection.send(content: out, completion: .contentProcessed { _ in connection.cancel() })
    }

    private func json(_ schema: Schema) -> [String: Any] {
        var out: [String: Any] = ["schema": schema.text]
        if let type = schema.type { out["schemaType"] = type }
        if !schema.references.isEmpty {
            out["references"] = schema.references.map { ["name": $0.name, "subject": $0.subject, "version": $0.version] }
        }
        return out
    }

    private func answer(_ request: HTTPRequest) -> (Int, Any) {
        let path = URLComponents(string: "http://x" + request.path)?.path ?? request.path
        lock.withLock { requests.append((path, request.headers)) }
        if let user {
            let expected = "Basic " + Data("\(user):\(password ?? "")".utf8).base64EncodedString()
            guard request.headers["authorization"] == expected else { return (401, ["error_code": 401, "message": "Unauthorized"]) }
        }
        let parts = path.split(separator: "/").map { String($0).removingPercentEncoding ?? String($0) }
        if parts == ["subjects"] { return (200, lock.withLock { Array(Set(bySubject.keys.map { String($0.split(separator: "@")[0]) })) }) }
        if parts.count == 3, parts[0] == "schemas", parts[1] == "ids", let id = Int32(parts[2]) {
            guard let schema = lock.withLock({ byID[id] }) else { return (404, ["error_code": 40403, "message": "Schema \(id) not found"]) }
            return (200, json(schema))
        }
        if parts.count == 4, parts[0] == "subjects", parts[2] == "versions" {
            guard let schema = lock.withLock({ bySubject["\(parts[1])@\(parts[3])"] }) else {
                return (404, ["error_code": 40401, "message": "Subject '\(parts[1])' not found."])
            }
            var out = json(schema)
            out["subject"] = parts[1]
            return (200, out)
        }
        return (404, ["error_code": 404, "message": "HTTP 404 Not Found"])
    }
}
#endif
