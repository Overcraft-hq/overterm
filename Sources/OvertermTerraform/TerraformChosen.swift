import Foundation

/// Which places terraform's own settings (`.terraformrc`, `*.tfrc`) name for
/// providers, and nothing else of them: they may hold tokens. Terraform reads
/// these files by an older form of its language, so they have a reader of
/// their own, and a strict one: what isn't understood here may be a place to
/// terraform, and is said to be none that is known. Places are as they are
/// written: from the folder where terraform runs, if they are no full path. Pure.
struct TerraformChosen: Equatable {
    /// `filesystem_mirror`: folders that an init takes providers from.
    var mirrors: [String] = []
    /// `dev_overrides`: folders with a program that is started without any init.
    var overrides: [String] = []

    /// Terraform's own settings are a few lines.
    static let longest = 1 << 20

    /// Nil: nobody can say what they name. JSON is such a one too, which
    /// nobody writes them in.
    static func read(_ text: String) -> TerraformChosen? {
        var reader = Reader(text)
        guard reader.tokenize(), let items = reader.items(0) else { return nil }
        var chosen = TerraformChosen()
        for item in items where item.names[0] == "provider_installation" {
            guard let methods = item.block else { return nil }
            for method in methods {
                switch method.names[0] {
                case "direct", "network_mirror": break
                case "filesystem_mirror":
                    guard let settings = method.block else { return nil }
                    for setting in settings where setting.names[0].lowercased() == "path" {
                        guard let place = setting.text else { return nil }
                        chosen.mirrors.append(place)
                    }
                case "dev_overrides":
                    guard let programs = method.block else { return nil }
                    for program in programs {
                        // A variable in it is worked out, here and not in a mirror's.
                        guard let place = program.text, !place.contains("$") else { return nil }
                        chosen.overrides.append(place)
                    }
                default: return nil
                }
            }
        }
        return chosen
    }

    private struct Item {
        /// Never empty.
        var names: [String]
        var value: Value

        var block: [Item]? { if case .items(let items) = value, names.count == 1 { items } else { nil } }
        var text: String? { if case .text(let text) = value, names.count == 1 { text } else { nil } }
    }

    private indirect enum Value {
        case text(String)
        case items([Item])
        case other
    }

    private enum Token: Equatable {
        case text(String)
        /// A name, a number, `true`.
        case word(String)
        /// One of `{}[]=,`.
        case mark(Unicode.Scalar)
    }

    private struct Reader {
        /// Deeper than any setting is.
        private static let deepest = 16

        /// Not characters: `\r\n` is one of those.
        private let letters: [Unicode.Scalar]
        private var tokens: [Token] = []
        private var at = 0

        init(_ text: String) {
            letters = Array(text.unicodeScalars.first == "\u{FEFF}" ? text.unicodeScalars.dropFirst() : text.unicodeScalars[...])
        }

        private mutating func next() -> Token? {
            guard at < tokens.count else { return nil }
            defer { at += 1 }
            return tokens[at]
        }

        /// Up to the brace that closes them; at the top, to the end.
        mutating func items(_ depth: Int) -> [Item]? {
            var items: [Item] = []
            while true {
                var names: [String]
                switch next() {
                case nil: return depth == 0 ? items : nil
                case .mark("}"): return depth > 0 ? items : nil
                case .mark(","): continue
                case .text(let name), .word(let name): names = [name]
                case .mark: return nil
                }
                var value: Value?
                while value == nil {
                    switch next() {
                    case .text(let name), .word(let name): names.append(name)
                    case .mark("="):
                        guard let first = next(), let found = self.value(first, depth) else { return nil }
                        value = found
                    case .mark("{"):
                        guard let found = self.value(.mark("{"), depth) else { return nil }
                        value = found
                    case .mark, nil: return nil
                    }
                }
                items.append(Item(names: names, value: value ?? .other))
            }
        }

        private mutating func value(_ first: Token, _ depth: Int) -> Value? {
            guard depth < Self.deepest else { return nil }
            switch first {
            case .text(let text): return .text(text)
            case .word: return .other
            case .mark("{"): return items(depth + 1).map(Value.items)
            case .mark("["):
                while let token = next() {
                    if token == .mark("]") { return .other }
                    if token != .mark(","), value(token, depth + 1) == nil { return nil }
                }
                return nil
            case .mark: return nil
            }
        }

        private static func isInWord(_ letter: Unicode.Scalar) -> Bool {
            letter.properties.isAlphabetic || letter.properties.numericType != nil || "_-.+".unicodeScalars.contains(letter)
        }

        /// Whether terraform takes all of it for one name or one number. It
        /// ends a number at the first letter, and what follows is a name.
        private static func isOne(_ word: String) -> Bool {
            word.wholeMatch(of: /[A-Za-z_][A-Za-z0-9_.\-]*|-?[0-9]+(\.[0-9]+)?/) != nil
        }

        private func has(_ start: String, _ index: Int) -> Bool { letters[index...].starts(with: start.unicodeScalars) }

        mutating func tokenize() -> Bool {
            var index = 0
            while index < letters.count {
                let first = letters[index]
                if first == "#" || has("//", index) {
                    let end = letters[index...].firstIndex(of: "\n") ?? letters.count
                    let line = letters[index..<end]
                    // Alone it ends a line to some readers, and what comes after it is in none.
                    if (line.last == "\r" ? line.dropLast() : line).contains("\r") { return false }
                    index = end
                } else if has("/*", index) {
                    index += 2
                    while index < letters.count, !has("*/", index) { index += 1 }
                    guard index < letters.count else { return false }
                    index += 2
                } else if first == "\"" {
                    guard let (text, after) = quoted(index + 1) else { return false }
                    tokens.append(.text(text))
                    index = after
                } else if Self.isInWord(first) {
                    let end = letters[index...].firstIndex { !Self.isInWord($0) } ?? letters.count
                    let word = Self.string(letters[index..<end])
                    guard Self.isOne(word) else { return false }
                    tokens.append(.word(word))
                    index = end
                } else {
                    switch first {
                    case " ", "\t", "\r", "\n": break
                    case "{", "}", "[", "]", "=", ",": tokens.append(.mark(first))
                    default: return false
                    }
                    index += 1
                }
            }
            return true
        }

        /// A text up to its last quote, and where it goes on behind that. One
        /// with a template in it may have quotes of its own there.
        private func quoted(_ start: Int) -> (String, Int)? {
            var (plain, index) = ([Unicode.Scalar](), start)
            while index < letters.count {
                switch letters[index] {
                case "\"":
                    let text = Self.string(plain[...])
                    return text.contains("${") ? nil : (text, index + 1)
                case "\n": return nil
                case "\\":
                    index += 1
                    guard index < letters.count, letters[index] == "\"" || letters[index] == "\\" else { return nil }
                    plain.append(letters[index])
                default: plain.append(letters[index])
                }
                index += 1
            }
            return nil
        }

        private static func string(_ letters: ArraySlice<Unicode.Scalar>) -> String {
            var text = String.UnicodeScalarView()
            text.append(contentsOf: letters)
            return String(text)
        }
    }
}
