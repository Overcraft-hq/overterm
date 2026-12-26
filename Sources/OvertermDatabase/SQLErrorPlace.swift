import Foundation

/// Where in a statement its server says it failed: each engine's own words
/// or field, read into UTF-16 offsets of the text that was sent — a token,
/// or the line where only the line is known. Whatever doesn't fit that text
/// is nil: no place is better than a wrong one. Pure.
package enum SQLErrorPlace {
    // MARK: The engines

    /// PostgreSQL's `position`: characters from 1, not bytes nor UTF-16.
    package static func postgres(position: String?, in sql: String) -> NSRange? {
        guard let position = position.flatMap({ Int($0) }), position >= 1 else { return nil }
        let scalars = sql.unicodeScalars
        guard let index = scalars.index(scalars.startIndex, offsetBy: position - 1, limitedBy: scalars.endIndex) else { return nil }
        return token(at: index.utf16Offset(in: sql), in: sql)
    }

    /// `sqlite3_error_offset`: UTF-8 bytes from 0, -1 when it can't say. A
    /// name the message gives must be there: a view's or a trigger's own
    /// text has offsets too.
    package static func sqlite(offset: Int, message: String, in sql: String) -> NSRange? {
        guard let start = utf16(byte: offset, in: sql), let found = token(at: start, in: sql) else { return nil }
        for lead in ["no such column: ", "no such table: ", "no such function: ", "ambiguous column name: ", "near \""] {
            guard let range = message.range(of: lead) else { continue }
            let word = bare((sql as NSString).substring(with: found))
            return !word.isEmpty && message[range.upperBound...].localizedCaseInsensitiveContains(word) ? found : nil
        }
        return found
    }

    /// `… near 'FROM t WHERE …' at line 2`: the text from the error on, cut
    /// at 80 — its place where that is certain, else the whole line.
    package static func mysql(message: String, in sql: String) -> NSRange? {
        guard let said = groups(#"(?s)near '(.*)' at line (\d+)\s*$"#, in: message), let line = Int(said[1]) else { return nil }
        let ns = sql as NSString
        let near = said[0] as NSString
        guard let whole = self.line(line, in: ns) else { return nil }
        // Nothing left: the statement ended too soon.
        guard near.length > 0 else { return token(at: ns.length, in: sql) }
        func isThere(_ at: Int) -> Bool { at >= whole.location && at <= NSMaxRange(whole) }
        if ns.hasSuffix(near as String), isThere(ns.length - near.length) { return token(at: ns.length - near.length, in: sql) }
        var found: [Int] = []
        var from = whole.location
        while from <= NSMaxRange(whole), found.count < 2 {
            let next = ns.range(of: near as String, options: .literal, range: NSRange(location: from, length: ns.length - from))
            guard next.location != NSNotFound, isThere(next.location) else { break }
            found.append(next.location)
            from = next.location + 1
        }
        return found.count == 1 ? token(at: found[0], in: sql) : trimmed(whole, in: ns)
    }

    /// `failed at position 15 ('FORM') (line 1, col 15)`: bytes from 1, and
    /// the text there, which must be the statement's.
    package static func clickhouse(message: String, in sql: String) -> NSRange? {
        guard let said = groups(#"failed at position (\d+)(?: \((end of query|'(?s:.*?)')\))?"#, in: message), let position = Int(said[0]) else { return nil }
        if said[1] == "end of query" { return token(at: (sql as NSString).length, in: sql) }
        guard let start = utf16(byte: position - 1, in: sql), let found = token(at: start, in: sql) else { return nil }
        guard !said[1].isEmpty else { return found }
        let quoted = String(said[1].dropFirst().dropLast())
        return !quoted.isEmpty && (sql as NSString).substring(from: start).hasPrefix(quoted) ? found : nil
    }

    /// `… at [2:8]`: a line and a column of characters from 1, a tab going
    /// on to the next multiple of 8. A view's own text has places too.
    package static func bigquery(message: String, in sql: String) -> NSRange? {
        guard let said = groups(#" at \[(\d+):(\d+)\]\.?\s*$"#, in: message), let line = Int(said[0]), let column = Int(said[1]), column >= 1,
            message.range(of: #"\bview\b"#, options: [.regularExpression, .caseInsensitive]) == nil
        else { return nil }
        let ns = sql as NSString
        guard let whole = self.line(line, in: ns) else { return nil }
        var at = 1
        var offset = whole.location
        for scalar in ns.substring(with: whole).unicodeScalars {
            if at >= column { break }
            at = scalar == "\t" ? ((at - 1) / 8 + 1) * 8 + 1 : at + 1
            offset += scalar.utf16.count
        }
        return at == column ? token(at: offset, in: sql) : nil
    }

    /// DuckDB draws it: `LINE 2: …the line` and a `^` under the place. The
    /// caret counts columns on screen, so after anything but ASCII only the
    /// line is known.
    package static func duckdb(message: String, in sql: String) -> NSRange? {
        let lines = message.components(separatedBy: "\n")
        guard let at = lines.lastIndex(where: { $0.range(of: #"^LINE \d+: "#, options: .regularExpression) != nil }), at + 1 < lines.count,
            let caret = lines[at + 1].firstIndex(of: "^"), lines[at + 1][..<caret].allSatisfy({ $0 == " " }),
            let said = groups(#"^LINE (\d+): (.*)$"#, in: lines[at]), let number = Int(said[0])
        else { return nil }
        let ns = sql as NSString
        guard let whole = line(number, in: ns) else { return nil }
        var shown = said[1]
        var column = lines[at + 1].distance(from: lines[at + 1].startIndex, to: caret) - (lines[at].utf16.count - shown.utf16.count)
        // A long line is cut at both ends.
        let isCut = shown.hasPrefix("...")
        if isCut {
            shown.removeFirst(3)
            column -= 3
        }
        if shown.hasSuffix("...") { shown.removeLast(3) }
        while let last = shown.last, last.isWhitespace { shown.removeLast() }
        let place = ns.range(of: shown, options: .literal, range: whole)
        guard !shown.isEmpty, place.location != NSNotFound, isCut || place.location == whole.location else { return nil }
        guard column >= 0, column <= (shown as NSString).length, (shown as NSString).substring(to: column).unicodeScalars.allSatisfy(\.isASCII),
            // Drawn as something else: a tab, a wide letter further on changes nothing before it.
            !(shown as NSString).substring(to: column).contains("\t"),
            // The same piece twice in the line: which is not said.
            !isCut || ns.range(of: shown, options: [.literal, .backwards], range: whole).location == place.location
        else { return trimmed(whole, in: ns) }
        return token(at: place.location + column, in: sql)
    }

    // MARK: From what was sent to what is written

    /// The place in the statement as the console has it, its `:name`s not
    /// filled in: one inside a value is the whole `:name`. nil when the two
    /// don't match.
    package static func written(_ place: NSRange, statement: String, values: [String: String], dialect: SQLDialect, sent: String) -> NSRange? {
        var pieces: [(sent: NSRange, written: NSRange, isValue: Bool)] = []
        var from = 0
        var to = 0
        func add(_ sentLength: Int, _ writtenLength: Int, isValue: Bool) {
            pieces.append((NSRange(location: to, length: sentLength), NSRange(location: from, length: writtenLength), isValue))
            from += writtenLength
            to += sentLength
        }
        for placeholder in SQLText.placeholders(in: statement) {
            guard let value = values[placeholder.name] else { return nil }
            add(placeholder.range.location - from, placeholder.range.location - from, isValue: false)
            add(SQLParameters.value(value, dialect: dialect).utf16.count, placeholder.range.length, isValue: true)
        }
        let rest = statement.utf16.count - from
        add(rest, rest, isValue: false)
        guard to == sent.utf16.count, place.length > 0, NSMaxRange(place) <= to else { return nil }
        func piece(_ offset: Int) -> (sent: NSRange, written: NSRange, isValue: Bool)? { pieces.first { NSLocationInRange(offset, $0.sent) } }
        guard let first = piece(place.location), let last = piece(NSMaxRange(place) - 1) else { return nil }
        let start = first.isValue ? first.written.location : first.written.location + place.location - first.sent.location
        let end = last.isValue ? NSMaxRange(last.written) : last.written.location + NSMaxRange(place) - last.sent.location
        return NSRange(location: start, length: end - start)
    }

    // MARK: Text

    /// The word, the quoted name or the one character at `offset`; the last
    /// of the statement when it is past what is written.
    package static func token(at offset: Int, in sql: String) -> NSRange? {
        let ns = sql as NSString
        guard offset >= 0, offset <= ns.length else { return nil }
        func isSpace(_ i: Int) -> Bool { [0x20, 0x09, 0x0A, 0x0B, 0x0C, 0x0D].contains(ns.character(at: i)) }
        func isWord(_ i: Int) -> Bool {
            let c = ns.character(at: i)
            return (c >= 0x30 && c <= 0x39) || (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || c == 0x5F || c > 0x7F
        }
        var end = ns.length
        while end > 0, isSpace(end - 1) { end -= 1 }
        guard end > 0 else { return nil }
        if offset >= end {
            var start = end - 1
            while start > 0, isWord(start), isWord(start - 1) { start -= 1 }
            return isWord(start) ? NSRange(location: start, length: end - start) : ns.rangeOfComposedCharacterSequence(at: end - 1)
        }
        var at = offset
        while isSpace(at) { at += 1 }
        let c = ns.character(at: at)
        if [0x22, 0x27, 0x60].contains(c) {
            let line = ns.lineRange(for: NSRange(location: at, length: 0))
            let close = ns.range(
                of: ns.substring(with: NSRange(location: at, length: 1)), options: .literal,
                range: NSRange(location: at + 1, length: min(end, NSMaxRange(line)) - at - 1))
            if close.location != NSNotFound { return NSRange(location: at, length: NSMaxRange(close) - at) }
        }
        guard isWord(at) else { return ns.rangeOfComposedCharacterSequence(at: at) }
        var stop = at
        while stop < end, isWord(stop) { stop += 1 }
        return NSRange(location: at, length: stop - at)
    }

    /// The UTF-16 offset of a UTF-8 one; nil past the end or inside a character.
    private static func utf16(byte offset: Int, in sql: String) -> Int? {
        let bytes = sql.utf8
        guard offset >= 0, let index = bytes.index(bytes.startIndex, offsetBy: offset, limitedBy: bytes.endIndex),
            index == bytes.endIndex || index.samePosition(in: sql.unicodeScalars) != nil
        else { return nil }
        return index.utf16Offset(in: sql)
    }

    /// The nth line, from 1, without its end — `\n`'s, a `\r` before it left out.
    private static func line(_ number: Int, in ns: NSString) -> NSRange? {
        guard number >= 1 else { return nil }
        var start = 0
        var left = number - 1
        while left > 0 {
            let newline = ns.range(of: "\n", options: .literal, range: NSRange(location: start, length: ns.length - start))
            guard newline.location != NSNotFound else { return nil }
            start = NSMaxRange(newline)
            left -= 1
        }
        let newline = ns.range(of: "\n", options: .literal, range: NSRange(location: start, length: ns.length - start))
        var end = newline.location == NSNotFound ? ns.length : newline.location
        if end > start, ns.character(at: end - 1) == 0x0D { end -= 1 }
        return NSRange(location: start, length: end - start)
    }

    /// A line without the space around it; nil when that is all it is.
    private static func trimmed(_ range: NSRange, in ns: NSString) -> NSRange? {
        let text = ns.substring(with: range)
        let lead = text.prefix { $0.isWhitespace }.utf16.count
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines).utf16.count
        return body > 0 ? NSRange(location: range.location + lead, length: body) : nil
    }

    private static func bare(_ text: String) -> String { text.trimmingCharacters(in: CharacterSet(charactersIn: "\"'`[]")) }

    private static func groups(_ pattern: String, in text: String) -> [String]? {
        guard let regex = try? NSRegularExpression(pattern: pattern),
            let match = regex.firstMatch(in: text, range: NSRange(location: 0, length: (text as NSString).length))
        else { return nil }
        return (1..<match.numberOfRanges).map { match.range(at: $0).location == NSNotFound ? "" : (text as NSString).substring(with: match.range(at: $0)) }
    }
}
