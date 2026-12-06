import Foundation

/// Inspect's JSON as the engine's pretty-printed text, folded by its
/// structure and searched (DOCK-U13): each object or array that opens at a
/// line's end (`"Config" : {`) closes at the line that starts with its
/// bracket; folded, it is one line — `"Config" : { … },` — unless a line
/// inside matches what is searched, which keeps it open. Pure.
package struct DockerInspectOutline: Equatable, Sendable {
    /// A line as shown: the text's line it stands for, its words, and how
    /// many lines a fold hides behind it (nil when it hides none).
    package struct Line: Equatable, Sendable {
        package var source: Int
        package var text: String
        package var hidden: Int?
    }

    package let lines: [String]
    /// Each opening line's closing line.
    package let blocks: [Int: Int]
    /// Each opening line's depth: the outer object's is 0.
    package let depths: [Int: Int]

    package init(_ text: String) {
        lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        var blocks: [Int: Int] = [:]
        var depths: [Int: Int] = [:]
        var open: [Int] = []
        for (index, line) in lines.enumerated() {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("}") || trimmed.hasPrefix("]"), let opener = open.popLast() { blocks[opener] = index }
            if trimmed.hasSuffix("{") || trimmed.hasSuffix("[") {
                depths[index] = open.count
                open.append(index)
            }
        }
        self.blocks = blocks
        self.depths = depths.filter { blocks[$0.key] != nil }
    }

    /// Whether a line holds what is searched: any case.
    package static func holds(_ line: String, _ query: String) -> Bool {
        !query.isEmpty && line.range(of: query, options: [.caseInsensitive]) != nil
    }

    /// The text's lines that hold `query`.
    package func matches(_ query: String) -> [Int] {
        guard !query.isEmpty else { return [] }
        return lines.indices.filter { Self.holds(lines[$0], query) }
    }

    /// The openers deeper than `depth`, folded: 1 shows the top-level keys
    /// alone. Nil folds none.
    package func folds(deeperThan depth: Int?) -> Set<Int> {
        guard let depth else { return [] }
        return Set(depths.filter { $0.value >= depth }.map(\.key))
    }

    /// The blocks a match is inside: never shown folded.
    package func opened(by matches: [Int]) -> Set<Int> {
        var opened = Set<Int>()
        for match in matches {
            for (opener, closer) in blocks where opener < match && match <= closer { opened.insert(opener) }
        }
        return opened
    }

    /// The lines as shown, `folded` folded, those around a match of `query` open.
    package func visible(folded: Set<Int>, query: String = "") -> [Line] {
        let open = opened(by: matches(query))
        var shown: [Line] = []
        var index = 0
        while index < lines.count {
            if folded.contains(index), !open.contains(index), let closer = blocks[index], closer > index {
                let close = lines[closer].trimmingCharacters(in: .whitespaces)
                shown.append(Line(source: index, text: lines[index] + " … " + close, hidden: closer - index))
                index = closer + 1
            } else {
                shown.append(Line(source: index, text: lines[index], hidden: nil))
                index += 1
            }
        }
        return shown
    }
}
