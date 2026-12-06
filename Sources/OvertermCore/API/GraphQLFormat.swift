/// A GraphQL document laid out as GraphiQL's Prettify lays one out
/// (API-G12): a field a line, two spaces a level, arguments on the
/// field's line ", " apart, a blank line between definitions; strings and
/// block strings as written, a comment ending its line. Pure: only the
/// space between tokens changes — commas, which GraphQL ignores, put back
/// where they read — so a query that doesn't parse yet is laid out too.
package enum GraphQLFormat {
    package enum Token: Equatable {
        case name(String)
        /// A number, a string or a block string, as written.
        case value(String)
        case punctuator(String)
        case comment(String)
    }

    package static func tokens(_ text: String) -> [Token] {
        let chars = Array(text)
        var tokens: [Token] = []
        var index = 0
        func isNameStart(_ c: Character) -> Bool { c == "_" || (c.isASCII && c.isLetter) }
        func isDigit(_ c: Character) -> Bool { c.isASCII && c.isNumber }
        while index < chars.count {
            let c = chars[index]
            if c.isWhitespace || c == "\u{FEFF}" {
                index += 1
            } else if c == "#" {
                var end = index
                while end < chars.count, chars[end] != "\n", chars[end] != "\r" { end += 1 }
                tokens.append(.comment(String(chars[index..<end])))
                index = end
            } else if c == "\"" {
                var end: Int
                if index + 2 < chars.count, chars[index + 1] == "\"", chars[index + 2] == "\"" {
                    // A block string, to the next """ not escaped.
                    end = index + 3
                    while end < chars.count {
                        if chars[end] == "\\", end + 3 < chars.count, chars[end + 1] == "\"", chars[end + 2] == "\"", chars[end + 3] == "\"" {
                            end += 4
                        } else if chars[end] == "\"", end + 2 < chars.count, chars[end + 1] == "\"", chars[end + 2] == "\"" {
                            end += 3
                            break
                        } else {
                            end += 1
                        }
                    }
                } else {
                    end = index + 1
                    while end < chars.count, chars[end] != "\"", chars[end] != "\n" { end += chars[end] == "\\" ? 2 : 1 }
                    end += 1
                }
                end = min(end, chars.count)
                tokens.append(.value(String(chars[index..<end])))
                index = end
            } else if c == "-" || isDigit(c) {
                var end = index + 1
                while end < chars.count {
                    let d = chars[end]
                    let sign = (d == "+" || d == "-") && (chars[end - 1] == "e" || chars[end - 1] == "E")
                    guard isDigit(d) || d == "." || d == "e" || d == "E" || sign else { break }
                    end += 1
                }
                tokens.append(.value(String(chars[index..<end])))
                index = end
            } else if isNameStart(c) {
                var end = index + 1
                while end < chars.count, isNameStart(chars[end]) || isDigit(chars[end]) { end += 1 }
                tokens.append(.name(String(chars[index..<end])))
                index = end
            } else if c == ".", index + 2 < chars.count, chars[index + 1] == ".", chars[index + 2] == "." {
                tokens.append(.punctuator("..."))
                index += 3
            } else {
                tokens.append(.punctuator(String(c)))
                index += 1
            }
        }
        return tokens
    }

    /// What an open brace, parenthesis or bracket is.
    private enum Frame { case selection, arguments, object, list }

    /// `text` laid out.
    package static func format(_ text: String) -> String {
        let tokens = tokens(text)
        var frames: [Frame] = []
        var out = ""
        var lineStart = true
        var previous: Token?
        var beforePrevious: Token?

        func depth() -> Int { frames.reduce(0) { $0 + ($1 == .selection ? 1 : 0) } }
        func trimSpaces() { while out.last == " " { out.removeLast() } }
        func newline() {
            trimSpaces()
            if !out.isEmpty, out.last != "\n" { out += "\n" }
            lineStart = true
        }
        func emit(_ text: String) {
            if lineStart {
                out += String(repeating: "  ", count: depth())
                lineStart = false
            }
            out += text
        }
        /// One space before what comes next, unless the line just began or
        /// an opening bracket or a space is already there.
        func pad() {
            guard !lineStart, let last = out.last, last != " ", last != "(", last != "[", last != "{" else { return }
            out += " "
        }
        /// A token after which a name begins a new item.
        func endsItem(_ token: Token?) -> Bool {
            switch token {
            case .name?, .value?: return true
            case .punctuator(let p)?: return p == ")" || p == "]" || p == "}" || p == "!"
            default: return false
            }
        }

        for (index, token) in tokens.enumerated() {
            let next = index + 1 < tokens.count ? tokens[index + 1] : nil
            switch token {
            case .comment(let text):
                pad()
                emit(text)
                newline()
            case .name(let word), .value(let word):
                let glued = previous == .punctuator("$") || previous == .punctuator("@")
                switch frames.last {
                case nil:
                    // A definition after the one before: a blank line between.
                    if previous == .punctuator("}") {
                        newline()
                        out += "\n"
                    }
                    if !glued { pad() }
                case .selection?:
                    let afterOn = previous == .name("on") && beforePrevious == .punctuator("...")
                    if endsItem(previous), !afterOn {
                        newline()
                    } else if previous == .punctuator("...") {
                        // `... on Type`, but `...Fragment`.
                        if word == "on" { pad() }
                    } else if !glued {
                        pad()
                    }
                case .arguments?, .object?:
                    if endsItem(previous), next == .punctuator(":") {
                        trimSpaces()
                        out += ", "
                    } else if !glued {
                        pad()
                    }
                case .list?:
                    if endsItem(previous) {
                        trimSpaces()
                        out += ", "
                    }
                }
                emit(word)
            case .punctuator(let p):
                switch p {
                case "{":
                    if frames.last == nil || frames.last == .selection {
                        if frames.isEmpty, previous == .punctuator("}") {
                            newline()
                            out += "\n"
                        }
                        pad()
                        emit("{")
                        frames.append(.selection)
                        newline()
                    } else {
                        if frames.last == .list, endsItem(previous) {
                            trimSpaces()
                            out += ", "
                        }
                        emit("{")
                        frames.append(.object)
                    }
                case "}":
                    if frames.last == .selection {
                        newline()
                        frames.removeLast()
                        emit("}")
                        newline()
                    } else {
                        if frames.last == .object { frames.removeLast() }
                        emit("}")
                    }
                case "(":
                    trimSpaces()
                    emit("(")
                    frames.append(.arguments)
                case ")":
                    if frames.last == .arguments { frames.removeLast() }
                    emit(")")
                case "[":
                    if frames.last == .list, endsItem(previous) {
                        trimSpaces()
                        out += ", "
                    }
                    emit("[")
                    frames.append(.list)
                case "]":
                    if frames.last == .list { frames.removeLast() }
                    emit("]")
                case ":":
                    trimSpaces()
                    emit(": ")
                case "=":
                    pad()
                    emit("= ")
                case "!":
                    emit("!")
                case "...":
                    if frames.last == .selection, endsItem(previous) { newline() }
                    emit("...")
                case "@":
                    pad()
                    emit("@")
                case "$":
                    if frames.last == .arguments, endsItem(previous) {
                        trimSpaces()
                        out += ", "
                    } else {
                        pad()
                    }
                    emit("$")
                case ",":
                    // Ignored by GraphQL: put back where it reads, by the rules above.
                    continue
                case "|", "&":
                    pad()
                    emit(p + " ")
                default:
                    pad()
                    emit(p)
                }
            }
            beforePrevious = previous
            previous = token
        }
        while out.last == " " || out.last == "\n" { out.removeLast() }
        return out
    }
}
