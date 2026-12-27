import Foundation

/// Ask Agent on a failed statement, a slow one, a Slow Queries row or a
/// Locks row (DB-N1): the engine and its version, the statement with its
/// secrets masked, what went wrong, and the columns, keys and indexes of
/// the tables it names — handed to Ask an Agent's sheet, where each part
/// can be left out. A row's values go only when the person ticks
/// "Selected rows", off by default; a column whose name says secret is
/// masked even then. The words are pure; `gather` reads the catalog.
package struct DatabaseAgentBrief: Equatable {
    /// What is asked about.
    package enum Subject: Equatable {
        /// A statement that failed, with what the server said.
        case failed(sql: String, error: String)
        /// A statement that ran: why it took so long.
        case ran(sql: String, duration: TimeInterval, rows: Int?)
        /// A Slow Queries row.
        case slow(SlowQuery)
        /// A Locks row.
        case lock(LockWait)
    }

    /// The question typed into the agent's prompt.
    package var message: String
    /// The sheet's title line.
    package var subject: String
    /// What always goes: the engine, the statement, the error.
    package var text: String
    /// What goes unless switched off — the tables — and the rows, only when switched on.
    package var parts: [AskAgentModel.Part]

    /// A table the statement names, as the catalog read it.
    package struct Table: Equatable {
        package var schema: String
        package var name: String
        package var columns: [CatalogColumn]
        package var structure: TableStructure?

        package init(schema: String, name: String, columns: [CatalogColumn], structure: TableStructure? = nil) {
            self.schema = schema
            self.name = name
            self.columns = columns
            self.structure = structure
        }
    }

    /// Text that leaves the app for an agent: SQL's password literals,
    /// URLs' passwords and token shapes masked.
    package static func masked(_ text: String) -> String {
        Secrets.maskTokens(in: Secrets.maskURLs(in: OpsText.maskSecrets(text))).text
    }

    /// In a fence longer than any run of backticks inside it, as Ask an Agent fences.
    package static func fenced(_ text: String, info: String) -> String {
        var longest = 0
        var run = 0
        for character in text {
            run = character == "`" ? run + 1 : 0
            longest = max(longest, run)
        }
        let fence = String(repeating: "`", count: max(3, longest + 1))
        return "\(fence)\(info)\n\(text)\(text.hasSuffix("\n") ? "" : "\n")\(fence)"
    }

    /// The most rows "Selected rows" sends.
    package static let rowCap = 20

    package static func make(
        _ about: Subject, connection: DatabaseConnection, version: String?, tables: [Table], rows: QueryResult? = nil,
        unsaved: Bool = false
    ) -> DatabaseAgentBrief {
        let engine = connection.kind.title + (version.map { " \(DatabaseAgentBrief.masked($0))" } ?? "")
        let which = unsaved ? "the connection “\(connection.name)”, not saved, so no tool of yours lists it" : "the saved connection “\(connection.name)”"
        var lines = ["Database: \(engine) — \(which)\(connection.isProduction ? ", production" : "")."]
        let message: String
        let subject: String
        func statement(_ sql: String, title: String = "Statement") {
            lines.append("")
            lines.append("\(title) (secrets masked):")
            lines.append(fenced(masked(sql), info: "sql"))
        }
        // Parts the person ticks: a row's values, other sessions' statements.
        var optional: [AskAgentModel.Part] = []
        switch about {
        case .failed(let sql, let error):
            subject = "A failed statement on “\(connection.name)”"
            message = "Why did this statement fail, and how should it be written?"
            statement(sql)
            lines.append("")
            // The server's detail names a row's values (Failing row
            // contains (…), Key (email)=(…)): those only when ticked.
            let said = masked(error)
            let withoutValues = rowValuesRedacted(said)
            lines.append("The server said\(withoutValues == said ? "" : " (the row's values left out)"):")
            lines.append(fenced(withoutValues, info: ""))
            if withoutValues != said {
                optional.append(AskAgentModel.Part(title: "The server's detail, with the row's values", text: fenced(said, info: ""), on: false))
            }
        case .ran(let sql, let duration, let rows):
            subject = "A slow statement on “\(connection.name)”"
            message = "Why is this statement slow, and what would make it faster?"
            statement(sql)
            lines.append("")
            lines.append("It took \(InfoText.duration(duration))" + (rows.map { " and gave \($0) row\($0 == 1 ? "" : "s")" } ?? "") + ".")
        case .slow(let query):
            subject = "A slow query on “\(connection.name)”"
            message = "Why is this query slow, and what would make it faster?"
            statement(query.statement)
            lines.append("")
            var facts = "Called \(query.calls) time\(query.calls == 1 ? "" : "s"), \(InfoText.duration(query.mean)) a call, \(InfoText.duration(query.total)) in all"
            if let rows = query.rows { facts += ", \(rows) rows" }
            if let database = query.database { facts += ", in \(database)" }
            lines.append(facts + "." + (query.detail.map { " \(masked($0))." } ?? ""))
        case .lock(let wait):
            subject = "A session waiting on a lock on “\(connection.name)”"
            message = "Why is the first session waiting on the second, and what should be done about it?"
            lines.append("")
            lines.append(
                "Session \(wait.waiting)\(wait.waitingUser.map { " (\($0))" } ?? "") waits on session \(wait.blocking)\(wait.blockingUser.map { " (\($0))" } ?? "")"
                    + (wait.lock.map { " for \($0)" } ?? "") + (wait.seconds.map { ", for \(InfoText.duration($0))" } ?? "") + ".")
            // Other sessions' statements — anyone's, their literals
            // included — only when ticked.
            if let sql = wait.waitingStatement {
                optional.append(AskAgentModel.Part(title: "The waiting session's statement", text: fenced(masked(sql), info: "sql"), on: false))
            }
            if let sql = wait.blockingStatement {
                optional.append(AskAgentModel.Part(title: "The blocking session's statement", text: fenced(masked(sql), info: "sql"), on: false))
            }
        }
        var parts: [AskAgentModel.Part] = []
        if !tables.isEmpty {
            parts.append(AskAgentModel.Part(title: tables.count == 1 ? "Its table" : "Its \(tables.count) tables", text: tablesText(tables)))
        }
        parts += optional
        if let rows, rows.hasRows, !rows.rows.isEmpty {
            parts.append(AskAgentModel.Part(title: "Selected rows", text: rowsText(rows), on: false))
        }
        return DatabaseAgentBrief(message: message, subject: subject, text: lines.joined(separator: "\n"), parts: parts)
    }

    /// A server's error without the values of the row it names:
    /// PostgreSQL's `Failing row contains (…)` and `Key (col)=(…)`,
    /// MySQL's `Duplicate entry '…'`. Pure.
    package static func rowValuesRedacted(_ error: String) -> String {
        var text = error
        let rules: [(String, String)] = [
            // The rest of the line goes with the values: they may hold parentheses.
            (#"Failing row contains \([^\n]*"#, "Failing row contains (…)"),
            (#"(Key \([^)\n]*\))=\([^\n]*"#, "$1=(…)"),
            (#"Duplicate entry '(?:[^'\\]|\\.|'')*'"#, "Duplicate entry '…'"),
        ]
        for (pattern, template) in rules {
            text = text.replacingOccurrences(of: pattern, with: template, options: .regularExpression)
        }
        return text
    }

    /// Each table's columns — with keys, defaults and indexes where the catalog read them.
    package static func tablesText(_ tables: [Table]) -> String {
        tables.map { table in
            let body: String
            if let structure = table.structure, structure.failure == nil {
                body = structure.agentText(columns: table.columns)
            } else {
                body = table.columns.map { "- \($0.name) \($0.type)\($0.nullable ? "" : " NOT NULL")" }.joined(separator: "\n")
            }
            return "Table \(table.schema).\(table.name):\n" + (body.isEmpty ? "(its columns weren't read)" : body)
        }
        .joined(separator: "\n\n")
    }

    /// Rows as a Markdown table, at most `rowCap`; a secret-named column's values masked.
    package static func rowsText(_ result: QueryResult) -> String {
        let secret = result.columns.map(Secrets.isSecretColumn)
        func cell(_ value: String?, _ index: Int) -> String {
            guard let value else { return "NULL" }
            if secret[safe: index] == true { return Secrets.mask(value) }
            return masked(value).replacingOccurrences(of: "|", with: "\\|", options: .literal).replacingOccurrences(of: "\n", with: " ")
        }
        var lines = ["| " + result.columns.joined(separator: " | ") + " |", "|" + result.columns.map { _ in " --- |" }.joined()]
        for row in result.rows.prefix(rowCap) {
            lines.append("| " + row.enumerated().map { cell($0.element, $0.offset) }.joined(separator: " | ") + " |")
        }
        if result.rows.count > rowCap { lines.append("(the first \(rowCap) of \(result.rows.count) rows)") }
        return lines.joined(separator: "\n")
    }

    /// The statement that asks a kind's version; nil where none is asked.
    package static func versionQuery(_ kind: DatabaseKind) -> String? {
        switch kind {
        case .postgres, .redshift: "SHOW server_version"
        case .mysql, .mariadb, .clickhouse: "SELECT version()"
        case .sqlite: "SELECT sqlite_version()"
        case .duckdb: "SELECT version()"
        case .oracle: "SELECT banner FROM v$version WHERE ROWNUM = 1"
        default: nil
        }
    }

    /// The most tables a brief reads.
    package static let tableCap = 5

    /// The brief, the catalog read for it: the version, each named table's
    /// columns and structure — plain reads on the session, kept out of the history.
    @MainActor
    package static func gather(_ about: Subject, session: DatabaseSession, rows: QueryResult? = nil) async -> DatabaseAgentBrief {
        let connection = session.connection
        if !session.isOpen { await session.open() }
        var version: String?
        if session.isOpen, let query = versionQuery(connection.kind) {
            var answer: Result<QueryResult, Error>?
            await session.run([query], limit: 1) { _, outcome in answer = outcome }
            if case .success(let result)? = answer { version = result.rows.first?.first ?? nil }
        }
        var tables: [Table] = []
        let sqls: [String]
        switch about {
        case .failed(let sql, _), .ran(let sql, _, _): sqls = [sql]
        case .slow(let query): sqls = [query.statement]
        case .lock(let wait): sqls = [wait.waitingStatement, wait.blockingStatement].compactMap { $0 }
        }
        var seen: Set<String> = []
        if session.isOpen, SQLParameters.dialect(connection.kind) != nil {
            for named in sqls.flatMap(SQLText.tables(in:)) where tables.count < tableCap {
                guard let schema = named.schema ?? session.schema, seen.insert("\(schema).\(named.name)".lowercased()).inserted else { continue }
                await session.loadColumns(schema)
                let columns = session.columns(of: named.name, in: schema)
                guard !columns.isEmpty else { continue }
                let name = columns.first?.table ?? named.name
                var structure: TableStructure?
                if TableStructure.kinds.contains(connection.kind) { structure = await session.loadStructure(name, in: schema) }
                tables.append(Table(schema: schema, name: name, columns: columns, structure: structure))
            }
        }
        return make(about, connection: connection, version: version, tables: tables, rows: rows, unsaved: session.unsaved)
    }

    /// The window's Ask an Agent sheet, set by the shell.
    @MainActor package static var present: ((DatabaseAgentBrief) -> Void)?
}
