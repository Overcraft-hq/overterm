import Foundation

/// The vault's notes searched by what they say: every word of the query on
/// a line, case and accents ignored — a few lines a note, the notes whose
/// names match first. Reads the files through `NoteFiles`, coordinated and
/// never asking iCloud for one: a note only in iCloud is counted, not
/// searched, and the search says so (NOTE-G7). Run off the main thread.
package enum NotesSearch {
    /// What a search found, and how many notes it couldn't look in because
    /// iCloud hasn't put them on this Mac.
    package struct Found: Sendable, Equatable {
        package var lines: [ContentMatch] = []
        package var notDownloaded = 0
    }

    package nonisolated static func lines(
        _ query: String, in vault: NotesVault, paths: [String], perNote: Int = 2, limit: Int = 30
    ) -> [ContentMatch] {
        search(query, in: vault, paths: paths, perNote: perNote, limit: limit).lines
    }

    package nonisolated static func search(
        _ query: String, in vault: NotesVault, paths: [String], perNote: Int = 2, limit: Int = 30
    ) -> Found {
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty, query.count >= 2 else { return Found() }
        var found = Found()
        for path in paths {
            if Task.isCancelled { break }
            let url = vault.root.appendingPathComponent(path)
            // Counted even once the lines are full: what wasn't looked in is said whole.
            if NoteFiles.isNotDownloaded(url) {
                found.notDownloaded += 1
                continue
            }
            if found.lines.count >= limit { continue }
            guard let text = NoteFiles.readIfDownloaded(url) else { continue }
            // A note's text as a whole first: most don't hold every word.
            guard words.allSatisfy({ text.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }) else { continue }
            var inNote = 0
            var number = 0
            text.enumerateLines { line, stop in
                number += 1
                if words.allSatisfy({ line.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }) {
                    found.lines.append(ContentMatch(path: path, line: number, text: String(line.trimmingCharacters(in: .whitespaces).prefix(200))))
                    inNote += 1
                    if inNote >= perNote || found.lines.count >= limit { stop = true }
                }
            }
        }
        return found
    }

    /// What a search says of the notes it couldn't look in; nil for none.
    package nonisolated static func notDownloadedNote(_ count: Int) -> String? { SpotlightModel.notDownloadedLine(count) }
}
