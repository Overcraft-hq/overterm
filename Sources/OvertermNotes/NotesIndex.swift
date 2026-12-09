import Foundation

/// Which file a link means, as Obsidian decides: a path from the note's
/// folder or from the vault's root, else a name — `[[Plan]]` is whichever
/// `Plan.md` is closest: in the note's own folder, else the shortest path.
/// Case doesn't matter; a link without an extension means a note.
package struct LinkResolver: Sendable {
    /// Every file, vault-relative, `.md` kept.
    package let files: [String]
    private let byPath: [String: String]
    private let byName: [String: [String]]

    package init(files: [String]) {
        self.files = files
        var byPath: [String: String] = [:]
        var byName: [String: [String]] = [:]
        for file in files {
            byPath[file.lowercased()] = file
            byName[Self.name(of: file).lowercased(), default: []].append(file)
        }
        self.byPath = byPath
        self.byName = byName
    }

    /// `Folder/Plan.md` → `Plan.md`.
    package static func name(of path: String) -> String { (path as NSString).lastPathComponent }

    package static func folder(of path: String) -> String { (path as NSString).deletingLastPathComponent }

    /// The file `target` names from the note at `source`; nil when none does
    /// (a link to a note not written yet). An empty target is the note itself.
    package func resolve(_ target: String, from source: String) -> String? {
        var target = target.trimmingCharacters(in: .whitespaces)
        if target.isEmpty { return source }
        if target.hasPrefix("/") { target.removeFirst() }
        let spellings = [target, target + ".md"]
        // A path: from the note's folder, then from the root.
        let folder = Self.folder(of: source)
        if !folder.isEmpty {
            for spelling in spellings {
                let joined = Self.standardized(folder + "/" + spelling)
                if let joined, let file = byPath[joined.lowercased()] { return file }
            }
        }
        for spelling in spellings {
            if let file = byPath[spelling.lowercased()] { return file }
        }
        // A name, or the end of a path: the closest file that answers.
        for spelling in spellings {
            let lowered = spelling.lowercased()
            let candidates = (byName[Self.name(of: lowered)] ?? []).filter { file in
                let path = file.lowercased()
                return path == lowered || path.hasSuffix("/" + lowered)
            }
            if let best = Self.closest(candidates, to: folder) { return best }
        }
        return nil
    }

    /// How a new link names `path` from `source`: Obsidian's "shortest"
    /// (the name, when no other file has it), "relative" or "absolute".
    /// A note without `.md`, anything else whole.
    package func linkText(for path: String, from source: String, format: String = "shortest") -> String {
        let shown = path.lowercased().hasSuffix(".md") ? String(path.dropLast(3)) : path
        switch format {
        case "absolute":
            return shown
        case "relative":
            return Self.relative(shown, from: Self.folder(of: source))
        default:
            let name = Self.name(of: path)
            let unique = (byName[name.lowercased()]?.count ?? 0) <= 1
            return unique ? Self.name(of: shown) : shown
        }
    }

    private static func closest(_ candidates: [String], to folder: String) -> String? {
        candidates.min { a, b in
            let aHere = Self.folder(of: a) == folder
            let bHere = Self.folder(of: b) == folder
            if aHere != bHere { return aHere }
            let aDepth = a.split(separator: "/").count
            let bDepth = b.split(separator: "/").count
            if aDepth != bDepth { return aDepth < bDepth }
            return a.localizedStandardCompare(b) == .orderedAscending
        }
    }

    /// `a/b/../c` → `a/c`; nil when it climbs out of the vault.
    package static func standardized(_ path: String) -> String? {
        var parts: [Substring] = []
        for part in path.split(separator: "/") {
            switch part {
            case ".": continue
            case "..":
                guard !parts.isEmpty else { return nil }
                parts.removeLast()
            default: parts.append(part)
            }
        }
        return parts.joined(separator: "/")
    }

    package static func relative(_ path: String, from folder: String) -> String {
        let to = path.split(separator: "/")
        let from = folder.split(separator: "/")
        var common = 0
        while common < min(to.count - 1, from.count), to[common] == from[common] { common += 1 }
        let up = Array(repeating: "..", count: from.count - common)
        return (up + to[common...].map(String.init)).joined(separator: "/")
    }
}

/// What the vault holds, read once and kept: every note's links, tags,
/// headings and tasks — so backlinks, the tag list and the task list are
/// lookups, not reads. A value: built off the main thread, handed over
/// whole; a rebuild reads only the notes whose date changed.
package struct NotesIndex: Sendable {
    package struct Entry: Sendable {
        package var document: NoteDocument
        package var modified: Date
        package var isEvicted = false

        package init(document: NoteDocument, modified: Date, isEvicted: Bool = false) {
            self.document = document
            self.modified = modified
            self.isEvicted = isEvicted
        }
    }

    /// A link into a note, from another.
    package struct Backlink: Equatable, Hashable, Sendable {
        package var source: String
        package var link: NoteDocument.Link
    }

    package struct TaskItem: Equatable, Hashable, Sendable {
        package var path: String
        package var task: NoteDocument.Task
    }

    /// Notes by vault-relative path (`.md` kept).
    package private(set) var notes: [String: Entry] = [:]
    package private(set) var resolver = LinkResolver(files: [])
    /// Into each path, from every note linking it.
    package private(set) var incoming: [String: [Backlink]] = [:]
    /// Links to notes not written yet, by what they name.
    package private(set) var unresolved: [String: [Backlink]] = [:]

    /// A canvas's links (`.canvas`, JSON Canvas): its file cards by their
    /// paths from the root, its text cards' links as a note's — Obsidian
    /// counts both, so a note shows the canvas among its backlinks. Kept
    /// apart from `notes`: a canvas has no tags, tasks or headings, and a
    /// rename never writes one (Overterm never writes a canvas).
    package struct CanvasEntry: Sendable {
        package var cards: [NoteDocument.Link]
        package var text: [NoteDocument.Link]
        package var modified: Date

        package init(cards: [NoteDocument.Link], text: [NoteDocument.Link], modified: Date) {
            self.cards = cards
            self.text = text
            self.modified = modified
        }

        package init(_ canvas: CanvasFile, modified: Date) {
            self.init(cards: canvas.cardLinks, text: canvas.textLinks, modified: modified)
        }
    }

    /// Canvases by vault-relative path.
    package private(set) var canvases: [String: CanvasEntry] = [:]

    /// What a base reads of a file that isn't in its text: its dates and size.
    package struct FileFacts: Equatable, Sendable {
        package var modified: Date
        package var created: Date?
        package var size: Int?

        package init(modified: Date, created: Date? = nil, size: Int? = nil) {
            self.modified = modified
            self.created = created
            self.size = size
        }
    }

    /// Every file's facts, by vault-relative path — notes, attachments, all.
    package private(set) var facts: [String: FileFacts] = [:]

    package init() {}

    package init(notes: [String: Entry], files: [String], canvases: [String: CanvasEntry] = [:], facts: [String: FileFacts] = [:]) {
        self.notes = notes
        self.canvases = canvases
        self.facts = facts
        relink(files: files)
    }

    /// The notes' paths in Finder's order, sorted once a change (it was a
    /// sort a keystroke, and a hover in the graph).
    package private(set) var paths: [String] = []

    package func document(_ path: String) -> NoteDocument? { notes[path]?.document }

    package func resolve(_ link: NoteDocument.Link, from source: String) -> String? { resolver.resolve(link.target, from: source) }

    package func backlinks(of path: String) -> [Backlink] { incoming[path, default: []].filter { $0.source != path } }

    /// The note's own links (NOTE-G1): the notes they reach, and the names
    /// they give that no note has yet — each once, in the order written.
    /// Itself, files that aren't notes (an image embedded) and a missing
    /// file's name with another extension are left out: none is a note to write.
    package func outgoing(of path: String) -> (written: [String], unwritten: [String]) {
        guard let document = document(path) else { return ([], []) }
        var written: [String] = []
        var unwritten: [String] = []
        for link in document.links where !link.target.isEmpty {
            if let target = resolver.resolve(link.target, from: path) {
                if target != path, notes[target] != nil, !written.contains(target) { written.append(target) }
            } else {
                let ext = (link.target as NSString).pathExtension.lowercased()
                guard ext.isEmpty || ext == "md" else { continue }
                if !unwritten.contains(where: { $0.caseInsensitiveCompare(link.target) == .orderedSame }) { unwritten.append(link.target) }
            }
        }
        return (written, unwritten)
    }

    /// Every tag with how many notes carry it — a nested tag's notes count
    /// for its parents too, as Obsidian's tag pane counts them.
    package var tags: [String: Int] {
        var counts: [String: Int] = [:]
        for entry in notes.values {
            var seen = Set<String>()
            for tag in entry.document.allTags {
                let parts = tag.split(separator: "/")
                for end in 1...max(1, parts.count) {
                    let name = parts.prefix(end).joined(separator: "/")
                    if seen.insert(name.lowercased()).inserted { counts[name, default: 0] += 1 }
                }
            }
        }
        return counts
    }

    /// Every property key the notes use, with how many notes do (NOTE-G11):
    /// what the properties block completes.
    package var propertyKeys: [String: Int] {
        var counts: [String: Int] = [:]
        for entry in notes.values {
            for key in entry.document.properties.keys { counts[key, default: 0] += 1 }
        }
        return counts
    }

    /// Notes carrying `tag` or one nested under it.
    package func notes(tagged tag: String) -> [String] {
        let lowered = tag.lowercased()
        return paths.filter { path in
            notes[path]!.document.allTags.contains { $0.lowercased() == lowered || $0.lowercased().hasPrefix(lowered + "/") }
        }
    }

    package var tasks: [TaskItem] {
        paths.flatMap { path in notes[path]!.document.tasks.map { TaskItem(path: path, task: $0) } }
    }

    /// Notes whose name, path or alias holds `query`, best first: the name
    /// starting with it, then holding it, then the rest.
    package func notes(matching query: String, limit: Int = 50) -> [String] {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return Array(paths.prefix(limit)) }
        func rank(_ path: String) -> Int? {
            let name = (LinkResolver.name(of: path) as NSString).deletingPathExtension
            if name.range(of: query, options: [.caseInsensitive, .anchored, .diacriticInsensitive]) != nil { return 0 }
            if name.range(of: query, options: [.caseInsensitive, .diacriticInsensitive]) != nil { return 1 }
            if notes[path]?.document.aliases.contains(where: { $0.localizedCaseInsensitiveContains(query) }) == true { return 2 }
            if path.localizedCaseInsensitiveContains(query) { return 3 }
            return nil
        }
        return paths.compactMap { path in rank(path).map { (path, $0) } }
            .sorted { $0.1 < $1.1 }
            .prefix(limit).map(\.0)
    }

    // MARK: Changing

    package mutating func set(_ path: String, text: String, modified: Date) {
        notes[path] = Entry(document: NoteParser.parse(text), modified: modified)
        facts[path, default: FileFacts(modified: modified)].modified = modified
        var files = resolver.files
        if !files.contains(path) { files.append(path) }
        relink(files: files)
    }

    package mutating func remove(_ path: String) {
        notes[path] = nil
        canvases[path] = nil
        facts[path] = nil
        relink(files: resolver.files.filter { $0 != path })
    }

    private mutating func relink(files: [String]) {
        paths = notes.keys.sorted { $0.localizedStandardCompare($1) == .orderedAscending }
        resolver = LinkResolver(files: files)
        incoming = [:]
        unresolved = [:]
        for (source, entry) in notes {
            for link in entry.document.links {
                if let target = resolver.resolve(link.target, from: source) {
                    incoming[target, default: []].append(Backlink(source: source, link: link))
                } else {
                    unresolved[link.target, default: []].append(Backlink(source: source, link: link))
                }
            }
        }
        for (source, entry) in canvases {
            // A card names its file by its path from the root.
            for link in entry.cards {
                guard let target = resolver.resolve(link.target, from: ""), target != source else { continue }
                incoming[target, default: []].append(Backlink(source: source, link: link))
            }
            for link in entry.text {
                if let target = resolver.resolve(link.target, from: source) {
                    incoming[target, default: []].append(Backlink(source: source, link: link))
                } else {
                    unresolved[link.target, default: []].append(Backlink(source: source, link: link))
                }
            }
        }
        for key in incoming.keys { incoming[key]!.sort { ($0.source, $0.link.range.location) < ($1.source, $1.link.range.location) } }
    }

    // MARK: Building

    /// Reads the vault: the notes whose modification date `previous` already
    /// has are kept, the others read and parsed. Runs off the main thread.
    package nonisolated static func build(_ vault: NotesVault, tree: NoteItem? = nil, previous: NotesIndex = NotesIndex()) -> NotesIndex {
        let tree = tree ?? NoteFiles.tree(of: vault)
        var notes: [String: Entry] = [:]
        var canvases: [String: CanvasEntry] = [:]
        var files: [String] = []
        var facts: [String: FileFacts] = [:]
        for item in tree.allFiles {
            let path = vault.relativePath(of: item.url)
            files.append(path)
            facts[path] = FileFacts(modified: item.modified, created: item.created, size: item.size)
            if item.kind == .canvas {
                guard !item.isEvicted else { continue }
                if let kept = previous.canvases[path], kept.modified == item.modified {
                    canvases[path] = kept
                    continue
                }
                let size = (try? item.url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
                guard size <= CanvasFile.readLimit, let text = try? String(contentsOf: item.url, encoding: .utf8),
                    let canvas = CanvasFile.parse(text)
                else { continue }
                canvases[path] = CanvasEntry(canvas, modified: item.modified)
                continue
            }
            // A `.excalidraw.md` is a note to Obsidian too: its text elements
            // are searched, its links followed.
            guard item.kind == .note || (item.kind == .drawing && item.url.pathExtension.lowercased() == "md") else { continue }
            if item.isEvicted {
                // Not on this Mac yet: known by name, read when opened.
                notes[path] = previous.notes[path] ?? Entry(document: NoteDocument(), modified: .distantPast, isEvicted: true)
                continue
            }
            if let kept = previous.notes[path], kept.modified == item.modified, !kept.isEvicted {
                notes[path] = kept
                continue
            }
            guard let text = try? String(contentsOf: item.url, encoding: .utf8) else { continue }
            notes[path] = Entry(document: NoteParser.parse(text), modified: item.modified)
        }
        return NotesIndex(notes: notes, files: files, canvases: canvases, facts: facts)
    }
}
