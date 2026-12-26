import Foundation

/// A one-table SELECT whose WHERE and ORDER BY can be written again in
/// place — the filter bar's and a header click's work. What it reads is
/// what `EditableQuery` takes (`SELECT * | columns FROM table [alias]
/// [WHERE …] [ORDER BY …] [LIMIT …]`), read more strictly: a statement it
/// isn't sure of is refused, and every one it writes is read again and
/// must say what was asked, everything else as it was. Pure.
/// docs/architecture.md, Database: Browsing a table.
package struct TableBrowse: Equatable {
    /// One of ORDER BY's, as written.
    package struct SortItem: Equatable {
        package var text: String
        /// The column it names; nil for an expression, a position.
        package var column: String?
        package var isQuoted = false
        package var ascending = true
        /// Its name as written, and what follows its direction (NULLS LAST).
        fileprivate var nameText = ""
        fileprivate var nulls = ""

        package static func make(_ column: String, ascending: Bool, dialect: SQLDialect) -> SortItem {
            let name = dialect.columnReference(column)
            return SortItem(text: name + (ascending ? "" : " DESC"), column: column, isQuoted: true, ascending: ascending, nameText: name)
        }

        fileprivate func turned(ascending: Bool) -> SortItem {
            var item = self
            item.ascending = ascending
            item.text = nameText + (ascending ? "" : " DESC") + nulls
            return item
        }
    }

    package private(set) var statement: String
    package private(set) var dialect: SQLDialect
    package private(set) var table: TableName
    /// The WHERE's expression on one line; "" for none.
    package private(set) var filter: String
    package private(set) var sort: [SortItem]
    /// What follows them, as written: LIMIT 100.
    private var tail: String
    /// Whether the filter has an OR a condition joined to it would fall into.
    private var filterNeedsParentheses: Bool

    /// WHERE's keyword to its last token, and the expression alone.
    private var whereRange: NSRange?
    private var filterRange: NSRange?
    private var orderRange: NSRange?
    private var sortRange: NSRange?
    /// Where a WHERE goes when there is none: after the table and its alias.
    private var tableEnd: Int
    /// A clause a line, as the statement is laid out.
    private var multiline: Bool

    // MARK: Reading

    package static func parse(_ statement: String, dialect: SQLDialect) -> TableBrowse? {
        guard case .success(let query) = EditableQuery.parse(statement), case .success(let all) = SQLScanner.tokens(statement, dialect: dialect) else { return nil }
        var tokens = all.filter { !$0.isComment }
        while tokens.last?.text == ";" { tokens.removeLast() }
        guard !tokens.contains(where: { $0.text == ";" }) else { return nil }
        let ns = statement as NSString
        func keyword(_ index: Int) -> String { tokens.indices.contains(index) ? tokens[index].keyword : "" }
        func text(_ index: Int) -> String { tokens.indices.contains(index) ? tokens[index].text : "" }
        func isName(_ index: Int) -> Bool {
            guard tokens.indices.contains(index) else { return false }
            return tokens[index].kind == .name || (tokens[index].kind == .word && !SQLTokens.reserved.contains(tokens[index].keyword))
        }
        guard keyword(0) == "SELECT" else { return nil }
        var at = 1
        // The select list: `*`, names, `t.name`, `t.*`.
        while true {
            if text(at) == "*" {
                at += 1
            } else {
                guard isName(at) else { return nil }
                at += 1
                if text(at) == "." {
                    guard text(at + 1) == "*" || isName(at + 1) else { return nil }
                    at += 2
                }
            }
            guard text(at) == "," else { break }
            at += 1
        }
        guard keyword(at) == "FROM" else { return nil }
        let multiline = ns.substring(with: NSRange(location: tokens[at - 1].end, length: tokens[at].range.location - tokens[at - 1].end)).unicodeScalars.contains("\n")
        at += 1
        guard isName(at), !["ONLY", "LATERAL", "TABLE", "UNNEST", "VALUES", "FINAL"].contains(keyword(at)) else { return nil }
        at += 1
        if text(at) == "." {
            guard tokens.indices.contains(at + 1), [.name, .word].contains(tokens[at + 1].kind) else { return nil }
            at += 2
        }
        let stops = Self.stops(dialect.engine)
        if keyword(at) == "AS" {
            guard isName(at + 1), !stops.contains(keyword(at + 1)) else { return nil }
            at += 2
        } else if isName(at), !stops.contains(keyword(at)), !(dialect.engine == .clickhouse && keyword(at) == "FINAL") {
            at += 1
        }
        if dialect.engine == .clickhouse, keyword(at) == "FINAL" { at += 1 }
        let tableEnd = tokens[at - 1].end

        /// From `start`, the first index at the top level that starts another clause.
        func clauseEnd(from start: Int) -> Int? {
            var depth = 0
            var index = start
            while index < tokens.count {
                switch text(index) {
                case "(", "[", "{": depth += 1
                case ")", "]", "}":
                    depth -= 1
                    if depth < 0 { return nil }
                default:
                    if depth == 0, Self.enders.contains(keyword(index)) { return index }
                    if depth == 0, stops.contains(keyword(index)) { return nil }
                    // IS DISTINCT FROM alone: any other FROM is another statement's.
                    if depth == 0, keyword(index) == "FROM", keyword(index - 1) != "DISTINCT" { return nil }
                }
                index += 1
            }
            return depth == 0 ? index : nil
        }
        func span(_ from: Int, _ to: Int) -> NSRange {
            NSRange(location: tokens[from].range.location, length: tokens[to - 1].end - tokens[from].range.location)
        }
        func oneLine(_ range: NSRange) -> String { Self.oneLine(all.filter { $0.range.location >= range.location && $0.end <= NSMaxRange(range) }) }

        var browse = TableBrowse(
            statement: statement, dialect: dialect, table: query.table, filter: "", sort: [], tail: "", filterNeedsParentheses: false, tableEnd: tableEnd,
            multiline: multiline)
        if keyword(at) == "WHERE" {
            guard let end = clauseEnd(from: at + 1), end > at + 1 else { return nil }
            let body = Array(tokens[(at + 1)..<end])
            // Oracle's ROWNUM is counted before the sort: sorted there, its rows would be others.
            if dialect.engine == .oracle, body.contains(where: { $0.keyword == "ROWNUM" }) { return nil }
            browse.whereRange = span(at, end)
            let range = span(at + 1, end)
            browse.filterRange = range
            browse.filter = oneLine(range)
            browse.filterNeedsParentheses = Self.hasLooseOr(body)
            at = end
        }
        if keyword(at) == "ORDER" {
            guard keyword(at + 1) == "BY", let end = clauseEnd(from: at + 2), end > at + 2 else { return nil }
            var depth = 0
            var start = at + 2
            for index in (at + 2)...end {
                let piece = index < end ? text(index) : ","
                if ["(", "[", "{"].contains(piece) { depth += 1 }
                if [")", "]", "}"].contains(piece) { depth -= 1 }
                guard piece == ",", depth == 0 else { continue }
                guard index > start else { return nil }
                let item = Self.sortItem(Array(tokens[start..<index]), text: oneLine(span(start, index)))
                // ORDER BY ALL is every column, not one beside another.
                if item.column?.uppercased() == "ALL", !item.isQuoted { return nil }
                browse.sort.append(item)
                start = index + 1
            }
            browse.orderRange = span(at, end)
            browse.sortRange = span(at + 2, end)
            at = end
        }
        // Only the row limits may follow.
        if at < tokens.count {
            guard Self.enders.contains(keyword(at)), keyword(at) != "ORDER" else { return nil }
            for index in at..<tokens.count {
                let token = tokens[index]
                let placeholder = index > at && tokens[index - 1].text == ":" && token.kind == .word
                guard token.kind == .number || [",", ":"].contains(token.text) || token.text.hasPrefix("$") || Self.limitWords.contains(token.keyword) || placeholder
                else { return nil }
            }
            browse.tail = oneLine(span(at, tokens.count))
        }
        return browse
    }

    /// Clauses that may follow a WHERE or an ORDER BY.
    private static let enders: Set<String> = ["ORDER", "LIMIT", "OFFSET", "FETCH"]
    private static let limitWords: Set<String> = ["LIMIT", "OFFSET", "FETCH", "FIRST", "NEXT", "ROW", "ROWS", "ONLY", "ALL", "NULL", "PERCENT", "WITH", "TIES"]

    /// Words at the top level that make it another statement than this one
    /// knows, by engine — a name one engine keeps is a column to the next.
    private static func stops(_ engine: SQLDialect.Engine) -> Set<String> {
        let shared: Set<String> = [
            "WHERE", "ORDER", "LIMIT", "OFFSET", "FETCH", "GROUP", "HAVING", "UNION", "INTERSECT", "EXCEPT", "WINDOW", "FOR", "INTO", "JOIN", "NATURAL",
            "CROSS", "LATERAL", "SELECT", "WITH", "RETURNING", "USING", "ON",
        ]
        switch engine {
        case .mysql, .mariadb: return shared.union(["LOCK", "PROCEDURE"])
        case .clickhouse: return shared.union(["SETTINGS", "FORMAT", "PREWHERE", "QUALIFY", "SAMPLE", "PARALLEL"])
        case .oracle: return shared.union(["MINUS", "CONNECT", "START", "MODEL"])
        case .redshift: return shared.union(["MINUS", "QUALIFY", "CONNECT", "START"])
        case .duckdb: return shared.union(["QUALIFY", "SAMPLE", "TABLESAMPLE"])
        case .bigquery: return shared.union(["QUALIFY", "TABLESAMPLE"])
        case .postgres: return shared.union(["TABLESAMPLE"])
        case .sqlite: return shared.union(["INDEXED"])
        }
    }

    private static func sortItem(_ tokens: [SQLScanner.Token], text: String) -> SortItem {
        var item = SortItem(text: text)
        var at = 0
        guard let first = tokens.first, first.name != nil else { return item }
        var named = first
        at = 1
        if tokens.count > 2, tokens[1].text == ".", tokens[2].name != nil {
            named = tokens[2]
            at = 3
        }
        let nameText = tokens[..<at].map(\.text).joined()
        var ascending = true
        if at < tokens.count, ["ASC", "DESC"].contains(tokens[at].keyword) {
            ascending = tokens[at].keyword == "ASC"
            at += 1
        }
        var nulls = ""
        if at + 1 < tokens.count, tokens[at].keyword == "NULLS", ["FIRST", "LAST"].contains(tokens[at + 1].keyword) {
            nulls = " " + tokens[at].text + " " + tokens[at + 1].text
            at += 2
        }
        guard at == tokens.count else { return item }
        item.column = named.name
        item.isQuoted = named.kind == .name
        item.ascending = ascending
        item.nameText = nameText
        item.nulls = nulls
        return item
    }

    /// An OR at the top level (or what binds as loosely): AND after it would take only its last part.
    private static func hasLooseOr(_ tokens: [SQLScanner.Token]) -> Bool {
        var depth = 0
        for (index, token) in tokens.enumerated() {
            if ["(", "[", "{"].contains(token.text) { depth += 1 }
            if [")", "]", "}"].contains(token.text) { depth -= 1 }
            guard depth == 0 else { continue }
            if ["OR", "XOR", "CASE"].contains(token.keyword) { return true }
            // MySQL's `||` is an OR; `:=` binds loosest of all.
            if token.text == "|", index > 0, tokens[index - 1].text == "|", tokens[index - 1].end == token.range.location { return true }
            if token.text == "=", index > 0, tokens[index - 1].text == ":" { return true }
        }
        return false
    }

    /// Tokens on one line: every space between them one space, a `--`
    /// comment a `/* … */` — or it would take what follows with it.
    private static func oneLine(_ tokens: [SQLScanner.Token]) -> String {
        var out = ""
        var end: Int?
        for token in tokens {
            var text = token.text
            if token.kind == .lineComment {
                let words = text.drop { $0 == "-" || $0 == "#" }.trimmingCharacters(in: .whitespaces)
                if words.isEmpty || words.contains("*/") || words.contains("/*") { continue }
                text = "/* \(words) */"
            } else if token.kind == .blockComment {
                text = text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: " ")
            }
            if let end, token.range.location > end || token.kind == .lineComment { out += " " }
            out += text
            end = token.end
        }
        return out
    }

    // MARK: The filter

    /// The statement with `expression` as its WHERE — or none, for an empty
    /// one. Refused, with why, when it would be more than a condition.
    package func filtered(by expression: String) -> Result<TableBrowse, BrowseRefusal> {
        let condition: String
        switch Self.condition(expression, dialect: dialect) {
        case .success(let read): condition = read
        case .failure(let refusal): return .failure(refusal)
        }
        guard condition != filter else { return .success(self) }
        return rewritten(filter: condition, sort: nil)
    }

    /// An expression on one line, when it is one condition and nothing else. Pure.
    package static func condition(_ expression: String, dialect: SQLDialect) -> Result<String, BrowseRefusal> {
        var tokens: [SQLScanner.Token]
        switch SQLScanner.tokens(expression, dialect: dialect) {
        case .failure(let refusal): return .failure(.scan(refusal))
        case .success(let read): tokens = read
        }
        // `WHERE total > 5`, typed whole.
        if tokens.first?.keyword == "WHERE" { tokens.removeFirst() }
        if tokens.isEmpty { return .success("") }
        let words = tokens.filter { !$0.isComment }
        guard !words.isEmpty else { return .failure(tokens[0].kind == .lineComment ? .lineComment : .onlyAComment) }
        guard !words.contains(where: { $0.text == ";" }) else { return .failure(.semicolon) }
        guard !tokens.contains(where: { $0.kind == .lineComment }) else { return .failure(.lineComment) }
        let stops = Self.stops(dialect.engine).union(["FROM"])
        var open: [String] = []
        for (index, token) in words.enumerated() {
            let next = words[safe: index + 1]?.keyword ?? ""
            switch token.text {
            case "(", "[", "{": open.append(token.text)
            case ")", "]", "}":
                let pair = [")": "(", "]": "[", "}": "{"][token.text]
                guard open.popLast() == pair else { return .failure(.parenthesis) }
            default: break
            }
            let keyword = token.keyword
            if open.isEmpty, stops.contains(keyword), !(keyword == "FROM" && index > 0 && words[index - 1].keyword == "DISTINCT") {
                return .failure(.clause(token.text))
            }
            // Inside a subquery too: a new table or file, rows locked or written.
            if keyword == "INTO" { return .failure(.clause(token.text)) }
            if keyword == "FOR", ["UPDATE", "SHARE", "NO", "KEY"].contains(next) { return .failure(.locks) }
            if keyword == "LOCK", next == "IN" { return .failure(.locks) }
            if token.text == "(", ["INSERT", "UPDATE", "DELETE", "MERGE"].contains(next) { return .failure(.writes) }
            if dialect.engine == .oracle, keyword == "ROWNUM" { return .failure(.rownum) }
        }
        guard open.isEmpty else { return .failure(.parenthesis) }
        // A comment at either end belongs to nothing: the clause ends at its last word.
        while tokens.first?.isComment == true { tokens.removeFirst() }
        while tokens.last?.isComment == true { tokens.removeLast() }
        return .success(oneLine(tokens))
    }

    /// The statement with a condition added to its WHERE (Filter by This Value).
    package func adding(_ condition: String) -> Result<TableBrowse, BrowseRefusal> {
        if filter.isEmpty { return filtered(by: condition) }
        // Asked again: it is there already.
        if filter == condition || (!filterNeedsParentheses && filter.hasSuffix(" AND " + condition)) { return .success(self) }
        return filtered(by: (filterNeedsParentheses ? "(\(filter))" : filter) + " AND " + condition)
    }

    // MARK: The sort

    package enum Direction: Equatable, Sendable { case ascending, descending, none }

    /// Which of the sort's items is `column`'s.
    package func sortIndex(of column: String) -> Int? {
        sort.firstIndex { $0.column == column }
            ?? sort.firstIndex { item in
                guard let name = item.column, !item.isQuoted || dialect.foldsQuotedNames else { return false }
                return name.caseInsensitiveCompare(column) == .orderedSame
            }
    }

    /// What a header click does next to a column: ascending, descending,
    /// none — ascending again when it sorts after another.
    package func nextDirection(of column: String) -> Direction {
        guard let index = sortIndex(of: column), index == 0 else { return .ascending }
        return sort[index].ascending ? .descending : .none
    }

    /// The statement sorted by `column` first. The person's own ORDER BY
    /// stays after it; `replacing`, the column a header click put there
    /// before, goes.
    package func sorted(by column: String, _ direction: Direction, replacing: String? = nil) -> Result<TableBrowse, BrowseRefusal> {
        var items = sort
        let index = sortIndex(of: column)
        let existing = index.map { sort[$0] }
        var drop: Set<Int> = []
        if let index { drop.insert(index) }
        if let replacing, replacing != column, sortIndex(of: replacing) == 0 { drop.insert(0) }
        items = items.enumerated().filter { !drop.contains($0.offset) }.map(\.element)
        if direction != .none {
            let ascending = direction == .ascending
            items.insert(existing?.turned(ascending: ascending) ?? .make(column, ascending: ascending, dialect: dialect), at: 0)
        }
        return rewritten(filter: nil, sort: items)
    }

    /// The statement without its ORDER BY.
    package func unsorted() -> Result<TableBrowse, BrowseRefusal> { rewritten(filter: nil, sort: []) }

    // MARK: Writing

    /// The statement with its clauses replaced (nil: kept, byte for byte),
    /// read again: what it says now must be what was asked.
    private func rewritten(filter newFilter: String?, sort newSort: [SortItem]?) -> Result<TableBrowse, BrowseRefusal> {
        let text = NSMutableString(string: statement)
        let gap = multiline ? "\n" : " "
        // The later clause first: the earlier one's place holds.
        if let newSort {
            let list = newSort.map(\.text).joined(separator: ", ")
            if let orderRange, let sortRange {
                if newSort.isEmpty { remove(orderRange, from: text) } else { text.replaceCharacters(in: sortRange, with: list) }
            } else if !newSort.isEmpty {
                text.insert(gap + "ORDER BY " + list, at: whereRange.map(NSMaxRange) ?? tableEnd)
            }
        }
        if let newFilter {
            if let whereRange, let filterRange {
                if newFilter.isEmpty { remove(whereRange, from: text) } else { text.replaceCharacters(in: filterRange, with: newFilter) }
            } else if !newFilter.isEmpty {
                text.insert(gap + "WHERE " + newFilter, at: tableEnd)
            }
        }
        guard let read = Self.parse(text as String, dialect: dialect), read.table == table, read.tail == tail, read.filter == newFilter ?? filter,
            read.sort.map(\.text) == (newSort ?? sort).map(\.text)
        else { return .failure(.unreadable) }
        return .success(read)
    }

    /// A clause out with the space before it — kept after a `--` comment, whose line it ends.
    private func remove(_ range: NSRange, from text: NSMutableString) {
        var start = range.location
        var end = NSMaxRange(range)
        while start > 0, let space = Unicode.Scalar(text.character(at: start - 1)), space.properties.isWhitespace { start -= 1 }
        if case .success(let tokens) = SQLScanner.tokens(statement, dialect: dialect), tokens.contains(where: { $0.kind == .lineComment && $0.end == start }) {
            start = range.location
            // The clause's own line goes, not left empty.
            if start > 0, text.character(at: start - 1) == 0x0A, end < text.length, text.character(at: end) == 0x0A { end += 1 }
        }
        text.deleteCharacters(in: NSRange(location: start, length: end - start))
    }
}

extension TableBrowse {
    /// The columns the word before the caret may be the start of, those it
    /// starts first; nothing in a string, a comment or a quoted name. Pure.
    package static func completion(before text: String, columns: [String], dialect: SQLDialect) -> (typed: String, columns: [String])? {
        guard case .success(let tokens) = SQLScanner.tokens(text, dialect: dialect), let last = tokens.last, last.kind == .word, last.end == (text as NSString).length
        else { return nil }
        let typed = last.text
        let starts = columns.filter { $0.lowercased().hasPrefix(typed.lowercased()) }
        let holds = columns.filter { !starts.contains($0) && $0.localizedCaseInsensitiveContains(typed) }
        let found = starts + holds
        // Written whole already: nothing to offer, so ↩ runs the filter.
        guard !found.isEmpty, !found.contains(where: { dialect.plainReference($0) == typed }) else { return nil }
        return (typed, found)
    }
}

/// Why a filter or a sort isn't run — said at the bar.
package enum BrowseRefusal: Error, Equatable {
    case scan(SQLScanner.Refusal)
    case semicolon, lineComment, onlyAComment, parenthesis, locks, writes, rownum, unreadable
    case clause(String)
    case said(String)

    package var message: String {
        switch self {
        case .scan(.openString): "A quote is left open: close it with '."
        case .scan(.openName): "A quoted name is left open."
        case .scan(.openComment): "A comment is left open: close it with */."
        case .scan(.versionedComment): "The server would run what is inside /*! … */: leave it out."
        case .scan(.ambiguous(let what)): "Not read safely: it has \(what). Write it in the console."
        case .semicolon: "A filter is one condition: a ; would end the statement."
        case .lineComment: "A -- comment would take the rest of the statement with it: use /* … */."
        case .onlyAComment: "Only a comment: there is no condition in it."
        case .parenthesis: "Its parentheses don't pair up."
        case .locks: "It would lock the rows it reads: a filter only reads."
        case .writes: "It would change rows: a filter only reads."
        case .rownum: "Oracle counts ROWNUM before it sorts: write it in the console."
        case .clause(let word): "\(word.uppercased()) starts another clause: a filter is only what follows WHERE. A column of that name goes in quotes."
        case .unreadable: "The statement can't be written again safely: change it in the console."
        case .said(let words): words
        }
    }
}

extension SQLDialect {
    /// Whether two quoted names that differ in case are the same column.
    package var foldsQuotedNames: Bool {
        switch engine {
        case .mysql, .mariadb, .sqlite, .duckdb, .bigquery, .redshift: true
        case .postgres, .oracle, .clickhouse: false
        }
    }

    /// A result's column as a condition or a sort names it: quoted — but a
    /// row's own address, which is no column's name.
    package func columnReference(_ name: String) -> String {
        if engine == .sqlite, ["rowid", "_rowid_", "oid"].contains(name.lowercased()) { return name }
        if engine == .oracle, name == "ROWID" { return name }
        return identifier(name)
    }

    /// A column's name as a person would write it: quoted only when it has to be.
    package func plainReference(_ name: String) -> String {
        let pattern = engine == .oracle ? #"^[A-Z][A-Z0-9_]*$"# : engine == .postgres || engine == .redshift ? #"^[a-z_][a-z0-9_]*$"# : #"^[A-Za-z_][A-Za-z0-9_]*$"#
        let plain = name.range(of: pattern, options: .regularExpression) != nil && !Self.words.contains(name.uppercased())
        return plain ? name : columnReference(name)
    }

    /// Words some engine keeps for itself: a column called one is quoted.
    private static let words: Set<String> = SQLTokens.reserved.union([
        "ALTER", "ANALYZE", "AND", "ANY", "ARRAY", "ASC", "BETWEEN", "BOTH", "BY", "CHECK", "COLLATE", "COLUMN", "COMMENT", "CONSTRAINT", "CREATE", "CURRENT",
        "CURRENT_DATE", "CURRENT_TIME", "CURRENT_TIMESTAMP", "CURRENT_USER", "DATE", "DEFAULT", "DELETE", "DESC", "DROP", "ELSE", "END", "EXISTS", "FALSE",
        "FOREIGN", "FORMAT", "GRANT", "GROUPS", "IF", "IN", "INDEX", "INSERT", "INTERVAL", "IS", "KEY", "KEYS", "LEVEL", "LIKE", "LOCK", "MINUS", "MODE",
        "NUMBER", "OF", "OR", "PLACING", "PRIMARY", "QUALIFY", "RANGE", "RANK", "REFERENCES", "RETURNING", "ROW", "ROWNUM", "ROWS", "SAMPLE", "SESSION",
        "SESSION_USER", "SET", "SETTINGS", "SIZE", "SOME", "START", "SYMMETRIC", "TABLE", "THEN", "TO", "TRAILING", "TRUE", "UID", "UNIQUE", "UPDATE", "USER",
        "VALUES", "VIEW", "WHEN", "WITH",
    ])
}
