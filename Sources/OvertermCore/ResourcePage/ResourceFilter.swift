import Foundation

/// The keys a page's filter field knows: what a word's `name:` means,
/// aliases included. Each page has its own (Docker's is `DockerFilterKey`).
package protocol ResourceFilterKey: Hashable, Sendable {
    /// A word with no known key: free text.
    static var text: Self { get }
    /// Every name a key goes by, lowercased (`project`, `p`, `stack`).
    static var names: [String: Self] { get }
    /// The page's words as its help lists them (CON-U5), in order: each
    /// key once, by `word(_:_:_:)`. Every name in `names` but free text's
    /// is in it — `ResourceFilterTests` checks each page's.
    static var help: [ResourceFilterWord] { get }
}

/// One key of a filter as the help lists it: its name, then every other
/// name it goes by, and what it takes. Pure.
package struct ResourceFilterWord: Equatable, Sendable, Identifiable {
    /// The key's name first (`status`), then its other names, longest first (`state`, `is`).
    package var names: [String]
    /// What it takes: `running, exited, paused…`.
    package var takes: String
    package var id: String { names.first ?? takes }

    package init(names: [String], takes: String) {
        self.names = names
        self.takes = takes
    }

    /// `status:`
    package var name: String { (names.first ?? "") + ":" }

    /// `running, exited… — also state:, is:`
    package var line: String {
        let others = names.dropFirst().map { $0 + ":" }
        return others.isEmpty ? takes : takes + " — also " + others.joined(separator: ", ")
    }

    /// What every page's filter reads the same way, before its own words.
    package static let syntax: [(name: String, takes: String)] = [
        ("words", "every word must hold; text matches names"),
        ("-word", "not: -status:exited"),
        ("a|b", "either, inside a value: status:running|paused"),
        (">3 <=3", "a number compared, where a key counts: restarts:>3"),
    ]

    /// The field's tooltip: its keys on one line, then where the rest is.
    package static func tooltip(
        _ words: [ResourceFilterWord], example: String? = nil, syntax: String = "-word not · a|b either — ? lists what each takes"
    ) -> String {
        let keys = words.map(\.name).joined(separator: " ")
        let head = example.map { $0 + "\n" } ?? ""
        return head + "Keys: " + keys + "\n" + syntax
    }
}

extension ResourceFilterKey {
    /// None unless the page says them.
    package static var help: [ResourceFilterWord] { [] }

    /// A key's help: `name` first, then the other names `names` gives it.
    package static func word(_ key: Self, _ name: String, _ takes: String) -> ResourceFilterWord {
        let others = names.filter { $0.value == key && $0.key != name }.map(\.key)
            .sorted { $0.count != $1.count ? $0.count > $1.count : $0 < $1 }
        return ResourceFilterWord(names: [name] + others, takes: takes)
    }
}

/// What a page's filter field says: words that must all match, some of
/// them `key:value`, any of them negated with a leading `-`. Words split on
/// whitespace and are matched lowercased (`value`), the words as typed kept
/// for what is case-sensitive (`raw`: a selector sent to a server, as in
/// `label:app=API`); a name the page doesn't know (as in `http://x`) leaves
/// the whole word text, and a known key with no value is nothing. What a term means for a resource is the page's (`matches(by:)`).
///
///     api                    free text
///     status:running         a key's value
///     -status:exited         not that
///     restarts:>3            a value read as a number (`Term.compare`)
///     status:running|paused  either (`Term.alternatives`, `matchesAny(by:)`)
///
/// Pure.
package struct ResourceFilter<Key: ResourceFilterKey>: Equatable, Sendable {
    package struct Term: Equatable, Sendable {
        package var key: Key
        /// The value lowercased, for matching.
        package var value: String
        package var negated: Bool
        /// The value as typed: what a case-sensitive key reads.
        package var raw: String

        package init(key: Key, value: String, negated: Bool, raw: String? = nil) {
            self.key = key
            self.value = value
            self.negated = negated
            self.raw = raw ?? value
        }
    }

    package var terms: [Term]

    package var isEmpty: Bool { terms.isEmpty }

    package init(_ text: String) {
        terms = text.split(whereSeparator: \.isWhitespace).compactMap { word in
            var word = Substring(word)
            let negated = word.hasPrefix("-") && word.count > 1
            if negated { word = word.dropFirst() }
            if let colon = word.firstIndex(of: ":"), colon != word.startIndex {
                let name = word[..<colon].lowercased()
                let raw = String(word[word.index(after: colon)...])
                if let key = Key.names[name] {
                    return raw.isEmpty ? nil : Term(key: key, value: raw.lowercased(), negated: negated, raw: raw)
                }
            }
            return Term(key: .text, value: word.lowercased(), negated: negated, raw: String(word))
        }
    }

    /// Every term holds for a resource — a negated one when it doesn't.
    /// `match` says whether a term, read as not negated, holds.
    package func matches(by match: (Term) -> Bool) -> Bool {
        terms.allSatisfy { match($0) != $0.negated }
    }

    /// Every term holds, a term with `|` in its value when any of its
    /// choices does (`-status:exited|dead`: neither). Every page's (CON-U5).
    package func matchesAny(by match: (Term) -> Bool) -> Bool {
        matches(by: { term in term.choices.contains(where: match) })
    }
}

extension ResourceFilter.Term {
    /// The value's `|`-separated choices, any of which may hold (htop 3.2's).
    package var alternatives: [String] {
        let parts = value.split(separator: "|", omittingEmptySubsequences: true).map(String.init)
        return parts.isEmpty ? [value] : parts
    }

    /// The term once for each choice, value and raw alike.
    package var choices: [Self] {
        guard value.contains("|") else { return [self] }
        let raws = raw.split(separator: "|", omittingEmptySubsequences: true).map(String.init)
        let values = alternatives
        guard raws.count == values.count else { return values.map { Self(key: key, value: $0, negated: negated) } }
        return zip(values, raws).map { Self(key: key, value: $0, negated: negated, raw: $1) }
    }
}

extension ResourceFilter.Term {
    /// The value as a comparison with a number: `>3`, `>=3`, `<3`, `<=3`,
    /// `=3` or `3`. nil when the value is not one.
    package var comparison: ResourceFilterComparison? { ResourceFilterComparison(value) }

    /// Whether `number` passes the value as a comparison; false when the
    /// value is not one.
    package func compare(_ number: Int) -> Bool { comparison?.holds(for: number) ?? false }
}

/// A filter value read as a number compared: `restarts:>3`.
package struct ResourceFilterComparison: Equatable, Sendable {
    package enum Operator: String, Sendable { case less = "<", lessOrEqual = "<=", equal = "=", greaterOrEqual = ">=", greater = ">" }

    package var op: Operator
    package var number: Int

    package init(op: Operator, number: Int) {
        self.op = op
        self.number = number
    }

    package init?(_ text: String) {
        // Two-character operators first: `>=` is not `>` then `=3`.
        let ops: [Operator] = [.lessOrEqual, .greaterOrEqual, .less, .greater, .equal]
        let op = ops.first { text.hasPrefix($0.rawValue) } ?? .equal
        let digits = text.hasPrefix(op.rawValue) ? text.dropFirst(op.rawValue.count) : Substring(text)
        guard !digits.isEmpty, digits.allSatisfy({ $0.isASCII && $0.isNumber }), let number = Int(digits) else { return nil }
        self.op = op
        self.number = number
    }

    package func holds(for value: Int) -> Bool {
        switch op {
        case .less: value < number
        case .lessOrEqual: value <= number
        case .equal: value == number
        case .greaterOrEqual: value >= number
        case .greater: value > number
        }
    }
}

/// A filter value read as a number compared, with a unit (6.6): `>1g`,
/// `<5m`, `>=12.5`. Its operators are `ResourceFilterComparison`'s.
/// Activity's `mem:` and `age:`, Kubernetes' `age:`. Pure.
package struct ResourceFilterQuantity: Equatable, Sendable {
    package enum Unit: Sendable {
        /// Plain: as it is.
        case plain
        /// Bytes; a bare number is MB (`mem:>500`), else k, m, g, t.
        case bytes
        /// Seconds; a bare number is seconds, else s, m, h, d.
        case seconds
    }

    package var op: ResourceFilterComparison.Operator
    package var value: Double

    package init?(_ text: String, unit: Unit) {
        let ops: [ResourceFilterComparison.Operator] = [.lessOrEqual, .greaterOrEqual, .less, .greater, .equal]
        let op = ops.first { text.hasPrefix($0.rawValue) } ?? .equal
        let rest = text.hasPrefix(op.rawValue) ? Substring(text.dropFirst(op.rawValue.count)) : Substring(text)
        let split = rest.firstIndex(where: \.isLetter) ?? rest.endIndex
        let digits = rest[..<split]
        let suffix = String(rest[split...])
        let scale: Double
        switch (unit, suffix) {
        case (.plain, ""): scale = 1
        case (.bytes, ""), (.bytes, "m"), (.bytes, "mb"): scale = 1024 * 1024
        case (.bytes, "b"): scale = 1
        case (.bytes, "k"), (.bytes, "kb"): scale = 1024
        case (.bytes, "g"), (.bytes, "gb"): scale = 1024 * 1024 * 1024
        case (.bytes, "t"), (.bytes, "tb"): scale = 1024 * 1024 * 1024 * 1024
        case (.seconds, ""), (.seconds, "s"): scale = 1
        case (.seconds, "m"), (.seconds, "min"): scale = 60
        case (.seconds, "h"): scale = 3_600
        case (.seconds, "d"): scale = 86_400
        default: return nil
        }
        guard !digits.isEmpty, digits.allSatisfy({ $0.isASCII && ($0.isNumber || $0 == ".") }), let number = Double(digits) else { return nil }
        self.op = op
        self.value = number * scale
    }

    package func holds(for value: Double) -> Bool {
        switch op {
        case .less: value < self.value
        case .lessOrEqual: value <= self.value
        case .equal: value == self.value
        case .greaterOrEqual: value >= self.value
        case .greater: value > self.value
        }
    }
}
