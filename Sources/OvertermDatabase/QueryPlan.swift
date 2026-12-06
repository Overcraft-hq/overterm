import Foundation

/// A statement's plan (DB-G5): how PostgreSQL, MySQL, MariaDB, SQLite or
/// ClickHouse would run it — or, with Analyze, ran it — as an indented
/// tree. The statement that asks and the reading of what comes back are
/// pure; `SQLConsole.explain` runs it.
package struct QueryPlan: Equatable, Sendable {
    package struct Node: Equatable, Sendable {
        package var depth: Int
        package var text: String
    }

    package var nodes: [Node]
    /// Explain Analyze's: the statement ran, its times are real.
    package var analyzed = false

    /// The kinds Explain is offered on.
    package static let kinds: Set<DatabaseKind> = [.postgres, .mysql, .mariadb, .sqlite, .clickhouse]

    /// The plan as text, two spaces a level: what Copy Plan gives.
    package var text: String {
        nodes.map { String(repeating: "  ", count: $0.depth) + $0.text }.joined(separator: "\n")
    }

    /// `sql` without its trailing semicolons and space.
    package static func trimmed(_ sql: String) -> String {
        var text = sql.trimmingCharacters(in: .whitespacesAndNewlines)
        while text.hasSuffix(";") { text = String(text.dropLast()).trimmingCharacters(in: .whitespacesAndNewlines) }
        return text
    }

    /// Why Analyze isn't offered on a kind; nil where it is.
    package static func noAnalyze(_ kind: DatabaseKind) -> String? {
        switch kind {
        case .sqlite: "SQLite has no Explain Analyze — Explain says how it would run the statement."
        case .clickhouse: "ClickHouse has no Explain Analyze — Explain says how it would run the statement; system.query_log what one read."
        default: nil
        }
    }

    /// The statement that explains `sql` on `kind`; throws why not. Pure.
    package static func statement(for sql: String, kind: DatabaseKind, analyze: Bool) throws -> String {
        guard kinds.contains(kind) else { throw DatabaseError.failed("Explain is for PostgreSQL, MySQL, MariaDB, SQLite and ClickHouse.") }
        let body = trimmed(sql)
        guard !body.isEmpty else { throw DatabaseError.failed("Put the caret in a statement first.") }
        guard statementCount(body, kind: kind) == 1 else {
            throw DatabaseError.failed("Explain takes one statement: the selection holds several, and the server would run every one. Select one statement.")
        }
        let first = body.split(whereSeparator: \.isWhitespace).first.map { $0.uppercased() }
        guard first != "EXPLAIN", !(kind == .mariadb && first == "ANALYZE") else {
            throw DatabaseError.failed("It is an Explain already: Run it.")
        }
        if analyze, let why = noAnalyze(kind) { throw DatabaseError.failed(why) }
        switch kind {
        case .postgres: return analyze ? "EXPLAIN (ANALYZE, BUFFERS) \(body)" : "EXPLAIN \(body)"
        case .mysql: return analyze ? "EXPLAIN ANALYZE \(body)" : "EXPLAIN FORMAT=TREE \(body)"
        case .mariadb: return analyze ? "ANALYZE \(body)" : "EXPLAIN \(body)"
        case .sqlite: return "EXPLAIN QUERY PLAN \(body)"
        default: return "EXPLAIN \(body)"
        }
    }

    /// How many statements `body` holds as `kind`'s server would split
    /// them. `#` begins a comment only in MySQL and MariaDB: elsewhere a
    /// `;` after one still ends a statement, so it isn't let hide one. Pure.
    package static func statementCount(_ body: String, kind: DatabaseKind) -> Int {
        let hashIsComment = kind == .mysql || kind == .mariadb
        return SQLText.statements(in: hashIsComment ? body : body.replacingOccurrences(of: "#", with: " ")).count
    }

    /// What came back, as a tree. SQLite's rows by their parent; a plan
    /// as indented text (PostgreSQL's, MySQL's tree, ClickHouse's) by its
    /// indentation, each distinct indent a level, `->` dropped; a table
    /// (MariaDB's) a row a line, its columns named. Pure.
    package static func parse(_ result: QueryResult, analyzed: Bool) -> QueryPlan {
        let columns = result.columns.map { $0.lowercased() }
        if let id = columns.firstIndex(of: "id"), let parent = columns.firstIndex(of: "parent"), let detail = columns.firstIndex(of: "detail") {
            var depths: [String: Int] = [:]
            var nodes: [Node] = []
            for row in result.rows {
                let own = row[safe: id].flatMap { $0 } ?? ""
                let up = row[safe: parent].flatMap { $0 } ?? "0"
                let depth = depths[up].map { $0 + 1 } ?? 0
                depths[own] = depth
                nodes.append(Node(depth: depth, text: row[safe: detail].flatMap { $0 } ?? ""))
            }
            return QueryPlan(nodes: nodes, analyzed: analyzed)
        }
        if result.columns.count == 1 {
            let lines = result.rows.flatMap { ($0.first.flatMap { $0 } ?? "").components(separatedBy: "\n") }
                .filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            let indents = lines.map(indent)
            let levels = Array(Set(indents)).sorted()
            let nodes = zip(lines, indents).map { line, indent in
                var text = line.trimmingCharacters(in: .whitespaces)
                if text.hasPrefix("->") { text = String(text.dropFirst(2)).trimmingCharacters(in: .whitespaces) }
                return Node(depth: levels.firstIndex(of: indent) ?? 0, text: text)
            }
            return QueryPlan(nodes: nodes, analyzed: analyzed)
        }
        let nodes = result.rows.map { row in
            Node(
                depth: 0,
                text: zip(result.columns, row).compactMap { column, value in value.flatMap { $0.isEmpty ? nil : "\(column): \($0)" } }
                    .joined(separator: " · "))
        }
        return QueryPlan(nodes: nodes, analyzed: analyzed)
    }

    /// Leading spaces, a tab as four.
    private static func indent(_ line: String) -> Int {
        var count = 0
        for character in line {
            if character == " " {
                count += 1
            } else if character == "\t" {
                count += 4
            } else {
                break
            }
        }
        return count
    }

    /// A Slow Queries row's statement as it goes into the console: the
    /// server's normalized text — `$1`, `?` where its values were — said
    /// so above it, its password literals masked. Pure.
    package static func fromSlowQuery(_ statement: String) -> String {
        "-- From Slow Queries: the server normalized it — put values back where it says $1 or ?, then Explain.\n"
            + OpsText.maskSecrets(trimmed(statement)) + ";"
    }

    /// Explain Analyze's question: it runs the statement — a write is
    /// written. On production, the name typed (D-3). Pure.
    @MainActor
    package static func analyzeQuestion(_ sql: String, writes: Bool, on connection: DatabaseConnection) -> WriteConfirmation {
        DatabaseProduction.guarded(
            WriteConfirmation(
                title: "Explain Analyze on “\(connection.name)”?", scope: "\(connection.kind.title) · \(connection.summary)",
                detail: VisibleText.displayed(trimmed(sql))
                    + (writes
                        ? "\n\nExplain Analyze runs the statement, and it writes: what it changes is changed."
                        : "\n\nExplain Analyze runs the statement to time it."),
                button: "Run It", cancel: "Don't Run", destroys: writes), on: connection)
    }
}
