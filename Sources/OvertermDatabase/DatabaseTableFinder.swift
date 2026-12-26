import Foundation

/// ⌘K's Go to Table…: the tables of the catalogs already read, found by
/// what is typed. Each word is in the table's name, its schema's or its
/// connection's; a table that is called what was typed comes first, then
/// one that starts so. Made once as the list opens, its names folded then,
/// so a key typed over ten thousand tables only compares bytes. Pure.
package struct DatabaseTableFinder: Sendable {
    package struct Entry: Equatable, Sendable {
        package var connection: UUID
        package var connectionName: String
        package var table: CatalogTable

        package init(connection: UUID, connectionName: String, table: CatalogTable) {
            self.connection = connection
            self.connectionName = connectionName
            self.table = table
        }
    }

    package let entries: [Entry]
    private let names: [[UInt8]]
    /// Schemas and connections, each folded once: a number an entry.
    private let places: [[UInt8]]
    private let place: [(schema: Int, connection: Int)]

    /// `entries` in the order they show when nothing is typed, and among equals.
    package init(_ entries: [Entry]) {
        self.entries = entries
        names = entries.map { Self.folded($0.table.name) }
        var known: [String: Int] = [:]
        var places: [[UInt8]] = []
        func number(_ text: String) -> Int {
            if let at = known[text] { return at }
            known[text] = places.count
            places.append(Self.folded(text))
            return places.count - 1
        }
        place = entries.map { (number($0.table.schema), number($0.connectionName)) }
        self.places = places
    }

    /// The best `limit`, and how many there are in all.
    package func find(_ query: String, limit: Int) -> (found: [Entry], total: Int) {
        let words = query.split { $0.isWhitespace || $0 == "." }.map { Self.folded(String($0)) }
        guard !words.isEmpty else { return (Array(entries.prefix(limit)), entries.count) }
        // What a word says of a schema or a connection is the same for all its tables.
        let inPlace = words.map { word in places.map { Self.score(word, in: $0) } }
        var hits: [(score: Int, at: Int)] = []
        next: for i in entries.indices {
            var score = 0
            for (w, word) in words.enumerated() {
                var best = Self.score(word, in: names[i]).map { $0 * 4 }
                if let schema = inPlace[w][place[i].schema] { best = max(best ?? 0, schema * 2) }
                if let connection = inPlace[w][place[i].connection] { best = max(best ?? 0, connection) }
                guard let best else { continue next }
                score += best
            }
            // Of two as well matched, the shorter name.
            hits.append((score * 256 - min(names[i].count, 255), i))
        }
        hits.sort { $0.score != $1.score ? $0.score > $1.score : $0.at < $1.at }
        return (hits.prefix(limit).map { entries[$0.at] }, hits.count)
    }

    private static func folded(_ text: String) -> [UInt8] {
        Array(text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil).utf8)
    }

    /// The whole name, its start, a word's start in it, anywhere, or its
    /// letters in order; nil when it isn't there.
    private static func score(_ word: [UInt8], in text: [UInt8]) -> Int? {
        guard word.count <= text.count else { return nil }
        return word.withUnsafeBufferPointer { word in
            text.withUnsafeBufferPointer { text in
                var inside = false
                for start in 0...(text.count - word.count) where text[start] == word[0] {
                    var j = 1
                    while j < word.count, text[start + j] == word[j] { j += 1 }
                    guard j == word.count else { continue }
                    if start == 0 { return word.count == text.count ? 100 : 60 }
                    if !isLetter(text[start - 1]) { return 40 }
                    inside = true
                }
                if inside { return 20 }
                // `ordit` is order_items — not one or two letters found anywhere.
                guard word.count > 2, word[0] == text[0] else { return nil }
                var at = 0
                for byte in text where at < word.count && byte == word[at] { at += 1 }
                return at == word.count ? 5 : nil
            }
        }
    }

    private static func isLetter(_ byte: UInt8) -> Bool { (byte >= 0x61 && byte <= 0x7A) || (byte >= 0x30 && byte <= 0x39) || byte > 0x7F }
}

extension DatabaseModel {
    /// The connections with a console, as `checkout`'s window lists them: its own first.
    package func consoleConnections(for checkout: String?) -> [DatabaseConnection] {
        panelSections(for: checkout).flatMap(\.connections).filter { !$0.kind.isStorage }
    }

    /// What is read already of the open connections' tables: nothing is asked of a server for it.
    package func readTables(for checkout: String?) -> [DatabaseTableFinder.Entry] {
        consoleConnections(for: checkout).flatMap { connection -> [DatabaseTableFinder.Entry] in
            guard let session = sessions[connection.id], session.isOpen else { return [] }
            return session.schemas.flatMap { schema in
                (session.tables[schema] ?? []).filter { DatabaseRowMenus.rows(of: $0, on: connection) != nil }.map {
                    DatabaseTableFinder.Entry(connection: connection.id, connectionName: connection.name, table: $0)
                }
            }
        }
    }

    /// Whether `readTables` has any, without making them.
    package func hasReadTables(for checkout: String?) -> Bool {
        consoleConnections(for: checkout).contains { connection in
            guard let session = sessions[connection.id], session.isOpen else { return false }
            return session.tables.values.contains { !$0.isEmpty }
        }
    }

    /// A table opened in the panel, its columns and structure under it, the
    /// keyboard on it — as a click there does. A filter that hides it goes.
    package func reveal(_ table: CatalogTable, on connection: DatabaseConnection, checkout: String?) {
        let key = connection.id.uuidString
        let schemaKey = "\(key)/\(table.schema)"
        let tableKey = "\(schemaKey)/\(table.name)"
        if !filter.isEmpty, !shows(connection) || shownTables([table], session: sessions[connection.id]).isEmpty { filter = "" }
        for section in panelSections(for: checkout) where section.connections.contains(where: { $0.id == connection.id }) {
            if let title = section.title { collapsedGroups.remove(title) }
        }
        expanded.formUnion([key, schemaKey, tableKey])
        if let session = sessions[connection.id] { Task { await session.loadSchema(table.schema) } }
        // Once its row is there to be scrolled to.
        keyRow = nil
        DispatchQueue.main.async { [weak self] in MainActor.assumeIsolated { self?.press(tableKey) } }
    }
}
