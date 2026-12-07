import Foundation

/// The rows an UPDATE or a DELETE will change, counted before it is sent
/// (DB-N8, Settings ▸ Database ▸ Count the rows a change touches): the
/// same table and WHERE as a `SELECT count(*)`, and the question says
/// "This changes N rows of <table> on <connection>". Only a statement on
/// one table whose WHERE is plain is counted — a join, a FROM or USING, an
/// ORDER BY or LIMIT, WITH, or WHERE CURRENT OF can't be, and the question
/// says it couldn't count. Pure.
package enum SQLRowCount {
    /// What a statement's count is run as, and the table it names.
    package struct Count: Equatable, Sendable {
        package var table: String
        package var sql: String
        package var deletes: Bool
        /// The table's schema as the statement names it (unquoted), nil when it names none.
        package var schema: String? = nil
        /// The table's own name, unquoted.
        package var name: String = ""
    }

    /// What the question says of the rows.
    package enum Outcome: Equatable, Sendable {
        /// `cascades`: the tables whose rows a DELETE's foreign keys
        /// (ON DELETE CASCADE) may delete with them.
        case counted(Int, table: String, deletes: Bool, cascades: [String] = [])
        /// Not counted: why, in words.
        case notCounted(String)
    }

    /// Whether the statement is one this counts (an UPDATE or a DELETE on a SQL connection).
    package static func applies(to statement: String, kind: DatabaseKind) -> Bool {
        guard SQLFormatter.dialect(kind) != nil else { return false }
        let verb = SQLText.verb(of: statement)
        if verb == "WITH" { return SQLText.stripped(statement).uppercased().range(of: #"\b(UPDATE|DELETE)\b"#, options: .regularExpression) != nil }
        return verb == "UPDATE" || verb == "DELETE"
    }

    /// The count to run; else why it can't be.
    package static func count(for statement: String, kind: DatabaseKind) -> Result<Count, Refusal> {
        guard let dialect = SQLFormatter.dialect(kind) else { return .failure(.notSQL) }
        guard let raw = SQLFormatter.tokens(statement, dialect: dialect) else { return .failure(.unreadable) }
        // An optimizer hint or MySQL's versioned comment is read by the
        // engine: the count, without it, wouldn't be the statement's.
        if raw.contains(where: { $0.kind == .blockComment && ($0.text.hasPrefix("/*!") || $0.text.hasPrefix("/*+")) }) { return .failure(.hint) }
        // MySQL's `--` is a comment only before whitespace: `--x` is two minuses.
        if kind == .mysql || kind == .mariadb,
            raw.contains(where: { $0.kind == .lineComment && $0.text.hasPrefix("--") && $0.text.dropFirst(2).first.map { !$0.isWhitespace } == true })
        {
            return .failure(.unreadable)
        }
        // Comments out — a space where one was, never two words glued.
        var tokens: [SQLFormatter.Token] = []
        var gap = false
        for var token in raw {
            if token.kind == .lineComment || token.kind == .blockComment {
                gap = true
                continue
            }
            if gap { token.spaced = true }
            gap = false
            tokens.append(token)
        }
        while tokens.last?.text == ";" { tokens.removeLast() }
        guard !tokens.contains(where: { $0.text == ";" }) else { return .failure(.unreadable) }
        func upper(_ index: Int) -> String { tokens.indices.contains(index) && tokens[index].kind == .word ? tokens[index].text.uppercased() : "" }
        let verb = upper(0)
        if verb == "WITH" { return .failure(.with) }
        guard verb == "UPDATE" || verb == "DELETE" else { return .failure(.notAChange) }
        var at = 1
        if verb == "DELETE" {
            guard upper(at) == "FROM" else { return .failure(.severalTables) }
            at += 1
        }
        // ONLY (PostgreSQL), LOW_PRIORITY and IGNORE (MySQL) before the table.
        var lead: [SQLFormatter.Token] = []
        while ["ONLY", "LOW_PRIORITY", "IGNORE", "QUICK"].contains(upper(at)) {
            if upper(at) == "ONLY" { lead.append(tokens[at]) }
            at += 1
        }
        // The table: a name, `schema.name`, quoted or not.
        let tableStart = at
        guard tokens.indices.contains(at), tokens[at].kind == .word || tokens[at].kind == .quoted else { return .failure(.unreadable) }
        at += 1
        while tokens.indices.contains(at + 1), tokens[at].text == ".", tokens[at + 1].kind == .word || tokens[at + 1].kind == .quoted { at += 2 }
        let table = tokens[tableStart..<at]
        // An alias: `AS a`, or a name that isn't the next clause's word.
        var alias: [SQLFormatter.Token] = []
        if upper(at) == "AS" {
            alias = Array(tokens[at...min(at + 1, tokens.count - 1)])
            at += 2
        } else if tokens.indices.contains(at), tokens[at].kind == .word || tokens[at].kind == .quoted, !["SET", "WHERE", "USING", "RETURNING"].contains(upper(at)) {
            alias = [tokens[at]]
            at += 1
        }
        // What follows, at the top level: SET's list, then WHERE, then RETURNING.
        var depth = 0
        var whereAt: Int?
        var end = tokens.count
        for index in at..<tokens.count {
            let token = tokens[index]
            if token.text == "(" { depth += 1 }
            if token.text == ")" { depth -= 1 }
            guard depth == 0 else { continue }
            let word = upper(index)
            if token.text == "," && whereAt == nil && verb == "DELETE" { return .failure(.severalTables) }
            switch word {
            case "JOIN", "FROM", "USING": return .failure(.severalTables)
            case "ORDER", "LIMIT": return .failure(.orderOrLimit)
            case "WHERE": if whereAt == nil { whereAt = index }
            case "RETURNING", "OUTPUT":
                end = index
            default: break
            }
            if end != tokens.count { break }
            if word == "CURRENT", upper(index + 1) == "OF" { return .failure(.cursor) }
        }
        if verb == "UPDATE" {
            // A comma before SET is MySQL's several tables.
            guard upper(at) == "SET" else { return .failure(.severalTables) }
        } else if at != (whereAt ?? end) {
            return .failure(.unreadable)
        }
        var sql = "SELECT count(*) FROM " + text(lead + table + alias)
        if let whereAt {
            guard whereAt + 1 < end else { return .failure(.unreadable) }
            sql += " WHERE " + text(Array(tokens[(whereAt + 1)..<end]))
        }
        let names = table.filter { $0.text != "." }.map { unquoted($0) }
        return .success(
            Count(
                table: text(Array(table)), sql: sql, deletes: verb == "DELETE", schema: names.count > 1 ? names[names.count - 2] : nil,
                name: names.last ?? ""))
    }

    /// Why a statement isn't counted.
    package enum Refusal: Error, Equatable, Sendable {
        case notSQL, notAChange, unreadable, severalTables, orderOrLimit, cursor, with, hint

        package var words: String {
            switch self {
            case .notSQL: "this connection's statements aren't SQL"
            case .notAChange: "it isn't an UPDATE or a DELETE"
            case .unreadable: "Overterm couldn't read its table and WHERE"
            case .severalTables: "it names more than one table (a join, FROM or USING)"
            case .orderOrLimit: "its ORDER BY or LIMIT picks the rows"
            case .cursor: "it changes a cursor's row"
            case .with: "it starts with WITH"
            case .hint: "it has an optimizer hint or a versioned comment, which the engine reads and a count wouldn't"
            }
        }
    }

    /// A name token without its quotes: `"Order Items"` → `Order Items`.
    private static func unquoted(_ token: SQLFormatter.Token) -> String {
        guard token.kind == .quoted, let open = token.text.first, token.text.count >= 2 else { return token.text }
        let close: Character = open == "[" ? "]" : open
        let inner = String(token.text.dropFirst().dropLast())
        return inner.replacingOccurrences(of: String(close) + String(close), with: String(close))
    }

    /// The tables whose foreign keys delete their rows with a row of
    /// `table` (ON DELETE CASCADE): a catalog read, nil where the kind's
    /// catalog isn't read here.
    package static func cascadeQuery(kind: DatabaseKind, schema: String?, table: String) -> String? {
        switch kind {
        case .postgres:
            let relation = DatabaseDrivers.literal(
                (schema.map { TableStructure.pgIdentifier($0) + "." } ?? "") + TableStructure.pgIdentifier(table))
            return """
                SELECT DISTINCT cn.nspname::text || '.' || cl.relname::text FROM pg_constraint c \
                JOIN pg_class cl ON cl.oid = c.conrelid JOIN pg_namespace cn ON cn.oid = cl.relnamespace \
                WHERE c.contype = 'f' AND c.confdeltype = 'c' AND c.confrelid = \(relation)::regclass ORDER BY 1
                """
        case .mysql, .mariadb:
            let database = schema.map(TableStructure.mysqlLiteral) ?? "DATABASE()"
            return """
                SELECT DISTINCT TABLE_NAME FROM information_schema.REFERENTIAL_CONSTRAINTS \
                WHERE DELETE_RULE = 'CASCADE' AND UNIQUE_CONSTRAINT_SCHEMA = \(database) AND REFERENCED_TABLE_NAME = \(TableStructure.mysqlLiteral(table)) ORDER BY 1
                """
        case .sqlite:
            let schema = schema ?? "main"
            return """
                SELECT DISTINCT m.name FROM \(TableStructure.pgIdentifier(schema)).sqlite_master AS m \
                JOIN pragma_foreign_key_list(m.name, \(DatabaseDrivers.literal(schema))) AS f \
                WHERE m.type = 'table' AND f."table" = \(DatabaseDrivers.literal(table)) COLLATE NOCASE AND upper(f.on_delete) = 'CASCADE' ORDER BY 1
                """
        default:
            return nil
        }
    }

    /// The cascade query's answer: each table's name.
    package static func cascades(in result: QueryResult) -> [String] {
        result.rows.compactMap { $0.first ?? nil }.filter { !$0.isEmpty }
    }

    /// Tokens as text again: a space where the statement had whitespace.
    private static func text(_ tokens: [SQLFormatter.Token]) -> String {
        var out = ""
        for (index, token) in tokens.enumerated() {
            if index > 0, token.spaced { out += " " }
            out += token.text
        }
        return out
    }

    /// A count's answer: its first cell, a whole number.
    package static func rows(in result: QueryResult) -> Int? {
        guard let cell = result.rows.first?.first ?? nil else { return nil }
        return Int(cell.trimmingCharacters(in: .whitespaces)) ?? Double(cell).map { Int($0) }
    }

    /// What the question says first: "This changes 12 rows of public.users on “Shop”."
    package static func sentence(_ outcome: Outcome, on connection: DatabaseConnection) -> String {
        switch outcome {
        case .counted(let rows, let table, let deletes, let cascades):
            let verb = deletes ? "deletes" : "changes"
            let start = "This \(verb) \(rows) row\(rows == 1 ? "" : "s") of \(table) on “\(connection.name)”"
            guard rows > 0, !cascades.isEmpty else { return start + "." }
            let shown = cascades.prefix(5).joined(separator: ", ") + (cascades.count > 5 ? " and \(cascades.count - 5) more" : "")
            return start + ", and may cascade to " + shown + "."
        case .notCounted(let why): return "Overterm couldn't count the rows this changes: \(why)."
        }
    }

    /// The question it is asked with: the count, the statement whole, and
    /// why it destroys when it does. Pure.
    @MainActor package static func question(_ sql: String, outcome: Outcome, why: String?, on connection: DatabaseConnection) -> WriteConfirmation {
        let destroys: Bool
        if case .counted(let rows, _, _, _) = outcome { destroys = rows > 0 || why != nil } else { destroys = true }
        return WriteConfirmation(
            title: "Run this on “\(connection.name)”?", scope: "\(connection.kind.title) · \(connection.summary)",
            detail: sentence(outcome, on: connection) + "\n\n" + VisibleText.displayed(sql) + (why.map { "\n\n" + $0 } ?? ""), button: "Run",
            cancel: "Don't Run", destroys: destroys)
    }
}
