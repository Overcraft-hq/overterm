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
    }

    /// What the question says of the rows.
    package enum Outcome: Equatable, Sendable {
        case counted(Int, table: String, deletes: Bool)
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
        guard var tokens = SQLFormatter.tokens(statement, dialect: dialect) else { return .failure(.unreadable) }
        tokens.removeAll { $0.kind == .lineComment || $0.kind == .blockComment }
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
        return .success(Count(table: text(Array(table)), sql: sql, deletes: verb == "DELETE"))
    }

    /// Why a statement isn't counted.
    package enum Refusal: Error, Equatable, Sendable {
        case notSQL, notAChange, unreadable, severalTables, orderOrLimit, cursor, with

        package var words: String {
            switch self {
            case .notSQL: "this connection's statements aren't SQL"
            case .notAChange: "it isn't an UPDATE or a DELETE"
            case .unreadable: "Overterm couldn't read its table and WHERE"
            case .severalTables: "it names more than one table (a join, FROM or USING)"
            case .orderOrLimit: "its ORDER BY or LIMIT picks the rows"
            case .cursor: "it changes a cursor's row"
            case .with: "it starts with WITH"
            }
        }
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
        case .counted(let rows, let table, let deletes):
            let verb = deletes ? "deletes" : "changes"
            return "This \(verb) \(rows) row\(rows == 1 ? "" : "s") of \(table) on “\(connection.name)”."
        case .notCounted(let why): return "Overterm couldn't count the rows this changes: \(why)."
        }
    }

    /// The question it is asked with: the count, the statement whole, and
    /// why it destroys when it does. Pure.
    @MainActor package static func question(_ sql: String, outcome: Outcome, why: String?, on connection: DatabaseConnection) -> WriteConfirmation {
        let destroys: Bool
        if case .counted(let rows, _, _) = outcome { destroys = rows > 0 || why != nil } else { destroys = true }
        return WriteConfirmation(
            title: "Run this on “\(connection.name)”?", scope: "\(connection.kind.title) · \(connection.summary)",
            detail: sentence(outcome, on: connection) + "\n\n" + VisibleText.displayed(sql) + (why.map { "\n\n" + $0 } ?? ""), button: "Run",
            cancel: "Don't Run", destroys: destroys)
    }
}
