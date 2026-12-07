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

    /// Whether a statement of a run comes after one that may change rows:
    /// every question is asked before any statement runs, so its count would
    /// read the rows as they were before the earlier one. Opening a
    /// transaction or a savepoint changes none.
    package static func changedEarlier(in statements: [String], before index: Int, kind: DatabaseKind) -> Bool {
        statements.prefix(max(0, index)).contains { statement in
            !kind.onlyReads(statement) && !["BEGIN", "START", "SAVEPOINT"].contains(SQLText.verb(of: statement))
        }
    }

    /// Why a later write of a run isn't counted.
    package static let earlierChange = "an earlier statement in this run changes rows first, and the count would read them as they are now"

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
            // `AS` with no name after it — the statement cut short — isn't read.
            guard tokens.indices.contains(at + 1), tokens[at + 1].kind == .word || tokens[at + 1].kind == .quoted else { return .failure(.unreadable) }
            alias = Array(tokens[at...(at + 1)])
            at += 2
        } else if tokens.indices.contains(at), tokens[at].kind == .word || tokens[at].kind == .quoted, !["SET", "WHERE", "USING", "RETURNING"].contains(upper(at)) {
            alias = [tokens[at]]
            at += 1
        }
        // What follows, at the top level: SET's list, then WHERE, then RETURNING.
        var depth = 0
        var whereAt: Int?
        var end = tokens.count
        guard at <= tokens.count else { return .failure(.unreadable) }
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
            if let why = refusal(inWhere: Array(tokens[(whereAt + 1)..<end])) { return .failure(why) }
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
        case notSQL, notAChange, unreadable, severalTables, orderOrLimit, cursor, with, hint, locks
        /// A function the count would call that may do more than read.
        case function(String)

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
            case .locks: "its WHERE locks rows (FOR UPDATE or FOR SHARE)"
            case .function(let name): "its WHERE calls \(name)(), which a count would call too"
            }
        }
    }

    /// Words before `(` a count may call: the engines' own pure functions,
    /// types (`numeric(10, 2)`) and the keywords a parenthesis follows.
    /// Anything else — a function of the database's (it may write), a
    /// sequence's `nextval`, a qualified name — isn't counted.
    package static let pureCalls: Set<String> = [
        // Keywords and types.
        "in", "exists", "any", "all", "some", "not", "and", "or", "values", "array", "row", "between", "like", "ilike", "is", "on", "as", "select",
        "where", "then", "else", "when", "case", "int", "integer", "bigint", "smallint", "numeric", "decimal", "varchar", "char", "character",
        "text", "timestamp", "timestamptz", "date", "time", "interval", "float", "double", "real", "uuid", "boolean", "binary", "varbinary",
        // Functions that only compute.
        "abs", "ceil", "ceiling", "floor", "round", "trunc", "truncate", "mod", "power", "sqrt", "sign", "lower", "upper", "length",
        "char_length", "character_length", "octet_length", "trim", "ltrim", "rtrim", "btrim", "substring", "substr", "left", "right",
        "concat", "concat_ws", "replace", "position", "strpos", "instr", "locate", "coalesce", "nullif", "ifnull", "nvl", "greatest",
        "least", "cast", "convert", "extract", "date_trunc", "date_part", "year", "month", "day", "hour", "minute", "now",
        "current_date", "current_timestamp", "localtimestamp", "to_char", "to_date", "to_timestamp", "to_number", "lpad", "rpad", "reverse",
        "date_add", "date_sub", "datediff", "unix_timestamp", "from_unixtime", "strftime", "julianday", "datetime", "json_extract",
        "jsonb_extract_path", "jsonb_extract_path_text", "json_extract_path_text", "lag", "md5", "regexp_like", "if",
    ]

    /// Why a WHERE isn't counted as it is, nil when it may be: a lock
    /// (FOR UPDATE, FOR SHARE — in a subquery too) or a call to a function
    /// that isn't a known pure one.
    private static func refusal(inWhere tokens: [SQLFormatter.Token]) -> Refusal? {
        for (index, token) in tokens.enumerated() {
            let word = token.kind == .word ? token.text.uppercased() : ""
            let next = tokens.indices.contains(index + 1) ? tokens[index + 1] : nil
            if word == "FOR", let next, next.kind == .word, ["UPDATE", "SHARE", "NO", "KEY"].contains(next.text.uppercased()) { return .locks }
            if word == "LOCK", next?.kind == .word, next?.text.uppercased() == "IN" { return .locks }
            guard next?.text == "(", token.kind == .word || token.kind == .quoted else { continue }
            let qualified = index > 0 && tokens[index - 1].text == "."
            if token.kind == .quoted || qualified || !pureCalls.contains(token.text.lowercased()) { return .function(unquoted(token)) }
        }
        return nil
    }

    /// How a count is sent: read only where the engine has such a
    /// transaction, under a time limit (`timeout` seconds) where it has
    /// one — `before` it, the count, then `after` whatever the count did.
    package struct Sending: Equatable, Sendable {
        package var before: [String] = []
        package var count: String
        package var after: [String] = []
    }

    package static let timeout = 5

    package static func sending(_ count: Count, kind: DatabaseKind) -> Sending {
        let milliseconds = timeout * 1000
        let rest = count.sql.hasPrefix("SELECT ") ? String(count.sql.dropFirst("SELECT ".count)) : count.sql
        switch kind {
        case .postgres, .redshift:
            return Sending(before: ["BEGIN READ ONLY", "SET LOCAL statement_timeout = \(milliseconds)"], count: count.sql, after: ["ROLLBACK"])
        case .mysql:
            return Sending(before: ["START TRANSACTION READ ONLY"], count: "SELECT /*+ MAX_EXECUTION_TIME(\(milliseconds)) */ " + rest, after: ["ROLLBACK"])
        case .mariadb:
            return Sending(before: ["START TRANSACTION READ ONLY"], count: "SET STATEMENT max_statement_time = \(timeout) FOR " + count.sql, after: ["ROLLBACK"])
        case .clickhouse:
            return Sending(count: count.sql + " SETTINGS max_execution_time = \(timeout)")
        default:
            return Sending(count: count.sql)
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
