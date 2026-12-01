import Combine
import Foundation

/// What a feature above says a changed line leads to, laid on the changes
/// pane's hunks (TF-G2: the Terraform plan's replace and delete rows a
/// line of this branch causes). The pane knows nothing of the feature: a
/// file's new-side lines, each with the items it leads to, and a press.
@MainActor
package final class DiffHunkMarks: ObservableObject {
    package init() {}

    /// One thing a line leads to: `verb` what happens (`replace`), `id` to what.
    package struct Item: Equatable, Hashable, Sendable {
        package var id: String
        package var verb: String

        package init(id: String, verb: String) {
            self.id = id
            self.verb = verb
        }
    }

    /// A hunk's mark: what its added lines lead to, and the lines that do.
    package struct Mark: Equatable, Sendable {
        package var items: [Item]
        package var lines: ClosedRange<Int>

        /// `plan: replace random_pet.acme`, or `plan: 2 replace · 1 delete`.
        package func label(noun: String) -> String {
            if items.count == 1 { return "\(noun): \(items[0].verb) \(items[0].id)" }
            var verbs: [String] = []
            var counts: [String: Int] = [:]
            for item in items {
                if counts[item.verb] == nil { verbs.append(item.verb) }
                counts[item.verb, default: 0] += 1
            }
            return "\(noun): " + verbs.map { "\(counts[$0] ?? 0) \($0)" }.joined(separator: " · ")
        }

        package var help: String { items.map { "\($0.verb) \($0.id)" }.joined(separator: "\n") }
    }

    /// What the marks are of, said on each: `plan`.
    @Published package var noun = "plan"
    /// Per file (its path in the checkout), per new-side line: what it leads to.
    @Published package var lines: [String: [Int: [Item]]] = [:]
    /// A mark pressed: its file and lines.
    package var onPress: (String, ClosedRange<Int>) -> Void = { _, _ in }

    /// Each hunk's mark, by its `@@` line's id: the hunk's added lines
    /// that lead somewhere, their items in order, each once. Pure.
    package nonisolated static func marks(_ lines: [DiffLine], marked: [Int: [Item]]) -> [Int: Mark] {
        guard !marked.isEmpty else { return [:] }
        var marks: [Int: Mark] = [:]
        var hunk: Int?
        func add(_ number: Int, _ items: [Item]) {
            guard let hunk else { return }
            var mark = marks[hunk] ?? Mark(items: [], lines: number...number)
            for item in items where !mark.items.contains(item) { mark.items.append(item) }
            mark.lines = min(mark.lines.lowerBound, number)...max(mark.lines.upperBound, number)
            marks[hunk] = mark
        }
        for line in lines {
            switch line.kind {
            case .hunk: hunk = line.id
            case .added:
                if let number = line.newNumber, let items = marked[number], !items.isEmpty { add(number, items) }
            default: break
            }
        }
        return marks
    }
}
