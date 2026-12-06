import Foundation

/// ksqlDB over its REST API (8088): statements to `/ksql`, queries to
/// `/query` read a line at a time — a pull query to its end, a push query
/// (`EMIT CHANGES`, `PRINT`) for `KsqlText.pushSeconds` or the row limit,
/// then closed, which ends it on the server. A read-only connection
/// refuses anything but SHOW, LIST, DESCRIBE, EXPLAIN, SELECT and PRINT
/// before it is sent. The tree is `streams`, `tables` (their columns
/// below them), `queries` and `topics`.
package actor KsqlDBDriver: DatabaseCancelling {
    package let config: DatabaseConnection
    private let rest: KafkaREST
    /// How long a push query is read; tests shorten it.
    package var pushWindow: TimeInterval = KsqlText.pushSeconds

    package init(_ connection: DatabaseConnection, password: String?) {
        config = connection
        // A pull query over a big table may take a while; a push query's own clock is `pushWindow`.
        rest = KafkaREST(connection, password: password, timeout: 120)
    }

    package func setPushWindow(_ seconds: TimeInterval) { pushWindow = seconds }

    /// Stop (DB-U3): nothing more to ask — the `/query` stream closes when
    /// the waiting stops, and ksqlDB ends the query with its connection.
    package nonisolated func cancelRunning() async throws {}
    /// A push query is a stream: ksqlDB ends it when its connection closes,
    /// which stopping the wait does — nothing more is sent.
    package static var stopsWhenClosed: Bool { true }

    private static let accept = "application/vnd.ksql.v1+json"

    /// One statement to `/ksql`, its answer read.
    private func ksql(_ statement: String) async throws -> Data {
        let body: [String: Any] = ["ksql": KsqlText.body(statement) + ";", "streamsProperties": [String: Any]()]
        let (data, status) = try await rest.send(try rest.request("POST", "/ksql", body: body, accept: Self.accept))
        guard (200..<300).contains(status) else {
            if status == 404 { throw DatabaseError.failed("No ksqlDB at \(config.host):\(config.port ?? 8088) — its REST API answers POST /ksql.") }
            throw DatabaseError.failed(KsqlText.said(data, status: status))
        }
        return data
    }

    // MARK: DatabaseDriver

    package func connect() async throws {
        let (data, status) = try await rest.send(try rest.request("GET", "/info", accept: Self.accept))
        guard status == 200, let info = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["KsqlServerInfo"] as? [String: Any]
        else {
            throw DatabaseError.failed("No ksqlDB at \(config.host):\(config.port ?? 8088) — its REST API answers GET /info with KsqlServerInfo.")
        }
        if let state = info["serverStatus"] as? String, state != "RUNNING" {
            throw DatabaseError.failed("ksqlDB at \(config.host) is \(state.lowercased()), not running yet.")
        }
    }

    package func close() async { rest.close() }

    package func execute(_ text: String, limit: Int) async throws -> QueryResult {
        let statement = KsqlText.body(text)
        guard !statement.isEmpty else { throw DatabaseError.failed("No statement.") }
        if config.readOnly, !KsqlText.onlyReads(statement) { throw DatabaseError.readOnly(KsqlText.verb(of: statement)) }
        let started = Date()
        var result: QueryResult
        do {
            if KsqlText.isQuery(statement) {
                result = try await query(statement, limit: max(limit, 1))
            } else {
                result = try KsqlText.result(try await ksql(statement))
                if result.rows.count > limit {
                    result.rows = Array(result.rows.prefix(limit))
                    result.truncated = true
                }
            }
        } catch let problem as KsqlText.Problem {
            throw DatabaseError.failed(problem.message)
        }
        result.duration = Date().timeIntervalSince(started)
        return result
    }

    /// What a query's lines gave, gathered as they come.
    private final class Gathered: @unchecked Sendable {
        private let lock = NSLock()
        private var _columns: [String] = []
        private var _types: [String] = []
        private var _rows: [[String?]] = []
        private var _end: String?
        private var _error: String?
        private var _failure: (Data, Int)?
        let limit: Int

        init(limit: Int) { self.limit = limit }

        /// Takes a line; true when no more are wanted.
        func take(_ line: KsqlText.QueryLine) -> Bool {
            lock.withLock {
                switch line {
                case .header(_, let columns, let types):
                    _columns = columns
                    _types = types
                case .row(let values):
                    _rows.append(values)
                case .text(let text):
                    if _columns.isEmpty {
                        _columns = ["record"]
                        _types = ["string"]
                    }
                    _rows.append([text])
                case .end(let message):
                    _end = message
                    return true
                case .error(let message):
                    _error = message
                    return true
                }
                return _rows.count >= limit
            }
        }

        func fail(_ data: Data, _ status: Int) { lock.withLock { _failure = (data, status) } }

        var snapshot: (columns: [String], types: [String], rows: [[String?]], end: String?, error: String?, failure: (Data, Int)?) {
            lock.withLock { (_columns, _types, _rows, _end, _error, _failure) }
        }
    }

    private func query(_ statement: String, limit: Int) async throws -> QueryResult {
        let body: [String: Any] = ["ksql": statement + ";", "streamsProperties": [String: Any]()]
        let request = try rest.request("POST", "/query", body: body, accept: Self.accept)
        let session = rest.http.session
        let gathered = Gathered(limit: limit)
        let push = KsqlText.isPush(statement)
        let window = pushWindow
        var timedOut = false
        do {
            timedOut = try await withThrowingTaskGroup(of: Bool.self) { group in
                group.addTask {
                    let (bytes, response) = try await session.bytes(for: request)
                    let status = (response as? HTTPURLResponse)?.statusCode ?? 0
                    guard status == 200 else {
                        var data = Data()
                        for try await byte in bytes {
                            data.append(byte)
                            if data.count > 100_000 { break }
                        }
                        gathered.fail(data, status)
                        return false
                    }
                    for try await line in bytes.lines {
                        if let parsed = KsqlText.queryLine(line), gathered.take(parsed) { break }
                    }
                    return false
                }
                if push {
                    group.addTask {
                        try await Task.sleep(nanoseconds: UInt64(window * 1_000_000_000))
                        return true
                    }
                }
                let first = try await group.next() ?? false
                // The other's reading closed: ksqlDB ends a query whose connection closes.
                group.cancelAll()
                return first
            }
        } catch is CancellationError {
            // Stopped: what came so far is the answer.
        } catch let error as URLError where error.code == .cancelled {
        } catch let error as DatabaseError {
            throw error
        } catch {
            throw HTTPDriverTransport.unreachable(error, kind: config.kind, url: request.url)
        }
        let got = gathered.snapshot
        if let (data, status) = got.failure {
            if status == 401 { throw DatabaseError.failed("ksqlDB refused \(config.user.isEmpty ? "the request" : config.user) (401).") }
            throw DatabaseError.failed(KsqlText.said(data, status: status))
        }
        if let error = got.error, got.rows.isEmpty { throw DatabaseError.failed(error) }
        var result = QueryResult(columns: got.columns.isEmpty ? ["row"] : got.columns, types: got.types, rows: got.rows)
        let n = got.rows.count
        let rows = "\(n) row\(n == 1 ? "" : "s")"
        if let error = got.error {
            result.message = "\(rows), then: \(error)"
        } else if n >= limit, got.end == nil {
            result.truncated = true
            result.message = push ? "\(rows) — the row limit; the push query is closed." : nil
        } else if timedOut {
            result.message = "\(rows) in \(Int(window)) s — a push query runs until stopped; it is closed now (LIMIT n ends it sooner)."
        } else if Task.isCancelled {
            result.message = "Stopped after \(rows)."
        } else if let end = got.end, push {
            result.message = "\(rows) — \(end)."
        }
        return result
    }

    // MARK: The catalog

    package func schemas() async throws -> [String] {
        [KsqlText.streamsSchema, KsqlText.tablesSchema, KsqlText.queriesSchema, KsqlText.topicsSchema]
    }

    package func tables(in schema: String) async throws -> [CatalogTable] {
        switch schema {
        case KsqlText.streamsSchema: try KsqlText.sourceTables(try await ksql("SHOW STREAMS"), schema: schema)
        case KsqlText.tablesSchema: try KsqlText.sourceTables(try await ksql("SHOW TABLES"), schema: schema)
        case KsqlText.queriesSchema: try KsqlText.queryTables(try await ksql("SHOW QUERIES"))
        case KsqlText.topicsSchema: try KsqlText.topicTables(try await ksql("SHOW TOPICS"))
        default: []
        }
    }

    package func columns(in schema: String) async throws -> [CatalogColumn] {
        switch schema {
        case KsqlText.streamsSchema: try KsqlText.sourceColumns(try await ksql("SHOW STREAMS EXTENDED"))
        case KsqlText.tablesSchema: try KsqlText.sourceColumns(try await ksql("SHOW TABLES EXTENDED"))
        default: []
        }
    }
}
