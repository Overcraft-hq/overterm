import Foundation

/// A vault's files on disk — listed, read and written as iCloud and Obsidian
/// expect: through NSFileCoordinator, so a write never lands in the middle
/// of a sync or of Obsidian's own; and a file iCloud hasn't downloaded (a
/// `.name.md.icloud` placeholder) listed under its real name and fetched
/// when it is opened.
package enum NoteFiles {
    package enum Problem: LocalizedError {
        case notDownloaded(String)
        package var errorDescription: String? {
            switch self {
            case .notDownloaded(let name): "“\(name)” is still downloading from iCloud."
            }
        }
    }

    // MARK: Placeholders

    /// `.Note.md.icloud` → `Note.md`; nil for anything else.
    package static func realName(ofPlaceholder name: String) -> String? {
        guard name.hasPrefix("."), name.hasSuffix(".icloud"), name.count > 8 else { return nil }
        return String(name.dropFirst().dropLast(7))
    }

    package static func placeholder(of url: URL) -> URL {
        url.deletingLastPathComponent().appendingPathComponent("." + url.lastPathComponent + ".icloud")
    }

    /// Whether `url` is only a placeholder on this Mac.
    package static func isEvicted(_ url: URL) -> Bool {
        !FileManager.default.fileExists(atPath: url.path) && FileManager.default.fileExists(atPath: placeholder(of: url).path)
    }

    /// Asks iCloud for the file and waits for it, a few seconds at most.
    package static func download(_ url: URL, timeout: TimeInterval = 15) throws {
        guard isEvicted(url) else { return }
        try FileManager.default.startDownloadingUbiquitousItem(at: url)
        let deadline = Date().addingTimeInterval(timeout)
        while isEvicted(url) && Date() < deadline { Thread.sleep(forTimeInterval: 0.1) }
        if isEvicted(url) { throw Problem.notDownloaded(url.deletingPathExtension().lastPathComponent) }
    }

    // MARK: Reading and writing, coordinated

    package static func read(_ url: URL) throws -> String {
        try download(url)
        var result: Result<String, Error> = .failure(CocoaError(.fileReadUnknown))
        var coordinationError: NSError?
        NSFileCoordinator().coordinate(readingItemAt: url, options: [], error: &coordinationError) { url in
            result = Result { try String(contentsOf: url, encoding: .utf8) }
        }
        if let coordinationError { throw coordinationError }
        return try result.get()
    }

    /// The note's text only if it is on this Mac — never asking iCloud for
    /// it: nil for a placeholder, a file iCloud lists as not downloaded, or
    /// one that can't be read. Coordinated, as every read; for a search
    /// that goes over the whole vault (NOTE-G7), where `read`'s download
    /// would fetch every note the Mac made room by evicting.
    package static func readIfDownloaded(_ url: URL) -> String? {
        guard !isNotDownloaded(url) else { return nil }
        var text: String?
        var coordinationError: NSError?
        NSFileCoordinator().coordinate(readingItemAt: url, options: .withoutChanges, error: &coordinationError) { url in
            text = try? String(contentsOf: url, encoding: .utf8)
        }
        return coordinationError == nil ? text : nil
    }

    /// Whether `url` is in iCloud but not on this Mac: a placeholder, or a
    /// file under its own name iCloud says isn't downloaded (a dataless
    /// file — reading it would fetch it).
    package static func isNotDownloaded(_ url: URL) -> Bool {
        if isEvicted(url) { return true }
        guard let status = try? url.resourceValues(forKeys: [.ubiquitousItemDownloadingStatusKey]).ubiquitousItemDownloadingStatus else {
            return false
        }
        return status == .notDownloaded
    }

    package static func write(_ text: String, to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        var result: Result<Void, Error> = .success(())
        var coordinationError: NSError?
        NSFileCoordinator().coordinate(writingItemAt: url, options: [], error: &coordinationError) { url in
            result = Result { try text.write(to: url, atomically: true, encoding: .utf8) }
        }
        if let coordinationError { throw coordinationError }
        try result.get()
    }

    /// An empty note at `url` — never over one that is there, here or in iCloud.
    package static func create(_ url: URL) throws {
        if FileManager.default.fileExists(atPath: url.path) || isEvicted(url) { throw CocoaError(.fileWriteFileExists) }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        var result: Result<Void, Error> = .success(())
        var coordinationError: NSError?
        NSFileCoordinator().coordinate(writingItemAt: url, options: [], error: &coordinationError) { url in
            result = Result { try Data().write(to: url, options: .withoutOverwriting) }
        }
        if let coordinationError { throw coordinationError }
        try result.get()
    }

    /// A new note at `url` holding `text` — never over one that is there,
    /// here or in iCloud: the write itself refuses an existing file.
    package static func add(_ text: String, to url: URL) throws {
        if FileManager.default.fileExists(atPath: url.path) || isEvicted(url) { throw CocoaError(.fileWriteFileExists) }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        var result: Result<Void, Error> = .success(())
        var coordinationError: NSError?
        NSFileCoordinator().coordinate(writingItemAt: url, options: [], error: &coordinationError) { url in
            result = Result { try Data(text.utf8).write(to: url, options: .withoutOverwriting) }
        }
        if let coordinationError { throw coordinationError }
        try result.get()
    }

    /// Asks iCloud for a file only a placeholder is here for, and calls back
    /// on the main thread once it has come (or, after `timeout`, hasn't) —
    /// without holding the main thread meanwhile.
    @MainActor package static func whenDownloaded(_ url: URL, timeout: TimeInterval = 30, _ done: @escaping @MainActor (Bool) -> Void) {
        guard isEvicted(url) else { return done(true) }
        do {
            try FileManager.default.startDownloadingUbiquitousItem(at: url)
        } catch {
            return done(false)
        }
        let deadline = Date().addingTimeInterval(timeout)
        func poll() {
            if !isEvicted(url) { return done(true) }
            guard Date() < deadline else { return done(false) }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { MainActor.assumeIsolated { poll() } }
        }
        poll()
    }

    package static func move(_ from: URL, to: URL) throws {
        var result: Result<Void, Error> = .success(())
        var coordinationError: NSError?
        NSFileCoordinator().coordinate(
            writingItemAt: from, options: .forMoving, writingItemAt: to, options: .forReplacing, error: &coordinationError
        ) { from, to in
            result = Result { try FileManager.default.moveItem(at: from, to: to) }
        }
        if let coordinationError { throw coordinationError }
        try result.get()
    }

    // MARK: The tree

    /// The vault's folders and files, Obsidian's way: folders first, then
    /// files, each by name as Finder sorts them (numbers by value); hidden
    /// and excluded ones left out; placeholders under their real names.
    package static func tree(of vault: NotesVault) -> NoteItem {
        func walk(_ folder: URL, depth: Int, isExcluded: Bool = false) -> [NoteItem] {
            guard depth < 32,
                let children = try? FileManager.default.contentsOfDirectory(
                    at: folder, includingPropertiesForKeys: [.isDirectoryKey, .contentModificationDateKey, .creationDateKey, .fileSizeKey], options: [])
            else { return [] }
            var folders: [NoteItem] = []
            var files: [NoteItem] = []
            for child in children {
                var url = child
                var evicted = false
                if let real = realName(ofPlaceholder: child.lastPathComponent) {
                    url = child.deletingLastPathComponent().appendingPathComponent(real)
                    evicted = true
                }
                guard !vault.isHidden(url) else { continue }
                let excluded = isExcluded || vault.isExcluded(url)
                if !evicted, (try? child.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
                    var folder = NoteItem(url: url, kind: .folder, children: walk(url, depth: depth + 1, isExcluded: excluded))
                    folder.isExcluded = excluded
                    folders.append(folder)
                } else {
                    let values = try? child.resourceValues(forKeys: [.contentModificationDateKey, .creationDateKey, .fileSizeKey])
                    var file = NoteItem(url: url, kind: NoteItem.Kind(url), modified: values?.contentModificationDate ?? .distantPast, isEvicted: evicted)
                    // A placeholder's are its own, not the file's: unknown.
                    if !evicted {
                        file.created = values?.creationDate
                        file.size = values?.fileSize
                    }
                    file.isExcluded = excluded
                    files.append(file)
                }
            }
            func byName(_ a: NoteItem, _ b: NoteItem) -> Bool { a.name.localizedStandardCompare(b.name) == .orderedAscending }
            return folders.sorted(by: byName) + files.sorted(by: byName)
        }
        return NoteItem(url: vault.root, kind: .folder, children: walk(vault.root, depth: 0))
    }
}

/// A folder or a file of the vault.
package struct NoteItem: Identifiable, Equatable, Hashable, Sendable {
    package enum Kind: String, Sendable {
        case folder, note, drawing, canvas, base, image, pdf, other

        package init(_ url: URL) {
            // Before `.md`: an Excalidraw drawing is markdown too.
            if DrawingFile.isDrawing(url) {
                self = .drawing
                return
            }
            switch url.pathExtension.lowercased() {
            case "md": self = .note
            case "canvas": self = .canvas
            case "base": self = .base
            case "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "heic", "avif": self = .image
            case "pdf": self = .pdf
            default: self = .other
            }
        }
    }

    package let url: URL
    package let kind: Kind
    package var children: [NoteItem]?
    package var modified: Date = .distantPast
    /// Only a placeholder on this Mac: iCloud fetches it when opened.
    package var isEvicted = false
    /// Under Obsidian's "Excluded files": left out of the tree, kept in the index.
    package var isExcluded = false
    /// When it was made and its bytes — a base's `file.ctime` and `file.size`.
    package var created: Date?
    package var size: Int?

    package init(url: URL, kind: Kind, children: [NoteItem]? = nil, modified: Date = .distantPast, isEvicted: Bool = false, isExcluded: Bool = false) {
        self.url = url
        self.kind = kind
        self.children = children
        self.modified = modified
        self.isEvicted = isEvicted
        self.isExcluded = isExcluded
    }

    package var id: String { url.path }
    package var isFolder: Bool { kind == .folder }
    /// As Obsidian shows it: a note without `.md`, a drawing without
    /// `.excalidraw.md`, anything else whole.
    package var name: String {
        switch kind {
        case .note: url.deletingPathExtension().lastPathComponent
        case .drawing: DrawingFile.title(of: url)
        default: url.lastPathComponent
        }
    }

    package var allNotes: [NoteItem] {
        guard let children else { return kind == .note ? [self] : [] }
        return children.flatMap(\.allNotes)
    }

    package var allFiles: [NoteItem] {
        guard let children else { return [self] }
        return children.flatMap(\.allFiles)
    }

    /// The tree without what "Excluded files" lists — what the panel shows.
    package var shown: NoteItem {
        var copy = self
        copy.children = children?.filter { !$0.isExcluded }.map(\.shown)
        return copy
    }

    /// Notes and folders whose name holds `query`, the folders around them kept.
    package func filtered(_ query: String) -> NoteItem? {
        guard !query.isEmpty else { return self }
        guard let children else { return name.localizedCaseInsensitiveContains(query) ? self : nil }
        let kept = children.compactMap { $0.filtered(query) }
        if kept.isEmpty && !name.localizedCaseInsensitiveContains(query) { return nil }
        var copy = self
        copy.children = kept.isEmpty ? children : kept
        return copy
    }
}
