import Foundation

extension SQLText {
    /// One piece of a statement as its words are read: comments are gone,
    /// a string is only a string, a quoted name is the name it quotes.
    package enum Token: Equatable, Sendable {
        /// An unquoted word — a keyword or a name — as written.
        case word(String)
        /// A name in `"…"`, `` `…` `` or `[…]`, without its quotes.
        case quoted(String)
        /// A string literal or a `$tag$…$tag$` body: its text never matters here.
        case string
        /// Anything else, one character: `.`, `,`, `(`, `)`, `;`…
        case symbol(Character)

        /// The word upper-cased; nil for anything but a word.
        package var keyword: String? {
            if case .word(let word) = self { return word.uppercased() }
            return nil
        }

        /// The name it gives, quoted or not; nil for a string or a symbol.
        package var name: String? {
            switch self {
            case .word(let word): word
            case .quoted(let name): name
            default: nil
            }
        }
    }

    /// The statement's tokens, the first `limit` of them — skipping what
    /// `statements(in:)` skips: strings, comments, `$tag$` bodies. A `;` in a
    /// string doesn't end one, a keyword in a comment isn't one. Pure.
    package static func tokens(in statement: String, limit: Int = 4_000) -> [Token] {
        let ns = statement as NSString
        let length = ns.length
        var tokens: [Token] = []
        var i = 0
        func isWord(_ c: unichar) -> Bool {
            (c >= 0x30 && c <= 0x39) || (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || c == 0x5F || c == 0x24 || c > 0x7F
        }
        while i < length, tokens.count < limit {
            let c = ns.character(at: i)
            switch c {
            case 0x27:  // '
                i = skipQuoted(ns, from: i, quote: c)
                tokens.append(.string)
            case 0x22, 0x60:  // " `
                let end = skipQuoted(ns, from: i, quote: c)
                let inner = ns.substring(with: NSRange(location: i + 1, length: max(0, min(end, length) - i - 2)))
                let quote = String(utf16CodeUnits: [c], count: 1)
                tokens.append(.quoted(inner.replacingOccurrences(of: quote + quote, with: quote)))
                i = end
            case 0x5B:  // [name] (SQLite's)
                let close = ns.range(of: "]", options: [], range: NSRange(location: i + 1, length: length - i - 1))
                let end = close.location == NSNotFound ? length : close.location
                tokens.append(.quoted(ns.substring(with: NSRange(location: i + 1, length: end - i - 1))))
                i = min(length, end + 1)
            case 0x2D where i + 1 < length && ns.character(at: i + 1) == 0x2D:  // --
                i = skipLine(ns, from: i)
            case 0x23:  // #
                i = skipLine(ns, from: i)
            case 0x2F where i + 1 < length && ns.character(at: i + 1) == 0x2A:  // /*
                let close = ns.range(of: "*/", options: [], range: NSRange(location: i + 2, length: length - i - 2))
                i = close.location == NSNotFound ? length : NSMaxRange(close)
            case 0x24 where skipDollarQuoted(ns, from: i) != nil:  // $tag$ … $tag$
                i = skipDollarQuoted(ns, from: i) ?? length
                tokens.append(.string)
            default:
                if Unicode.Scalar(c).map(CharacterSet.whitespacesAndNewlines.contains) == true {
                    i += 1
                } else if isWord(c) {
                    var end = i + 1
                    while end < length, isWord(ns.character(at: end)) { end += 1 }
                    tokens.append(.word(ns.substring(with: NSRange(location: i, length: end - i))))
                    i = end
                } else {
                    tokens.append(.symbol(Character(Unicode.Scalar(c) ?? " ")))
                    i += 1
                }
            }
        }
        return tokens
    }
}
