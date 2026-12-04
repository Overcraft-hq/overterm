import Foundation

/// A saved command. `{{name}}` marks a value asked for when it is used.
package struct Snippet: Codable, Identifiable, Equatable {
    package var id = UUID()
    package var name: String
    package var command: String

    package init(id: UUID = UUID(), name: String, command: String) {
        self.id = id
        self.name = name
        self.command = command
    }

    /// Placeholder names in order of first appearance, without repeats.
    package var placeholders: [String] {
        var seen: [String] = []
        for name in Self.placeholderNames(in: command) where !seen.contains(name) {
            seen.append(name)
        }
        return seen
    }

    /// The command with each `{{name}}` replaced by `values[name]`
    /// (missing ones left as they are).
    package func filled(with values: [String: String]) -> String {
        var result = command
        for (name, value) in values {
            result = result.replacingOccurrences(of: "{{\(name)}}", with: value)
        }
        return result
    }

    private static func placeholderNames(in text: String) -> [String] {
        var names: [String] = []
        var rest = text[...]
        while let open = rest.range(of: "{{"), let close = rest[open.upperBound...].range(of: "}}") {
            let name = rest[open.upperBound..<close.lowerBound].trimmingCharacters(in: .whitespaces)
            if !name.isEmpty, name.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" }) {
                names.append(name)
            }
            rest = rest[close.upperBound...]
        }
        return names
    }
}

/// Snippets, kept as a JSON file you can also edit by hand — in Overterm's
/// editor (⌘K's Open Snippets File) or anywhere else: the file is watched,
/// as settings.json is, and a save from the panel reads an edit it hasn't
/// seen yet first, so it never writes over one.
@MainActor
package final class SnippetStore: ObservableObject {
    @Published package private(set) var snippets: [Snippet] = []
    package let url: URL

    /// The panel's filter (EDIT-U11): this window's, never saved.
    @Published package var filter = ""
    /// What the panel lists, in the saved order: every snippet, or those
    /// the filter matches. The keyboard walks these.
    package var shown: [Snippet] { Self.matching(snippets, filter: filter) }

    /// The file as last read or written, to tell an outside edit from our own.
    private var known: Data?
    /// The file on disk doesn't decode (an edit half made, a typo): the list
    /// stays as it was, and the next save sets the file aside first.
    private var unreadable = false
    /// The file is there but couldn't be read (its permissions, say): the
    /// list stays as it was, and nothing is changed or written until it
    /// reads again — a save would write over what it holds.
    package private(set) var readFailed = false
    /// Where an unreadable file goes before a save (a test's stand-in
    /// fails); nil: it couldn't be moved, and nothing is written over it.
    package var setAside: (URL) -> URL? = { UnreadableFile.setAside($0) }
    private var watcher: DirectoryWatcher?

    package static var defaultURL: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("snippets.json")
    }

    /// What a first run used to be planted with, up to v1.31.1: five
    /// invented commands — someone else's deploy script, a task runner this
    /// repository doesn't have. They are dropped from the file the next time
    /// it is read, matched name *and* command, so one you edited or wrote
    /// yourself stays. The list starts empty now.
    private static let planted: Set<[String]> = [
        ["Validate everything", "mise run validate"],
        ["Deploy a service", "infra/scripts/deploy.sh release {{service}}"],
        ["Rollout status", "infra/scripts/deploy.sh status"],
        ["Open a PR", "gh pr create --fill --draft"],
        ["Worktrees", "git worktree list"],
    ]

    /// `snippets` without the planted ones. Pure, so what it spares is tested.
    package static func withoutPlanted(_ snippets: [Snippet]) -> [Snippet] {
        snippets.filter { !planted.contains([$0.name, $0.command]) }
    }

    /// `watch`: follow the file on disk (the app's stores; a test reads it
    /// again with `reload()`). Its folder is the support folder — an
    /// isolated run's own.
    package init(url: URL = defaultURL, watch: Bool = true) {
        self.url = url
        let data: Data?
        switch Self.read(url) {
        case .data(let bytes): data = bytes
        case .missing: data = nil
        case .failed:
            data = nil
            readFailed = true
        }
        known = data
        if readFailed {
            // Read again at the next reload; the list starts empty.
        } else if let data, let saved = try? JSONDecoder().decode([Snippet].self, from: data) {
            snippets = Self.withoutPlanted(saved)
            // Only when it dropped something: a save on every launch would
            // rewrite a file the user may be editing by hand.
            if snippets.count != saved.count { save() }
        } else if data == nil {
            // Nothing written until there is a snippet to write.
        } else {
            // Unreadable: set aside, so the next save doesn't write over what
            // was in it; the list starts empty. Not moved: the next write
            // tries again first, and writes nothing while it can't.
            unreadable = setAside(url) == nil
            known = unreadable ? data : nil
        }
        if watch {
            // FSEvents follows a folder that exists (Settings' reason).
            let directory = url.deletingLastPathComponent()
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            watcher = DirectoryWatcher(root: directory, latency: 0.2) { [weak self] _ in self?.reload() }
        }
    }

    /// Reads the file again when it changed since it was last read or
    /// written: what the watcher does, and every write first.
    package func reload() {
        let data: Data?
        switch Self.read(url) {
        case .data(let bytes): data = bytes
        case .missing: data = nil
        case .failed:
            if !readFailed { GhosttyRuntime.logger.error("snippets.json couldn't be read: the list is kept, and nothing is saved until it can") }
            readFailed = true
            return
        }
        readFailed = false
        guard data != known else { return }
        known = data
        guard let data else {
            // Removed by hand: nothing left to keep.
            unreadable = false
            if !snippets.isEmpty { snippets = [] }
            return
        }
        guard let saved = try? JSONDecoder().decode([Snippet].self, from: data) else {
            unreadable = true
            return
        }
        unreadable = false
        let kept = Self.withoutPlanted(saved)
        if kept != snippets { snippets = kept }
    }

    /// What reading the file found: it, no file at all, or a file that
    /// couldn't be read.
    private enum Read {
        case data(Data)
        case missing
        case failed
    }

    private static func read(_ url: URL) -> Read {
        do {
            return .data(try Data(contentsOf: url))
        } catch {
            return isMissing(error) ? .missing : .failed
        }
    }

    /// Whether a read failed because there is no file — not its
    /// permissions or anything else. Pure.
    package nonisolated static func isMissing(_ error: Error) -> Bool {
        let error = error as NSError
        switch error.domain {
        case NSCocoaErrorDomain: return error.code == NSFileReadNoSuchFileError || error.code == NSFileNoSuchFileError
        case NSPOSIXErrorDomain: return error.code == Int(ENOENT)
        default: return false
        }
    }

    /// The file for the editor: made, an empty list, when nothing has been
    /// written yet.
    package func fileForEditing() -> URL {
        reload()
        if !readFailed, !FileManager.default.fileExists(atPath: url.path) { save() }
        return url
    }

    /// Whether it was saved: not while the file can't be read or set aside.
    @discardableResult
    package func upsert(_ snippet: Snippet) -> Bool {
        // An outside edit the watcher hasn't reported yet is read first:
        // this write keeps it.
        guard readyToWrite() else { return false }
        if let i = snippets.firstIndex(where: { $0.id == snippet.id }) {
            snippets[i] = snippet
        } else {
            snippets.append(snippet)
        }
        save()
        return true
    }

    /// Whether it went: not while the file can't be read or set aside.
    @discardableResult
    package func delete(_ snippet: Snippet) -> Bool {
        guard readyToWrite() else { return false }
        snippets.removeAll { $0.id == snippet.id }
        save()
        return true
    }

    /// Each word of `filter` in the name or the command, case and accents
    /// ignored; the order kept. Pure.
    package nonisolated static func matching(_ snippets: [Snippet], filter: String) -> [Snippet] {
        let words = filter.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return snippets }
        return snippets.filter { snippet in
            words.allSatisfy { snippet.name.localizedStandardContains($0) || snippet.command.localizedStandardContains($0) }
        }
    }

    /// `id` put where `target` stands — after it when it came from above,
    /// before it when from below: a row dropped on another. Pure.
    package nonisolated static func moving(_ id: UUID, onto target: UUID, in snippets: [Snippet]) -> [Snippet] {
        guard id != target, let from = snippets.firstIndex(where: { $0.id == id }), let to = snippets.firstIndex(where: { $0.id == target })
        else { return snippets }
        var result = snippets
        let moved = result.remove(at: from)
        result.insert(moved, at: to)
        return result
    }

    /// The panel's drag (EDIT-U11): the saved order is the list's.
    package func move(_ id: UUID, onto target: UUID) {
        guard readyToWrite() else { return }
        let moved = Self.moving(id, onto: target, in: snippets)
        guard moved != snippets else { return }
        snippets = moved
        save()
    }

    /// Delete…'s question (EDIT-U10): the snippet named, its command shown,
    /// Return on Cancel — there is no undo.
    package static func deleteQuestion(for snippet: Snippet) -> WriteConfirmation {
        WriteConfirmation(
            title: "Delete the snippet “\(snippet.name)”?",
            detail: "\(snippet.command)\n\nIt is removed from snippets.json; there is no undo.", button: "Delete", destroys: true)
    }

    /// The panel's Delete…: `ask` answers the question, and nothing goes
    /// before it says yes. Whether it went.
    @discardableResult
    package func delete(_ snippet: Snippet, asking ask: @MainActor (WriteConfirmation) async -> Bool) async -> Bool {
        guard await ask(Self.deleteQuestion(for: snippet)) else { return false }
        return delete(snippet)
    }

    /// Before a change: the file read again, and — when what it holds
    /// can't be decoded — set aside, kept beside it rather than lost.
    /// False when it couldn't be read, or couldn't be moved while still
    /// there: then nothing changes, and nothing is written over it.
    private func readyToWrite() -> Bool {
        reload()
        guard !readFailed else { return false }
        guard unreadable else { return true }
        if setAside(url) == nil, FileManager.default.fileExists(atPath: url.path) {
            GhosttyRuntime.logger.error("snippets.json can't be decoded nor set aside: nothing is saved over it")
            return false
        }
        unreadable = false
        return true
    }

    private func save() {
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            let data = try encoder.encode(snippets)
            try data.write(to: url, options: .atomic)
            known = data
        } catch {
            GhosttyRuntime.logger.error("snippets save failed: \(error.localizedDescription, privacy: .public)")
        }
    }
}
