import Foundation

/// The review's file list filtered (GIT-U11): the words of the field, each
/// in the file's path, and `is:unviewed` / `is:viewed` by its Viewed mark —
/// GitHub's "Viewed". Pure.
package struct ReviewFileFilter: Equatable, Sendable {
    package enum Viewed: Equatable, Sendable { case any, viewed, unviewed }

    /// Lowercased, each to be found in the path.
    package let words: [String]
    package let viewed: Viewed

    package init(_ query: String) {
        var words: [String] = []
        var viewed = Viewed.any
        for word in query.split(whereSeparator: \.isWhitespace).map({ $0.lowercased() }) {
            switch word {
            case "is:unviewed": viewed = .unviewed
            case "is:viewed": viewed = .viewed
            default: words.append(word)
            }
        }
        self.words = words
        self.viewed = viewed
    }

    package var isEmpty: Bool { words.isEmpty && viewed == .any }

    package func matches(_ file: ChangedFile, viewed marked: Set<String>) -> Bool {
        switch viewed {
        case .any: break
        case .viewed: guard marked.contains(file.path) else { return false }
        case .unviewed: guard !marked.contains(file.path) else { return false }
        }
        let path = file.path.lowercased()
        let original = file.originalPath?.lowercased()
        return words.allSatisfy { path.contains($0) || original?.contains($0) == true }
    }

    package func files(_ files: [ChangedFile], viewed marked: Set<String>) -> [ChangedFile] {
        isEmpty ? files : files.filter { matches($0, viewed: marked) }
    }
}
