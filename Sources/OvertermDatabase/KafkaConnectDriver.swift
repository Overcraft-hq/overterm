import Foundation

/// What Kafka Connect's and ksqlDB's drivers share: their REST API over
/// `HTTPDriverTransport` (TLS as the connection's mode, a proxy's path),
/// Basic auth when a user is set — the password from the keychain, never
/// kept anywhere else — and a broker's port said as one.
package struct KafkaREST: Sendable {
    package let config: DatabaseConnection
    private let password: String?
    package let http: HTTPDriverTransport

    package init(_ connection: DatabaseConnection, password: String?, timeout: TimeInterval = 60) {
        config = connection
        self.password = password
        http = HTTPDriverTransport(connection, timeout: timeout)
    }

    package func request(_ method: String, _ path: String, query: [(String, String)] = [], body: Any? = nil, accept: String = "application/json")
        throws -> URLRequest
    {
        guard let url = http.url(path, query) else { throw DatabaseError.failed("\(path) isn't a valid address.") }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue(accept, forHTTPHeaderField: "Accept")
        if !config.user.isEmpty || !(password ?? "").isEmpty {
            request.setValue("Basic " + Data("\(config.user):\(password ?? "")".utf8).base64EncodedString(), forHTTPHeaderField: "Authorization")
        }
        if let body {
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONSerialization.data(withJSONObject: body, options: [.withoutEscapingSlashes])
        }
        return request
    }

    /// The answer and its status; a failure to reach the server said as one.
    package func send(_ request: URLRequest) async throws -> (Data, Int) {
        do {
            let (data, response) = try await http.send(request)
            if response.statusCode == 401 {
                throw DatabaseError.failed(
                    "\(config.kind.title) refused \(config.user.isEmpty ? "the request — it wants a user and a password" : config.user) (401).")
            }
            return (data, response.statusCode)
        } catch let error as DatabaseError {
            // A broker's port answers HTTP with Kafka's protocol, then closes.
            if let port = request.url?.port, [9092, 9093, 9094, 29092].contains(port) {
                throw DatabaseError.failed(
                    "\(port) is a Kafka broker's port — \(config.kind.title)'s REST API is on \(config.kind.defaultPort ?? 0) unless it was moved.")
            }
            throw error
        }
    }

    package func close() { http.close() }
}

/// Kafka Connect over its REST API (8083): its connectors, their status,
/// tasks and errors, their configs (secret-looking values masked as they
/// are read), the plugins installed; created, changed, paused, resumed,
/// restarted and deleted from the console (`ConnectText`); an UPDATE's
/// keys laid over the config read just before it (`ConnectText.merged`),
/// a REPLACE the whole of it. A read-only
/// connection refuses every write before it is sent; the tree is
/// `connectors` (a connector's tasks below it) and `plugins`.
package actor KafkaConnectDriver: DatabaseDriver {
    package let config: DatabaseConnection
    private let rest: KafkaREST

    package init(_ connection: DatabaseConnection, password: String?) {
        config = connection
        rest = KafkaREST(connection, password: password)
    }

    /// GET, else what Connect said; a 404 as nil.
    private func call(_ method: String, _ path: String, query: [(String, String)] = [], body: Any? = nil) async throws -> (Data, Int) {
        let (data, status) = try await rest.send(try rest.request(method, path, query: query, body: body))
        guard (200..<300).contains(status) || status == 404 else { throw DatabaseError.failed(ConnectText.said(data, status: status)) }
        return (data, status)
    }

    private func path(_ connector: String) -> String {
        "/connectors/" + (connector.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~"))) ?? connector)
    }

    // MARK: DatabaseDriver

    package func connect() async throws {
        let (data, status) = try await call("GET", "/")
        guard status == 200, let info = try? JSONSerialization.jsonObject(with: data) as? [String: Any], info["version"] != nil else {
            throw DatabaseError.failed(
                "No Kafka Connect at \(config.host):\(config.port ?? 8083) — its REST API answers GET / with its version.")
        }
        // ksqlDB answers / too — with a redirect to its own pages, not this.
        guard info["kafka_cluster_id"] != nil || info["commit"] != nil else {
            throw DatabaseError.failed("\(config.host):\(config.port ?? 8083) answers, but not as Kafka Connect does.")
        }
    }

    package func close() async { rest.close() }

    package func execute(_ text: String, limit: Int) async throws -> QueryResult {
        let statement = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !statement.isEmpty else { throw DatabaseError.failed("No statement.") }
        let command: ConnectText.Command
        do {
            command = try ConnectText.parse(statement)
        } catch let problem as ConnectText.Problem {
            throw DatabaseError.failed(problem.message)
        }
        if config.readOnly, command.writes { throw DatabaseError.readOnly(ConnectText.verb(of: statement)) }
        let started = Date()
        var result: QueryResult
        do {
            result = try await run(command, limit: limit)
        } catch let problem as ConnectText.Problem {
            throw DatabaseError.failed(problem.message)
        }
        if result.rows.count > limit {
            result.rows = Array(result.rows.prefix(limit))
            result.truncated = true
        }
        result.duration = Date().timeIntervalSince(started)
        return result
    }

    /// A connector's config as Connect keeps it — unmasked, for a merge or
    /// a diff inside the driver, never shown.
    private func currentConfig(_ name: String, for verb: String) async throws -> [String: String] {
        let (data, status) = try await call("GET", path(name) + "/config")
        if status == 404 { throw DatabaseError.failed("There's no connector \(name) — \(verb) changes one; CREATE or REPLACE makes it.") }
        return try configStrings(data)
    }

    private func configStrings(_ data: Data) throws -> [String: String] {
        guard let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
            throw DatabaseError.failed("Kafka Connect's config answered no object.")
        }
        return object.compactMapValues { HTTPDriverTransport.text($0) }
    }

    private func missing(_ status: Int, _ connector: String) throws {
        if status == 404 { throw DatabaseError.failed("There's no connector \(connector).") }
    }

    private func run(_ command: ConnectText.Command, limit: Int) async throws -> QueryResult {
        switch command {
        case .info:
            return try ConnectText.info(try await call("GET", "/").0)
        case .connectors:
            let (data, _) = try await call("GET", "/connectors", query: [("expand", "status"), ("expand", "info")])
            let all = try ConnectText.connectors(data)
            var result = ConnectText.connectorRows(all)
            let failing = all.filter { $0.firstError != nil }.count
            result.message = "\(all.count) connector\(all.count == 1 ? "" : "s")" + (failing > 0 ? ", \(failing) with a failure — STATUS shows its trace." : ".")
            return result
        case .status(let name):
            let (data, status) = try await call("GET", path(name) + "/status")
            if status == 404 {
                // Just made, a connector is listed a moment before its status is.
                let (_, exists) = try await call("GET", path(name))
                try missing(exists, name)
                return ConnectText.starting(name)
            }
            return try ConnectText.status(data)
        case .config(let name):
            let (data, status) = try await call("GET", path(name) + "/config")
            try missing(status, name)
            return try ConnectText.config(data)
        case .plugins:
            return try ConnectText.plugins(try await call("GET", "/connector-plugins").0)
        case .create(let name, let config):
            let (data, status) = try await call("POST", "/connectors", body: ["name": name, "config": config])
            if status == 404 { throw DatabaseError.failed(ConnectText.said(data, status: status)) }
            let tasks = ((try? JSONSerialization.jsonObject(with: data)) as? [String: Any])?["tasks"] as? [Any]
            return QueryResult(affected: 1, message: "Created connector \(name)\(tasks.map { " (\($0.count) tasks so far)" } ?? "") — STATUS \(ConnectText.quoted(name)) shows how it starts.")
        case .update(let name, let set, let remove):
            let current = try await currentConfig(name, for: "UPDATE")
            let config = ConnectText.merged(current, set: set, remove: remove)
            let changed = ConnectText.changes(from: current, to: config, connector: name).rows.count
            guard changed > 0 else { return QueryResult(message: "Nothing changes: \(name)'s config already says so — nothing was sent.") }
            _ = try await call("PUT", path(name) + "/config", body: config)
            return QueryResult(
                affected: 1, message: "Changed \(changed) key\(changed == 1 ? "" : "s") of \(name)'s config, the rest kept; its tasks restart with it.")
        case .replace(let name, let config):
            let (_, status) = try await call("PUT", path(name) + "/config", body: config)
            return QueryResult(
                affected: 1, message: status == 201 ? "There was no \(name): it is created with this config." : "Replaced \(name)'s config; its tasks restart with it.")
        case .diff(.update(let name, let set, let remove)):
            let current = try await currentConfig(name, for: "UPDATE")
            return ConnectText.changes(from: current, to: ConnectText.merged(current, set: set, remove: remove), connector: name)
        case .diff(.replace(let name, let config)):
            let (data, status) = try await call("GET", path(name) + "/config")
            let current = status == 404 ? [:] : try configStrings(data)
            var result = ConnectText.changes(from: current, to: config, connector: name)
            if status == 404 { result.message = "There's no connector \(name): REPLACE creates it with this config." }
            return result
        case .diff:
            throw DatabaseError.failed("DIFF takes an UPDATE or a REPLACE.")
        case .pause(let name):
            let (_, status) = try await call("PUT", path(name) + "/pause")
            try missing(status, name)
            return QueryResult(affected: 1, message: "Pausing \(name): its tasks stop until RESUME.")
        case .resume(let name):
            let (_, status) = try await call("PUT", path(name) + "/resume")
            try missing(status, name)
            return QueryResult(affected: 1, message: "Resuming \(name).")
        case .restart(let name, let task?, _):
            let (_, status) = try await call("POST", path(name) + "/tasks/\(task)/restart")
            if status == 404 { throw DatabaseError.failed("\(name) has no task \(task) — or there's no connector \(name).") }
            return QueryResult(affected: 1, message: "Restarted task \(task) of \(name).")
        case .restart(let name, nil, let onlyFailed):
            let (_, status) = try await call(
                "POST", path(name) + "/restart", query: [("includeTasks", "true"), ("onlyFailed", onlyFailed ? "true" : "false")])
            try missing(status, name)
            return QueryResult(affected: 1, message: onlyFailed ? "Restarting \(name)'s failed parts." : "Restarting \(name) and its tasks.")
        case .delete(let name):
            let (_, status) = try await call("DELETE", path(name))
            try missing(status, name)
            return QueryResult(affected: 1, message: "Deleted connector \(name).")
        }
    }

    // MARK: The catalog

    package func schemas() async throws -> [String] { [ConnectText.connectorsSchema, ConnectText.pluginsSchema] }

    private func connectors() async throws -> [ConnectText.Connector] {
        try ConnectText.connectors(try await call("GET", "/connectors", query: [("expand", "status")]).0)
    }

    package func tables(in schema: String) async throws -> [CatalogTable] {
        switch schema {
        case ConnectText.connectorsSchema:
            return try await connectors().map { CatalogTable(schema: schema, name: $0.name, detail: $0.detail) }
        case ConnectText.pluginsSchema:
            return try ConnectText.pluginTables(try await call("GET", "/connector-plugins").0)
        default:
            return []
        }
    }

    /// A connector's tasks, each with its state.
    package func columns(in schema: String) async throws -> [CatalogColumn] {
        guard schema == ConnectText.connectorsSchema else { return [] }
        return try await connectors().flatMap { c in
            c.tasks.map { CatalogColumn(table: c.name, name: "task \($0.id)", type: $0.state + ($0.worker.map { " · \($0)" } ?? "")) }
        }
    }
}
