#if E2E
import Foundation
import Network

/// Kafka Connect's and ksqlDB's REST APIs as they answer, on 127.0.0.1,
/// for the tests and the database scenario — one server, both APIs:
/// Connect's connectors (made, changed, paused, resumed, restarted,
/// deleted; one may be made failing), its plugins; ksqlDB's `/info`,
/// SHOW STREAMS/TABLES/QUERIES/TOPICS, DESCRIBE, TERMINATE and `/query` —
/// a pull query's rows, or a push query that sends `pushRows` then keeps
/// the connection open until it is closed (`closedQueries` counts those).
/// Every request's method and path is kept (`seen`).
package final class FakeKafkaREST: @unchecked Sendable {
    package struct Connector: Sendable {
        package var config: [String: String]
        package var state = "RUNNING"
        package var tasks: [String] = ["RUNNING"]
        package var trace: String?
        /// Just made: real Connect lists it, but answers its status 404 for a moment.
        package var noStatusYet = false
    }

    private let queue = DispatchQueue(label: "overterm.fake-kafka-rest")
    private var listener: NWListener?
    private let lock = NSLock()
    private var connectors: [String: Connector] = [:]
    private var queries: [String] = ["CSAS_ORDERS_JSON_1"]
    private var requests: [(method: String, path: String)] = []
    private var closed = 0
    package private(set) var port: UInt16 = 0
    package var user: String?
    package var password: String?
    /// The rows a push query sends before it waits.
    package var pushRows = 2

    package init() {}

    package var seen: [(method: String, path: String)] { lock.withLock { requests } }
    package var closedQueries: Int { lock.withLock { closed } }
    package func connector(_ name: String) -> Connector? { lock.withLock { connectors[name] } }
    package func put(_ name: String, _ connector: Connector) { lock.withLock { connectors[name] = connector } }
    package var runningQueries: [String] { lock.withLock { queries } }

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
                self.answer(request, on: connection)
            }
        }
    }

    private func respond(_ connection: NWConnection, _ status: Int, _ body: Any?) {
        let data = body.flatMap { try? JSONSerialization.data(withJSONObject: $0, options: [.fragmentsAllowed]) } ?? Data()
        var head = "HTTP/1.1 \(status) \(HTTPURLResponse.localizedString(forStatusCode: status))\r\n"
        head += "Content-Type: application/json\r\nContent-Length: \(data.count)\r\nConnection: close\r\n\r\n"
        var out = Data(head.utf8)
        out.append(data)
        connection.send(content: out, completion: .contentProcessed { _ in connection.cancel() })
    }

    private func answer(_ request: HTTPRequest, on connection: NWConnection) {
        let components = URLComponents(string: "http://x" + request.path)
        let path = components?.path ?? request.path
        lock.withLock { requests.append((request.method, request.path)) }
        if let user {
            let expected = "Basic " + Data("\(user):\(password ?? "")".utf8).base64EncodedString()
            guard request.headers["authorization"] == expected else { return respond(connection, 401, ["error_code": 401, "message": "Unauthorized"]) }
        }
        let body = (try? JSONSerialization.jsonObject(with: request.body)) as? [String: Any]
        if path == "/query" { return query(body?["ksql"] as? String ?? "", on: connection) }
        let (status, answer) = ksql(path, body) ?? connect(request.method, path, components?.queryItems ?? [], body)
        respond(connection, status, answer)
    }

    // MARK: Kafka Connect

    private func status(_ name: String, _ c: Connector) -> [String: Any] {
        var own: [String: Any] = ["state": c.state, "worker_id": "127.0.0.1:8083"]
        if let trace = c.trace, c.state == "FAILED" { own["trace"] = trace }
        return [
            "name": name, "type": c.config["connector.class"]?.contains("Sink") == true ? "sink" : "source", "connector": own,
            "tasks": c.tasks.enumerated().map { i, state -> [String: Any] in
                var task: [String: Any] = ["id": i, "state": state, "worker_id": "127.0.0.1:8083"]
                if state == "FAILED" { task["trace"] = c.trace ?? "org.apache.kafka.connect.errors.ConnectException: failed\n\tat x" }
                return task
            },
        ]
    }

    private func connect(_ method: String, _ path: String, _ query: [URLQueryItem], _ body: [String: Any]?) -> (Int, Any?) {
        let parts = path.split(separator: "/").map { String($0).removingPercentEncoding ?? String($0) }
        return lock.withLock { () -> (Int, Any?) in
            func missing(_ name: String) -> (Int, Any?) { (404, ["error_code": 404, "message": "Connector \(name) not found"]) }
            switch (method, parts.count, parts.first) {
            case ("GET", 0, _):
                return (200, ["version": "3.9.0", "commit": "abc123", "kafka_cluster_id": "fake-cluster"])
            case ("GET", 1, "connector-plugins"):
                return (200, [["class": "org.apache.kafka.connect.file.FileStreamSinkConnector", "type": "sink", "version": "3.9.0"]])
            case ("GET", 1, "connectors"):
                let expand = Set(query.filter { $0.name == "expand" }.compactMap(\.value))
                guard !expand.isEmpty else { return (200, connectors.keys.sorted()) }
                var out: [String: Any] = [:]
                for (name, c) in connectors {
                    var entry: [String: Any] = [:]
                    if expand.contains("status") { entry["status"] = status(name, c) }
                    if expand.contains("info") { entry["info"] = ["name": name, "config": c.config, "tasks": [], "type": "sink"] }
                    out[name] = entry
                }
                return (200, out)
            case ("POST", 1, "connectors"):
                guard let name = body?["name"] as? String, let config = body?["config"] as? [String: String] else {
                    return (400, ["error_code": 400, "message": "Connector config must have a name and a config"])
                }
                guard connectors[name] == nil else { return (409, ["error_code": 409, "message": "Connector \(name) already exists"]) }
                connectors[name] = Connector(config: config)
                return (201, ["name": name, "config": config, "tasks": [["connector": name, "task": 0]], "type": "sink"])
            case (_, 2..., "connectors"):
                let name = parts[1]
                guard var c = connectors[name] else {
                    if method == "PUT", parts.count == 3, parts[2] == "config", let config = body as? [String: String] {
                        connectors[name] = Connector(config: config)
                        return (201, ["name": name, "config": config])
                    }
                    return missing(name)
                }
                switch (method, parts.dropFirst(2).joined(separator: "/")) {
                case ("GET", "status"):
                    return c.noStatusYet ? (404, ["error_code": 404, "message": "No status found for connector \(name)"]) : (200, status(name, c))
                case ("GET", ""): return (200, ["name": name, "config": c.config, "tasks": [], "type": "sink"])
                case ("GET", "config"): return (200, c.config)
                case ("PUT", "config"):
                    c.config = (body as? [String: String]) ?? [:]
                    connectors[name] = c
                    return (200, ["name": name, "config": c.config])
                case ("PUT", "pause"):
                    c.state = "PAUSED"
                    c.tasks = c.tasks.map { _ in "PAUSED" }
                    connectors[name] = c
                    return (202, nil)
                case ("PUT", "resume"):
                    c.state = "RUNNING"
                    c.tasks = c.tasks.map { _ in "RUNNING" }
                    connectors[name] = c
                    return (202, nil)
                case ("POST", "restart"):
                    let onlyFailed = query.first { $0.name == "onlyFailed" }?.value == "true"
                    c.tasks = c.tasks.map { onlyFailed && $0 != "FAILED" ? $0 : "RUNNING" }
                    if !onlyFailed || c.state == "FAILED" { c.state = "RUNNING" }
                    c.trace = nil
                    connectors[name] = c
                    return (202, status(name, c))
                case ("POST", let rest) where rest.hasPrefix("tasks/") && rest.hasSuffix("/restart"):
                    guard let i = Int(rest.split(separator: "/")[1]), c.tasks.indices.contains(i) else {
                        return (404, ["error_code": 404, "message": "Task not found"])
                    }
                    c.tasks[i] = "RUNNING"
                    connectors[name] = c
                    return (204, nil)
                case ("DELETE", ""):
                    connectors[name] = nil
                    return (204, nil)
                default:
                    return (405, ["error_code": 405, "message": "HTTP 405 Method Not Allowed"])
                }
            default:
                return (404, ["error_code": 404, "message": "HTTP 404 Not Found"])
            }
        }
    }

    // MARK: ksqlDB

    private func ksql(_ path: String, _ body: [String: Any]?) -> (Int, Any?)? {
        if path == "/info" {
            return (200, ["KsqlServerInfo": ["version": "0.29.0", "kafkaClusterId": "fake-cluster", "ksqlServiceId": "default_", "serverStatus": "RUNNING"]])
        }
        guard path == "/ksql" else { return nil }
        let text = (body?["ksql"] as? String ?? "").trimmingCharacters(in: CharacterSet(charactersIn: "; \n"))
        let upper = text.uppercased()
        func entity(_ e: [String: Any]) -> (Int, Any?) {
            var e = e
            e["statementText"] = text + ";"
            e["warnings"] = [Any]()
            return (200, [e])
        }
        let fields: [[String: Any]] = [
            ["name": "ID", "schema": ["type": "STRING"], "type": "KEY"], ["name": "AMOUNT", "schema": ["type": "DOUBLE"]],
        ]
        let orders: [String: Any] = [
            "name": "ORDERS", "type": "STREAM", "topic": "orders", "keyFormat": "KAFKA", "valueFormat": "JSON", "fields": fields,
            "readQueries": [["id": "CSAS_ORDERS_JSON_1"]], "writeQueries": [],
        ]
        switch upper {
        case "SHOW STREAMS":
            return entity([
                "@type": "streams",
                "streams": [["type": "STREAM", "name": "ORDERS", "topic": "orders", "keyFormat": "KAFKA", "valueFormat": "JSON", "isWindowed": false]],
            ])
        case "SHOW TABLES":
            return entity([
                "@type": "tables",
                "tables": [["type": "TABLE", "name": "TOTALS", "topic": "TOTALS", "keyFormat": "KAFKA", "valueFormat": "JSON", "isWindowed": false]],
            ])
        case "SHOW STREAMS EXTENDED":
            return entity(["@type": "source_descriptions", "sourceDescriptions": [orders]])
        case "SHOW TABLES EXTENDED":
            return entity(["@type": "source_descriptions", "sourceDescriptions": [Any]()])
        case "SHOW QUERIES":
            let list = lock.withLock { queries }
            return entity([
                "@type": "queries",
                "queries": list.map {
                    [
                        "id": $0, "queryType": "PERSISTENT", "state": "RUNNING", "sinks": ["ORDERS_JSON"], "sinkKafkaTopics": ["orders_json"],
                        "queryString": "CREATE STREAM ORDERS_JSON AS SELECT * FROM ORDERS;",
                    ]
                },
            ])
        case "SHOW TOPICS":
            return entity(["@type": "kafka_topics", "topics": [["name": "orders", "replicaInfo": [1, 1, 1]]]])
        case "DESCRIBE ORDERS":
            return entity(["@type": "sourceDescription", "sourceDescription": orders])
        default:
            if upper.hasPrefix("TERMINATE ") {
                let id = String(text.dropFirst("TERMINATE ".count))
                let found = lock.withLock { () -> Bool in
                    guard let at = queries.firstIndex(where: { $0.caseInsensitiveCompare(id) == .orderedSame }) else { return false }
                    queries.remove(at: at)
                    return true
                }
                guard found else {
                    return (400, ["@type": "statement_error", "error_code": 40001, "message": "Unknown queryId: \(id)", "statementText": text, "entities": []])
                }
                return entity(["@type": "currentStatus", "commandStatus": ["status": "SUCCESS", "message": "Query terminated."]])
            }
            return (400, ["@type": "statement_error", "error_code": 40001, "message": "line 1:1: Syntax Error", "statementText": text, "entities": []])
        }
    }

    /// `/query`: the header, then rows a line each; a pull query ends,
    /// a push query waits for the client to close.
    private func query(_ text: String, on connection: NWConnection) {
        let push = text.uppercased().contains("EMIT CHANGES")
        guard text.uppercased().range(of: #"FROM (ORDERS|TOTALS)\b"#, options: .regularExpression) != nil else {
            return respond(connection, 400, ["@type": "statement_error", "error_code": 40001, "message": "ORDERS2 does not exist.", "entities": []])
        }
        var lines = [#"[{"header":{"queryId":"transient_1","schema":"`ID` STRING KEY, `AMOUNT` DOUBLE"}},"#]
        let count = push ? pushRows : 3
        for i in 0..<count { lines.append(#"{"row":{"columns":["o-\#(i)",\#(i).5]}},"#) }
        if !push { lines.append(#"{"finalMessage":"Query Completed"}]"#) }
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.ksql.v1+json\r\nTransfer-Encoding: chunked\r\n\r\n"
        var out = Data(head.utf8)
        for line in lines {
            let data = Data((line + "\n").utf8)
            out.append(Data((String(data.count, radix: 16) + "\r\n").utf8))
            out.append(data)
            out.append(Data("\r\n".utf8))
        }
        if !push {
            out.append(Data("0\r\n\r\n".utf8))
            return connection.send(content: out, completion: .contentProcessed { _ in connection.cancel() })
        }
        connection.send(content: out, completion: .contentProcessed { _ in })
        // The client closes it: counted when the connection ends.
        connection.receive(minimumIncompleteLength: 1, maximumLength: 1024) { [weak self] _, _, _, _ in
            self?.lock.withLock { self?.closed += 1 }
            connection.cancel()
        }
    }
}
#endif
