import Foundation

/// Format Statement (DB-N10): a statement laid out a clause a line — FROM,
/// WHERE, the joins, GROUP BY and ORDER BY each on a line of its own, a
/// select list a column a line, AND and OR under their WHERE, a subquery
/// indented inside its parentheses. Only whitespace between tokens changes:
/// strings, quoted names, comments, dollar quotes and the words' case stay
/// as written, and a result whose tokens differ from the statement's is
/// never given (nil). A statement with an unclosed string or comment isn't
/// formatted either. Pure.
package enum SQLFormatter {
    /// One token as written; `spaced`: whitespace stood before it.
    package struct Token: Equatable {
        package enum Kind: Equatable { case word, number, string, quoted, symbol, lineComment, blockComment }
        package var kind: Kind
        package var text: String
        package var spaced = false
    }

    /// How a dialect writes what a lexer must step over.
    package struct Dialect: Equatable, Sendable {
        /// `#` starts a comment (MySQL's, MariaDB's).
        package var hashComments = false
        /// `\` escapes inside a string (MySQL, ClickHouse, BigQuery).
        package var backslashEscapes = false
        /// `$tag$ … $tag$` strings (PostgreSQL's, DuckDB's).
        package var dollarQuotes = false

        package init(hashComments: Bool = false, backslashEscapes: Bool = false, dollarQuotes: Bool = false) {
            self.hashComments = hashComments
            self.backslashEscapes = backslashEscapes
            self.dollarQuotes = dollarQuotes
        }
    }

    /// The SQL kinds it formats; nil for a console that isn't SQL.
    package static func dialect(_ kind: DatabaseKind) -> Dialect? {
        switch kind {
        case .postgres, .redshift, .duckdb: Dialect(dollarQuotes: true)
        case .mysql, .mariadb: Dialect(hashComments: true, backslashEscapes: true)
        case .clickhouse, .bigquery: Dialect(backslashEscapes: true)
        case .sqlite, .oracle: Dialect()
        default: nil
        }
    }

    package static func format(_ statement: String, kind: DatabaseKind) -> String? {
        guard let dialect = dialect(kind) else { return nil }
        return format(statement, dialect: dialect)
    }

    // MARK: Tokens

    /// The statement's tokens; nil when a string, quoted name or comment is left open.
    package static func tokens(_ text: String, dialect: Dialect = Dialect()) -> [Token]? {
        let chars = Array(text.unicodeScalars)
        var out: [Token] = []
        var i = 0
        var spaced = false
        func isWordStart(_ c: Unicode.Scalar) -> Bool { c == "_" || c.properties.isAlphabetic }
        func isWordPart(_ c: Unicode.Scalar) -> Bool { isWordStart(c) || c == "$" || ("0"..."9").contains(c) }
        func slice(_ from: Int, _ to: Int) -> String {
            var s = String.UnicodeScalarView()
            s.append(contentsOf: chars[from..<to])
            return String(s)
        }
        func add(_ kind: Token.Kind, _ from: Int, _ to: Int) {
            out.append(Token(kind: kind, text: slice(from, to), spaced: spaced))
            spaced = false
        }
        while i < chars.count {
            let c = chars[i]
            let next: Unicode.Scalar? = i + 1 < chars.count ? chars[i + 1] : nil
            if c.properties.isWhitespace {
                spaced = true
                i += 1
            } else if (c == "-" && next == "-") || (c == "#" && dialect.hashComments) {
                let start = i
                while i < chars.count, chars[i] != "\n" { i += 1 }
                add(.lineComment, start, i)
            } else if c == "/", next == "*" {
                let start = i
                i += 2
                while i + 1 < chars.count, !(chars[i] == "*" && chars[i + 1] == "/") { i += 1 }
                guard i + 1 < chars.count else { return nil }
                i += 2
                add(.blockComment, start, i)
            } else if c == "'" {
                // E'…' (PostgreSQL) escapes with a backslash wherever it is written.
                let escaped = dialect.backslashEscapes || isEPrefix(out.last, adjacent: !spaced)
                let start = i
                i += 1
                var closed = false
                while i < chars.count {
                    if escaped, chars[i] == "\\" {
                        i += 2
                        continue
                    }
                    if chars[i] == "'" {
                        if i + 1 < chars.count, chars[i + 1] == "'" {
                            i += 2
                            continue
                        }
                        closed = true
                        i += 1
                        break
                    }
                    i += 1
                }
                guard closed else { return nil }
                add(.string, start, i)
            } else if c == "\"" || c == "`" {
                let start = i
                i += 1
                var closed = false
                while i < chars.count {
                    if c == "`", dialect.backslashEscapes, !dialect.hashComments, chars[i] == "\\" {
                        i += 2
                        continue
                    }
                    if chars[i] == c {
                        if i + 1 < chars.count, chars[i + 1] == c {
                            i += 2
                            continue
                        }
                        closed = true
                        i += 1
                        break
                    }
                    i += 1
                }
                guard closed else { return nil }
                add(.quoted, start, i)
            } else if c == "$", dialect.dollarQuotes, let tagEnd = dollarTag(chars, at: i) {
                let tag = slice(i, tagEnd)
                let start = i
                i = tagEnd
                let tagChars = Array(tag.unicodeScalars)
                var closed = false
                while i < chars.count {
                    if chars[i] == "$", i + tagChars.count <= chars.count, Array(chars[i..<(i + tagChars.count)]) == tagChars {
                        i += tagChars.count
                        closed = true
                        break
                    }
                    i += 1
                }
                guard closed else { return nil }
                add(.string, start, i)
            } else if ("0"..."9").contains(c) || (c == "." && next.map { ("0"..."9").contains($0) } == true && out.last?.kind != .word && out.last?.kind != .quoted) {
                let start = i
                while i < chars.count, ("0"..."9").contains(chars[i]) || chars[i] == "." || chars[i] == "_" { i += 1 }
                if i < chars.count, chars[i] == "e" || chars[i] == "E" {
                    var j = i + 1
                    if j < chars.count, chars[j] == "+" || chars[j] == "-" { j += 1 }
                    if j < chars.count, ("0"..."9").contains(chars[j]) {
                        i = j
                        while i < chars.count, ("0"..."9").contains(chars[i]) { i += 1 }
                    }
                }
                // `1abc` reads as one word to the lexer's eye: kept together.
                while i < chars.count, isWordPart(chars[i]) { i += 1 }
                add(.number, start, i)
            } else if isWordStart(c) {
                let start = i
                while i < chars.count, isWordPart(chars[i]) { i += 1 }
                add(.word, start, i)
            } else if (c == ":" || c == "@" || c == "$" || c == "?"), next.map(isWordPart) == true, !(c == ":" && out.last?.text == ":" && !spaced) {
                // A placeholder or variable: `:name`, `@var`, `$1`, `?1` — one token.
                let start = i
                i += 1
                while i < chars.count, isWordPart(chars[i]) { i += 1 }
                add(.word, start, i)
            } else {
                let start = i
                let three = i + 2 < chars.count ? slice(i, i + 3) : ""
                let two = i + 1 < chars.count ? slice(i, i + 2) : ""
                if ["->>", "#>>", "<=>"].contains(three) {
                    i += 3
                } else if ["<=", ">=", "<>", "!=", "::", "||", "->", "#>", "@>", "<@", ":=", "=>", "&&", "<<", ">>", "~*", "!~"].contains(two) {
                    i += 2
                } else {
                    i += 1
                }
                add(.symbol, start, i)
            }
        }
        return out
    }

    private static func isEPrefix(_ token: Token?, adjacent: Bool) -> Bool {
        guard adjacent, let token, token.kind == .word else { return false }
        return token.text == "E" || token.text == "e"
    }

    /// Where `$tag$` ends, when one starts at `i`.
    private static func dollarTag(_ chars: [Unicode.Scalar], at i: Int) -> Int? {
        var j = i + 1
        while j < chars.count, chars[j] == "_" || chars[j].properties.isAlphabetic || (j > i + 1 && ("0"..."9").contains(chars[j])) { j += 1 }
        guard j < chars.count, chars[j] == "$" else { return nil }
        return j + 1
    }

    // MARK: Layout

    private static let clauses: Set<String> = [
        "SELECT", "FROM", "WHERE", "GROUP", "ORDER", "HAVING", "LIMIT", "OFFSET", "UNION", "INTERSECT", "EXCEPT", "VALUES", "SET", "RETURNING",
        "WINDOW", "FETCH", "QUALIFY",
    ]
    private static let joinStarts: Set<String> = ["JOIN", "LEFT", "RIGHT", "INNER", "FULL", "CROSS", "NATURAL", "OUTER"]
    private static let joinWords: Set<String> = ["LEFT", "RIGHT", "INNER", "FULL", "CROSS", "NATURAL", "OUTER"]

    /// The statement laid out; nil when it can't be read, or when the layout
    /// would change a token (never: the check is a guard).
    package static func format(_ statement: String, dialect: Dialect = Dialect()) -> String? {
        let trimmed = statement.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, let tokens = tokens(trimmed, dialect: dialect) else { return nil }
        // Each open parenthesis: whether it holds a query (its lines break) and the clause outside it.
        struct Level {
            var query: Bool
            var clause = ""
            var between = false
        }
        var stack: [Level] = [Level(query: true)]
        var out = ""
        func indent(_ extra: Int = 0) -> String {
            let depth = stack.filter(\.query).count - 1
            return String(repeating: " ", count: 4 * (depth + extra))
        }
        func newline(_ extra: Int = 0) {
            while out.hasSuffix(" ") { out.removeLast() }
            if !out.hasSuffix("\n") { out += "\n" }
            out += indent(extra)
        }
        var lineCommentOpen = false
        for (index, token) in tokens.enumerated() {
            let upper = token.kind == .word ? token.text.uppercased() : ""
            let previous = index > 0 ? tokens[index - 1] : nil
            let previousUpper = previous.map { $0.kind == .word ? $0.text.uppercased() : "" } ?? ""
            let nextText = index + 1 < tokens.count ? tokens[index + 1].text : ""
            let breaks = stack.last?.query == true
            // A line may break only where the statement had whitespace, never inside `a.b`, `::int` or `:name`.
            let canBreak = index > 0 && breaks && (token.spaced || lineCommentOpen) && previous?.text != "." && previous?.text != "::"
            var broke = false
            if lineCommentOpen {
                let continues = (upper == "AND" || upper == "OR") && ["WHERE", "HAVING", "ON", "JOIN"].contains(stack.last?.clause ?? "")
                newline(continues ? 1 : 0)
                broke = true
                lineCommentOpen = false
            } else if canBreak, token.kind == .word {
                if clauses.contains(upper), nextText != "(" || upper == "VALUES" || upper == "SELECT" {
                    // DELETE FROM, IS DISTINCT FROM and WITHIN GROUP stay on their line.
                    let stays = (upper == "FROM" && ["DELETE", "DISTINCT"].contains(previousUpper)) || (upper == "GROUP" && previousUpper == "WITHIN")
                    if !stays {
                        newline()
                        broke = true
                    }
                } else if joinStarts.contains(upper), nextText != "(", !joinWords.contains(previousUpper) {
                    newline()
                    broke = true
                } else if upper == "AND" || upper == "OR", let level = stack.last, ["WHERE", "HAVING", "ON", "JOIN"].contains(level.clause) {
                    if upper == "AND", level.between {
                        stack[stack.count - 1].between = false
                    } else {
                        newline(1)
                        broke = true
                    }
                }
            }
            let atLineStart = out.reversed().prefix { $0 != "\n" }.allSatisfy { $0 == " " } && out.contains("\n")
            if !broke, index > 0, !atLineStart {
                if token.kind == .lineComment || token.kind == .blockComment {
                    out += token.spaced ? " " : ""
                } else if token.text == "," || token.text == ";" || token.text == ")" || token.text == "." || token.text == "::" {
                    // Never a space put before these; one the statement had is kept out too.
                } else if previous?.text == "(" || previous?.text == "." || previous?.text == "::" {
                    out += token.spaced ? " " : ""
                } else if previous?.text == "," {
                    out += " "
                } else {
                    out += token.spaced ? " " : ""
                }
            }
            // A closing parenthesis of a query: on its own line under its opening's line.
            if token.text == ")", stack.count > 1, stack.last?.query == true {
                stack.removeLast()
                newline()
                out += ")"
                continue
            }
            out += token.text
            if token.kind == .lineComment { lineCommentOpen = true }
            switch token.text {
            case "(":
                let opensQuery = ["SELECT", "WITH"].contains(nextText.uppercased())
                stack.append(Level(query: opensQuery))
                if opensQuery { newline() }
            case ")":
                if stack.count > 1 { stack.removeLast() }
            case ",":
                if breaks, let clause = stack.last?.clause, ["SELECT", "SET"].contains(clause) { newline(1) }
            default:
                break
            }
            if token.kind == .word, breaks {
                if clauses.contains(upper) || upper == "ON" || upper == "JOIN" || ["WHERE", "HAVING"].contains(upper) {
                    stack[stack.count - 1].clause = upper
                    stack[stack.count - 1].between = false
                }
                if upper == "BETWEEN" { stack[stack.count - 1].between = true }
            }
        }
        let laidOut = out.trimmingCharacters(in: .whitespacesAndNewlines)
        // Only whitespace moved: the same tokens, in the same order.
        guard let again = Self.tokens(laidOut, dialect: dialect), again.map(\.text) == tokens.map(\.text), again.map(\.kind) == tokens.map(\.kind) else { return nil }
        return laidOut
    }
}

/// A table's statements written out with its real columns (DB-N10): a
/// SELECT naming each column, and INSERT, UPDATE and DELETE templates
/// whose values are `:name` placeholders — asked for when run (DB-G7).
/// An UPDATE's and a DELETE's WHERE is the primary key when it is known,
/// else a placeholder condition to write. Pure.
package enum SQLTemplates {
    package enum Statement: String, CaseIterable, Sendable {
        case select, insert, update, delete

        package var title: String {
            switch self {
            case .select: "SELECT"
            case .insert: "INSERT"
            case .update: "UPDATE"
            case .delete: "DELETE"
            }
        }
    }

    /// `:name` as a placeholder takes it — letters, digits and `_` only;
    /// another name's placeholder is `:column_n`.
    package static func placeholder(_ column: String, at index: Int) -> String {
        let plain = column.range(of: #"^[A-Za-z_][A-Za-z0-9_]*$"#, options: .regularExpression) != nil
        return ":" + (plain ? column : "column_\(index + 1)")
    }

    /// `table` already qualified and quoted as the connection writes it;
    /// `quote` a column's name likewise.
    package static func make(
        _ statement: Statement, table: String, columns: [String], key: [String], limit: Int = 100, quote: (String) -> String
    ) -> String {
        let indexed = Array(columns.enumerated())
        let keyColumns = key.filter { columns.contains($0) }
        func placeholder(_ name: String) -> String { Self.placeholder(name, at: columns.firstIndex(of: name) ?? 0) }
        let condition =
            keyColumns.isEmpty
            ? "<condition>"
            : keyColumns.map { "\(quote($0)) = \(placeholder($0))" }.joined(separator: " AND ")
        switch statement {
        case .select:
            let list = columns.isEmpty ? "*" : columns.map(quote).joined(separator: ",\n    ")
            return "SELECT \(list)\nFROM \(table)\nLIMIT \(limit);"
        case .insert:
            guard !columns.isEmpty else { return "INSERT INTO \(table) VALUES (<values>);" }
            return "INSERT INTO \(table) (\(columns.map(quote).joined(separator: ", ")))\nVALUES (\(indexed.map { Self.placeholder($0.element, at: $0.offset) }.joined(separator: ", ")));"
        case .update:
            let set = columns.filter { !keyColumns.contains($0) }
            let assignments = (set.isEmpty ? columns : set).map { "\(quote($0)) = \(placeholder($0))" }
            return "UPDATE \(table)\nSET \(assignments.isEmpty ? "<column> = <value>" : assignments.joined(separator: ",\n    "))\nWHERE \(condition);"
        case .delete:
            return "DELETE FROM \(table)\nWHERE \(condition);"
        }
    }
}
