import Foundation

/// A statement cut into tokens that know where they are, as its engine
/// reads it — for rewriting one in place (`TableBrowse`). Where engines or
/// their settings read the same text two ways, it refuses rather than
/// guesses: a clause put in the wrong place is worse than none. Pure.
package enum SQLScanner {
    package struct Token: Equatable {
        package enum Kind: Equatable { case word, number, string, name, symbol, lineComment, blockComment }
        package var kind: Kind
        /// As written, its quotes with it.
        package var text: String
        package var range: NSRange
        /// The name it gives, unquoted; nil for anything but a word or a quoted name.
        package var name: String?

        package var isComment: Bool { kind == .lineComment || kind == .blockComment }
        /// An unquoted word upper-cased; "" for anything else.
        package var keyword: String { kind == .word ? text.uppercased() : "" }
        package var end: Int { NSMaxRange(range) }
    }

    /// Why text isn't read.
    package enum Refusal: Error, Equatable {
        case openString, openName, openComment
        /// `/*! … */`, which MySQL runs.
        case versionedComment
        /// Read one way by one engine or setting, another way by the next: what it is.
        case ambiguous(String)
    }

    package static func tokens(_ sql: String, dialect: SQLDialect) -> Result<[Token], Refusal> {
        let ns = sql as NSString
        let length = ns.length
        let engine = dialect.engine
        let isPostgres = engine == .postgres || engine == .redshift || engine == .duckdb
        let backslashes = engine == .clickhouse || engine == .bigquery || (dialect.isMySQL && dialect.backslashEscapes)
        var out: [Token] = []
        var i = 0
        func at(_ index: Int) -> unichar { index < length ? ns.character(at: index) : 0 }
        func add(_ kind: Token.Kind, _ end: Int, name: String? = nil) {
            let range = NSRange(location: i, length: end - i)
            out.append(Token(kind: kind, text: ns.substring(with: range), range: range, name: name))
            i = end
        }
        /// Past the closing quote; nil when there is none.
        func closing(from start: Int, quote: unichar, escapes: Bool, doubles: Bool = true) -> Int? {
            var j = start
            while j < length {
                let c = at(j)
                if escapes, c == 0x5C {
                    j += 2
                } else if c == quote {
                    if doubles, at(j + 1) == quote, j + 1 < length {
                        j += 2
                    } else {
                        return j + 1
                    }
                } else {
                    j += 1
                }
            }
            return nil
        }
        /// The name between quotes, its escapes undone.
        func unquoted(_ end: Int, quote: String, escapes: Bool) -> String {
            let inner = ns.substring(with: NSRange(location: i + 1, length: end - i - 2))
            let plain = inner.replacingOccurrences(of: quote + quote, with: quote)
            return escapes ? plain.replacingOccurrences(of: "\\" + quote, with: quote).replacingOccurrences(of: "\\\\", with: "\\") : plain
        }
        while i < length {
            let c = at(i)
            switch c {
            case 0:
                return .failure(.ambiguous("a NUL character"))
            case 0x20, 0x09, 0x0A, 0x0B, 0x0C, 0x0D:
                i += 1
            case 0x2D where at(i + 1) == 0x2D:  // --
                // MySQL's is a comment only before a space: `5--1` is five minus minus one.
                if dialect.isMySQL, i + 2 < length, at(i + 2) > 0x20 { return .failure(.ambiguous("-- with no space after it")) }
                guard let end = lineEnd(ns, from: i) else { return .failure(.ambiguous("a comment ended by a lone carriage return")) }
                add(.lineComment, end)
            case 0x23 where !isPostgres:  // #
                guard dialect.isMySQL, let end = lineEnd(ns, from: i) else { return .failure(.ambiguous("#")) }
                add(.lineComment, end)
            case 0x2F where at(i + 1) == 0x2A:  // /*
                let rest = NSRange(location: i + 2, length: length - i - 2)
                let close = ns.range(of: "*/", options: [], range: rest)
                guard close.location != NSNotFound else { return .failure(.openComment) }
                let inner = ns.substring(with: NSRange(location: i + 2, length: close.location - i - 2))
                if inner.hasPrefix("!") || inner.hasPrefix("M!") { return .failure(.versionedComment) }
                // PostgreSQL nests comments, MySQL doesn't.
                if inner.contains("/*") { return .failure(.ambiguous("a comment inside a comment")) }
                add(.blockComment, NSMaxRange(close))
            case 0x27,
                0x22 where dialect.isMySQL || engine == .bigquery:  // ' — and " where it is a string
                if engine == .bigquery, at(i + 1) == c, at(i + 2) == c { return .failure(.ambiguous("a triple-quoted string")) }
                guard let end = closing(from: i + 1, quote: c, escapes: backslashes) else { return .failure(.openString) }
                let text = ns.substring(with: NSRange(location: i, length: end - i))
                // Redshift's backslash escapes a quote; with ANSI_QUOTES MySQL's "…" is a name, where none does.
                if text.unicodeScalars.contains("\\"), engine == .redshift || (dialect.isMySQL && c == 0x22) { return .failure(.ambiguous("a backslash in a string")) }
                add(.string, end)
            case 0x22:
                let escapes = engine == .clickhouse
                guard let end = closing(from: i + 1, quote: c, escapes: escapes) else { return .failure(.openName) }
                add(.name, end, name: unquoted(end, quote: "\"", escapes: escapes))
            case 0x60:  // `
                guard dialect.isMySQL || engine == .clickhouse || engine == .bigquery || engine == .sqlite else { return .failure(.ambiguous("`")) }
                let escapes = engine == .clickhouse || engine == .bigquery
                guard let end = closing(from: i + 1, quote: c, escapes: escapes) else { return .failure(.openName) }
                add(.name, end, name: unquoted(end, quote: "`", escapes: escapes))
            case 0x5B where engine == .sqlite:  // [name]
                guard let end = closing(from: i + 1, quote: 0x5D, escapes: false, doubles: false) else { return .failure(.openName) }
                add(.name, end, name: ns.substring(with: NSRange(location: i + 1, length: end - i - 2)))
            case 0x24:  // $
                guard isPostgres else { return .failure(.ambiguous("$")) }
                if let tag = dollarTag(ns, at: i) {
                    let close = ns.range(of: tag, options: [], range: NSRange(location: i + (tag as NSString).length, length: length - i - (tag as NSString).length))
                    guard close.location != NSNotFound else { return .failure(.openString) }
                    add(.string, NSMaxRange(close))
                } else {
                    add(.symbol, wordEnd(ns, from: i + 1))
                }
            case 0x30...0x39:
                var j = i
                while j < length, (0x30...0x39).contains(at(j)) || at(j) == 0x2E { j += 1 }
                if at(j) | 0x20 == 0x65, (0x30...0x39).contains(at(j + 1)) || ((at(j + 1) == 0x2B || at(j + 1) == 0x2D) && (0x30...0x39).contains(at(j + 2))) { j += 2 }
                add(.number, wordEnd(ns, from: j))
            default:
                guard isWord(c) else {
                    // A space that isn't ASCII's: a name's letter to some engines, a space to others.
                    add(.symbol, i + 1)
                    continue
                }
                let end = wordEnd(ns, from: i)
                let word = ns.substring(with: NSRange(location: i, length: end - i))
                if word.unicodeScalars.contains(where: { $0.value > 0x7F && ($0.properties.isWhitespace || $0.properties.isDefaultIgnorableCodePoint) }) {
                    return .failure(.ambiguous("a space that isn't a plain one"))
                }
                if at(end) == 0x27 || at(end) == 0x22 {
                    let prefix = word.lowercased()
                    if isPostgres, prefix == "e", at(end) == 0x27 {
                        guard let close = closing(from: end + 1, quote: 0x27, escapes: true) else { return .failure(.openString) }
                        add(.string, close)
                        continue
                    }
                    if engine == .bigquery, ["r", "b", "rb", "br"].contains(prefix) { return .failure(.ambiguous("a raw or bytes string")) }
                    if engine == .oracle, ["q", "nq"].contains(prefix) { return .failure(.ambiguous("a q'…' string")) }
                }
                add(.word, end, name: word)
            }
        }
        return .success(out)
    }

    private static func isWord(_ c: unichar) -> Bool {
        (c >= 0x30 && c <= 0x39) || (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || c == 0x5F || c == 0x24 || c > 0x7F
    }

    private static func wordEnd(_ ns: NSString, from start: Int) -> Int {
        var j = start
        while j < ns.length, isWord(ns.character(at: j)) { j += 1 }
        return j
    }

    /// Where a line comment ends; nil when a lone CR is in it — an end to PostgreSQL, not to the others.
    private static func lineEnd(_ ns: NSString, from start: Int) -> Int? {
        let newline = ns.range(of: "\n", options: [], range: NSRange(location: start, length: ns.length - start))
        var end = newline.location == NSNotFound ? ns.length : newline.location
        if end > start, end < ns.length, ns.character(at: end - 1) == 0x0D { end -= 1 }
        let line = NSRange(location: start, length: end - start)
        return ns.range(of: "\r", options: [], range: line).location == NSNotFound ? end : nil
    }

    /// `$tag$` when one starts at `i`.
    private static func dollarTag(_ ns: NSString, at i: Int) -> String? {
        var j = i + 1
        while j < ns.length, ns.character(at: j) != 0x24 {
            let c = ns.character(at: j)
            guard isWord(c), j > i + 1 || !(0x30...0x39).contains(c) else { return nil }
            j += 1
        }
        guard j < ns.length else { return nil }
        return ns.substring(with: NSRange(location: i, length: j - i + 1))
    }
}
