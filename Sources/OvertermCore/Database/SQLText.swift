import Foundation

/// SQL as text: where its statements are, what a statement does, and what
/// the caret is in the middle of writing. Pure — no database is asked.
package enum SQLText {
    // MARK: Statements

    /// The statements of `text`, each one's range without its `;` and the
    /// space around it. A `;` inside a string, a quoted name, a comment or a
    /// PostgreSQL `$tag$…$tag$` body doesn't end one.
    package static func statements(in text: String) -> [NSRange] {
        let ns = text as NSString
        let length = ns.length
        var ranges: [NSRange] = []
        var start = 0
        var i = 0
        func add(_ end: Int) {
            let range = trimmed(NSRange(location: start, length: end - start), in: ns)
            if range.length > 0 { ranges.append(range) }
        }
        while i < length {
            let c = ns.character(at: i)
            switch c {
            case 0x27, 0x22, 0x60:  // ' " `
                i = skipQuoted(ns, from: i, quote: c)
                continue
            case 0x2D where i + 1 < length && ns.character(at: i + 1) == 0x2D:  // --
                i = skipLine(ns, from: i)
                continue
            case 0x23:  // # (MySQL's line comment)
                i = skipLine(ns, from: i)
                continue
            case 0x2F where i + 1 < length && ns.character(at: i + 1) == 0x2A:  // /*
                let close = ns.range(of: "*/", options: [], range: NSRange(location: i + 2, length: length - i - 2))
                i = close.location == NSNotFound ? length : NSMaxRange(close)
                continue
            case 0x24:  // $tag$ … $tag$
                if let end = skipDollarQuoted(ns, from: i) {
                    i = end
                    continue
                }
            case 0x3B:  // ;
                add(i)
                start = i + 1
            default:
                break
            }
            i += 1
        }
        add(length)
        return ranges
    }

    /// The statement the caret is in — or, between two, the one it just left.
    package static func statement(at caret: Int, in text: String) -> NSRange? {
        let all = statements(in: text)
        if let inside = all.first(where: { caret >= $0.location && caret <= NSMaxRange($0) }) { return inside }
        return all.last { NSMaxRange($0) <= caret } ?? all.first
    }

    private static func trimmed(_ range: NSRange, in ns: NSString) -> NSRange {
        var start = range.location
        var end = NSMaxRange(range)
        let space = CharacterSet.whitespacesAndNewlines
        func isSpace(_ i: Int) -> Bool { Unicode.Scalar(ns.character(at: i)).map(space.contains) ?? false }
        while start < end, isSpace(start) { start += 1 }
        while end > start, isSpace(end - 1) { end -= 1 }
        return NSRange(location: start, length: end - start)
    }

    static func skipQuoted(_ ns: NSString, from i: Int, quote: unichar) -> Int {
        var j = i + 1
        while j < ns.length {
            let c = ns.character(at: j)
            if c == 0x5C, quote != 0x60 {  // a backslash escape (MySQL's strings)
                j += 2
                continue
            }
            if c == quote {
                // A doubled quote is the quote itself.
                if j + 1 < ns.length, ns.character(at: j + 1) == quote {
                    j += 2
                    continue
                }
                return j + 1
            }
            j += 1
        }
        return ns.length
    }

    static func skipLine(_ ns: NSString, from i: Int) -> Int {
        let newline = ns.range(of: "\n", options: [], range: NSRange(location: i, length: ns.length - i))
        return newline.location == NSNotFound ? ns.length : newline.location
    }

    static func skipDollarQuoted(_ ns: NSString, from i: Int) -> Int? {
        var j = i + 1
        while j < ns.length {
            let c = ns.character(at: j)
            if c == 0x24 { break }
            guard (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || (c >= 0x30 && c <= 0x39) || c == 0x5F else { return nil }
            j += 1
        }
        guard j < ns.length else { return nil }
        let tag = ns.substring(with: NSRange(location: i, length: j - i + 1))
        let close = ns.range(of: tag, options: [], range: NSRange(location: j + 1, length: ns.length - j - 1))
        return close.location == NSNotFound ? ns.length : NSMaxRange(close)
    }

    // MARK: Parameters (DB-G7)

    /// A `:name` in a statement, where it is.
    package struct Placeholder: Equatable, Sendable {
        package var name: String
        package var range: NSRange
    }

    /// The `:name` placeholders of `text`, in order — outside strings,
    /// quoted names, comments and `$tag$` bodies. Never PostgreSQL's
    /// `::type` cast, MySQL's `:=`, an array slice's `[1:n]`, nor `$1` or
    /// `?`: `$1` is a function body's own, `?` an operator. Pure.
    package static func placeholders(in text: String) -> [Placeholder] {
        let ns = text as NSString
        let length = ns.length
        var found: [Placeholder] = []
        func isNameStart(_ c: unichar) -> Bool { (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || c == 0x5F }
        func isNameChar(_ c: unichar) -> Bool { isNameStart(c) || (c >= 0x30 && c <= 0x39) }
        var i = 0
        while i < length {
            let c = ns.character(at: i)
            switch c {
            case 0x27, 0x22, 0x60:  // ' " `
                i = skipQuoted(ns, from: i, quote: c)
                continue
            case 0x2D where i + 1 < length && ns.character(at: i + 1) == 0x2D:  // --
                i = skipLine(ns, from: i)
                continue
            case 0x23:  // #
                i = skipLine(ns, from: i)
                continue
            case 0x2F where i + 1 < length && ns.character(at: i + 1) == 0x2A:  // /*
                let close = ns.range(of: "*/", options: [], range: NSRange(location: i + 2, length: length - i - 2))
                i = close.location == NSNotFound ? length : NSMaxRange(close)
                continue
            case 0x24:  // $tag$ … $tag$
                if let end = skipDollarQuoted(ns, from: i) {
                    i = end
                    continue
                }
            case 0x3A:  // :
                // `::` is a cast: both colons passed over.
                if i + 1 < length, ns.character(at: i + 1) == 0x3A {
                    i += 2
                    continue
                }
                let before = i > 0 ? ns.character(at: i - 1) : 0x20
                guard i + 1 < length, isNameStart(ns.character(at: i + 1)), !isNameChar(before), before != 0x5D else { break }
                var end = i + 1
                while end < length, isNameChar(ns.character(at: end)) { end += 1 }
                found.append(Placeholder(name: ns.substring(with: NSRange(location: i + 1, length: end - i - 1)), range: NSRange(location: i, length: end - i)))
                i = end
                continue
            default:
                break
            }
            i += 1
        }
        return found
    }

    /// `text` with each placeholder replaced by `value(name)`; one it
    /// gives nil for kept. Pure.
    package static func replacingPlaceholders(in text: String, _ value: (String) -> String?) -> String {
        let ns = NSMutableString(string: text)
        for placeholder in placeholders(in: text).reversed() {
            guard let replacement = value(placeholder.name) else { continue }
            ns.replaceCharacters(in: placeholder.range, with: replacement)
        }
        return ns as String
    }

    // MARK: What a statement does

    /// Its first word, upper-cased, comments skipped: SELECT, INSERT, WITH…
    package static func verb(of statement: String) -> String {
        var text = Substring(statement)
        while true {
            text = text.drop { $0.isWhitespace }
            if text.hasPrefix("--") || text.hasPrefix("#") {
                // A `\r\n` is one Character.
                text = text.drop { !$0.isNewline }
            } else if text.hasPrefix("/*"), let close = text.range(of: "*/") {
                text = text[close.upperBound...]
            } else {
                break
            }
        }
        return String(text.prefix { $0.isLetter }).uppercased()
    }

    /// Statements that only read. Everything else is refused on a read-only
    /// connection. WITH counts as a read: a CTE that writes is rare, and the
    /// database's own read-only mode (set where it has one) catches it.
    package static func onlyReads(_ statement: String) -> Bool {
        ["SELECT", "WITH", "SHOW", "DESCRIBE", "DESC", "EXPLAIN", "VALUES", "TABLE", "PRAGMA"].contains(verb(of: statement))
    }

    /// Why a statement should be asked about first; nil when it needn't be.
    package static func danger(of statement: String) -> String? {
        let verb = verb(of: statement)
        let upper = stripped(statement).uppercased()
        switch verb {
        case "DROP": return "It drops \(upper.split(separator: " ").dropFirst().prefix(2).joined(separator: " ").lowercased())."
        case "TRUNCATE": return "It empties the table."
        case "DELETE", "UPDATE":
            return upper.range(of: #"\bWHERE\b"#, options: .regularExpression) == nil
                ? "It has no WHERE: every row of the table is \(verb == "DELETE" ? "deleted" : "changed")."
                : nil
        default: return nil
        }
    }

    /// The statement with its strings and comments blanked — so a WHERE in a
    /// string isn't taken for one.
    package static func stripped(_ statement: String) -> String {
        let ns = statement as NSString
        var out = ""
        var i = 0
        while i < ns.length {
            let c = ns.character(at: i)
            if c == 0x27 || c == 0x22 {
                i = skipQuoted(ns, from: i, quote: c)
                out += " ''"
                continue
            }
            if c == 0x2D, i + 1 < ns.length, ns.character(at: i + 1) == 0x2D {
                i = skipLine(ns, from: i)
                continue
            }
            if c == 0x2F, i + 1 < ns.length, ns.character(at: i + 1) == 0x2A {
                let close = ns.range(of: "*/", options: [], range: NSRange(location: i + 2, length: ns.length - i - 2))
                i = close.location == NSNotFound ? ns.length : NSMaxRange(close)
                // `DELETE/**/FROM` is two words.
                out += " "
                continue
            }
            out += String(utf16CodeUnits: [c], count: 1)
            i += 1
        }
        return out
    }

    // MARK: Completion

    /// What the caret is in the middle of writing.
    package enum CompletionContext: Equatable {
        /// A table (or view) — after FROM, JOIN, INTO, UPDATE, TABLE.
        case table(schema: String?, prefix: String)
        /// A column of `table` — after `alias.` or `table.`.
        case qualifiedColumn(table: String, prefix: String)
        /// Anything: a keyword, a column of the statement's tables, a table.
        case any(prefix: String)
    }

    /// From the statement's text up to the caret.
    package static func completionContext(before text: String) -> CompletionContext {
        let ns = text as NSString
        var start = ns.length
        func isWord(_ c: unichar) -> Bool {
            (c >= 0x30 && c <= 0x39) || (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || c == 0x5F || c > 0x7F
        }
        while start > 0, isWord(ns.character(at: start - 1)) { start -= 1 }
        let prefix = ns.substring(from: start)
        // `x.` before the word: a qualified name.
        if start > 0, ns.character(at: start - 1) == 0x2E {
            var qualifierStart = start - 1
            while qualifierStart > 0,
                isWord(ns.character(at: qualifierStart - 1)) || ns.character(at: qualifierStart - 1) == 0x22
                    || ns.character(at: qualifierStart - 1) == 0x60
            {
                qualifierStart -= 1
            }
            let qualifier = unquote(ns.substring(with: NSRange(location: qualifierStart, length: start - 1 - qualifierStart)))
            let before = ns.substring(to: qualifierStart)
            if lastKeyword(before).map(tableKeywords.contains) == true { return .table(schema: qualifier, prefix: prefix) }
            return .qualifiedColumn(table: qualifier, prefix: prefix)
        }
        if lastKeyword(ns.substring(to: start)).map(tableKeywords.contains) == true { return .table(schema: nil, prefix: prefix) }
        return .any(prefix: prefix)
    }

    package static let tableKeywords: Set<String> = ["FROM", "JOIN", "INTO", "UPDATE", "TABLE", "DESCRIBE", "DESC"]

    /// The word before the caret's word, upper-cased; nil when what is
    /// before it isn't a word (a comma, a parenthesis).
    private static func lastKeyword(_ text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let word = trimmed.reversed().prefix { $0.isLetter }
        return word.isEmpty ? nil : String(word.reversed()).uppercased()
    }

    /// The tables a statement names, with what they are called in it:
    /// `FROM orders o JOIN public.users AS u` → o: orders, u: public.users.
    package static func tables(in statement: String) -> [(name: String, schema: String?, alias: String?)] {
        let text = stripped(statement)
        let pattern =
            #"(?i)\b(?:FROM|JOIN|UPDATE|INTO)\s+((?:[`"]?[\w$]+[`"]?\.)?[`"]?[\w$]+[`"]?)(?:\s+(?:AS\s+)?([A-Za-z_][\w$]*))?"#
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return [] }
        let ns = text as NSString
        let reserved: Set<String> = [
            "WHERE", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "ON", "USING", "GROUP", "ORDER", "LIMIT", "SET",
            "VALUES", "SELECT", "UNION", "HAVING", "WINDOW", "OFFSET", "NATURAL", "LATERAL", "AS",
        ]
        var found: [(String, String?, String?)] = []
        for match in regex.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
            let qualified = ns.substring(with: match.range(at: 1))
            let parts = qualified.split(separator: ".").map { unquote(String($0)) }
            var alias = match.range(at: 2).location == NSNotFound ? nil : ns.substring(with: match.range(at: 2))
            if let candidate = alias, reserved.contains(candidate.uppercased()) { alias = nil }
            found.append((parts.last ?? qualified, parts.count > 1 ? parts.first : nil, alias))
        }
        return found
    }

    package static func unquote(_ name: String) -> String {
        name.trimmingCharacters(in: CharacterSet(charactersIn: "\"`[]"))
    }

    /// The keywords completion offers, the common ones.
    package static let keywords = [
        "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "IN", "IS", "NULL", "LIKE", "ILIKE", "BETWEEN", "EXISTS", "JOIN", "LEFT JOIN",
        "RIGHT JOIN", "INNER JOIN", "FULL JOIN", "CROSS JOIN", "ON", "USING", "GROUP BY", "ORDER BY", "HAVING", "LIMIT", "OFFSET",
        "DISTINCT", "AS", "CASE", "WHEN", "THEN", "ELSE", "END", "UNION", "UNION ALL", "INSERT INTO", "VALUES", "UPDATE", "SET",
        "DELETE FROM", "CREATE TABLE", "ALTER TABLE", "DROP TABLE", "WITH", "RETURNING", "COUNT", "SUM", "AVG", "MIN", "MAX",
        "COALESCE", "CAST", "NOW()", "CURRENT_DATE", "ASC", "DESC", "TRUE", "FALSE", "EXPLAIN", "DESCRIBE", "SHOW TABLES",
    ]
}

// MARK: What an agent may run unasked

extension SQLText {
    /// Whether an agent's statement only reads, judged more strictly than
    /// a person's: a WITH that hides an INSERT, UPDATE, DELETE or MERGE,
    /// an INTO (a new table, or a file), a PRAGMA that sets, and a second
    /// statement write. Text can't see what a function does — a read-only
    /// connection is the database's own guarantee.
    package static func agentReads(_ statement: String) -> Bool {
        guard onlyReads(statement) else { return false }
        let upper = agentText(statement)
        guard isOne(upper) else { return false }
        let writes = #"\b(INSERT|UPDATE|DELETE|MERGE|DROP|ALTER|CREATE|TRUNCATE|GRANT|REVOKE|COPY|CALL|INTO)\b"#
        if upper.range(of: writes, options: .regularExpression) != nil { return false }
        switch verb(of: statement) {
        // EXPLAIN ANALYZE runs what it explains.
        case "EXPLAIN": return upper.range(of: #"\b(EXECUTE|REFRESH)\b"#, options: .regularExpression) == nil
        case "PRAGMA": return pragmaReads(upper)
        default: return true
        }
    }

    /// What an agent's statement is judged by, upper-cased: itself without
    /// its strings and comments where every engine finds those in the same
    /// places, else all of it. A word in a string may then count as a
    /// write, and is asked about; one that is run is never missed.
    package static func agentText(_ statement: String) -> String {
        (readsAlike(statement) ? stripped(statement) : statement).uppercased()
    }

    /// No `;` but at its end.
    package static func isOne(_ text: String) -> Bool {
        let end = CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: ";"))
        return !text.trimmingCharacters(in: end).utf8.contains(UInt8(ascii: ";"))
    }

    /// Whether every engine finds this text's strings, names and comments in
    /// the same places. A backslash ends no string in PostgreSQL and escapes
    /// its quote in MySQL; `#`, `$tag$`, `[…]`, `/*!`, a comment in a
    /// comment, a lone carriage return after `--`: each is read two ways, and
    /// what is hidden from one engine another runs.
    package static func readsAlike(_ statement: String) -> Bool {
        let units = Array(statement.utf16)
        let marks = Set("'\"`;\\#$".utf16)
        func at(_ i: Int) -> UInt16 { i < units.count ? units[i] : 0 }
        func startsComment(_ i: Int) -> Bool { at(i) == 0x2D && at(i + 1) == 0x2D || at(i) == 0x2F && at(i + 1) == 0x2A }
        /// The next `close`, with nothing on the way that would mean something outside.
        func plainEnd(from start: Int, close: UInt16) -> Int? {
            var j = start
            while j < units.count, units[j] != close {
                if marks.contains(units[j]) || startsComment(j) { return nil }
                j += 1
            }
            return j < units.count ? j : nil
        }
        var i = 0
        /// Up to here brackets are known to close: one in another ends at the same `]`.
        var closed = 0
        while i < units.count {
            let c = units[i]
            switch c {
            case 0x27, 0x22:  // ' "
                // BigQuery's '''…''' holds single ones.
                if at(i + 1) == c, at(i + 2) == c { return false }
                var j = i + 1
                while at(j) != c || at(j + 1) == c {
                    if j >= units.count || units[j] == 0x5C { return false }
                    j += units[j] == c ? 2 : 1
                }
                i = j + 1
            case 0x60:  // `
                guard let end = plainEnd(from: i + 1, close: c) else { return false }
                i = end + 1
            case 0x5B:  // [ — a name in SQLite, an array elsewhere
                if i >= closed {
                    guard let end = plainEnd(from: i + 1, close: 0x5D) else { return false }
                    closed = end
                }
                i += 1
            case 0x2D where at(i + 1) == 0x2D:  // --
                // `5--1` is a sum to MySQL.
                if i + 2 < units.count, at(i + 2) > 0x20 { return false }
                while i < units.count, units[i] != 0x0A {
                    if units[i] == 0x0D, at(i + 1) != 0x0A { return false }
                    i += 1
                }
            case 0x2F where at(i + 1) == 0x2A:  // /*
                // MySQL runs what is in `/*! … */`, MariaDB in `/*M! … */`.
                if at(i + 2) == 0x21 || at(i + 2) == 0x4D && at(i + 3) == 0x21 { return false }
                i += 2
                while at(i) != 0x2A || at(i + 1) != 0x2F {
                    if i >= units.count || startsComment(i) && at(i) == 0x2F { return false }
                    i += 1
                }
                i += 2
            case 0x2F where at(i + 1) == 0x2F: return false  // a comment or a division
            case 0x24:  // $ — `$tag$` opens a string, `$1` is a parameter
                var j = i + 1
                while j < units.count, isWord(units[j]) { j += 1 }
                if at(j) == 0x24 { return false }
                i = j
            case 0, 0x23, 0x5C: return false  // # \
            case 0x2018, 0x2019, 0x201C, 0x201D: return false  // ‘ ’ “ ” are quotes to ClickHouse
            default: i += 1
            }
        }
        return true
    }

    private static func isWord(_ c: UInt16) -> Bool {
        (c >= 0x30 && c <= 0x39) || (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || c == 0x5F || c > 0x7F
    }

    /// SQLite's PRAGMAs that look something up: what stands in their
    /// parentheses is what for. Any other sets it.
    private static let lookups: Set<String> = [
        "TABLE_INFO", "TABLE_XINFO", "TABLE_LIST", "INDEX_LIST", "INDEX_INFO", "INDEX_XINFO", "FOREIGN_KEY_LIST", "FOREIGN_KEY_CHECK",
        "INTEGRITY_CHECK", "QUICK_CHECK",
    ]
    /// Those that do something by their name alone.
    private static let acts: Set<String> = ["OPTIMIZE", "WAL_CHECKPOINT", "INCREMENTAL_VACUUM", "SHRINK_MEMORY"]

    private static func pragmaReads(_ upper: String) -> Bool {
        // A name in quotes is no `\w+`: it is asked about, never the schema
        // before it taken for the name.
        let pattern = #"^\s*PRAGMA\s+(?:\w+\s*\.\s*)?(\w+)\s*([=(]|;|$)"#
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return false }
        let ns = upper as NSString
        guard let match = regex.firstMatch(in: upper, range: NSRange(location: 0, length: ns.length)) else { return false }
        let name = ns.substring(with: match.range(at: 1))
        switch ns.substring(with: match.range(at: 2)) {
        case "=": return false
        case "(": return lookups.contains(name)
        default: return !acts.contains(name)
        }
    }
}
