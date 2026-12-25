import Foundation

/// One of the client's own JSON files beside `connections.json` — the
/// checkouts' bindings, the saved queries, the history — read entry by
/// entry: one this version can't read hides no other and is written back
/// as it was; a file that is no such list is set aside; one that could
/// neither be read nor moved is never written over.
package struct DatabaseKeptFile {
    package let url: URL
    /// What its entries are, for the panel's words: "saved query", "saved queries".
    private let one: String
    private let many: String
    /// Entries not read, as the file has them: a list's…
    private var unreadItems: [Any] = []
    /// …and a map's, by key.
    private var unreadValues: [String: Any] = [:]
    /// Where a file that couldn't be parsed went.
    package private(set) var aside: URL?
    /// Why the file is left alone: it is there and was not read.
    package private(set) var locked: String?
    /// The last write's failure; nil once one goes through.
    package private(set) var failure: String?
    private let setAside: (URL) -> URL?

    package init(_ url: URL, one: String, many: String, setAside: @escaping (URL) -> URL? = { UnreadableFile.setAside($0) }) {
        self.url = url
        self.one = one
        self.many = many
        self.setAside = setAside
    }

    package var unreadCount: Int { unreadItems.count + unreadValues.count }

    /// The file's JSON; nil when there is none, or it was not read — then
    /// kept beside, or left where it is and locked.
    private mutating func object<Root>(_ root: Root.Type) -> (root: Root, data: Data)? {
        unreadItems = []
        unreadValues = [:]
        aside = nil
        locked = nil
        guard FileManager.default.fileExists(atPath: url.path) else { return nil }
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch {
            locked = error.localizedDescription
            return nil
        }
        if let found = (try? JSONSerialization.jsonObject(with: data)) as? Root { return (found, data) }
        aside = setAside(url)
        if aside == nil, FileManager.default.fileExists(atPath: url.path) { locked = "It isn't the JSON it should be, and couldn't be moved aside." }
        return nil
    }

    private static func decode<Entry: Decodable>(_ entry: Any, as type: Entry.Type) -> Entry? {
        // An entry alone may be a word or a number, which JSONSerialization
        // writes only inside a list.
        guard let data = try? JSONSerialization.data(withJSONObject: [entry]) else { return nil }
        return (try? JSONDecoder().decode([Entry].self, from: data))?.first
    }

    package mutating func list<Entry: Decodable>(of type: Entry.Type) -> [Entry] {
        guard let found = object([Any].self) else { return [] }
        if let all = try? JSONDecoder().decode([Entry].self, from: found.data) { return all }
        var read: [Entry] = []
        for entry in found.root {
            if let one = Self.decode(entry, as: type) { read.append(one) } else { unreadItems.append(entry) }
        }
        return read
    }

    /// A map whose keys are ids: a key that is none is an entry not read.
    package mutating func map<Entry: Decodable>(of type: Entry.Type) -> [UUID: Entry] {
        var read: [UUID: Entry] = [:]
        for (key, value) in object([String: Any].self)?.root ?? [:] {
            if let id = UUID(uuidString: key), let one = Self.decode(value, as: type) { read[id] = one } else { unreadValues[key] = value }
        }
        return read
    }

    package mutating func write<Entry: Encodable>(_ list: [Entry]) {
        let unreadItems = unreadItems
        write { encoder in
            let data = try encoder.encode(list)
            guard !unreadItems.isEmpty, let known = try JSONSerialization.jsonObject(with: data) as? [Any] else { return data }
            return try JSONSerialization.data(withJSONObject: known + unreadItems)
        }
    }

    package mutating func write<Entry: Encodable>(_ map: [UUID: Entry]) {
        let unreadValues = unreadValues
        write { encoder in
            encoder.outputFormatting = [.sortedKeys, .prettyPrinted]
            let data = try encoder.encode(Dictionary(uniqueKeysWithValues: map.map { ($0.key.uuidString, $0.value) }))
            guard !unreadValues.isEmpty, let known = try JSONSerialization.jsonObject(with: data) as? [String: Any] else { return data }
            // One bound here again by hand wins over what couldn't be read of it.
            return try JSONSerialization.data(withJSONObject: known.merging(unreadValues) { ours, _ in ours }, options: [.sortedKeys, .prettyPrinted])
        }
    }

    /// Written whole, the user's alone — never over a file that was not read.
    private mutating func write(_ make: (JSONEncoder) throws -> Data) {
        guard locked == nil else { return }
        do {
            let data = try make(JSONEncoder())
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try data.write(to: url, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
            failure = nil
        } catch {
            failure = error.localizedDescription
        }
    }

    /// What the panel says about the file; nil when all of it was read and
    /// what changed was written.
    package var note: String? {
        if let locked { return "The \(many) weren't read, and changes to them aren't saved: \(url.lastPathComponent) is left as it is. \(locked)" }
        if let failure { return "The \(many) couldn't be saved: \(failure)" }
        if let aside { return Self.asideNote(many, file: url, aside: aside) }
        guard unreadCount > 0 else { return nil }
        return (unreadCount == 1 ? "1 \(one) isn't shown" : "\(unreadCount) \(many) aren't shown") + ": this version of Overterm can't read "
            + (unreadCount == 1 ? "it. Kept in the file as it is." : "them. Kept in the file as they are.")
    }

    /// A file set aside, as the panel says it.
    package static func asideNote(_ many: String, file: URL, aside: URL) -> String {
        "The \(many) couldn't be read: \(file.lastPathComponent) is kept as \(aside.lastPathComponent), and a new one is begun."
    }
}

extension DatabaseModel {
    /// What the panel says about its own files, above the list.
    package var fileNotes: [String] { [bindingsFile.note, savedFile.note, historyFile.note].compactMap { $0 } }
}
