import Foundation

/// What moving a note or a folder to the Trash breaks, said in its
/// question (NOTE-U7): the notes that link to it — for a folder, the notes
/// it holds and the ones outside it that link in. Pure, from the index
/// (`NotesIndex.backlinks`).
package enum NoteTrash {
    /// The notes that go, and the notes left that link to them — by path,
    /// sorted as Finder sorts.
    package static func linking(index: NotesIndex, path: String, isFolder: Bool) -> (inside: [String], linking: [String]) {
        let prefix = path.isEmpty ? "" : path + "/"
        let inside = isFolder ? index.paths.filter { $0.hasPrefix(prefix) } : (index.notes[path] != nil ? [path] : [])
        let gone = Set(inside)
        var sources = Set<String>()
        for target in inside {
            for link in index.backlinks(of: target) where !gone.contains(link.source) { sources.insert(link.source) }
        }
        return (inside, sources.sorted { $0.localizedStandardCompare($1) == .orderedAscending })
    }

    /// The sentence; nil when nothing links to it and a folder holds no note.
    package static func warning(index: NotesIndex, path: String, isFolder: Bool, named limit: Int = 3) -> String? {
        let (inside, linking) = linking(index: index, path: path, isFolder: isFolder)
        var said: [String] = []
        if isFolder, !inside.isEmpty { said.append("It holds \(count(inside.count, "note")).") }
        if !linking.isEmpty {
            let names = linking.prefix(limit).map { "“" + (LinkResolver.name(of: $0) as NSString).deletingPathExtension + "”" }
            let more = linking.count > limit ? ["\(linking.count - limit) more"] : []
            let what = isFolder ? "into it" : "to it"
            said.append(
                "\(count(linking.count, "note")) \(linking.count == 1 ? "links" : "link") \(what) — \(join(names + more)) — and those links will break.")
        }
        return said.isEmpty ? nil : said.joined(separator: " ")
    }

    /// "A", "A and B", "A, B and C" — the app's words, whatever the locale.
    package static func join(_ items: [String]) -> String {
        guard items.count > 1 else { return items.first ?? "" }
        return items.dropLast().joined(separator: ", ") + " and " + items[items.count - 1]
    }

    private static func count(_ n: Int, _ noun: String) -> String { "\(n) \(noun)\(n == 1 ? "" : "s")" }
}
