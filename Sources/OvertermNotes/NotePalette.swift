import Foundation

/// ⌘K's notes (NOTE-N5): the notes of the index already read whose name,
/// alias or path holds what was typed — never a read of the disk — and,
/// last, a row that makes a note of that name when none has it. Pure.
package enum NotePalette {
    package struct Row: Equatable, Sendable {
        package var path: String
        package var title: String
        package var subtitle: String
    }

    /// At most this many notes a query: the palette ranks the rest away anyway.
    package static let limit = 20

    /// The notes for `query`, best first; none before anything is typed —
    /// the palette's first screen is for actions.
    package static func rows(_ query: String, in index: NotesIndex, limit: Int = limit) -> [Row] {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return [] }
        return index.notes(matching: query, limit: limit).map { path in
            let name = title(of: path)
            let folder = LinkResolver.folder(of: path)
            var subtitle = folder.isEmpty ? "Note" : folder
            // Found by an alias: said, so the row isn't a riddle.
            if name.range(of: query, options: [.caseInsensitive, .diacriticInsensitive]) == nil,
                let alias = index.document(path)?.aliases.first(where: { $0.localizedCaseInsensitiveContains(query) })
            {
                subtitle = "alias “\(alias)” — " + subtitle
            }
            return Row(path: path, title: name, subtitle: subtitle)
        }
    }

    /// A note's name as a link says it: no folder, no `.md` (nor a drawing's `.excalidraw.md`).
    package static func title(of path: String) -> String {
        let name = LinkResolver.name(of: path)
        for suffix in [".excalidraw.md", ".md"] where name.lowercased().hasSuffix(suffix) {
            return String(name.dropLast(suffix.count))
        }
        return name
    }

    /// The name a "Create Note" row makes: what was typed, when it can be a
    /// note's name and no note has it already; nil otherwise.
    package static func creatable(_ query: String, in index: NotesIndex) -> String? {
        let name = query.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, !name.hasPrefix("."), !name.contains(where: { NoteNaming.refused.contains($0) }) else { return nil }
        let lowered = name.lowercased()
        let bare = lowered.hasSuffix(".md") ? String(lowered.dropLast(3)) : lowered
        guard !bare.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
        if index.paths.contains(where: { title(of: $0).lowercased() == bare }) { return nil }
        return name
    }
}
