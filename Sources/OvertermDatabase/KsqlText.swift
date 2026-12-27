import Foundation

/// ksqlDB's console: ksqlDB's own statements, ended by `;` as SQL's are
/// (`SQLText` splits them), sent to its REST API — a query (`SELECT`,
/// `PRINT`) to `/query`, whose rows come a line at a time, everything
/// else to `/ksql`. Pure — the language and the answers read.
///
/// A pull query ends by itself; a push query (`EMIT CHANGES`, `PRINT`)
/// runs until it is stopped: the console reads it for at most
/// `pushSeconds` and the row limit, then closes it (ksqlDB ends a query
/// whose connection closes), and Stop ends it sooner. Only SHOW, LIST,
/// DESCRIBE, EXPLAIN, SELECT and PRINT read; anything else — CREATE,
/// DROP, INSERT, TERMINATE… — is a write: refused on a read-only
/// connection, asked of an agent.
package enum KsqlText: KindConsoleText {
    package static let completesSQL = true
    /// The tree's folders.
    package static let streamsSchema = "streams"
    package static let tablesSchema = "tables"
    package static let queriesSchema = "queries"
    package static let topicsSchema = "topics"
    /// How long a push query is read before it is closed.
    package static let pushSeconds: TimeInterval = 30

    package static let readVerbs: Set<String> = ["SHOW", "LIST", "DESCRIBE", "EXPLAIN", "SELECT", "PRINT"]

    package static let help = """
        -- ksqlDB — statements end with ;
        --   SHOW STREAMS;  SHOW TABLES;  SHOW QUERIES;  SHOW TOPICS;  SHOW PROPERTIES;
        --   DESCRIBE <stream or table>;            its columns, formats, the queries reading and writing it
        --   SELECT * FROM <table> WHERE …;         a pull query: what it holds now
        --   SELECT * FROM <stream> EMIT CHANGES;   a push query: rows as they come — read for 30 s
        --                                          or the row limit, then closed; Stop ends it sooner
        --   PRINT '<topic>' FROM BEGINNING LIMIT 10;
        --   TERMINATE <query id>;  CREATE …;  DROP …;  INSERT …;   writes: refused on a read-only connection

        """

    // MARK: Statements

    package static func statements(in text: String) -> [NSRange] { SQLText.statements(in: text) }

    /// The statement without the comments before it, nor its `;`.
    package static func body(_ statement: String) -> String {
        var lines = statement.components(separatedBy: "\n")
        while let first = lines.first, first.trimmingCharacters(in: .whitespaces).hasPrefix("--") || first.trimmingCharacters(in: .whitespaces).isEmpty {
            lines.removeFirst()
        }
        var text = lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        while text.hasSuffix(";") { text = String(text.dropLast()).trimmingCharacters(in: .whitespacesAndNewlines) }
        return text
    }

    private static func words(_ statement: String, _ count: Int) -> [String] {
        Array(body(statement).split(whereSeparator: { $0.isWhitespace }).prefix(count).map { String($0) })
    }

    /// The first word — two for CREATE, DROP and SHOW (CREATE STREAM, DROP TABLE, SHOW QUERIES).
    package static func verb(of statement: String) -> String {
        let first = words(statement, 3).map { $0.uppercased() }
        guard let verb = first.first else { return "" }
        if ["CREATE", "DROP", "SHOW", "LIST"].contains(verb), first.count > 1 {
            // CREATE OR REPLACE STREAM: the kind is the fourth word; keep it short.
            return first[1] == "OR" ? "CREATE OR REPLACE" : "\(verb) \(first[1])"
        }
        return verb
    }

    package static func onlyReads(_ statement: String) -> Bool {
        guard let first = words(statement, 1).first?.uppercased() else { return false }
        return readVerbs.contains(first)
    }

    /// An agent reads what a person may read on a read-only connection, a
    /// statement at a time: the server runs all it is sent.
    package static func agentReads(_ statement: String) -> Bool {
        onlyReads(statement) && SQLText.isOne(SQLText.agentText(statement))
    }

    /// A query: its rows come from `/query`, a line at a time.
    package static func isQuery(_ statement: String) -> Bool {
        let first = words(statement, 1).first?.uppercased()
        return first == "SELECT" || first == "PRINT"
    }

    /// A push query: it runs until it is closed.
    package static func isPush(_ statement: String) -> Bool {
        let upper = body(statement).uppercased()
        return upper.hasPrefix("PRINT") || upper.range(of: #"EMIT\s+CHANGES"#, options: .regularExpression) != nil
    }

    package static func danger(of statement: String) -> String? {
        let upper = words(statement, 8).map { $0.uppercased() }
        guard let first = upper.first else { return nil }
        if first == "TERMINATE" {
            let id = words(statement, 2).dropFirst().first ?? "the query"
            return id.uppercased() == "ALL"
                ? "TERMINATE ALL stops every persistent query: nothing they write is written until each is made again."
                : "TERMINATE stops the persistent query \(id): what it writes stops being written until it is made again."
        }
        if first == "DROP" {
            let deletesTopic = body(statement).uppercased().range(of: #"DELETE\s+TOPIC"#, options: .regularExpression) != nil
            return deletesTopic
                ? "DROP … DELETE TOPIC removes it and its Kafka topic — every message in it, which can't be had back."
                : "DROP removes the stream or table from ksqlDB (its topic stays); a query writing it must be terminated first."
        }
        return nil
    }

    /// What a statement is about: the stream or table after FROM, DESCRIBE's, PRINT's topic, TERMINATE's query.
    package static func subject(of statement: String) -> String? {
        let all = body(statement).split(whereSeparator: { $0.isWhitespace }).map(String.init)
        let upper = all.map { $0.uppercased() }
        func after(_ word: String) -> String? {
            guard let at = upper.firstIndex(of: word), at + 1 < all.count else { return nil }
            return all[at + 1].trimmingCharacters(in: CharacterSet(charactersIn: "'`\";,"))
        }
        switch upper.first {
        case "SELECT": return after("FROM")
        case "DESCRIBE": return upper.count > 1 && upper[1] == "EXTENDED" ? after("EXTENDED") : after("DESCRIBE")
        case "PRINT": return after("PRINT")
        case "TERMINATE", "EXPLAIN": return all.count > 1 ? all[1].trimmingCharacters(in: CharacterSet(charactersIn: ";")) : nil
        default: return nil
        }
    }

    /// What the panel's "Select Top" runs for a tree's row.
    package static func browse(_ table: CatalogTable, limit: Int) -> String? {
        switch table.schema {
        case streamsSchema: "SELECT * FROM \(identifier(table.name)) EMIT CHANGES LIMIT \(limit);"
        case tablesSchema: "SELECT * FROM \(identifier(table.name)) LIMIT \(limit);"
        case queriesSchema: "EXPLAIN \(table.name);"
        case topicsSchema: "PRINT '\(table.name.replacingOccurrences(of: "'", with: "''", options: .literal))' FROM BEGINNING LIMIT \(min(limit, 100));"
        default: nil
        }
    }

    /// The folder's SHOW.
    package static func show(_ schema: String) -> String? {
        [streamsSchema, tablesSchema, queriesSchema, topicsSchema].contains(schema) ? "SHOW \(schema.uppercased());" : nil
    }

    /// The tree's menu item for `browse`.
    package static func browseTitle(_ table: CatalogTable) -> String {
        switch table.schema {
        case streamsSchema: "Push Query (\(Int(pushSeconds)) s, 100 rows)"
        case tablesSchema: "Pull Query (100 rows)"
        case queriesSchema: "Explain"
        default: "Print 100 from the Beginning"
        }
    }

    /// A name as ksqlDB reads it: bare when it is an upper-case word, else in backticks.
    package static func identifier(_ name: String) -> String {
        name.range(of: #"^[A-Z_][A-Z0-9_]*$"#, options: .regularExpression) != nil ? name : "`" + name.replacingOccurrences(of: "`", with: "``", options: .literal) + "`"
    }

    // MARK: /ksql's answers

    package struct Problem: Error, Equatable {
        package let message: String
    }

    private static func json(_ data: Data) throws -> Any {
        do {
            return try JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
        } catch {
            throw Problem(message: "ksqlDB's answer wasn't JSON: \(String(decoding: data.prefix(200), as: UTF8.self))")
        }
    }

    private static func text(_ value: Any?) -> String? { HTTPDriverTransport.text(value) }

    /// `/ksql`'s answer — a list of one entity a statement — as rows: each
    /// `@type` it has its own columns, the rest as keys and values.
    package static func result(_ data: Data) throws -> QueryResult {
        let answer = try json(data)
        let entities = (answer as? [[String: Any]]) ?? (answer as? [String: Any]).map { [$0] } ?? []
        guard let entity = entities.last else { return QueryResult(message: "Done.") }
        var result = try self.entity(entity)
        let warnings = entities.flatMap { ($0["warnings"] as? [[String: Any]] ?? []).compactMap { $0["message"] as? String } }
        if !warnings.isEmpty { result.message = ([result.message].compactMap { $0 } + warnings).joined(separator: " ") }
        return result
    }

    private static func entity(_ entity: [String: Any]) throws -> QueryResult {
        let type = entity["@type"] as? String ?? ""
        switch type {
        case "statement_error", "generic_error":
            throw Problem(message: entity["message"] as? String ?? "ksqlDB refused it.")
        case "streams", "tables":
            let sources = entity[type] as? [[String: Any]] ?? []
            return QueryResult(
                columns: ["name", "topic", "key format", "value format", "windowed"], types: Array(repeating: "string", count: 5),
                rows: sources.map { [text($0["name"]), text($0["topic"]), text($0["keyFormat"]), text($0["valueFormat"]), text($0["isWindowed"])] }
                    .sorted { ($0[0] ?? "") < ($1[0] ?? "") })
        case "queries":
            let queries = entity["queries"] as? [[String: Any]] ?? []
            return QueryResult(
                columns: ["id", "type", "state", "sinks", "sink topics", "query"], types: Array(repeating: "string", count: 6),
                rows: queries.map { q in
                    [
                        text(q["id"]), text(q["queryType"]), text(q["state"]) ?? stateCount(q["statusCount"]),
                        (q["sinks"] as? [String])?.joined(separator: ", "), (q["sinkKafkaTopics"] as? [String])?.joined(separator: ", "),
                        text(q["queryString"]),
                    ]
                })
        case "kafka_topics", "kafka_topics_extended":
            let topics = entity["topics"] as? [[String: Any]] ?? []
            return QueryResult(
                columns: ["topic", "partitions", "replicas"], types: ["string", "int", "string"],
                rows: topics.map { t in
                    let replicas = (t["replicaInfo"] as? [Any])?.compactMap { text($0) } ?? []
                    return [text(t["name"]), "\(replicas.count)", replicas.joined(separator: ", ")]
                }.sorted { ($0[0] ?? "") < ($1[0] ?? "") })
        case "properties":
            let properties = entity["properties"] as? [[String: Any]] ?? []
            return QueryResult(
                columns: ["property", "scope", "value"], types: ["string", "string", "string"],
                rows: properties.map { p in
                    let name = text(p["name"]) ?? ""
                    return [name, text(p["scope"]), text(p["value"]).map { Secrets.isSecretColumn(name) ? Secrets.mask($0) : Secrets.maskURL($0) }]
                })
        case "sourceDescription":
            return describe(entity["sourceDescription"] as? [String: Any] ?? [:])
        case "queryDescription":
            let q = entity["queryDescription"] as? [String: Any] ?? [:]
            let fields = (q["fields"] as? [[String: Any]] ?? []).map(field)
            return QueryResult(
                columns: ["column", "type", "key"], types: ["string", "string", "string"], rows: fields,
                message: [
                    text(q["id"]).map { "Query \($0)" }, text(q["state"]), text(q["statementText"]),
                    (q["sources"] as? [String]).map { "reads " + $0.joined(separator: ", ") },
                    (q["sinks"] as? [String]).map { "writes " + $0.joined(separator: ", ") },
                ].compactMap { $0 }.joined(separator: " · "))
        case "currentStatus":
            let status = entity["commandStatus"] as? [String: Any] ?? [:]
            return QueryResult(message: text(status["message"]) ?? text(status["status"]) ?? "Done.")
        case "function_names":
            let functions = entity["functions"] as? [[String: Any]] ?? []
            return QueryResult(
                columns: ["function", "category", "type"], types: ["string", "string", "string"],
                rows: functions.map { [text($0["name"]), text($0["category"]), text($0["type"])] })
        default:
            let keys = entity.keys.filter { !["@type", "statementText", "warnings"].contains($0) }.sorted()
            return QueryResult(columns: ["key", "value"], types: ["string", "string"], rows: keys.map { [$0, text(entity[$0])] })
        }
    }

    private static func stateCount(_ value: Any?) -> String? {
        guard let counts = value as? [String: Any], !counts.isEmpty else { return nil }
        return counts.keys.sorted().map { "\($0) \(text(counts[$0]) ?? "")" }.joined(separator: ", ")
    }

    private static func field(_ field: [String: Any]) -> [String?] {
        let schema = field["schema"] as? [String: Any]
        let key = (field["type"] as? String).map { $0 == "KEY" ? "key" : "" } ?? ""
        return [text(field["name"]), text(schema?["type"]), key]
    }

    /// DESCRIBE: its columns as rows, the rest said.
    private static func describe(_ source: [String: Any]) -> QueryResult {
        let fields = (source["fields"] as? [[String: Any]] ?? []).map(field)
        let reads = (source["readQueries"] as? [[String: Any]] ?? []).compactMap { $0["id"] as? String }
        let writes = (source["writeQueries"] as? [[String: Any]] ?? []).compactMap { $0["id"] as? String }
        var said = "\(text(source["type"]) ?? "SOURCE") \(text(source["name"]) ?? "")"
        if let topic = text(source["topic"]) { said += " on topic \(topic)" }
        let formats = [text(source["keyFormat"]), text(source["valueFormat"])].compactMap { $0 }
        if !formats.isEmpty { said += " (key \(formats.first!)\(formats.count > 1 ? ", value \(formats[1])" : ""))" }
        if !reads.isEmpty { said += "; read by \(reads.joined(separator: ", "))" }
        if !writes.isEmpty { said += "; written by \(writes.joined(separator: ", "))" }
        return QueryResult(columns: ["column", "type", "key"], types: ["string", "string", "string"], rows: fields, message: said + ".")
    }

    /// SHOW STREAMS/TABLES as the tree's rows.
    package static func sourceTables(_ data: Data, schema: String) throws -> [CatalogTable] {
        try result(data).rows.compactMap { row in
            guard let name = row[0] ?? nil else { return nil }
            let detail = [row[1] ?? nil, row[3] ?? nil].compactMap { $0 }.joined(separator: " · ")
            return CatalogTable(schema: schema, name: name, isView: schema == tablesSchema, detail: detail.isEmpty ? nil : detail)
        }
    }

    package static func queryTables(_ data: Data) throws -> [CatalogTable] {
        try result(data).rows.compactMap { row in
            guard let id = row[0] ?? nil else { return nil }
            let detail = [row[2] ?? nil, row[3].flatMap { $0 }.map { "→ \($0)" }].compactMap { $0 }.joined(separator: " ")
            return CatalogTable(schema: queriesSchema, name: id, detail: detail.isEmpty ? nil : detail)
        }
    }

    package static func topicTables(_ data: Data) throws -> [CatalogTable] {
        try result(data).rows.compactMap { row in
            guard let name = row[0] ?? nil else { return nil }
            return CatalogTable(schema: topicsSchema, name: name, detail: "\(row[1] ?? "0") partitions")
        }
    }

    /// SHOW STREAMS EXTENDED / SHOW TABLES EXTENDED: every source's columns.
    package static func sourceColumns(_ data: Data) throws -> [CatalogColumn] {
        let answer = try json(data)
        let entities = (answer as? [[String: Any]]) ?? []
        var out: [CatalogColumn] = []
        for entity in entities {
            for source in entity["sourceDescriptions"] as? [[String: Any]] ?? [] {
                guard let name = source["name"] as? String else { continue }
                for f in (source["fields"] as? [[String: Any]] ?? []).map(field) {
                    guard let column = f[0] ?? nil else { continue }
                    out.append(CatalogColumn(table: name, name: column, type: (f[1] ?? nil).map { f[2] == "key" ? "\($0) KEY" : $0 } ?? ""))
                }
            }
        }
        return out
    }

    // MARK: /query's lines

    /// One line of a `/query` answer, which streams a JSON list an element a line.
    package enum QueryLine: Equatable {
        case header(queryID: String?, columns: [String], types: [String])
        case row([String?])
        case end(String)
        case error(String)
        /// PRINT's lines are text.
        case text(String)
    }

    package static func queryLine(_ raw: String) -> QueryLine? {
        var line = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if line.hasPrefix("[") { line.removeFirst() }
        if line.hasSuffix("]") { line.removeLast() }
        if line.hasSuffix(",") { line.removeLast() }
        line = line.trimmingCharacters(in: .whitespaces)
        guard !line.isEmpty else { return nil }
        guard line.hasPrefix("{"), let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] else {
            return .text(line)
        }
        if let header = object["header"] as? [String: Any] {
            let columns = schemaColumns(header["schema"] as? String ?? "")
            return .header(queryID: header["queryId"] as? String, columns: columns.map(\.name), types: columns.map(\.type))
        }
        if let row = object["row"] as? [String: Any] {
            let values = (row["columns"] as? [Any] ?? []).map { text($0) }
            return .row(values)
        }
        if let final = object["finalMessage"] as? String { return .end(final) }
        if let error = object["errorMessage"] as? [String: Any] { return .error(text(error["message"]) ?? "ksqlDB stopped the query.") }
        if object["@type"] != nil, let message = object["message"] as? String { return .error(message) }
        return .text(line)
    }

    /// A header's schema — "`ID` BIGINT KEY, `NAME` STRING, `S` STRUCT<`A` INT, `B` STRING>" — as columns.
    package static func schemaColumns(_ schema: String) -> [(name: String, type: String)] {
        var parts: [String] = []
        var depth = 0
        var current = ""
        var inName = false
        for c in schema {
            if c == "`" { inName.toggle() }
            if !inName {
                if c == "<" || c == "(" { depth += 1 }
                if c == ">" || c == ")" { depth -= 1 }
                if c == ",", depth == 0 {
                    parts.append(current)
                    current = ""
                    continue
                }
            }
            current.append(c)
        }
        if !current.trimmingCharacters(in: .whitespaces).isEmpty { parts.append(current) }
        return parts.map { part in
            let part = part.trimmingCharacters(in: .whitespaces)
            if part.hasPrefix("`"), let close = part.dropFirst().firstIndex(of: "`") {
                let name = String(part[part.index(after: part.startIndex)..<close])
                return (name, part[part.index(after: close)...].trimmingCharacters(in: .whitespaces))
            }
            let name = part.prefix { !$0.isWhitespace }
            return (String(name), part.dropFirst(name.count).trimmingCharacters(in: .whitespaces))
        }
    }

    /// What ksqlDB said when it refused: its `message`, else the text.
    package static func said(_ data: Data, status: Int) -> String {
        HTTPDriverTransport.said(data, status: status, kind: .ksqldb)
    }
}
