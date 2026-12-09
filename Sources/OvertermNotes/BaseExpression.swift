import Foundation

/// An expression of Obsidian Bases' language — a filter's string or a
/// formula — read into a tree (help.obsidian.md/bases/syntax): literals
/// (`"text"`, `'text'`, numbers, `true`/`false`/`null`, `[lists]`,
/// `/regex/flags`), names (`status`, `note.status`, `file.name`,
/// `formula.x`, `this`), `.member`, `[index]`, calls, `!` and `-`, then
/// `* / %`, `+ -`, `< <= > >=`, `== !=`, `&&`, `||` — JavaScript's order,
/// as the docs say functions follow JavaScript. Pure.
package indirect enum BaseExpr: Equatable, Sendable {
    case literal(BaseValue)
    case name(String)
    case member(BaseExpr, String)
    case index(BaseExpr, BaseExpr)
    case call(BaseExpr, [BaseExpr])
    case unary(String, BaseExpr)
    case binary(String, BaseExpr, BaseExpr)
    case list([BaseExpr])
    case regex(pattern: String, flags: String)

    package struct Problem: LocalizedError, Equatable, Sendable {
        package let message: String
        package init(_ message: String) { self.message = message }
        package var errorDescription: String? { message }
    }

    /// Expressions longer than this aren't read (a filter is a line).
    package static let maxLength = 20_000

    package static func parse(_ text: String) throws -> BaseExpr {
        guard text.count <= maxLength else { throw Problem("The expression is too long.") }
        var parser = Parser(tokens: try tokens(text))
        guard parser.peek != nil else { throw Problem("The expression is empty.") }
        let expression = try parser.expression(0)
        if let extra = parser.peek { throw Problem("“\(extra.text)” isn't understood here.") }
        return expression
    }

    // MARK: Tokens

    fileprivate enum Kind: Equatable { case number, string, name, op, regex }

    fileprivate struct Token: Equatable {
        var kind: Kind
        var text: String
        var number = 0.0
        var flags = ""
    }

    private static let twoCharacter: Set<String> = ["==", "!=", "<=", ">=", "&&", "||"]

    private static func tokens(_ text: String) throws -> [Token] {
        var out: [Token] = []
        let chars = Array(text)
        var i = 0
        /// A `/` starts a regex where a value is expected — first, or after an operator.
        func expectsValue() -> Bool {
            guard let last = out.last else { return true }
            return last.kind == .op && ![")", "]"].contains(last.text)
        }
        while i < chars.count {
            let c = chars[i]
            if c.isWhitespace {
                i += 1
                continue
            }
            if c == "\"" || c == "'" {
                var value = ""
                i += 1
                while i < chars.count, chars[i] != c {
                    if chars[i] == "\\", i + 1 < chars.count {
                        i += 1
                        switch chars[i] {
                        case "n": value.append("\n")
                        case "t": value.append("\t")
                        default: value.append(chars[i])
                        }
                    } else {
                        value.append(chars[i])
                    }
                    i += 1
                }
                guard i < chars.count else { throw Problem("A quoted text isn't closed.") }
                i += 1
                out.append(Token(kind: .string, text: value))
                continue
            }
            if c.isNumber || (c == "." && i + 1 < chars.count && chars[i + 1].isNumber) {
                var number = ""
                while i < chars.count, chars[i].isNumber || chars[i] == "." {
                    number.append(chars[i])
                    i += 1
                }
                guard let value = Double(number) else { throw Problem("“\(number)” isn't a number.") }
                out.append(Token(kind: .number, text: number, number: value))
                continue
            }
            if c.isLetter || c == "_" || c == "$" {
                var word = ""
                while i < chars.count, chars[i].isLetter || chars[i].isNumber || chars[i] == "_" || chars[i] == "$" {
                    word.append(chars[i])
                    i += 1
                }
                out.append(Token(kind: .name, text: word))
                continue
            }
            if c == "/", expectsValue() {
                var pattern = ""
                var inClass = false
                i += 1
                while i < chars.count, chars[i] != "/" || inClass {
                    if chars[i] == "\\", i + 1 < chars.count {
                        pattern.append(chars[i])
                        i += 1
                    } else if chars[i] == "[" {
                        inClass = true
                    } else if chars[i] == "]" {
                        inClass = false
                    }
                    pattern.append(chars[i])
                    i += 1
                }
                guard i < chars.count else { throw Problem("A regular expression isn't closed.") }
                i += 1
                var flags = ""
                while i < chars.count, chars[i].isLetter {
                    flags.append(chars[i])
                    i += 1
                }
                out.append(Token(kind: .regex, text: pattern, flags: flags))
                continue
            }
            let two = i + 1 < chars.count ? String([c, chars[i + 1]]) : ""
            if twoCharacter.contains(two) {
                out.append(Token(kind: .op, text: two))
                i += 2
                continue
            }
            if "+-*/%<>!()[],.".contains(c) {
                out.append(Token(kind: .op, text: String(c)))
                i += 1
                continue
            }
            throw Problem("“\(c)” isn't understood here.")
        }
        return out
    }

    // MARK: Parsing

    private struct Parser {
        var tokens: [Token]
        var at = 0
        /// Nesting deep enough to overflow the stack is refused.
        var depth = 0

        var peek: Token? { at < tokens.count ? tokens[at] : nil }

        mutating func take(_ op: String) -> Bool {
            guard let token = peek, token.kind == .op, token.text == op else { return false }
            at += 1
            return true
        }

        static func precedence(_ op: String) -> Int? {
            switch op {
            case "||": 1
            case "&&": 2
            case "==", "!=": 3
            case "<", ">", "<=", ">=": 4
            case "+", "-": 5
            case "*", "/", "%": 6
            default: nil
            }
        }

        mutating func expression(_ minimum: Int) throws -> BaseExpr {
            depth += 1
            defer { depth -= 1 }
            guard depth <= 128 else { throw Problem("The expression nests too deep.") }
            var left = try unary()
            while let token = peek, token.kind == .op, let precedence = Self.precedence(token.text), precedence > minimum {
                at += 1
                let right = try expression(precedence)
                left = .binary(token.text, left, right)
            }
            return left
        }

        mutating func unary() throws -> BaseExpr {
            if take("!") {
                depth += 1
                defer { depth -= 1 }
                guard depth <= 128 else { throw Problem("The expression nests too deep.") }
                return .unary("!", try unary())
            }
            if take("-") {
                depth += 1
                defer { depth -= 1 }
                guard depth <= 128 else { throw Problem("The expression nests too deep.") }
                return .unary("-", try unary())
            }
            return try postfix(try primary())
        }

        mutating func primary() throws -> BaseExpr {
            guard let token = peek else { throw Problem("The expression ends too soon.") }
            at += 1
            switch token.kind {
            case .number: return .literal(.number(token.number))
            case .string: return .literal(.string(token.text))
            case .regex: return .regex(pattern: token.text, flags: token.flags)
            case .name:
                switch token.text {
                case "true": return .literal(.bool(true))
                case "false": return .literal(.bool(false))
                case "null": return .literal(.null)
                default: return .name(token.text)
                }
            case .op:
                if token.text == "(" {
                    let inner = try expression(0)
                    guard take(")") else { throw Problem("A parenthesis isn't closed.") }
                    return inner
                }
                if token.text == "[" {
                    var items: [BaseExpr] = []
                    if !take("]") {
                        repeat { items.append(try expression(0)) } while take(",")
                        guard take("]") else { throw Problem("A list isn't closed.") }
                    }
                    return .list(items)
                }
                throw Problem("“\(token.text)” isn't understood here.")
            }
        }

        mutating func postfix(_ start: BaseExpr) throws -> BaseExpr {
            var expression = start
            while true {
                if take(".") {
                    guard let name = peek, name.kind == .name else { throw Problem("A “.” is followed by a name.") }
                    at += 1
                    expression = .member(expression, name.text)
                } else if take("[") {
                    let key = try self.expression(0)
                    guard take("]") else { throw Problem("A “[” isn't closed.") }
                    expression = .index(expression, key)
                } else if take("(") {
                    var arguments: [BaseExpr] = []
                    if !take(")") {
                        repeat { arguments.append(try self.expression(0)) } while take(",")
                        guard take(")") else { throw Problem("A call's parenthesis isn't closed.") }
                    }
                    expression = .call(expression, arguments)
                } else {
                    return expression
                }
            }
        }
    }
}
