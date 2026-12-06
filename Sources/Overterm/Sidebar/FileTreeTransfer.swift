import Foundation

/// The Files panel's moves, copies and duplicates (EDIT-G7): the name a
/// copy takes, and which drops are refused. Pure — the window does the
/// moving (`TerminalWindowController+Files`).
package enum FileTreeTransfer {
    /// Why a drop of `source` onto `folder` isn't done.
    package enum Refusal: Equatable, Sendable {
        /// No checkout in the tree, or either end outside it.
        case outsideCheckout
        /// A folder into itself, or into a folder under it.
        case intoItself
        /// A move to the folder it is already in: nothing to do.
        case alreadyThere

        /// Said in the sheet; nil when nothing needs saying.
        package var message: String? {
            switch self {
            case .outsideCheckout: "Only a file of this checkout can be moved or copied here, and only into it."
            case .intoItself: "A folder can't go into itself."
            case .alreadyThere: nil
            }
        }
    }

    /// Why moving (or, `copy`, copying) `source` into `folder` is refused,
    /// or nil. Both ends must be inside `root` — the source strictly so,
    /// the checkout itself never moved.
    package static func refusal(moving source: URL, into folder: URL, root: URL?, copy: Bool) -> Refusal? {
        guard let root else { return .outsideCheckout }
        let rootPath = root.standardizedFileURL.path
        let sourcePath = source.standardizedFileURL.path
        let folderPath = folder.standardizedFileURL.path
        guard sourcePath != rootPath, isInside(sourcePath, rootPath), isInside(folderPath, rootPath) else { return .outsideCheckout }
        if isInside(folderPath, sourcePath) { return .intoItself }
        if !copy, source.standardizedFileURL.deletingLastPathComponent().path == folderPath { return .alreadyThere }
        return nil
    }

    /// Where `source` goes in `folder`: under its own name.
    package static func target(for source: URL, in folder: URL) -> URL {
        folder.appendingPathComponent(source.lastPathComponent)
    }

    /// Finder's name for a duplicate: "name copy.ext", then "name copy
    /// 2.ext"…, the first `taken` says isn't there. A duplicate of "a
    /// copy.txt" is "a copy 2.txt", not "a copy copy.txt". A folder's name
    /// is all stem; so is a dot file's (".env" → ".env copy").
    package static func duplicateName(_ name: String, isDirectory: Bool, taken: (String) -> Bool) -> String {
        let parts = split(name, isDirectory: isDirectory)
        var stem = parts.stem
        let ext = parts.ext
        if let range = stem.range(of: #" copy( [0-9]+)?$"#, options: .regularExpression), range.lowerBound != stem.startIndex {
            stem = String(stem[..<range.lowerBound])
        }
        for number in 1...9_999 {
            let candidate = stem + (number == 1 ? " copy" : " copy \(number)") + ext
            if !taken(candidate) { return candidate }
        }
        return stem + " copy \(UUID().uuidString.prefix(8))" + ext
    }

    /// The name's stem and its extension with the dot ("a.tar.gz" →
    /// "a.tar", ".gz").
    package static func split(_ name: String, isDirectory: Bool) -> (stem: String, ext: String) {
        guard !isDirectory, let dot = name.lastIndex(of: "."), dot != name.startIndex else { return (name, "") }
        return (String(name[..<dot]), String(name[dot...]))
    }

    /// `path` is `root` or under it.
    static func isInside(_ path: String, _ root: String) -> Bool {
        root == "/" || path == root || path.hasPrefix(root + "/")
    }
}
