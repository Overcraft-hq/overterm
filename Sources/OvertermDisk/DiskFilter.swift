import Foundation

/// The Disk page's filter (`/`; docs/design/disk/analysis.md, 6.6), the
/// vocabulary's syntax (rule 13): words separated by spaces must all
/// match; `a|b` matches either; `-word` leaves out what matches; `name:`
/// the name, `is:` a flag (`idle`, `merged`, `running`, `shared`,
/// `regenerable`, `stale`, `partial`), `class:` a class it holds
/// (`build`, `deps`, `cache`, `source`, `other`), and a size against
/// `>1gb` `<200mb`. A plain word is in the name or the path. Pure.
package struct DiskFilter: Equatable, Sendable {
    /// What a row offers the filter.
    package struct Subject: Equatable, Sendable {
        package var name: String
        package var path: String
        package var flags: Set<String>
        package var classes: Set<String>
        package var size: Int64?

        package init(name: String, path: String = "", flags: Set<String> = [], classes: Set<String> = [], size: Int64? = nil) {
            self.name = name
            self.path = path
            self.flags = flags
            self.classes = classes
            self.size = size
        }
    }

    enum Test: Equatable, Sendable {
        case word(String)
        case name(String)
        case flag(String)
        case diskClass(String)
        case larger(Int64)
        case smaller(Int64)
    }

    struct Term: Equatable, Sendable {
        var negated: Bool
        var any: [Test]
    }

    let terms: [Term]

    package init(_ text: String) {
        terms = text.split(whereSeparator: \.isWhitespace).compactMap { word in
            var word = word.lowercased()
            let negated = word.hasPrefix("-") && word.count > 1
            if negated { word.removeFirst() }
            let tests = word.split(separator: "|").compactMap { Self.test(String($0)) }
            return tests.isEmpty ? nil : Term(negated: negated, any: tests)
        }
    }

    package var isEmpty: Bool { terms.isEmpty }

    /// The words `?` and the field's tooltip list.
    package static let words: [ResourceFilterWord] = [
        ResourceFilterWord(names: ["name"], takes: "its name or path contains it"),
        ResourceFilterWord(names: ["is"], takes: "idle (no tab, unchanged 30 days), merged, running, shared, regenerable, stale, partial"),
        ResourceFilterWord(names: ["class"], takes: "build, deps, cache, source, other"),
        ResourceFilterWord(names: ["size"], takes: "written bare, compared, decimal: >1gb, <500mb"),
    ]

    /// The field's tooltip.
    package static var help: String { ResourceFilterWord.tooltip(words, example: "is:idle >1gb -main", syntax: "a|b either, -word not") }

    /// The names `class:` reads, and the class each is.
    package static let classNames: [String: DiskClass] = [
        "build": .build, "deps": .dependencies, "dependencies": .dependencies, "cache": .cache, "source": .source, "other": .notRecognised,
    ]

    /// `is:`'s flags, as `?` and the tooltip say them.
    package static let flags = ["idle", "merged", "running", "shared", "regenerable", "stale", "partial"]

    static func test(_ word: String) -> Test? {
        guard !word.isEmpty else { return nil }
        if word.hasPrefix("name:") { return word.count > 5 ? .name(String(word.dropFirst(5))) : nil }
        if word.hasPrefix("is:") { return word.count > 3 ? .flag(String(word.dropFirst(3))) : nil }
        if word.hasPrefix("class:") {
            guard word.count > 6 else { return nil }
            let name = String(word.dropFirst(6))
            return .diskClass(classNames[name]?.rawValue ?? name)
        }
        if word.hasPrefix(">"), let bytes = size(String(word.dropFirst())) { return .larger(bytes) }
        if word.hasPrefix("<"), let bytes = size(String(word.dropFirst())) { return .smaller(bytes) }
        return .word(word)
    }

    /// `1gb`, `200mb`, `1.5g`, `500k`, `100` (bytes): decimal, as Finder counts.
    package static func size(_ text: String) -> Int64? {
        let units: [(String, Double)] = [("tb", 1e12), ("gb", 1e9), ("mb", 1e6), ("kb", 1e3), ("t", 1e12), ("g", 1e9), ("m", 1e6), ("k", 1e3), ("b", 1)]
        for (unit, factor) in units where text.hasSuffix(unit) {
            guard let number = Double(text.dropLast(unit.count)), number >= 0 else { return nil }
            return Int64(number * factor)
        }
        return Double(text).map { Int64($0) }
    }

    package func matches(_ subject: Subject) -> Bool {
        terms.allSatisfy { term in term.any.contains { Self.passes($0, subject) } != term.negated }
    }

    static func passes(_ test: Test, _ subject: Subject) -> Bool {
        switch test {
        case .word(let word): subject.name.lowercased().contains(word) || subject.path.lowercased().contains(word)
        case .name(let word): subject.name.lowercased().contains(word)
        case .flag(let flag): subject.flags.contains(flag)
        case .diskClass(let name): subject.classes.contains(name)
        case .larger(let bytes): (subject.size ?? -1) > bytes
        case .smaller(let bytes): subject.size.map { $0 < bytes } ?? false
        }
    }
}
